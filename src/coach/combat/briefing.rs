use super::super::decision::{items, key, legal, name, number, s, tr};
use super::sim::{has_power, project_steps, simulate_steps};
use super::tracking::option_signature;
use super::types::{
    CardGuide, CombatAlternative, CombatBriefing, CombatOutcome, CombatPlan, CombatStep,
};
use super::{MAX_COMBAT_STEPS, MAX_OPENING_STEPS};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BriefingReply {
    headline: String,
    #[serde(default)]
    plan_style: String,
    summary: String,
    #[serde(default)]
    priority_target: String,
    #[serde(default)]
    target_reason: String,
    #[serde(default)]
    card_guides: Vec<CardGuideRef>,
    #[serde(default)]
    contingencies: Vec<String>,
    #[serde(default)]
    coop_note: String,
    #[serde(default)]
    opening_steps: Vec<StepRef>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CardGuideRef {
    #[serde(rename = "ref")]
    key: String,
    role: String,
    priority: usize,
    #[serde(default)]
    target: String,
    #[serde(default)]
    note: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    reason: String,
    steps: Vec<StepRef>,
    #[serde(default)]
    outcome: Option<ReplyOutcome>,
    #[serde(default)]
    alternative: Option<ReplyAlternative>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepRef {
    #[serde(rename = "ref")]
    key: String,
    target: String,
    #[serde(default)]
    why: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReplyOutcome {
    expected_block: i64,
    expected_damage_taken: i64,
    expected_kills: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplyAlternative {
    label: String,
    reason: String,
    steps: Vec<StepRef>,
}

pub(crate) fn schema(frame: &Value) -> Value {
    let refs: Vec<_> = items(frame, "options").iter().map(key).collect();
    let card_refs: Vec<_> = refs.iter().copied().filter(|k| *k != "END_TURN").collect();
    let guide_refs = if card_refs.is_empty() { &refs } else { &card_refs };
    let step_schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["ref", "target", "why"],
        "properties": {
            "ref": { "type": "string", "enum": refs },
            "target": { "type": "string" },
            "why": { "type": "string" }
        }
    });
    let card_guide_schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["ref", "role", "priority", "target", "note"],
        "properties": {
            "ref": { "type": "string", "enum": guide_refs },
            "role": {
                "type": "string",
                "enum": ["opener", "core", "finisher", "defend", "hold", "optional"]
            },
            "priority": { "type": "integer" },
            "target": { "type": "string" },
            "note": { "type": "string" }
        }
    });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": [
            "headline",
            "planStyle",
            "summary",
            "priorityTarget",
            "targetReason",
            "cardGuides",
            "contingencies",
            "coopNote",
            "openingSteps"
        ],
        "properties": {
            "headline": { "type": "string" },
            "planStyle": {
                "type": "string",
                "enum": ["aggressive", "defensive", "balanced", "setup", "coop"]
            },
            "summary": { "type": "string" },
            "priorityTarget": { "type": "string" },
            "targetReason": { "type": "string" },
            "cardGuides": { "type": "array", "items": card_guide_schema },
            "contingencies": { "type": "array", "items": { "type": "string" } },
            "coopNote": { "type": "string" },
            "openingSteps": { "type": "array", "items": step_schema }
        }
    })
}

pub(crate) fn needs_target(card: &Value) -> bool {
    matches!(s(card, "target"), "AnyEnemy" | "AnyPlayer" | "AnyAlly")
}

pub(super) fn valid_target(card: &Value, target: &str) -> bool {
    if needs_target(card) {
        !target.is_empty()
            && items(card, "targets")
                .iter()
                .any(|t| t.as_str() == Some(target))
    } else {
        target.is_empty()
    }
}

pub(super) fn format_step_label(frame: &Value, option: &Value, target: &str) -> String {
    let mut label = name(option).to_owned();
    if !target.is_empty() {
        let actors = items(frame, "enemies").iter().chain(items(frame, "allies"));
        label.push_str(" → ");
        if let Some(actor) = actors.clone().find(|actor| s(actor, "id") == target) {
            label.push_str(name(actor));
            if actors.clone().filter(|a| name(a) == name(actor)).count() > 1 {
                let suffix = target.rsplit(':').next().unwrap_or(target);
                label.push_str(&format!(" #{suffix}"));
            }
        } else {
            label.push_str(target);
        }
    }
    label
}

