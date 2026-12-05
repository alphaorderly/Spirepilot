use super::super::decision::{self, items, key, legal, model, number, s};
use super::super::Advice;
use super::briefing::valid_target;
use super::sim::simulate_steps;
use serde_json::Value;
use std::collections::HashSet;

#[derive(PartialEq, Eq)]
pub(super) struct OptionSig<'a> {
    kind: &'a str,
    model_id: &'a str,
    upgrade: i64,
    cost: i64,
    cost_x: bool,
    star_cost: i64,
    star_cost_x: bool,
    enchantment: &'a str,
    affliction: &'a str,
    playable: bool,
}

pub(super) fn option_signature<'a>(opt: &'a Value, run: &Value) -> OptionSig<'a> {
    OptionSig {
        kind: s(opt, "kind"),
        model_id: model(opt),
        upgrade: number(opt, "upgrade").unwrap_or(0),
        cost: number(opt, "cost").unwrap_or(-1),
        cost_x: opt["costX"] == true || opt["costsX"] == true,
        star_cost: number(opt, "starCost").unwrap_or(0),
        star_cost_x: opt["starCostX"] == true,
        enchantment: s(opt, "enchantment"),
        affliction: s(opt, "affliction"),
        playable: legal(opt, run, "combat"),
    }
}

/// The last settled snapshot anchors the completed-play log. Never infer plays from missing cards.
pub(crate) struct Tracking {
    settled: Value,
    advice: Advice,
}

pub(crate) enum Progress {
    Resolving,
    Paused,
    Show(Advice),
    DrawInterrupted,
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
        {
            return Progress::Stop;
        }
        let before_int = before["interruptions"].as_u64();
        let now_int = now["interruptions"].as_u64();
        if now_int != before_int {
            if now_int > before_int && now["ready"] == true {
                return Progress::DrawInterrupted;
            }
            return Progress::Stop;
        }
        let Some(plays) = now["plays"].as_array() else {
            return Progress::Stop;
        };
        let Some(delta) = plays.strip_prefix(items(before, "plays")) else {
            return Progress::Stop;
        };

        let settled_opts = items(&self.settled, "options");
        let settled_run = &self.settled["run"];
        let plan = self.advice.combat_plan.as_mut().unwrap();
        let remaining_len = plan.steps.len().saturating_sub(plan.next);
        if delta.len() >= remaining_len {
            return Progress::Stop;
        }

        // Verify each play against the remaining steps, allowing identical copy swaps!
        let mut working_steps = plan.steps[plan.next..].to_vec();
        for (idx, play) in delta.iter().enumerate() {
            let played_key = s(play, "key");
            let played_target = s(play, "target");
            let expected = &working_steps[idx];
            if played_target != expected.target {
                return Progress::Stop;
            }
            if played_key == expected.key {
                continue;
            }
            // Check copy equivalence between played_key and expected.key in the settled hand!
            let played_opt = settled_opts.iter().find(|o| key(o) == played_key);
            let expected_opt = settled_opts.iter().find(|o| key(o) == expected.key);
            let equivalent = match (played_opt, expected_opt) {
                (Some(a), Some(b)) => {
                    s(a, "kind") == "card"
                        && option_signature(a, settled_run) == option_signature(b, settled_run)
                }
                _ => false,
            };
            if !equivalent {
                return Progress::Stop;
            }
            // Swap keys in any later step that referenced played_key so it now points to the unused copy!
            let unused_key = expected.key.clone();
            working_steps[idx].key = played_key.to_owned();
            for later in &mut working_steps[idx + 1..] {
                if later.key == played_key {
                    later.key = unused_key.clone();
                }
            }
        }

        if now["ready"] == false {
            return Progress::Resolving;
        }
        if now["ready"] != true {
            return Progress::Stop;
        }
        if delta.is_empty() {
            if decision::remote_input(frame) == decision::remote_input(&self.settled)
            {
                self.settled = frame.clone();
                return Progress::Show(self.advice.clone());
            }
            return Progress::Stop;
        }
        let played: HashSet<_> = delta.iter().map(|p| s(p, "key")).collect();
        let expected: HashSet<_> = settled_opts
            .iter()
            .map(key)
            .filter(|k| !played.contains(k))
            .collect();
        let present: HashSet<_> = items(frame, "options").iter().map(key).collect();
        let next = &working_steps[delta.len()];
        if expected != present
            || !items(frame, "options").iter().any(|o| {
                key(o) == next.key
                    && legal(o, &frame["run"], "combat")
                    && valid_target(o, &next.target)
            })
        {
            return Progress::Stop;
        }
        // Commit any copy-swapped keys into the active plan
        let start = plan.next;
        plan.steps[start..].clone_from_slice(&working_steps);
        self.advice.choice = Some(next.key.clone());
        plan.next += delta.len();
        plan.outcome = simulate_steps(frame, &plan.steps[plan.next..]);
        plan.alternative = None;
        self.settled = frame.clone();
        Progress::Show(self.advice.clone())
    }
}
