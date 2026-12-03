use super::decision::{items, key, legal, name, number, s};
use super::Advice;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct CombatStep {
    pub key: String,
    pub target: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct CombatPlan {
    pub steps: Vec<CombatStep>,
    #[serde(default)]
    pub next: usize,
}

impl CombatPlan {
    pub fn lines(&self) -> impl Iterator<Item = String> + '_ {
        self.steps.iter().enumerate().map(|(i, step)| {
            let marker = if i < self.next {
                "✓ "
            } else if i == self.next {
                "▸ "
            } else {
                ""
            };
            format!("{marker}{}. {}", i + 1, step.label)
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    reason: String,
    steps: Vec<StepRef>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepRef {
    #[serde(rename = "ref")]
    key: String,
    target: String,
}

pub(super) fn schema(frame: &Value) -> Value {
    let refs: Vec<_> = items(frame, "options").iter().map(key).collect();
    json!({
        "type":"object", "additionalProperties":false, "required":["steps","reason"],
        "properties":{
            "reason":{"type":"string"},
            "steps":{"type":"array","items":{
                "type":"object","additionalProperties":false,"required":["ref","target"],
                "properties":{"ref":{"type":"string","enum":refs},"target":{"type":"string"}}
            }}
        }
    })
}

pub(super) fn needs_target(card: &Value) -> bool {
    matches!(s(card, "target"), "AnyEnemy" | "AnyPlayer" | "AnyAlly")
}

fn valid_target(card: &Value, target: &str) -> bool {
    if needs_target(card) {
        !target.is_empty()
            && items(card, "targets")
                .iter()
                .any(|t| t.as_str() == Some(target))
    } else {
        target.is_empty()
    }
}

pub(super) fn parse(frame: &Value, reply: Value) -> Result<(CombatPlan, String), String> {
    let reply: Reply = serde_json::from_value(reply).map_err(|_| "Invalid combat plan format")?;
    let reason = reply.reason.trim();
    if reason.is_empty() || reply.steps.len() > 3 {
        return Err("Invalid combat plan length or reason".into());
    }
    let mut seen = HashSet::new();
    let mut steps = Vec::new();
    for (i, step) in reply.steps.iter().enumerate() {
        let option = items(frame, "options")
            .iter()
            .find(|o| key(o) == step.key)
            .ok_or("Unknown combat action")?;
        if !seen.insert(&step.key) || (i == 0 && !legal(option, &frame["run"], "combat")) {
            return Err("Unavailable combat action".into());
        }
        if !valid_target(option, &step.target) {
            return Err("Target no longer available".into());
        }
        if i + 1 < reply.steps.len()
            && (step.key == "END_TURN" || number(option, "draw").is_some_and(|n| n > 0))
        {
            return Err("Plan continues beyond a turn end or draw".into());
        }
        let mut label = name(option).to_owned();
        if !step.target.is_empty() {
            let actors = items(frame, "enemies").iter().chain(items(frame, "allies"));
            label.push_str(" → ");
            if let Some(actor) = actors.clone().find(|actor| s(actor, "id") == step.target) {
                label.push_str(name(actor));
                if actors.clone().filter(|a| name(a) == name(actor)).count() > 1 {
                    let suffix = step.target.rsplit(':').next().unwrap_or(&step.target);
                    label.push_str(&format!(" #{suffix}"));
                }
            } else {
                label.push_str(&step.target);
            }
        }
        steps.push(CombatStep {
            key: step.key.clone(),
            target: step.target.clone(),
            label,
        });
    }
    Ok((CombatPlan { steps, next: 0 }, reason.to_owned()))
}

/// The last settled snapshot anchors the completed-play log. Never infer plays from missing cards.
pub(super) struct Tracking {
    settled: Value,
    advice: Advice,
}

pub(super) enum Progress {
    Resolving,
    Paused,
    Show(Advice),
    Stop,
}

impl Tracking {
    pub fn start(frame: &Value, advice: &Advice) -> Option<Self> {
        let turn = &frame["combatTurn"];
        let plan = advice.combat_plan.as_ref()?;
        if plan.steps.len() < 2
            || s(frame, "session").is_empty()
            || number(&frame["run"], "turn").is_none()
            || turn["combatId"].as_u64().is_none()
            || turn["plays"].as_array().is_none()
            || turn["interruptions"].as_u64().is_none()
            || turn["ready"] != true
            || turn["playerTurn"] != true
        {
            return None;
        }
        Some(Self {
            settled: frame.clone(),
            advice: advice.clone(),
        })
    }

    pub fn observe(&mut self, frame: &Value) -> Progress {
        // Viewing deck, piles, non-travelable map, or pause during combat should not discard an active plan.
        if frame["screen"] != "combat" {
            if frame["screen"] == "idle"
                || frame["inCombat"] == true
                || (frame["screen"] == "map" && items(frame, "options").is_empty())
            {
                return Progress::Paused;
            }
            return Progress::Stop;
        }
        let before = &self.settled["combatTurn"];
        let now = &frame["combatTurn"];
        if now["playerTurn"] != true
            || self.settled["session"] != frame["session"]
            || self.settled["run"]["turn"] != frame["run"]["turn"]
            || now["combatId"] != before["combatId"]
            || now["interruptions"] != before["interruptions"]
        {
            return Progress::Stop;
        }
        let Some(plays) = now["plays"].as_array() else {
            return Progress::Stop;
        };
        let Some(delta) = plays.strip_prefix(items(before, "plays")) else {
            return Progress::Stop;
        };
        let plan = self.advice.combat_plan.as_mut().unwrap();
        let remaining = &plan.steps[plan.next..];
        if delta.len() >= remaining.len()
            || delta.iter().zip(remaining).any(|(play, step)| {
                play["key"].as_str() != Some(&step.key)
                    || play["target"].as_str() != Some(&step.target)
            })
        {
            return Progress::Stop;
        }
        if now["ready"] == false {
            return Progress::Resolving;
        }
        if now["ready"] != true {
            return Progress::Stop;
        }
        if delta.is_empty() {
            if super::decision::remote_input(frame) == super::decision::remote_input(&self.settled)
            {
                self.settled = frame.clone();
                return Progress::Show(self.advice.clone());
            }
            return Progress::Stop;
        }
        let played: HashSet<_> = delta.iter().map(|p| s(p, "key")).collect();
        let expected: HashSet<_> = items(&self.settled, "options")
            .iter()
            .map(key)
            .filter(|k| !played.contains(k))
            .collect();
        let present: HashSet<_> = items(frame, "options").iter().map(key).collect();
        let next = &remaining[delta.len()];
        if expected != present
            || !items(frame, "options").iter().any(|o| {
                key(o) == next.key
                    && legal(o, &frame["run"], "combat")
                    && valid_target(o, &next.target)
            })
        {
            return Progress::Stop;
        }
        self.advice.choice = Some(next.key.clone());
        plan.next += delta.len();
        self.settled = frame.clone();
        Progress::Show(self.advice.clone())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::coach) fn frame() -> Value {
        json!({
            "session":"game","screen":"combat","run":{"turn":1,"energy":3},
            "combatTurn":{"combatId":11,"playerTurn":true,"ready":true,"interruptions":0,"plays":[]},
            "enemies":[{"id":"slug:1","name":"Slug"},{"id":"slug:2","name":"Slug"}],
            "options":[
                {"key":"hand:a","id":"GUARD","name":"Guard","kind":"card","cost":1,"playable":true},
                {"key":"hand:b","id":"HIT","name":"Hit","kind":"card","cost":1,"target":"AnyEnemy","targets":["slug:1","slug:2"]},
                {"key":"hand:c","id":"HIT","name":"Hit","kind":"card","cost":1,"target":"AnyEnemy","targets":["slug:1","slug:2"]},
                {"key":"END_TURN","kind":"endTurn","name":"End turn"}
            ]
        })
    }

    pub(in crate::coach) fn reply() -> Value {
        json!({"reason":"Block before attacking.", "steps":[
            {"ref":"hand:a","target":""},{"ref":"hand:c","target":"slug:2"},{"ref":"hand:b","target":"slug:1"}
        ]})
    }

    pub(in crate::coach) fn play(frame: &mut Value, key: &str, target: &str) {
        frame["combatTurn"]["plays"]
            .as_array_mut()
            .unwrap()
            .push(json!({"key":key,"target":target}));
        frame["options"]
            .as_array_mut()
            .unwrap()
            .retain(|o| o["key"] != key);
        frame["run"]["energy"] = json!(frame["run"]["energy"].as_i64().unwrap() - 1);
    }

    fn accepted(frame: &Value) -> Advice {
        let (plan, detail) = parse(frame, reply()).unwrap();
        Advice {
            choice: Some(plan.steps[0].key.clone()),
            combat_plan: Some(plan),
            detail,
            ..Default::default()
        }
    }

    #[test]
    fn follows_finished_card_instances_across_intermediate_and_coalesced_frames() {
        let initial = frame();
        let mut f = initial.clone();
        let mut tracker = Tracking::start(&f, &accepted(&f)).unwrap();
        f["combatTurn"]["ready"] = json!(false);
        f["options"].as_array_mut().unwrap().remove(0);
        assert!(matches!(tracker.observe(&f), Progress::Resolving));
        f = initial;
        play(&mut f, "hand:a", "");
        play(&mut f, "hand:c", "slug:2");
        let Progress::Show(advice) = tracker.observe(&f) else {
            panic!("expected third step")
        };
        assert_eq!(advice.choice.as_deref(), Some("hand:b"));
        assert_eq!(advice.combat_target(), Some("slug:1"));
        assert_eq!(advice.combat_plan.unwrap().next, 2);
        play(&mut f, "hand:b", "slug:1");
        assert!(matches!(tracker.observe(&f), Progress::Stop));
    }

    #[test]
    fn discards_unverified_or_divergent_sequences() {
        let initial = frame();
        for variant in [
            "discard",
            "wrong copy",
            "wrong target",
            "draw",
            "energy",
            "dead target",
            "end turn",
            "new turn",
            "new fight",
            "missing log",
            "new card",
        ] {
            let mut tracker = Tracking::start(&initial, &accepted(&initial)).unwrap();
            let mut f = initial.clone();
            play(&mut f, "hand:a", "");
            match variant {
                "discard" => f["combatTurn"]["plays"] = json!([]),
                "wrong copy" => play(&mut f, "hand:b", "slug:2"),
                "wrong target" => play(&mut f, "hand:c", "slug:1"),
                "draw" => f["combatTurn"]["interruptions"] = json!(1),
                "energy" => f["run"]["energy"] = json!(0),
                "dead target" => f["options"][1]["targets"] = json!(["slug:1"]),
                "end turn" => f["combatTurn"]["playerTurn"] = json!(false),
                "new turn" => f["run"]["turn"] = json!(2),
                "new fight" => f["combatTurn"]["combatId"] = json!(12),
                "missing log" => f["combatTurn"] = Value::Null,
                "new card" => f["options"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"key":"new"})),
                _ => unreachable!(),
            }
            assert!(matches!(tracker.observe(&f), Progress::Stop), "{variant}");
        }
        let mut legacy = initial;
        legacy.as_object_mut().unwrap().remove("combatTurn");
        assert!(Tracking::start(&legacy, &accepted(&legacy)).is_none());
    }

    #[test]
    fn validates_sequence_boundaries_and_future_actions() {
        let mut f = frame();
        f["options"][2]["playable"] = json!(false);
        // A future card can become playable after an earlier card resolves.
        assert!(parse(&f, reply()).is_ok());
        let mut r = reply();
        r["steps"][0]["ref"] = json!("hand:c");
        assert!(parse(&f, r).is_err());
        for invalid in [
            json!([{"ref":"hand:a","target":""},{"ref":"hand:a","target":""}]),
            json!([{"ref":"END_TURN","target":""},{"ref":"hand:b","target":"slug:2"}]),
            json!([{"ref":"missing","target":""}]),
            json!([{"ref":"hand:a","target":"slug:1"}]),
            json!([{"ref":"hand:b","target":"missing"}]),
        ] {
            assert!(parse(&f, json!({"steps":invalid,"reason":"test"})).is_err());
        }
        f["options"][0]["draw"] = json!(1);
        assert!(parse(&f, reply()).is_err());
        assert!(parse(&f, json!({"steps":[],"reason":"Wait for the draw."})).is_ok());
    }
}