fn remaining_resource(
    budget: Option<i64>,
    cost: Option<i64>,
    spends_all: bool,
    gain: Option<i64>,
) -> Result<Option<i64>, ()> {
    let Some(available) = budget else {
        return Ok(None);
    };
    let spend = if spends_all {
        available
    } else {
        cost.unwrap_or(0).max(0)
    };
    if spend > available {
        return Err(());
    }
    Ok(Some(available - spend + gain.unwrap_or(0).max(0)))
}

fn validate_steps(
    frame: &Value,
    raw_steps: &[StepRef],
) -> Result<Vec<CombatStep>, String> {
    if raw_steps.len() > MAX_COMBAT_STEPS {
        return Err("Invalid combat plan length or reason".into());
    }
    let run = &frame["run"];
    let mut seen = HashSet::new();
    let mut steps = Vec::with_capacity(raw_steps.len());
    let mut energy_budget = number(run, "energy");
    let mut star_budget = number(run, "stars");

    let no_energy_gain = has_power(&run["powers"], "NO_ENERGY_GAIN");
    for (i, step) in raw_steps.iter().enumerate() {
        let option = items(frame, "options")
            .iter()
            .find(|o| key(o) == step.key)
            .ok_or("Unknown combat action")?;
        if !seen.insert(&step.key) {
            return Err("Unavailable combat action".into());
        }
        if i == 0 {
            if !legal(option, run, "combat") {
                return Err("Unavailable combat action".into());
            }
        } else if step.key != "END_TURN" && !legal(option, run, "combat") {
            // Later steps can become playable after earlier cards resolve (e.g. Clash or energy gain),
            // but unplayable negative-cost cards and unplayable Curse/Status cards cannot.
            let cost_x = option["costX"] == true || option["costsX"] == true;
            let cost = number(option, "cost").unwrap_or(-1);
            let card_type = s(option, "cardType");
            if (!cost_x && cost < 0)
                || (option["playable"] == false && matches!(card_type, "Curse" | "Status"))
            {
                return Err("Unavailable combat action".into());
            }
        }
        if !valid_target(option, &step.target) {
            return Err("Target no longer available".into());
        }
        if i + 1 < raw_steps.len()
            && (step.key == "END_TURN" || option["effectsIncomplete"] == true || number(option, "draw").is_some_and(|n| n > 0))
        {
            return Err("Plan continues beyond a turn end or draw".into());
        }
        if step.key != "END_TURN" {
            let pay_with_stars = run["payEnergyWithStars"] == true;
            let cost_x = option["costX"] == true || option["costsX"] == true;
            let cost = number(option, "cost").unwrap_or(0).max(0);
            let mut extra_stars = 0;
            if pay_with_stars && !cost_x {
                if let Some(avail) = energy_budget {
                    if cost > avail {
                        extra_stars = cost - avail;
                    }
                }
            }
            energy_budget = remaining_resource(
                energy_budget,
                Some((cost - extra_stars).max(0)),
                cost_x,
                if no_energy_gain { Some(0) } else { number(option, "energyGain") },
            )
            .map_err(|_| "Plan exceeds available energy")?;
            let star_cost = number(option, "starCost").unwrap_or(0).max(0) + extra_stars;
            star_budget = remaining_resource(
                star_budget,
                Some(star_cost),
                option["starCostX"] == true,
                number(option, "starGain"),
            )
            .map_err(|_| "Plan exceeds available stars")?;
        }
        steps.push(CombatStep {
            key: step.key.clone(),
            target: step.target.clone(),
            label: format_step_label(frame, option, &step.target),
            why: step.why.trim().to_owned(),
        });
    }
    Ok(steps)
}

fn project_outcome(
    frame: &Value,
    steps: &[CombatStep],
    fallback: Option<&ReplyOutcome>,
) -> Option<CombatOutcome> {
    simulate_steps(frame, steps).or_else(|| {
        let fb = fallback?;
        let run = &frame["run"];
        let pay_with_stars = run["payEnergyWithStars"] == true;
        let no_energy_gain = has_power(&run["powers"], "NO_ENERGY_GAIN");
        let mut energy = number(run, "energy");
        let mut stars = number(run, "stars");
        for step in steps.iter().take_while(|s| s.key != "END_TURN") {
            let opt = items(frame, "options")
                .iter()
                .find(|o| key(o) == step.key)?;
            let cost_x = opt["costX"] == true || opt["costsX"] == true;
            let cost = number(opt, "cost").unwrap_or(0).max(0);
            let mut extra_stars = 0;
            if pay_with_stars && !cost_x {
                if let Some(avail) = energy {
                    if cost > avail {
                        extra_stars = cost - avail;
                    }
                }
            }
            energy = remaining_resource(
                energy,
                Some((cost - extra_stars).max(0)),
                cost_x,
                if no_energy_gain { Some(0) } else { number(opt, "energyGain") },
            )
            .ok()?;
            let star_cost = number(opt, "starCost").unwrap_or(0).max(0) + extra_stars;
            stars = remaining_resource(
                stars,
                Some(star_cost),
                opt["starCostX"] == true,
                number(opt, "starGain"),
            )
            .ok()?;
        }
        Some(CombatOutcome {
            estimated: true,
            expected_block: fb.expected_block.max(0),
            expected_damage_taken: fb.expected_damage_taken.max(0),
            expected_kills: fb.expected_kills.min(items(frame, "enemies").len()),
            energy_left: energy.unwrap_or(0),
        })
    })
}

pub(crate) fn format_actor_label(frame: &Value, target: &str) -> String {
    if target.is_empty() {
        return String::new();
    }
    let actors = items(frame, "enemies").iter().chain(items(frame, "allies"));
    if let Some(actor) = actors.clone().find(|actor| s(actor, "id") == target) {
        let mut label = name(actor).to_owned();
        if actors.clone().filter(|a| name(a) == name(actor)).count() > 1 {
            let suffix = target.rsplit(':').next().unwrap_or(target);
            label.push_str(&format!(" #{suffix}"));
        }
        label
    } else {
        target.to_owned()
    }
}

pub(crate) fn actor_alive(frame: &Value, id: &str) -> bool {
    if id.is_empty() {
        return false;
    }
    items(frame, "enemies")
        .iter()
        .chain(items(frame, "allies"))
        .any(|a| s(a, "id") == id && number(a, "hp").unwrap_or(1) > 0)
}

fn normalize_role(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "opener" => "opener",
        "core" => "core",
        "finisher" => "finisher",
        "defend" => "defend",
        "hold" => "hold",
        _ => "optional",
    }
}

fn normalize_style(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "aggressive" => "aggressive",
        "defensive" => "defensive",
        "setup" => "setup",
        "coop" => "coop",
        _ => "balanced",
    }
}

pub fn normalize_focus(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "defensive" | "safe" => "defensive",
        "aggressive" | "kill" | "offense" => "aggressive",
        "coop" | "team" => "coop",
        _ => "balanced",
    }
}

pub fn same_combat_turn(a: &Value, b: &Value) -> bool {
    if s(a, "screen") != "combat" || s(b, "screen") != "combat" {
        return false;
    }
    if s(a, "session").is_empty() || a["session"] != b["session"] {
        return false;
    }
    let ta = &a["combatTurn"];
    let tb = &b["combatTurn"];
    if ta["combatId"].is_null() || ta["combatId"] != tb["combatId"] {
        return false;
    }
    if a["run"]["turn"].is_null() || a["run"]["turn"] != b["run"]["turn"] {
        return false;
    }
    ta["playerTurn"] == true && tb["playerTurn"] == true
}

pub(crate) fn enemy_conditions_changed(before: &Value, now: &Value) -> bool {
    let removed_threat = items(before, "enemies").iter().any(|enemy| {
        number(enemy, "damage").unwrap_or(0) > 0 && !actor_alive(now, s(enemy, "id"))
    });
    removed_threat || items(now, "enemies").iter().any(|enemy| {
        items(before, "enemies")
            .iter()
            .find(|old| old["id"] == enemy["id"])
            .is_none_or(|old| {
                ["intent", "intents", "damage", "hits", "powers"]
                    .iter()
                    .any(|k| old[*k] != enemy[*k])
            })
    })
}

/// True when a new enemy appeared or a surviving enemy's attack intent changed (ignoring deaths/debuffs
/// the player's own earlier planned step intentionally caused).
pub(crate) fn enemy_intents_changed(before: &Value, now: &Value) -> bool {
    items(now, "enemies").iter().any(|enemy| {
        if number(enemy, "hp").unwrap_or(1) <= 0 {
            return false;
        }
        items(before, "enemies")
            .iter()
            .find(|old| old["id"] == enemy["id"])
            .is_none_or(|old| {
                ["intent", "intents", "damage", "hits"]
                    .iter()
                    .any(|k| old[*k] != enemy[*k])
            })
    })
}

pub fn card_keys(frame: &Value) -> HashSet<String> {
    items(frame, "options")
        .iter()
        .filter(|o| matches!(s(o, "kind"), "card" | "potion"))
        .map(|o| key(o).to_owned())
        .filter(|k| !k.is_empty())
        .collect()
}

impl CombatBriefing {
    /// Reconcile a turn-level AI briefing against the live combat frame (0ms).
    /// Survives ally card plays, enemy deaths, out-of-order self plays, and draws without blanking out.
    #[cfg(test)]
    pub fn reconcile(
        &self,
        frame: &Value,
        initial_keys: &HashSet<String>,
        prior_plays: usize,
        en: bool,
    ) -> (CombatBriefing, Option<String>, Option<String>) {
        self.reconcile_with_origin(frame, None, initial_keys, prior_plays, en)
    }

    pub fn reconcile_with_origin(
        &self,
        frame: &Value,
        origin: Option<&Value>,
        initial_keys: &HashSet<String>,
        prior_plays: usize,
        en: bool,
    ) -> (CombatBriefing, Option<String>, Option<String>) {
        let run = &frame["run"];
        let options = items(frame, "options");
        let by_key: HashMap<&str, &Value> = options.iter().map(|o| (key(o), o)).collect();

        // Match identical-copy plays against planned opening steps before filtering card guides,
        // so playing Strike #2 instead of Strike #1 advances the opening cleanly and remaps remaining keys.
        let played = items(&frame["combatTurn"], "plays").get(prior_plays..).unwrap_or_default();
        let mut opening_steps = self.opening_steps.clone();
        let mut opening_next = self.opening_next.min(opening_steps.len());
        let mut opening_stale = self.opening_stale;
        let mut key_swaps: Vec<(String, String)> = Vec::new();
        if !opening_steps.is_empty() && !opening_stale {
            let mut matched_plays = vec![false; played.len()];
            let origin_opts = origin.map(|o| items(o, "options")).unwrap_or(&[]);
            let origin_run = origin.map(|o| &o["run"]);
            while opening_next < opening_steps.len() {
                let expected = &opening_steps[opening_next];
                if let Some(pidx) = played.iter().enumerate().position(|(i, p)| {
                    !matched_plays[i] && s(p, "key") == expected.key && s(p, "target") == expected.target
                }) {
                    matched_plays[pidx] = true;
                    opening_next += 1;
                    continue;
                }
                // Check identical-copy swap (same option_signature in origin hand, same target).
                let swap_match = origin_run.and_then(|orun| {
                    let expected_opt = origin_opts.iter().find(|o| key(o) == expected.key)?;
                    if s(expected_opt, "kind") != "card" {
                        return None;
                    }
                    let expected_sig = option_signature(expected_opt, orun);
                    played.iter().enumerate().find_map(|(i, p)| {
                        if matched_plays[i] || s(p, "target") != expected.target {
                            return None;
                        }
                        let pk = s(p, "key");
                        let p_opt = origin_opts.iter().find(|o| key(o) == pk)?;
                        (s(p_opt, "kind") == "card" && option_signature(p_opt, orun) == expected_sig)
                            .then(|| (i, pk.to_owned()))
                    })
                });
                if let Some((pidx, played_key)) = swap_match {
                    let unused_key = expected.key.clone();
                    matched_plays[pidx] = true;
                    opening_steps[opening_next].key = played_key.clone();
                    for later in &mut opening_steps[opening_next + 1..] {
                        if later.key == played_key {
                            later.key = unused_key.clone();
                        }
                    }
                    key_swaps.push((played_key, unused_key));
                    opening_next += 1;
                } else {
                    break;
                }
            }
            if let Some(step) = opening_steps.get(opening_next) {
                let valid = by_key.get(step.key.as_str()).is_some_and(|opt| {
                    legal(opt, run, "combat") && valid_target(opt, &step.target)
                        && (step.target.is_empty() || actor_alive(frame, &step.target))
                });
                if !valid {
                    opening_stale = true;
                }
            }
            for step in &mut opening_steps[opening_next..] {
                if let Some(opt) = by_key.get(step.key.as_str()) {
                    if !step.target.is_empty() && (!valid_target(opt, &step.target) || !actor_alive(frame, &step.target)) {
                        opening_stale = true;
                    }
                }
            }
        }

        let mut guides = Vec::with_capacity(self.card_guides.len());
        let mut seen_guide_keys = HashSet::new();
        for g in &self.card_guides {
            let mut gkey = g.key.clone();
            for (played_k, unused_k) in &key_swaps {
                if gkey == *played_k {
                    gkey = unused_k.clone();
                } else if gkey == *unused_k {
                    gkey = played_k.clone();
                }
            }
            if !seen_guide_keys.insert(gkey.clone()) {
                continue;
            }
            let Some(opt) = by_key.get(gkey.as_str()) else {
                continue;
            };
            let target_ok = !g.target.is_empty() && valid_target(opt, &g.target) && actor_alive(frame, &g.target);
            let target = if target_ok { g.target.clone() } else { String::new() };
            let target_label = if target_ok {
                format_actor_label(frame, &target)
            } else {
                String::new()
            };
            guides.push(CardGuide {
                key: gkey,
                label: name(opt).to_owned(),
                role: g.role.clone(),
                priority: g.priority,
                target,
                target_label,
                note: g.note.clone(),
                playable: legal(opt, run, "combat") && (!needs_target(opt) || target_ok),
            });
        }

        let priority_target_alive =
            !self.priority_target.is_empty() && actor_alive(frame, &self.priority_target);
        let (priority_target, priority_target_name, target_reason) = if priority_target_alive {
            (
                self.priority_target.clone(),
                format_actor_label(frame, &self.priority_target),
                self.target_reason.clone(),
            )
        } else {
            (String::new(), String::new(), String::new())
        };

        let current_keys = card_keys(frame);
        let drawn_since = current_keys.difference(initial_keys).count();
        let stale_hint = if drawn_since > 0 {
            Some(if en {
                format!("+{drawn_since} new card(s) · ↻ Re-analyze")
            } else {
                format!("새 카드 +{drawn_since}장 · ↻ 재분석 가능")
            })
        } else if !self.priority_target.is_empty() && !priority_target_alive {
            Some(
                tr(
                    en,
                    "우선 목표 처치됨 · ↻ 재분석 가능",
                    "Priority target defeated · ↻ Re-analyze",
                )
                .to_owned(),
            )
        } else {
            None
        };

        // Pick live primary highlight: next valid opening step -> else highest-priority playable non-hold card.
        let (choice, target) = if !opening_stale {
            if let Some(step) = opening_steps.get(opening_next) {
                (
                    Some(step.key.clone()),
                    (!step.target.is_empty()).then(|| step.target.clone()),
                )
            } else {
                pick_from_guides(&guides)
            }
        } else {
            pick_from_guides(&guides)
        };

        (
            CombatBriefing {
                headline: self.headline.clone(),
                plan_style: self.plan_style.clone(),
                focus: self.focus.clone(),
                summary: self.summary.clone(),
                priority_target,
                priority_target_name,
                target_reason,
                card_guides: guides,
                contingencies: self.contingencies.clone(),
                coop_note: self.coop_note.clone(),
                opening_steps,
                opening_next,
                opening_stale,
                needs_reassessment: false,
                drawn_since,
                stale_hint,
            },
            choice,
            target,
        )
    }
}

/// The guide to highlight and its own target; a card that picks no creature has none.
pub(super) fn pick_from_guides(guides: &[CardGuide]) -> (Option<String>, Option<String>) {
    let best = guides
        .iter()
        .find(|g| g.playable && g.role != "hold");
    let choice = best.map(|g| g.key.clone());
    let target = best.and_then(|g| (!g.target.is_empty()).then(|| g.target.clone()));
    (choice, target)
}

#[cfg(test)]
pub(crate) fn parse(frame: &Value, reply: Value) -> Result<(CombatPlan, String), String> {
    parse_with_focus(frame, reply, "balanced")
}

pub(crate) fn parse_with_focus(
    frame: &Value,
    reply: Value,
    focus: &str,
) -> Result<(CombatPlan, String), String> {
    if reply.get("headline").is_some() {
        return parse_briefing(frame, reply, focus);
    }
    let reply: Reply = serde_json::from_value(reply).map_err(|_| "Invalid combat plan format")?;
    let reason = reply.reason.trim();
    if reason.is_empty() {
        return Err("Invalid combat plan length or reason".into());
    }
    let steps = validate_steps(frame, &reply.steps)?;
    let outcome = project_outcome(frame, &steps, reply.outcome.as_ref());
    let alternative = reply.alternative.and_then(|alt| {
        let alt_label = alt.label.trim();
        let alt_reason = alt.reason.trim();
        if alt_label.is_empty() || alt_reason.is_empty() || alt.steps.is_empty() {
            return None;
        }
        let alt_steps = validate_steps(frame, &alt.steps).ok()?;
        let same = alt_steps.len() == steps.len()
            && alt_steps
                .iter()
                .zip(&steps)
                .all(|(a, b)| a.key == b.key && a.target == b.target);
        if same {
            return None;
        }
        let alt_outcome = project_outcome(frame, &alt_steps, None);
        Some(CombatAlternative {
            label: alt_label.to_owned(),
            reason: alt_reason.to_owned(),
            steps: alt_steps,
            outcome: alt_outcome,
        })
    });
    Ok((
        CombatPlan {
            steps,
            next: 0,
            outcome,
            alternative,
            is_local_lethal: false,
            safety_warning: None,
            briefing: None,
        },
        reason.to_owned(),
    ))
}

fn parse_briefing(
    frame: &Value,
    reply: Value,
    focus: &str,
) -> Result<(CombatPlan, String), String> {
    let reply: BriefingReply =
        serde_json::from_value(reply).map_err(|_| "Invalid combat briefing format")?;
    let headline = reply.headline.trim();
    let summary = reply.summary.trim();
    if headline.is_empty() || summary.is_empty() {
        return Err("Invalid combat briefing headline or summary".into());
    }
    let run = &frame["run"];
    let options = items(frame, "options");
    let mut seen = HashSet::new();
    let mut card_guides = Vec::new();
    for raw in &reply.card_guides {
        let Some(opt) = options.iter().find(|o| key(o) == raw.key) else {
            return Err("Unknown combat action".into());
        };
        if !seen.insert(raw.key.as_str()) {
            continue;
        }
        let target = if valid_target(opt, &raw.target) {
            raw.target.clone()
        } else {
            String::new()
        };
        let target_label = if target.is_empty() {
            String::new()
        } else {
            format_actor_label(frame, &target)
        };
        card_guides.push(CardGuide {
            key: raw.key.clone(),
            label: name(opt).to_owned(),
            role: normalize_role(&raw.role).to_owned(),
            priority: raw.priority.max(1),
            target,
            target_label,
            note: raw.note.trim().to_owned(),
            playable: legal(opt, run, "combat") && (!needs_target(opt) || actor_alive(frame, &raw.target) && valid_target(opt, &raw.target)),
        });
    }
    card_guides.sort_by_key(|g| (g.priority, g.role == "hold"));

    let opening_raw: Vec<StepRef> = reply
        .opening_steps
        .into_iter()
        .take(MAX_OPENING_STEPS)
        .collect();
    // Keep the longest legal prefix when a later draw, unknown gain or missing target breaks the line.
    let mut opening_steps = (1..=opening_raw.len()).rev()
        .find_map(|len| validate_steps(frame, &opening_raw[..len]).ok())
        .unwrap_or_default();
    let (known, projected) = project_steps(frame, &opening_steps);
    // An unsupported action can still be the model’s pick. Its successors depend on its actual result.
    if projected.is_none() {
        opening_steps.truncate(known.len() + 1);
    }
    let outcome = if opening_steps.is_empty() { None } else { projected };

    let priority_target = if actor_alive(frame, reply.priority_target.trim()) {
        reply.priority_target.trim().to_owned()
    } else {
        String::new()
    };
    let priority_target_name = if priority_target.is_empty() {
        String::new()
    } else {
        format_actor_label(frame, &priority_target)
    };
    let contingencies: Vec<String> = reply
        .contingencies
        .into_iter()
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty())
        .take(4)
        .collect();

    let briefing = CombatBriefing {
        headline: headline.to_owned(),
        plan_style: normalize_style(&reply.plan_style).to_owned(),
        focus: normalize_focus(focus).to_owned(),
        summary: summary.to_owned(),
        priority_target,
        priority_target_name,
        target_reason: reply.target_reason.trim().to_owned(),
        card_guides,
        contingencies,
        coop_note: reply.coop_note.trim().to_owned(),
        opening_steps: opening_steps.clone(),
        opening_next: 0,
        opening_stale: false,
        needs_reassessment: false,
        drawn_since: 0,
        stale_hint: None,
    };

    Ok((
        CombatPlan {
            steps: opening_steps,
            next: 0,
            outcome,
            alternative: None,
            is_local_lethal: false,
            safety_warning: None,
            briefing: Some(briefing),
        },
        summary.to_owned(),
    ))
}

// ---------------------------------------------------------------------------
// Local 0ms Tactical Solver & End-Turn Safety Guard
// ---------------------------------------------------------------------------
