use super::decision::{items, key, legal, model, name, number, s, tr};
use super::Advice;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const MAX_COMBAT_STEPS: usize = 6;
pub const MAX_OPENING_STEPS: usize = 4;
/// Hand entries the local solver simulates; the rest are too weak to change its answers.
const MAX_SIM_CARDS: usize = 12;
/// Search budget per analysis; repeated boards are merged, so normal hands stay far below it.
const MAX_NODES: usize = 40_000;
/// Longest play sequence the simulator explores in one turn.
const MAX_SIM_STEPS: usize = 8;

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardGuide {
    pub key: String,
    pub label: String,
    /// "opener" | "core" | "finisher" | "defend" | "hold" | "optional"
    pub role: String,
    pub priority: usize,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target_label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default = "default_true")]
    pub playable: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CombatBriefing {
    pub headline: String,
    /// "aggressive" | "defensive" | "balanced" | "setup" | "coop"
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub plan_style: String,
    /// Requested focus: "balanced" | "defensive" | "aggressive" | "coop"
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub focus: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub priority_target: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub priority_target_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target_reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub card_guides: Vec<CardGuide>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contingencies: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub coop_note: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub opening_steps: Vec<CombatStep>,
    #[serde(default)]
    pub opening_next: usize,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub opening_stale: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub needs_reassessment: bool,
    #[serde(default)]
    pub drawn_since: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct CombatStep {
    pub key: String,
    pub target: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CombatOutcome {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub estimated: bool,
    pub expected_block: i64,
    pub expected_damage_taken: i64,
    pub expected_kills: usize,
    pub energy_left: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CombatAlternative {
    pub label: String,
    pub reason: String,
    pub steps: Vec<CombatStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<CombatOutcome>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CombatPlan {
    pub steps: Vec<CombatStep>,
    #[serde(default)]
    pub next: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<CombatOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative: Option<CombatAlternative>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_local_lethal: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safety_warning: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub briefing: Option<CombatBriefing>,
}

impl CombatPlan {
    pub fn lines(&self) -> Vec<String> {
        if let Some(b) = &self.briefing {
            let mut out = Vec::new();
            if !b.headline.is_empty() {
                out.push(b.headline.clone());
            }
            if !b.priority_target_name.is_empty() {
                if b.target_reason.is_empty() {
                    out.push(format!("[TARGET] {}", b.priority_target_name));
                } else {
                    out.push(format!("[TARGET] {} — {}", b.priority_target_name, b.target_reason));
                }
            }
            for g in &b.card_guides {
                let target_part = if g.target_label.is_empty() {
                    String::new()
                } else {
                    format!(" → {}", g.target_label)
                };
                if g.note.is_empty() {
                    out.push(format!("[{}] {}{}", g.role, g.label, target_part));
                } else {
                    out.push(format!("[{}] {}{} — {}", g.role, g.label, target_part, g.note));
                }
            }
            if !b.coop_note.is_empty() {
                out.push(format!("[CO-OP] {}", b.coop_note));
            }
            for tip in &b.contingencies {
                if !tip.is_empty() {
                    out.push(format!("• {tip}"));
                }
            }
            return out;
        }
        self.steps
            .iter()
            .enumerate()
            .map(|(i, step)| {
                let marker = if i < self.next {
                    "[OK] "
                } else if i == self.next {
                    "> "
                } else {
                    ""
                };
                if step.why.is_empty() {
                    format!("{marker}{}. {}", i + 1, step.label)
                } else {
                    format!("{marker}{}. {} ({})", i + 1, step.label, step.why)
                }
            })
            .collect()
    }
}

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

pub(super) fn schema(frame: &Value) -> Value {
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

fn format_step_label(frame: &Value, option: &Value, target: &str) -> String {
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

pub(super) fn format_actor_label(frame: &Value, target: &str) -> String {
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

pub(super) fn actor_alive(frame: &Value, id: &str) -> bool {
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

pub(super) fn enemy_conditions_changed(before: &Value, now: &Value) -> bool {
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
pub(super) fn enemy_intents_changed(before: &Value, now: &Value) -> bool {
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
fn pick_from_guides(guides: &[CardGuide]) -> (Option<String>, Option<String>) {
    let best = guides
        .iter()
        .find(|g| g.playable && g.role != "hold");
    let choice = best.map(|g| g.key.clone());
    let target = best.and_then(|g| (!g.target.is_empty()).then(|| g.target.clone()));
    (choice, target)
}

pub(super) fn parse(frame: &Value, reply: Value) -> Result<(CombatPlan, String), String> {
    parse_with_focus(frame, reply, "balanced")
}

pub(super) fn parse_with_focus(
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

/// How one play's damage against one enemy is built, mirroring the game's damage hook order.
#[derive(Clone, Debug, PartialEq)]
struct HitModel {
    /// Per-hit damage in the current state (the game's own full calculation).
    now: i64,
    /// Base damage after additive hooks (Strength, enchantments); None when the bridge sent no breakdown.
    additive: Option<f64>,
    /// Product of multiplicative hooks (Vulnerable, Weak, ...) in the current state.
    multiplier: f64,
    /// Damage cap hooks (Intangible).
    cap: Option<i64>,
}

/// Power changes a play makes after it deals its damage, as read from the card's OnPlay code.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Effect {
    EnemyVulnerable,
    EnemyWeak,
    /// Strength change on enemies (negative: Disarm-style debuffs lower their attacks this turn).
    EnemyStrength(i64),
    EnemyPoison(i64),
    EnemyDoom(i64),
    SelfStrength(i64),
    SelfDexterity(i64),
    /// Vigor: bonus damage on the next powered attack card, consumed by it.
    SelfVigor(i64),
    SelfWeak,
    SelfVulnerable,
    SelfFrail,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ApplyTo {
    Target,
    AllEnemies,
    Player,
}

#[derive(Clone, Debug)]
struct SimCard {
    key: String,
    label_base: String,
    cost: i64,
    star_cost: i64,
    hits: i64,
    play_count: i64,
    block: i64,
    has_block: bool,
    aoe: bool,
    targeted: bool,
    potion: bool,
    skill: bool,
    /// Powered attack: Strength, Vulnerable and Weak apply (cards yes, potions no).
    powered: bool,
    /// Osty attack (Necrobinder): dealt by Osty, so player Strength/Vigor/Pen Nib do not apply.
    osty_attack: bool,
    valid_targets: Vec<usize>,
    /// One entry per enemy index; empty when the play deals no damage.
    hit_models: Vec<HitModel>,
    /// Untargeted total damage + block, used only to order candidates.
    rank: i64,
    effects: Vec<(Effect, ApplyTo)>,
    energy_gain: i64,
    star_gain: i64,
    /// HP the player pays to play it (Hemokinesis-style), lost before the damage resolves.
    self_hp_loss: i64,
    /// X-cost attack whose hit count is the energy spent (plus Chemical X-style bonus); spends all energy.
    x_hits: bool,
    x_bonus: i64,
    /// Creature the play must be aimed at when it is not an enemy (the player's own key for AnyPlayer potions).
    fixed_target: Option<String>,
}

impl SimCard {
    fn deals_damage(&self) -> bool {
        self.hit_models.iter().any(|m| m.now > 0 || m.additive.is_some())
    }

    /// Two plays are interchangeable when every simulated property matches (identical copies in hand).
    fn same_play(&self, other: &Self) -> bool {
        self.cost == other.cost
            && self.star_cost == other.star_cost
            && self.hits == other.hits
            && self.play_count == other.play_count
            && self.block == other.block
            && self.has_block == other.has_block
            && self.aoe == other.aoe
            && self.targeted == other.targeted
            && self.potion == other.potion
            && self.skill == other.skill
            && self.powered == other.powered
            && self.osty_attack == other.osty_attack
            && self.valid_targets == other.valid_targets
            && self.hit_models == other.hit_models
            && self.effects == other.effects
            && self.star_gain == other.star_gain
            && self.energy_gain == other.energy_gain
            && self.self_hp_loss == other.self_hp_loss
            && self.x_hits == other.x_hits
            && self.x_bonus == other.x_bonus
    }
}

#[derive(Clone, Debug)]
struct SimEnemy {
    id: String,
    name: String,
    hp: i64,
    max_hp: i64,
    block: i64,
    /// Per-hit damage and hit count for each attacking intent in the enemy's move.
    attack_intents: Vec<(i64, i64)>,
    vulnerable: bool,
    weak: bool,
    vulnerable_mult: f64,
    weak_mult: f64,
    hittable: bool,
    secondary: bool,
    initial_artifact: i64,
    initial_poison: i64,
    initial_doom: i64,
    guard: EnemyGuard,
}

impl SimEnemy {
    fn total_intent_damage(&self) -> i64 {
        self.attack_intents.iter().map(|&(d, h)| d.max(0) * h.max(0)).sum()
    }
}

/// How an enemy's powers change what the simulator may promise about killing it.
#[derive(Clone, Copy, Debug, Default)]
struct EnemyGuard {
    /// A power the simulator cannot model (revive, split, damage caps): never promise a kill.
    untrusted: bool,
    /// Every attack hit deals at most 1 damage (fallback when the bridge sent no damage cap).
    intangible: bool,
    /// Damage dealt back per attack hit (Thorns before the hit, Flame Barrier after); hits the player's block first.
    reflect: i64,
    /// Most HP this enemy can lose per hit (Hard to Kill).
    hp_loss_cap: Option<i64>,
    /// Slippery stacks: caps the next N hits to 1 HP loss each, decrementing on damage.
    slippery_stacks: i64,
    /// Hardened Shell: cumulative HP loss cap for this entire turn.
    hardened_shell: Option<i64>,
    /// Strength this enemy gains whenever the player plays a Skill (Enrage).
    enrage: i64,
    /// Block gained after the first attack card that damages it (Curl Up).
    curl_up: i64,
    /// Block gained after the first attack card that deals it unblocked damage (Skittish).
    skittish: i64,
    /// Blocked damage from powered attacks is dealt back to the attacker (Reflect).
    reflect_blocked: bool,
    /// Damage dealt to the player when it dies (Explosive).
    explosive: i64,
    /// Regen heals before Doom checks at end of enemy turn.
    regen: i64,
}

/// Everything fixed during one turn simulation.
struct Sim {
    player_known: bool,
    hp: i64,
    enemies: Vec<SimEnemy>,
    cards: Vec<SimCard>,
    self_weak: bool,
    self_vulnerable: bool,
    self_frail: bool,
    no_block: bool,
    no_energy_gain: bool,
    constrict: i64,
    pay_energy_with_stars: bool,
    pen_nib_active: bool,
    /// Vigor the player already has; it is part of every attack's current damage until consumed.
    vigor: i64,
    /// Names of playable cards left out of the simulation (draws, randomness, unmodeled effects, over the cap).
    excluded: Vec<String>,
    /// Buffer stacks: each one cancels the next instance of HP loss.
    buffer: i64,
    /// Block that arrives at end of turn before enemies act (Plating, Frost orbs).
    end_turn_block: i64,
    /// Orichalcum block gained at end of turn only when player has 0 block.
    orichalcum_block: i64,
    /// Osty HP+Block absorbing unblocked damage for Necrobinder (DieForYou).
    osty_soak: i64,
    /// Osty HP+Block redirecting pre-block powered attacks for Necrobinder (WuppysLoyalty).
    osty_pre_block_soak: i64,
    /// Tungsten Rod HP loss reduction per unblocked hit after Osty.
    tungsten_rod: i64,
    /// Beating Remnant remaining HP loss cap this turn.
    beating_remnant_left: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct EnemyBoard {
    hp: i64,
    block: i64,
    vulnerable: bool,
    weak: bool,
    artifact: i64,
    poison: i64,
    doom: i64,
    slippery_left: i64,
    hardened_shell_left: Option<i64>,
    /// Strength gained (Enrage) or lost (debuffs) this turn.
    strength_delta: i64,
    curl_up_ready: bool,
    skittish_ready: bool,
}

impl EnemyBoard {
    /// Dies immediately or to Poison at the start of the enemy turn before attacking.
    fn dies_before_attacking(&self) -> bool {
        self.hp <= 0 || self.poison >= self.hp
    }
    /// Dies this round (direct kill, Poison at enemy turn start, or Doom after Regen at enemy turn end).
    fn dies_this_round(&self, enemy: &SimEnemy) -> bool {
        if self.dies_before_attacking() {
            return true;
        }
        let hp_before_doom = (self.hp - self.poison + enemy.guard.regen).min(enemy.max_hp);
        self.doom >= hp_before_doom
    }
}

/// Mutable turn state; equal boards are merged so different orders reaching the same state are searched once.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Board {
    used: u32,
    energy: i64,
    stars: i64,
    block: i64,
    hp_lost: i64,
    strength: i64,
    dexterity: i64,
    vigor: i64,
    pen_nib_used: bool,
    weak: bool,
    vulnerable: bool,
    frail: bool,
    potions: usize,
    enemies: Vec<EnemyBoard>,
}

const SELF_WEAK_MULT: f64 = 0.75;
const SELF_VULNERABLE_MULT: f64 = 1.5;
const FRAIL_MULT: f64 = 0.75;

impl Sim {
    fn start(&self, energy: i64, stars: i64, block: i64) -> Board {
        Board {
            used: 0,
            energy,
            stars,
            block,
            hp_lost: 0,
            strength: 0,
            dexterity: 0,
            vigor: self.vigor,
            pen_nib_used: false,
            weak: self.self_weak,
            vulnerable: self.self_vulnerable,
            frail: self.self_frail,
            potions: 0,
            enemies: self
                .enemies
                .iter()
                .map(|e| EnemyBoard {
                    hp: e.hp,
                    block: e.block,
                    vulnerable: e.vulnerable,
                    weak: e.weak,
                    artifact: e.initial_artifact,
                    poison: e.initial_poison,
                    doom: e.initial_doom,
                    slippery_left: e.guard.slippery_stacks,
                    hardened_shell_left: e.guard.hardened_shell,
                    strength_delta: 0,
                    curl_up_ready: e.guard.curl_up > 0,
                    skittish_ready: e.guard.skittish > 0,
                })
                .collect(),
        }
    }

    /// Per-hit damage of a play against one enemy on this board: the game's current value, adjusted only
    /// for what changed this turn (Strength gained, Vulnerable/Weak newly applied, Vigor/Pen Nib consumed).
    fn hit_damage(&self, board: &Board, card: &SimCard, idx: usize) -> i64 {
        let model = &card.hit_models[idx];
        let enemy = &self.enemies[idx];
        let mut extra = 1.0;
        let mut strength = 0;
        if card.powered {
            if board.enemies[idx].vulnerable && !enemy.vulnerable {
                extra *= enemy.vulnerable_mult;
            }
            if !card.potion && self.pen_nib_active && board.pen_nib_used {
                extra *= 0.5;
            }
            if !card.osty_attack {
                if board.weak && !self.self_weak {
                    extra *= SELF_WEAK_MULT;
                }
                // Vigor gained this turn adds; Vigor already counted in the game's value drops once consumed.
                strength = board.strength + board.vigor - self.vigor;
            }
        }
        let mut dmg = if strength == 0 && extra == 1.0 {
            model.now
        } else {
            match model.additive {
                Some(additive) => {
                    ((additive + strength as f64).max(0.0) * model.multiplier * extra + 1e-6).floor() as i64
                }
                None => (((model.now + strength).max(0)) as f64 * extra + 1e-6).floor() as i64,
            }
        };
        if let Some(cap) = model.cap {
            dmg = dmg.min(cap);
        }
        if enemy.guard.intangible {
            dmg = dmg.min(1);
        }
        dmg.max(0)
    }

    fn primary_all_directly_dead(&self, board: &Board) -> bool {
        let has_primary = self.enemies.iter().any(|e| !e.secondary);
        !self.enemies.is_empty()
            && self
                .enemies
                .iter()
                .zip(&board.enemies)
                .filter(|(e, _)| !has_primary || !e.secondary)
                .all(|(_, b)| b.hp <= 0)
    }

    fn primary_all_dead_before_attack(&self, board: &Board) -> bool {
        let has_primary = self.enemies.iter().any(|e| !e.secondary);
        !self.enemies.is_empty()
            && self
                .enemies
                .iter()
                .zip(&board.enemies)
                .filter(|(e, _)| !has_primary || !e.secondary)
                .all(|(_, b)| b.dies_before_attacking())
    }

    /// Damage the player still takes at end of turn on this board, plus HP already lost this turn.
    /// Order matches STS2 hooks: Orichalcum/end-of-turn block -> Constrict (player turn end) ->
    /// Osty WuppysLoyalty (pre-block) -> Block -> Buffer -> Osty DieForYou -> TungstenRod -> BeatingRemnant.
    fn taken(&self, board: &Board) -> i64 {
        let orichalcum = if board.block == 0 { self.orichalcum_block } else { 0 };
        let mut block = board.block + orichalcum + self.end_turn_block;
        let mut buffer = self.buffer;
        let mut osty_pre = self.osty_pre_block_soak;
        let mut osty = self.osty_soak;
        let mut lost = 0;

        // Constrict deals unpowered damage at player AfterSideTurnEnd (before enemy turn Poison/Doom).
        if self.constrict > 0 && !self.primary_all_directly_dead(board) {
            let absorbed = block.min(self.constrict);
            block -= absorbed;
            let unblocked = self.constrict - absorbed;
            if unblocked > 0 {
                if buffer > 0 {
                    buffer -= 1;
                } else {
                    lost += (unblocked - self.tungsten_rod).max(0);
                }
            }
        }

        for (per, hits) in self.incoming_hits(board) {
            for _ in 0..hits {
                if osty_pre > 0 {
                    // WuppysLoyalty redirects the entire powered attack hit to Osty before player Block.
                    osty_pre = (osty_pre - per).max(0);
                    osty = osty.min(osty_pre);
                    continue;
                }
                let absorbed = block.min(per);
                block -= absorbed;
                let unblocked = per - absorbed;
                if unblocked > 0 {
                    if buffer > 0 {
                        buffer -= 1;
                    } else {
                        let soaked = osty.min(unblocked);
                        osty -= soaked;
                        let mut dmg = unblocked - soaked;
                        if dmg > 0 {
                            dmg = (dmg - self.tungsten_rod).max(0);
                        }
                        lost += dmg;
                    }
                }
            }
        }
        let mut total_lost = lost + board.hp_lost;
        if let Some(cap) = self.beating_remnant_left {
            total_lost = total_lost.min(cap);
        }
        total_lost
    }

    /// Per-hit damage and hit count of every living attacker on this board that survives Poison until its attack.
    fn incoming_hits(&self, board: &Board) -> Vec<(i64, i64)> {
        if self.primary_all_dead_before_attack(board) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (e, b) in self.enemies.iter().zip(&board.enemies) {
            if b.dies_before_attacking() || e.attack_intents.is_empty() {
                continue;
            }
            // Strength gained this turn passes through the multipliers already in the intent (Weak, Vulnerable).
            let mut existing = 1.0;
            if e.weak {
                existing *= e.weak_mult;
            }
            if self.self_vulnerable {
                existing *= SELF_VULNERABLE_MULT;
            }
            for &(intent_hit, hits) in &e.attack_intents {
                if hits <= 0 {
                    continue;
                }
                let mut per = (intent_hit as f64 + b.strength_delta as f64 * existing).max(0.0);
                if b.weak && !e.weak {
                    per *= e.weak_mult;
                }
                if board.vulnerable && !self.self_vulnerable {
                    per *= SELF_VULNERABLE_MULT;
                }
                let per_i64 = (per + 1e-6).floor() as i64;
                if per_i64 > 0 {
                    out.push((per_i64, hits));
                }
            }
        }
        out
    }

    /// Play one card or potion; None when it is unaffordable or the player dies mid-play.
    fn play(&self, board: &Board, ci: usize, target: Option<usize>) -> Option<Board> {
        let card = &self.cards[ci];
        // An X-cost attack spends all remaining energy and hits once per energy spent.
        let (energy_spend, star_spend, hits) = if card.x_hits {
            (board.energy, card.star_cost, board.energy + card.x_bonus)
        } else {
            let excess = (card.cost - board.energy).max(0);
            if excess > 0 && !self.pay_energy_with_stars {
                return None;
            }
            (card.cost.min(board.energy), card.star_cost + excess, card.hits)
        };
        if energy_spend > board.energy || star_spend > board.stars || hits <= 0 {
            return None;
        }
        let mut next = board.clone();
        next.used |= 1u32 << ci;
        next.energy -= energy_spend;
        next.stars -= star_spend;
        next.potions += usize::from(card.potion);

        let apply_hp_loss = |next: &mut Board, raw: i64| -> bool {
            let mut loss = (raw - self.tungsten_rod).max(0);
            if let Some(cap) = self.beating_remnant_left {
                let remaining_cap = (cap - next.hp_lost).max(0);
                loss = loss.min(remaining_cap);
            }
            next.hp_lost += loss;
            next.hp_lost < self.hp
        };

        for _ in 0..card.play_count.max(1) {
            if card.self_hp_loss > 0 && !apply_hp_loss(&mut next, card.self_hp_loss) {
                return None;
            }

            // Block resolves with the card's current preview plus Dexterity gained this turn (scaled by Frail).
            if card.has_block && (card.potion || !self.no_block) {
                let block = if card.potion {
                    card.block
                } else if self.self_frail {
                    (card.block as f64 + next.dexterity as f64 * FRAIL_MULT + 1e-6).floor() as i64
                } else if next.frail {
                    ((card.block + next.dexterity).max(0) as f64 * FRAIL_MULT + 1e-6).floor() as i64
                } else {
                    card.block + next.dexterity
                };
                next.block += block.max(0);
            }

            // Damage resolves hit by hit: reflect, then block, then Slippery/HardToKill/HardenedShell caps.
            if card.deals_damage() {
                let targets: Vec<usize> = match target {
                    Some(t) => vec![t],
                    None if card.aoe => (0..self.enemies.len())
                        .filter(|&i| self.enemies[i].hittable)
                        .collect(),
                    None => Vec::new(),
                };
                for t in targets {
                    if !self.enemies[t].hittable || next.enemies[t].hp <= 0 {
                        continue;
                    }
                    let per_hit = self.hit_damage(&next, card, t);
                    let guard = self.enemies[t].guard;
                    let mut damaged = false;
                    let mut unblocked = false;
                    for _ in 0..hits {
                        if next.enemies[t].hp <= 0 {
                            break;
                        }
                        if card.powered && !card.osty_attack && guard.reflect > 0 {
                            let absorbed = next.block.min(guard.reflect);
                            next.block -= absorbed;
                            let back_hp = guard.reflect - absorbed;
                            if back_hp > 0 && !apply_hp_loss(&mut next, back_hp) {
                                return None;
                            }
                        }
                        let enemy = &mut next.enemies[t];
                        let absorbed = enemy.block.min(per_hit);
                        enemy.block -= absorbed;
                        let mut loss = per_hit - absorbed;
                        if enemy.slippery_left > 0 && loss > 0 {
                            loss = loss.min(1);
                            enemy.slippery_left -= 1;
                        }
                        if let Some(cap) = guard.hp_loss_cap {
                            loss = loss.min(cap);
                        }
                        if let Some(rem) = enemy.hardened_shell_left.as_mut() {
                            if loss > 0 {
                                loss = loss.min(*rem);
                                *rem -= loss;
                            }
                        }
                        let was_alive = enemy.hp > 0;
                        enemy.hp = (enemy.hp - loss).max(0);
                        damaged |= per_hit > 0;
                        unblocked |= loss > 0;
                        // Reflect returns what its block stopped; Explosive goes off on death. Both hit block first.
                        let mut back = 0;
                        if card.powered && !card.osty_attack && guard.reflect_blocked {
                            back += absorbed;
                        }
                        if was_alive && next.enemies[t].hp == 0 {
                            back += guard.explosive;
                        }
                        if back > 0 {
                            let soaked = next.block.min(back);
                            next.block -= soaked;
                            let back_hp = back - soaked;
                            if back_hp > 0 && !apply_hp_loss(&mut next, back_hp) {
                                return None;
                            }
                        }
                    }
                    // Curl Up and Skittish raise block once the card has finished resolving.
                    let enemy = &mut next.enemies[t];
                    if card.powered && !card.potion && enemy.hp > 0 {
                        if enemy.curl_up_ready && damaged {
                            enemy.block += guard.curl_up;
                            enemy.curl_up_ready = false;
                        }
                        if enemy.skittish_ready && unblocked {
                            enemy.block += guard.skittish;
                            enemy.skittish_ready = false;
                        }
                    }
                }
            }

            // Powered attack cards consume Pen Nib (including Osty attacks); non-Osty attacks consume Vigor.
            if card.powered && !card.potion && card.deals_damage() {
                if !card.osty_attack {
                    next.vigor = 0;
                }
                if self.pen_nib_active {
                    next.pen_nib_used = true;
                }
            }

            // Powers land after the damage, matching the OnPlay order of cards like Bash and Uppercut.
            for &(effect, to) in &card.effects {
                let enemies: Vec<usize> = match to {
                    ApplyTo::Target => target.into_iter().collect(),
                    ApplyTo::AllEnemies => (0..self.enemies.len())
                        .filter(|&i| self.enemies[i].hittable)
                        .collect(),
                    ApplyTo::Player => Vec::new(),
                };
                match effect {
                    Effect::EnemyVulnerable => {
                        for i in enemies {
                            if next.enemies[i].hp <= 0 { continue; }
                            if next.enemies[i].artifact > 0 {
                                next.enemies[i].artifact -= 1;
                            } else {
                                next.enemies[i].vulnerable = true;
                            }
                        }
                    }
                    Effect::EnemyWeak => {
                        for i in enemies {
                            if next.enemies[i].hp <= 0 { continue; }
                            if next.enemies[i].artifact > 0 {
                                next.enemies[i].artifact -= 1;
                            } else {
                                next.enemies[i].weak = true;
                            }
                        }
                    }
                    Effect::EnemyStrength(n) => {
                        for i in enemies {
                            if next.enemies[i].hp <= 0 { continue; }
                            if n < 0 && next.enemies[i].artifact > 0 {
                                next.enemies[i].artifact -= 1;
                            } else {
                                next.enemies[i].strength_delta += n;
                            }
                        }
                    }
                    Effect::EnemyPoison(n) => {
                        for i in enemies {
                            if next.enemies[i].hp <= 0 { continue; }
                            if n > 0 && next.enemies[i].artifact > 0 {
                                next.enemies[i].artifact -= 1;
                            } else if n > 0 {
                                next.enemies[i].poison += n;
                            }
                        }
                    }
                    Effect::EnemyDoom(n) => {
                        for i in enemies {
                            if next.enemies[i].hp <= 0 { continue; }
                            if n > 0 && next.enemies[i].artifact > 0 {
                                next.enemies[i].artifact -= 1;
                            } else if n > 0 {
                                next.enemies[i].doom += n;
                            }
                        }
                    }
                    Effect::SelfVigor(n) => next.vigor += n,
                    Effect::SelfStrength(n) => next.strength += n,
                    Effect::SelfDexterity(n) => next.dexterity += n,
                    Effect::SelfWeak => next.weak = true,
                    Effect::SelfVulnerable => next.vulnerable = true,
                    Effect::SelfFrail => next.frail = true,
                }
            }
            if !self.no_energy_gain {
                next.energy += card.energy_gain;
            }
            next.stars += card.star_gain;
            if card.skill {
                for (enemy, sim) in next.enemies.iter_mut().zip(&self.enemies) {
                    if enemy.hp > 0 {
                        enemy.strength_delta += sim.guard.enrage;
                    }
                }
            }
        }
        Some(next)
    }
}

#[derive(Clone, Debug, Default)]
pub struct TacticalAnalysis {
    pub incoming_damage: i64,
    pub current_block: i64,
    pub unblocked_incoming: i64,
    pub min_damage_taken: i64,
    pub max_total_block: i64,
    pub max_single_target_damage: i64,
    pub killable_enemies: Vec<String>,
    pub next_turn_guaranteed_damage: i64,
    pub next_turn_max_damage: i64,
    pub next_turn_no_attack_enemies: Vec<String>,
    pub next_turn_heavy_threat_enemies: Vec<String>,
    pub allies_acting: usize,
    pub allies_total: usize,
    pub lethal_plan: Option<CombatPlan>,
    lethal_choices: Vec<(usize, CombatPlan)>,
    pub card_previews: HashMap<String, String>,
    pub safety_warning: Option<String>,
    /// The search hit its node budget, so min/max figures are estimates (a found lethal is still exact).
    pub truncated: bool,
    uncertain_effects: bool,
    /// Playable cards the simulation did not consider.
    pub excluded_cards: Vec<String>,
}

impl TacticalAnalysis {
    pub fn to_prompt_json(&self) -> Value {
        // Keys use neutral game vocabulary ("defeat", "clear") rather than "kill"/"lethal": provider safety
        // classifiers have rejected combat prompts whose framing read like real-world violence.
        let mut obj = json!({
            "incomingDamage": self.incoming_damage,
            "currentBlock": self.current_block,
            "unblockedIncoming": self.unblocked_incoming,
            "clearFound": self.lethal_plan.is_some(),
            "minDamageTaken": self.min_damage_taken,
            "maxTotalBlock": self.max_total_block,
            "maxSingleTargetDamage": self.max_single_target_damage,
            "defeatableEnemies": self.killable_enemies,
        });
        let refs = |steps: &[CombatStep]| -> Vec<Value> {
            steps.iter().map(|step| json!({"ref": step.key, "target": step.target})).collect()
        };
        if let Some(plan) = &self.lethal_plan {
            // Hand the verified, ordered clearing line to the model so it confirms it instead of rediscovering it.
            obj["clearSteps"] = json!(refs(&plan.steps));
        }
        if !self.lethal_choices.is_empty() {
            obj["clearChoices"] = json!(self.lethal_choices.iter().map(|(potions, p)| json!({
                "steps": refs(&p.steps), "hpLoss": p.outcome.as_ref().map(|o| o.expected_damage_taken),
                "potions": potions
            })).collect::<Vec<_>>());
        }
        if self.truncated || self.uncertain_effects {
            obj["tacticsEstimated"] = json!(true);
        }
        if !self.excluded_cards.is_empty() {
            // The clear/mitigation figures ignore these cards; the model may still find value in them.
            obj["notSimulated"] = json!(self.excluded_cards);
        }
        if self.allies_total > 0 {
            obj["alliesActing"] = json!(self.allies_acting);
            obj["alliesTotal"] = json!(self.allies_total);
        }
        if self.next_turn_max_damage > 0
            || !self.next_turn_no_attack_enemies.is_empty()
            || !self.next_turn_heavy_threat_enemies.is_empty()
        {
            obj["nextTurnGuaranteedDamage"] = json!(self.next_turn_guaranteed_damage);
            obj["nextTurnMaxDamage"] = json!(self.next_turn_max_damage);
            obj["nextTurnNoAttackEnemies"] = json!(self.next_turn_no_attack_enemies);
            obj["nextTurnHeavyThreatEnemies"] = json!(self.next_turn_heavy_threat_enemies);
        }
        obj
    }

    pub fn to_hud_json(&self) -> Value {
        let lethal_steps = self
            .lethal_plan
            .as_ref()
            .map(|p| p.steps.as_slice())
            .unwrap_or(&[]);
        json!({
            "incomingDamage": self.incoming_damage,
            "currentBlock": self.current_block,
            "unblockedIncoming": self.unblocked_incoming,
            "minDamageTaken": self.min_damage_taken,
            "maxTotalBlock": self.max_total_block,
            "nextTurnGuaranteedDamage": self.next_turn_guaranteed_damage,
            "nextTurnMaxDamage": self.next_turn_max_damage,
            "killableEnemies": self.killable_enemies,
            "alliesActing": self.allies_acting,
            "alliesTotal": self.allies_total,
            "lethalFound": self.lethal_plan.is_some(),
            "lethalSteps": lethal_steps,
            "lethalOutcome": self.lethal_plan.as_ref().and_then(|p| p.outcome.as_ref()),
            "cardPreviews": self.card_previews,
            "safetyWarning": self.safety_warning,
            "estimated": self.truncated || self.uncertain_effects,
            "excludedCards": self.excluded_cards,
        })
    }
}

/// How an enemy's next-turn hit differs from the value the bridge computed now: debuffs with one stack
/// left expire at the end of the coming enemy turn, and Ritual adds Strength before the next attack.
struct NextTurnShift {
    /// Multiplier removed because it expires (1.0 when nothing expires).
    expiring: f64,
    /// Multiplier that stays on next turn's hits.
    staying: f64,
    ritual: i64,
}

impl NextTurnShift {
    fn new(enemy: &Value, run: &Value, vulnerable_mult: f64, weak_mult: f64) -> Self {
        let mut shift = Self { expiring: 1.0, staying: 1.0, ritual: power_amount(&enemy["powers"], "RITUAL") };
        let mut part = |amount: i64, mult: f64| match amount {
            0 => {}
            1 => shift.expiring *= mult,
            _ => shift.staying *= mult,
        };
        part(power_amount(&enemy["powers"], "WEAK"), weak_mult);
        part(power_amount(&run["powers"], "VULNERABLE"), vulnerable_mult);
        shift
    }

    fn total(&self, now: i64, hits: i64, total_hits: i64) -> i64 {
        if now <= 0 {
            return 0;
        }
        if total_hits > hits {
            let base = now as f64 / self.expiring;
            (base + self.ritual as f64 * total_hits as f64 * self.staying).round() as i64
        } else {
            self.hit(now) * hits
        }
    }

    fn hit(&self, now: i64) -> i64 {
        if now <= 0 {
            return 0;
        }
        let base = now as f64 / self.expiring;
        (base + self.ritual as f64 * self.staying).round() as i64
    }
}

fn power_kind(id: &str) -> &str {
    id.strip_suffix("_POWER").unwrap_or(id)
}

fn power_amount(powers: &Value, needle: &str) -> i64 {
    powers
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| power_kind(s(p, "id")) == needle)
        .map(|p| number(p, "amount").unwrap_or(0).max(0))
        .sum()
}

/// Match the exact model id, accepting the game’s optional _POWER suffix.
fn has_power(powers: &Value, needle: &str) -> bool {
    powers
        .as_array()
        .is_some_and(|ps| ps.iter().any(|p| power_kind(s(p, "id")) == needle))
}

/// Player powers that either are modeled in `Sim`, are already baked into card previews, or only fire
/// outside single-turn card-play resolution (turn start/end, draw, passive) without breaking lethal math.
fn is_safe_player_power(id: &str) -> bool {
    matches!(
        id,
        "STRENGTH"
            | "DEXTERITY"
            | "WEAK"
            | "VULNERABLE"
            | "FRAIL"
            | "BUFFER"
            | "PLATING"
            | "VIGOR"
            | "NO_BLOCK"
            | "ACCURACY"
            | "BARRICADE"
            | "BLUR"
            | "FOCUS"
            | "LOOP"
            | "DEMON_FORM"
            | "NOXIOUS_FUMES"
            | "TOOLS_OF_THE_TRADE"
            | "MACHINE_LEARNING"
            | "DARK_EMBRACE"
            | "FEEL_NO_PAIN"
            | "METALLICIZE"
            | "THORNS"
            | "RITUAL"
            | "DRAW_CARDS_NEXT_TURN"
            | "NO_DRAW"
            | "NO_ENERGY_GAIN"
            | "RETAIN_HAND"
            | "BIASED_COGNITION"
            | "WRAITH_FORM"
            | "DOUBLE_DAMAGE"
            | "CALCIFY"
            | "FASTEN"
            | "SHADOW_STEP"
            | "CLARITY"
            | "FURNACE"
            | "ARCHERY"
            | "COOLANT"
            | "PREP_TIME"
            | "RAMPART"
            | "PALE_BLUE_DOT"
            | "ENTANGLED"
            | "HEXED"
            | "AMNESIA"
            | "ENNUI"
            | "MIND_ROT"
            | "TYRANNY"
            | "PYRE"
            | "DEMESNE"
            | "FRIENDSHIP"
            | "WASTE_AWAY"
            | "AGGRESSION"
            | "FERAL"
            | "HIDDEN_ROOTS"
            | "NEUROSURGE"
            | "CONSTRICT"
            | "ORBIT"
            | "CORROSIVE_WAVE"
            | "CONSUMING_SHADOW"
            | "HAILSTORM"
            | "THE_BOMB"
            | "DIE_FOR_YOU"
            | "WUPPYS_LOYALTY"
    )
}

/// Classify enemy powers: model the ones with plain numeric effects, allow passive/non-lethal-breaking ones,
/// and distrust kills through revive/split/reactive/unknown powers.
fn enemy_guard(enemy: &Value) -> EnemyGuard {
    let cap = |guard: &mut EnemyGuard, limit: i64| {
        guard.hp_loss_cap = Some(guard.hp_loss_cap.map_or(limit, |c: i64| c.min(limit)));
    };
    let mut guard = EnemyGuard::default();
    for p in items(enemy, "powers") {
        let id = power_kind(s(p, "id"));
        let amount = number(p, "amount").unwrap_or(0).max(0);
        // Amount-driven powers without an amount cannot be simulated safely.
        let needs_amount = |guard: &mut EnemyGuard| {
            if amount == 0 {
                guard.untrusted = true;
            }
        };
        if id == "INTANGIBLE" {
            guard.intangible = true;
        } else if id == "HARD_TO_KILL" {
            needs_amount(&mut guard);
            cap(&mut guard, amount);
        } else if id == "SLIPPERY" {
            needs_amount(&mut guard);
            guard.slippery_stacks += amount;
        } else if id == "HARDENED_SHELL" {
            // Remaining cap can legitimately be 0 once exhausted this turn; only flag missing amount.
            if number(p, "amount").is_none() {
                guard.untrusted = true;
            } else {
                guard.hardened_shell = Some(guard.hardened_shell.map_or(amount, |c| c.min(amount)));
            }
        } else if id == "ENRAGE" {
            guard.enrage += amount;
        } else if id == "CURL_UP" {
            needs_amount(&mut guard);
            guard.curl_up += amount;
        } else if id == "SKITTISH" {
            if p["triggered"] != true {
                needs_amount(&mut guard);
                guard.skittish += amount;
            }
        } else if id == "REGEN" {
            guard.regen += amount;
        } else if id == "THORNS"
            || id == "FLAME_BARRIER"
            || id == "SHARP_HIDE"
            || id == "SPIKY"
        {
            needs_amount(&mut guard);
            guard.reflect += amount;
        } else if id == "REFLECT" {
            guard.reflect_blocked = true;
        } else if id == "EXPLOSIVE" {
            needs_amount(&mut guard);
            guard.explosive += amount;
        } else if !matches!(
            id,
            "STRENGTH"
                | "WEAK"
                | "VULNERABLE"
                | "RITUAL"
                | "POISON"
                | "DOOM"
                | "ARTIFACT"
                | "MINION"
                | "IMPALED"
                | "STRANGLE"
                | "SLOW"
                | "TRACKING"
                | "LOCK_ON"
                | "HEX"
                | "BARRICADE"
                | "BLUR"
                | "BURROWED"
                | "PLATING"
                | "METALLICIZE"
                | "CONSTRICT"
                | "DEMON_FORM"
                | "TERRITORIAL"
                | "HIGH_VOLTAGE"
                | "HATCH"
                | "COUNTDOWN"
                | "SLOTH"
                | "NO_BLOCK"
                | "FRAIL"
                | "VIGOR"
                | "FOCUS"
                | "DEBILITATE"
        ) {
            guard.untrusted = true;
        }
    }
    guard
}

/// Cards and potions whose results the simulator can reproduce exactly (no draws, randomness or X costs).
fn is_deterministic_sim_option(opt: &Value) -> bool {
    match s(opt, "kind") {
        "card" => {}
        "potion" => {
            if number(opt, "damage").is_none()
                && number(opt, "block").is_none()
                && items(opt, "applies").is_empty()
                && number(opt, "energyGain").is_none()
                && number(opt, "starGain").is_none()
            {
                return false;
            }
        }
        _ => return false,
    }
    // X-cost cards are simulated only when their X is a plain hit count.
    let x_hits = opt["xHits"] == true;
    if (opt["costX"] == true || opt["costsX"] == true) && !x_hits || opt["starCostX"] == true {
        return false;
    }
    if opt["effectsIncomplete"] == true || number(opt, "draw").is_some_and(|n| n > 0) {
        return false;
    }
    // Self HP loss is simulated when the bridge read its amount from the card's code.
    let pays_hp = number(opt, "selfHpLoss").is_some();
    let desc = s(opt, "description").to_ascii_lowercase();
    if opt["effectsIncomplete"].is_null() && (desc.contains("discard")
        || desc.contains("버립니다")
        || desc.contains("버리고")
        || !pays_hp && desc.contains("lose ") && desc.contains("hp")
        || !pays_hp && desc.contains("체력을") && desc.contains("잃"))
    {
        return false;
    }
    x_hits || number(opt, "cost").unwrap_or(-1) >= 0
}

/// Read the bridge's per-enemy damage breakdown, falling back to plain numbers from older bridges.
fn hit_models(opt: &Value, enemies: &[SimEnemy]) -> Vec<HitModel> {
    let base = number(opt, "damage").unwrap_or(0).max(0);
    enemies
        .iter()
        .map(|e| {
            let now = number(&opt["damageByTarget"], &e.id).unwrap_or(base).max(0);
            let parts = opt["damageModel"][e.id.as_str()].as_array();
            let additive = parts.and_then(|p| p.first()).and_then(Value::as_f64);
            let multiplier = parts
                .and_then(|p| p.get(1))
                .and_then(Value::as_f64)
                .unwrap_or(1.0);
            let cap = parts.and_then(|p| p.get(2)).and_then(Value::as_i64);
            // Keep the breakdown only when it reproduces the game's own number.
            let additive = additive.filter(|a| {
                let rebuilt = (a.max(0.0) * multiplier + 1e-6).floor() as i64;
                cap.map_or(rebuilt, |c| rebuilt.min(c)) == now
            });
            HitModel {
                now,
                additive,
                multiplier,
                cap,
            }
        })
        .collect()
}

/// Return a modeled effect only when its receiver and power are known.
fn effect_of(apply: &Value, targeted: bool, _aoe: bool, self_target: bool) -> Option<(Effect, ApplyTo)> {
    let power = power_kind(s(apply, "power"));
    let amount = number(apply, "amount").unwrap_or(0);
    let to = match s(apply, "to") {
        "self" => ApplyTo::Player,
        "allEnemies" => ApplyTo::AllEnemies,
        "target" if targeted => ApplyTo::Target,
        // A potion's chosen creature is the player when it targets the player side (Strength Potion).
        "target" if self_target => ApplyTo::Player,
        "target" => return None,
        // Loop variables, random picks or other players: not something the simulator can place.
        "other" => return None,
        _ => return None,
    };
    let effect = match (power, to) {
        ("STRENGTH", ApplyTo::Player) => Effect::SelfStrength(amount),
        ("DEXTERITY", ApplyTo::Player) => Effect::SelfDexterity(amount),
        ("VIGOR", ApplyTo::Player) => Effect::SelfVigor(amount),
        ("STRENGTH", _) => Effect::EnemyStrength(amount),
        ("POISON", ApplyTo::Target | ApplyTo::AllEnemies) if amount > 0 => Effect::EnemyPoison(amount),
        ("DOOM", ApplyTo::Target | ApplyTo::AllEnemies) if amount > 0 => Effect::EnemyDoom(amount),
        ("WEAK", ApplyTo::Player) => Effect::SelfWeak,
        ("VULNERABLE", ApplyTo::Player) => Effect::SelfVulnerable,
        ("FRAIL", ApplyTo::Player) => Effect::SelfFrail,
        ("VULNERABLE", _) => Effect::EnemyVulnerable,
        ("WEAK", _) => Effect::EnemyWeak,
        _ => return None,
    };
    // A branch in the card's code can skip this effect: never count on a conditional benefit,
    // but keep conditional drawbacks so the plan stays on the safe side.
    if apply["conditional"] == true && is_beneficial(effect) {
        return None;
    }
    Some((effect, to))
}

/// Effects that help the player; conditional ones are dropped instead of assumed.
fn is_beneficial(effect: Effect) -> bool {
    match effect {
        Effect::EnemyVulnerable
        | Effect::EnemyWeak
        | Effect::EnemyPoison(_)
        | Effect::EnemyDoom(_)
        | Effect::SelfVigor(_) => true,
        Effect::EnemyStrength(n) => n < 0,
        Effect::SelfStrength(n) | Effect::SelfDexterity(n) => n > 0,
        Effect::SelfWeak | Effect::SelfVulnerable | Effect::SelfFrail => false,
    }
}

/// Build the turn simulator from a combat frame; `limit` caps how many plays it considers.
fn build_sim(frame: &Value, limit: usize) -> Sim {
    let run = &frame["run"];
    let self_powers = &run["powers"];
    let enemy_vulnerable_mult = run["enemyVulnerableMultiplier"].as_f64().unwrap_or(1.5);
    let enemy_weak_mult = run["enemyWeakMultiplier"].as_f64().unwrap_or(0.75);
    let mut enemies = Vec::new();
    for e in items(frame, "enemies") {
        let id = s(e, "id").to_owned();
        let hp = number(e, "hp").unwrap_or(0);
        if id.is_empty() || hp <= 0 {
            continue;
        }
        let max_hp = number(e, "maxHp").unwrap_or(hp).max(hp);
        let guard = enemy_guard(e);
        let mut attack_intents: Vec<(i64, i64)> = items(e, "intents")
            .iter()
            .filter_map(|intent| {
                let d = number(intent, "damage")?;
                let h = number(intent, "hits").unwrap_or(1).max(1);
                Some((d.max(0), h))
            })
            .collect();
        if attack_intents.is_empty() {
            if let Some(dmg) = number(e, "damage") {
                let hits = number(e, "hits").unwrap_or(1).max(1);
                if dmg > 0 || s(e, "intent").contains("Attack") {
                    attack_intents.push((dmg.max(0), hits));
                }
            }
        }
        let secondary = e["isSecondary"] == true || has_power(&e["powers"], "MINION");
        let hittable = e["hittable"] != false;
        let vuln_mult = e["vulnerableMultiplier"].as_f64().unwrap_or(enemy_vulnerable_mult);
        let weak_mult = e["weakMultiplier"].as_f64().unwrap_or(enemy_weak_mult);
        enemies.push(SimEnemy {
            id,
            name: name(e).to_owned(),
            hp,
            max_hp,
            block: number(e, "block").unwrap_or(0).max(0),
            attack_intents,
            vulnerable: has_power(&e["powers"], "VULNERABLE"),
            weak: has_power(&e["powers"], "WEAK"),
            vulnerable_mult: vuln_mult,
            weak_mult,
            hittable,
            secondary,
            initial_artifact: power_amount(&e["powers"], "ARTIFACT"),
            initial_poison: power_amount(&e["powers"], "POISON"),
            initial_doom: power_amount(&e["powers"], "DOOM"),
            guard,
        });
    }
    let id_to_idx: HashMap<&str, usize> = enemies
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();

    let self_key = items(frame, "allies")
        .iter()
        .find(|a| a["isSelf"] == true)
        .map(|a| s(a, "id").to_owned());
    let mut cards = Vec::new();
    let mut excluded = Vec::new();
    for opt in items(frame, "options") {
        let kind = s(opt, "kind");
        if !matches!(kind, "card" | "potion") || !legal(opt, run, "combat") {
            continue;
        }
        // Playable cards the simulator cannot reproduce are listed so the HUD can say what it left out.
        let excluded_name = name(opt);
        if !is_deterministic_sim_option(opt) {
            excluded.push(excluded_name.to_owned());
            continue;
        }
        let target_type = s(opt, "target");
        // A random target is only predictable while a single hittable enemy is left; then it behaves like AoE.
        if target_type == "RandomEnemy" && enemies.iter().filter(|e| e.hittable).count() != 1 {
            excluded.push(excluded_name.to_owned());
            continue;
        }
        let aoe = target_type == "AllEnemies" || target_type == "RandomEnemy";
        let targeted = target_type == "AnyEnemy";
        let hits = number(opt, "hits").unwrap_or(1).max(1);
        let has_block = number(opt, "block").is_some();
        let block = number(opt, "block").unwrap_or(0).max(0);
        let models = hit_models(opt, &enemies);
        let has_damage = models.iter().any(|m| m.now > 0 || m.additive.is_some());
        let effects: Option<Vec<_>> = items(opt, "applies").iter()
            .map(|a| effect_of(a, targeted, aoe, kind == "potion" && matches!(target_type, "Self" | "AnyPlayer")))
            .collect();
        let Some(effects) = effects else {
            excluded.push(excluded_name.to_owned());
            continue;
        };
        // A player-side pick is aimed at the player; skip it when the player is not a valid pick.
        let fixed_target = if matches!(target_type, "AnyPlayer" | "AnyAlly") {
            match &self_key {
                Some(me) if items(opt, "targets").iter().any(|t| t.as_str() == Some(me)) => Some(me.clone()),
                _ => {
                    excluded.push(excluded_name.to_owned());
                    continue;
                }
            }
        } else {
            None
        };
        let energy_gain = number(opt, "energyGain").unwrap_or(0).max(0);
        let star_gain = number(opt, "starGain").unwrap_or(0).max(0);
        let x_hits = opt["xHits"] == true && has_damage;
        if !has_damage && !has_block && effects.is_empty() && energy_gain == 0 && star_gain == 0 {
            excluded.push(excluded_name.to_owned());
            continue;
        }
        let valid_targets: Vec<usize> = if targeted {
            items(opt, "targets")
                .iter()
                .filter_map(|t| t.as_str().and_then(|id| id_to_idx.get(id).copied()))
                .filter(|&i| enemies[i].hittable)
                .collect()
        } else {
            Vec::new()
        };
        if targeted && valid_targets.is_empty() {
            excluded.push(excluded_name.to_owned());
            continue;
        }
        let play_count = 1 + number(opt, "replay").unwrap_or(0).max(0);
        let osty_attack = opt["ostyAttack"] == true;
        cards.push(SimCard {
            key: key(opt).to_owned(),
            label_base: name(opt).to_owned(),
            cost: if x_hits { 0 } else { number(opt, "cost").unwrap_or(0).max(0) },
            star_cost: number(opt, "starCost").unwrap_or(0).max(0),
            hits,
            play_count,
            block,
            has_block,
            aoe,
            targeted,
            potion: kind == "potion",
            skill: s(opt, "cardType") == "Skill",
            powered: opt["powered"].as_bool().unwrap_or(kind == "card"),
            osty_attack,
            valid_targets,
            rank: (number(opt, "damage").unwrap_or(0).max(0) * hits + block) * play_count,
            hit_models: if has_damage { models } else { Vec::new() },
            effects,
            energy_gain,
            star_gain,
            self_hp_loss: number(opt, "selfHpLoss").unwrap_or(0).max(0),
            x_hits,
            x_bonus: number(opt, "xBonus").unwrap_or(0),
            fixed_target,
        });
    }
    // Strongest plays first; setup cards stay in because order now matters. Identical copies end up adjacent.
    cards.sort_by(|a, b| {
        b.rank
            .cmp(&a.rank)
            .then_with(|| a.potion.cmp(&b.potion))
            .then_with(|| a.cost.cmp(&b.cost))
            .then_with(|| a.key.cmp(&b.key))
    });
    for dropped in cards.iter().skip(limit.min(31)) {
        excluded.push(dropped.label_base.clone());
    }
    cards.truncate(limit.min(31));
    let mut seen_names = std::collections::HashSet::new();
    excluded.retain(|n| seen_names.insert(n.clone()));
    // Re-sort so identical copies are adjacent for duplicate pruning, keeping the rank order otherwise.
    let mut grouped: Vec<SimCard> = Vec::with_capacity(cards.len());
    for card in cards {
        match grouped.iter().rposition(|c| c.same_play(&card)) {
            Some(pos) => grouped.insert(pos + 1, card),
            None => grouped.push(card),
        }
    }

    Sim {
        player_known: items(run, "powers")
            .iter()
            .all(|p| is_safe_player_power(power_kind(s(p, "id")))),
        hp: number(run, "hp").unwrap_or(50).max(1),
        enemies,
        cards: grouped,
        self_weak: has_power(self_powers, "WEAK"),
        self_vulnerable: has_power(self_powers, "VULNERABLE"),
        self_frail: has_power(self_powers, "FRAIL"),
        no_block: has_power(self_powers, "NO_BLOCK"),
        no_energy_gain: has_power(self_powers, "NO_ENERGY_GAIN"),
        constrict: power_amount(self_powers, "CONSTRICT"),
        pay_energy_with_stars: run["payEnergyWithStars"] == true,
        pen_nib_active: run["penNibActive"] == true,
        vigor: self_powers
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| power_kind(s(p, "id")) == "VIGOR")
            .map(|p| number(p, "amount").unwrap_or(0).max(0))
            .sum(),
        excluded,
        buffer: power_amount(self_powers, "BUFFER"),
        end_turn_block: power_amount(self_powers, "PLATING") + number(run, "endTurnBlock").unwrap_or(0).max(0),
        orichalcum_block: number(run, "orichalcumBlock").unwrap_or(0).max(0),
        osty_soak: number(run, "ostySoak").unwrap_or(0).max(0),
        osty_pre_block_soak: number(run, "ostyPreBlockSoak").unwrap_or(0).max(0),
        tungsten_rod: number(run, "tungstenRod").unwrap_or(0).max(0),
        beating_remnant_left: number(run, "beatingRemnantLeft").map(|v| v.max(0)),
    }
}

struct KillLine {
    potions: usize,
    hp_lost: i64,
    energy: i64,
    plays: Vec<(usize, Option<usize>)>,
}

impl KillLine {
    fn dominates(&self, potions: usize, hp_lost: i64, steps: usize, energy: i64) -> bool {
        self.potions <= potions
            && self.hp_lost <= hp_lost
            && ((self.potions, self.hp_lost) != (potions, hp_lost)
                || (self.plays.len(), -self.energy) <= (steps, -energy))
    }
}

/// Depth-first search over play *orders*; boards reached again at the same or a shallower depth are skipped,
/// so orders that do not matter collapse while orders that do (debuffs, Strength, reactive powers) stay distinct.
struct Search<'a> {
    sim: &'a Sim,
    seen: HashMap<Board, usize>,
    nodes: usize,
    truncated: bool,
    kill_lines: Vec<KillLine>,
    min_taken: i64,
    max_block: i64,
    max_single: i64,
    killed: Vec<bool>,
}

impl Search<'_> {
    fn visit(&mut self, board: &Board, path: &mut Vec<(usize, Option<usize>)>) {
        if self.nodes >= MAX_NODES {
            self.truncated = true;
            return;
        }
        self.nodes += 1;
        self.max_block = self.max_block.max(board.block);
        let total_taken = self.sim.taken(board);
        self.min_taken = self.min_taken.min(total_taken);
        let has_primary = self.sim.enemies.iter().any(|e| !e.secondary);
        let mut all_dead = true;
        let mut all_stopped_before_attack = true;
        for (i, (enemy, start)) in board.enemies.iter().zip(&self.sim.enemies).enumerate() {
            let dealt = (start.hp + start.block) - (enemy.hp + enemy.block).max(0);
            self.max_single = self.max_single.max(dealt);
            if enemy.dies_this_round(start) {
                self.killed[i] = true;
            }
            if !has_primary || !start.secondary {
                if !enemy.dies_this_round(start) {
                    all_dead = false;
                }
                if !enemy.dies_before_attacking() {
                    all_stopped_before_attack = false;
                }
            }
        }
        if all_dead && total_taken < self.sim.hp {
            if !self.kill_lines.iter().any(|line| line.dominates(board.potions, total_taken, path.len(), board.energy)) {
                let candidate = KillLine { potions: board.potions, hp_lost: total_taken,
                    energy: board.energy, plays: path.clone() };
                self.kill_lines.retain(|line| !candidate.dominates(line.potions, line.hp_lost, line.plays.len(), line.energy));
                self.kill_lines.push(candidate);
            }
            // Stop exploring once every primary enemy dies before attacking (HP 0 or Poison),
            // except at depth 0 so max_block / max_single stats still explore the hand.
            if all_stopped_before_attack && !path.is_empty() {
                return;
            }
        }
        if path.len() >= MAX_SIM_STEPS {
            return;
        }
        let sim = self.sim;
        for ci in 0..sim.cards.len() {
            if board.used & (1u32 << ci) != 0 {
                continue;
            }
            let card = &sim.cards[ci];
            // Identical copies are interchangeable: always spend the lower-indexed copy first.
            if ci > 0 && board.used & (1u32 << (ci - 1)) == 0 && sim.cards[ci - 1].same_play(card) {
                continue;
            }
            let targets: Vec<Option<usize>> = if card.targeted {
                card.valid_targets
                    .iter()
                    .copied()
                    .filter(|&t| board.enemies[t].hp > 0)
                    .map(Some)
                    .collect()
            } else {
                vec![None]
            };
            for target in targets {
                let Some(next) = sim.play(board, ci, target) else {
                    continue;
                };
                let depth = path.len() + 1;
                if self.seen.get(&next).is_some_and(|&d| d <= depth) {
                    continue;
                }
                self.seen.insert(next.clone(), depth);
                path.push((ci, target));
                self.visit(&next, path);
                path.pop();
            }
        }
    }
}

thread_local! {
    /// The HUD, the coach and the prompt builder analyze the same frame repeatedly; reuse the last result.
    static LAST_ANALYSIS: std::cell::RefCell<Option<(Value, bool, TacticalAnalysis)>> =
        const { std::cell::RefCell::new(None) };
}

pub fn analyze(frame: &Value, en: bool) -> TacticalAnalysis {
    if let Some(hit) = LAST_ANALYSIS.with(|last| {
        last.borrow()
            .as_ref()
            .filter(|(f, e, _)| *e == en && f == frame)
            .map(|(_, _, a)| a.clone())
    }) {
        return hit;
    }
    let analysis = analyze_uncached(frame, en);
    LAST_ANALYSIS.with(|last| *last.borrow_mut() = Some((frame.clone(), en, analysis.clone())));
    analysis
}

fn analyze_uncached(frame: &Value, en: bool) -> TacticalAnalysis {
    let run = &frame["run"];
    let hp = number(run, "hp").unwrap_or(50).max(1);
    let energy = number(run, "energy").unwrap_or(0).max(0);
    let stars = number(run, "stars").unwrap_or(0).max(0);
    let current_block = number(run, "block").unwrap_or(0).max(0);

    // Next-turn threat from the bridge's enemy move patterns.
    let mut next_turn_guaranteed_damage = 0i64;
    let mut next_turn_max_damage = 0i64;
    let mut next_turn_no_attack_enemies = Vec::new();
    let mut next_turn_heavy_threat_enemies = Vec::new();
    for e in items(frame, "enemies") {
        let id = s(e, "id");
        if id.is_empty() || number(e, "hp").unwrap_or(0) <= 0 {
            continue;
        }
        let Some(pattern) = e.get("pattern").filter(|p| p.is_object()) else {
            continue;
        };
        let threat = &pattern["threat"];
        let weak_mult = e["weakMultiplier"]
            .as_f64()
            .or_else(|| run["enemyWeakMultiplier"].as_f64())
            .unwrap_or(0.75);
        let shift = NextTurnShift::new(e, run, SELF_VULNERABLE_MULT, weak_mult);
        let totals: Vec<i64> = items(pattern, "next")
            .iter()
            .filter_map(|m| {
                let d = number(m, "damage")?;
                let hits = number(m, "hits").unwrap_or(1).max(1);
                let total_hits = number(m, "totalHits").unwrap_or(hits).max(hits);
                Some(shift.total(d.max(0), hits, total_hits))
            })
            .collect();
        let max_next = if !totals.is_empty() {
            totals.iter().copied().max().unwrap_or(0)
        } else {
            number(threat, "nextMaxDamage").unwrap_or(0).max(0)
        };
        next_turn_max_damage += max_next;
        let guaranteed_atk = threat["nextGuaranteedAttack"] == true;
        if guaranteed_atk {
            next_turn_guaranteed_damage += totals.iter().copied().min().unwrap_or(max_next);
        }
        if threat["nextNoAttack"] == true {
            next_turn_no_attack_enemies.push(id.to_owned());
        }
        // The bridge owns the heavy-threat rule (it scales with player HP); older bridges fall back here.
        let heavy = match threat["heavy"].as_bool() {
            Some(heavy) => heavy,
            None => (guaranteed_atk && max_next >= 16) || threat["nextHeavyDebuff"] == true,
        };
        if heavy {
            next_turn_heavy_threat_enemies.push(id.to_owned());
        }
    }

    let sim = build_sim(frame, MAX_SIM_CARDS);
    let incoming_damage: i64 = sim.enemies.iter().map(SimEnemy::total_intent_damage).sum();
    let unblocked_incoming = (incoming_damage - current_block).max(0);
    // With no plays at all: end-of-turn block and Buffer already soften the hit.
    let idle_taken = sim.taken(&sim.start(energy, stars, current_block));

    let mut has_free_benign_card = false;
    let mut has_playable_block_card = false;
    for opt in items(frame, "options") {
        if s(opt, "kind") != "card" || !legal(opt, run, "combat") {
            continue;
        }
        let cost = number(opt, "cost").unwrap_or(-1);
        let star_cost = number(opt, "starCost").unwrap_or(0).max(0);
        if number(opt, "block").unwrap_or(0) > 0 && cost <= energy && star_cost <= stars {
            has_playable_block_card = true;
        }
        let ct = s(opt, "cardType");
        if cost == 0 && star_cost == 0 && opt["costX"] != true && ct != "Curse" && ct != "Status" {
            has_free_benign_card = true;
        }
    }

    let allies_raw = items(frame, "allies");
    let has_is_self = allies_raw.iter().any(|a| a.get("isSelf").is_some());
    let (allies_total, allies_acting) = if has_is_self {
        let others: Vec<_> = allies_raw
            .iter()
            .filter(|a| a["isSelf"] != true && number(a, "hp").unwrap_or(1) > 0)
            .collect();
        (others.len(), others.iter().filter(|a| a["ready"] != true).count())
    } else if allies_raw.len() > 1 {
        let acting = allies_raw
            .iter()
            .filter(|a| a["ready"] != true)
            .count()
            .saturating_sub(1);
        (allies_raw.len() - 1, acting)
    } else {
        (0, 0)
    };

    let mut analysis = TacticalAnalysis {
        incoming_damage,
        current_block,
        unblocked_incoming,
        min_damage_taken: idle_taken,
        max_total_block: current_block,
        next_turn_guaranteed_damage,
        next_turn_max_damage,
        next_turn_no_attack_enemies,
        next_turn_heavy_threat_enemies,
        allies_acting,
        allies_total,
        excluded_cards: sim.excluded.clone(),
        uncertain_effects: !sim.player_known || sim.enemies.iter().any(|e| e.guard.untrusted) || !sim.excluded.is_empty(),
        ..Default::default()
    };

    if !sim.enemies.is_empty() {
        let start = sim.start(energy, stars, current_block);
        let mut search = Search {
            sim: &sim,
            seen: HashMap::new(),
            nodes: 0,
            truncated: false,
            kill_lines: Vec::new(),
            min_taken: sim.taken(&start),
            max_block: current_block,
            max_single: 0,
            killed: vec![false; sim.enemies.len()],
        };
        search.visit(&start, &mut Vec::new());

        analysis.min_damage_taken = search.min_taken;
        analysis.max_total_block = search.max_block;
        analysis.max_single_target_damage = search.max_single;
        analysis.truncated = search.truncated;
        let board_known = sim.player_known && sim.enemies.iter().all(|e| !e.guard.untrusted);
        for (i, e) in sim.enemies.iter().enumerate() {
            if board_known && search.killed[i] {
                analysis.killable_enemies.push(e.id.clone());
            }
        }

        // A HP/potion tradeoff belongs to the turn model. Only a single nondominated cost
        // can take over the HUD automatically.
        if board_known {
            let mut plans: Vec<_> = search.kill_lines.iter().filter_map(|line| {
                lethal_plan(frame, &sim, &start, &line.plays, en).map(|plan| (line.potions, plan))
            }).collect();
            let complete_cost_search = !search.truncated && sim.excluded.is_empty();
            let no_tradeoff = search.kill_lines.first().is_some_and(|line| line.potions == 0 && line.hp_lost == 0);
            if plans.len() == 1 && (complete_cost_search || no_tradeoff) {
                analysis.lethal_plan = plans.pop().map(|(_, plan)| plan);
            } else {
                analysis.lethal_choices = plans;
            }
        }
        analysis.card_previews = sim.card_previews(&start, en);
    }

    analysis.safety_warning = build_safety_warning(
        &analysis,
        hp,
        energy,
        has_playable_block_card,
        has_free_benign_card,
        en,
    );
    analysis
}

/// Turn a simulated kill sequence into plan steps, replaying it to explain what each step does.
fn lethal_plan(
    frame: &Value,
    sim: &Sim,
    start: &Board,
    seq: &[(usize, Option<usize>)],
    en: bool,
) -> Option<CombatPlan> {
    let mut board = start.clone();
    let mut steps = Vec::with_capacity(seq.len());
    for &(ci, target_idx) in seq {
        let card = &sim.cards[ci];
        let next = sim.play(&board, ci, target_idx)?;
        let target_id = target_idx
            .map(|ti| sim.enemies[ti].id.clone())
            .or_else(|| card.fixed_target.clone())
            .unwrap_or_default();
        let label = items(frame, "options")
            .iter()
            .find(|o| key(o) == card.key)
            .map(|o| format_step_label(frame, o, &target_id))
            .unwrap_or_else(|| card.label_base.clone());
        let why = step_reason(sim, &board, &next, card, target_idx, en);
        steps.push(CombatStep {
            key: card.key.clone(),
            target: target_id,
            label,
            why,
        });
        board = next;
    }
    if steps.is_empty() {
        // Depth-0 lethal (e.g. Poison/Doom already kills all primary enemies): end turn immediately.
        let end_opt = items(frame, "options").iter().find(|o| key(o) == "END_TURN");
        let label = end_opt
            .map(|o| name(o).to_owned())
            .unwrap_or_else(|| tr(en, "턴 종료", "End Turn").to_owned());
        steps.push(CombatStep {
            key: "END_TURN".to_owned(),
            target: String::new(),
            label,
            why: tr(
                en,
                "이미 지속 피해로 처치 확정 — 턴 종료",
                "Already lethal from end-of-turn damage — end turn",
            )
            .to_owned(),
        });
    }
    Some(CombatPlan {
        steps,
        next: 0,
        outcome: Some(sim.outcome(&board)),
        alternative: None,
        is_local_lethal: true,
        safety_warning: None,
        briefing: None,
    })
}

/// One short reason for a simulated step: damage dealt, or the setup it provides.
fn step_reason(sim: &Sim, before: &Board, after: &Board, card: &SimCard, target: Option<usize>, en: bool) -> String {
    let dealt = |i: usize| (before.enemies[i].hp + before.enemies[i].block) - (after.enemies[i].hp + after.enemies[i].block);
    let mut parts = Vec::new();
    if let Some(t) = target {
        let d = dealt(t);
        if d > 0 {
            parts.push(tr(
                en,
                &format!("{} 피해 {}", sim.enemies[t].name, d),
                &format!("{d} to {}", sim.enemies[t].name),
            ).to_owned());
        }
    } else if card.aoe {
        let total: i64 = (0..sim.enemies.len()).map(dealt).sum();
        if total > 0 {
            parts.push(tr(en, &format!("전체 피해 {total}"), &format!("AoE {total}")).to_owned());
        }
    }
    for &(effect, _) in &card.effects {
        let text = match effect {
            Effect::EnemyVulnerable => tr(en, "취약 부여", "applies Vulnerable"),
            Effect::EnemyWeak => tr(en, "약화 부여", "applies Weak"),
            Effect::EnemyPoison(_) => tr(en, "독 부여", "applies Poison"),
            Effect::EnemyDoom(_) => tr(en, "파멸 부여", "applies Doom"),
            Effect::SelfStrength(_) => tr(en, "힘 획득", "gains Strength"),
            Effect::SelfDexterity(_) => tr(en, "민첩 획득", "gains Dexterity"),
            Effect::SelfVigor(_) => tr(en, "활력 획득", "gains Vigor"),
            Effect::EnemyStrength(n) if n < 0 => tr(en, "적 힘 감소", "lowers enemy Strength"),
            _ => continue,
        };
        parts.push(text.to_owned());
    }
    if card.self_hp_loss > 0 {
        parts.push(tr(en, &format!("체력 -{}", card.self_hp_loss), &format!("-{} HP", card.self_hp_loss)).to_owned());
    }
    if card.energy_gain > 0 {
        parts.push(tr(en, &format!("에너지 +{}", card.energy_gain), &format!("+{} energy", card.energy_gain)).to_owned());
    }
    parts.join(" · ")
}

/// Per-action changes let a briefing compare the same remaining plays before and after a live update.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct PlayImpact {
    hp_saved: i64,
    block_gained: i64,
    energy_used: i64,
    stars_used: i64,
    damage: Vec<(String, i64, bool)>,
}

impl Sim {
    fn start_frame(&self, frame: &Value) -> Board {
        let run = &frame["run"];
        self.start(
            number(run, "energy").unwrap_or(0).max(0),
            number(run, "stars").unwrap_or(0).max(0),
            number(run, "block").unwrap_or(0).max(0),
        )
    }

    fn play_step(&self, board: &Board, step: &CombatStep) -> Option<Board> {
        let ci = self.cards.iter().position(|c| c.key == step.key)?;
        let card = &self.cards[ci];
        if board.used & (1u32 << ci) != 0 {
            return None;
        }
        let target = if card.targeted {
            Some(
                *card
                    .valid_targets
                    .iter()
                    .find(|&&i| self.enemies[i].id == step.target && board.enemies[i].hp > 0)?,
            )
        } else {
            if card.fixed_target.as_deref().unwrap_or("") != step.target {
                return None;
            }
            None
        };
        self.play(board, ci, target)
    }

    fn impact(&self, before: &Board, after: &Board) -> PlayImpact {
        let damage = self
            .enemies
            .iter()
            .zip(before.enemies.iter().zip(&after.enemies))
            .filter_map(|(enemy, (old, new))| {
                let lost = old.hp + old.block - new.hp - new.block;
                (lost != 0).then(|| (enemy.id.clone(), lost, old.hp > 0 && new.hp == 0))
            })
            .collect();
        PlayImpact {
            hp_saved: self.taken(before) - self.taken(after),
            block_gained: after.block - before.block,
            energy_used: before.energy - after.energy,
            stars_used: before.stars - after.stars,
            damage,
        }
    }

    fn card_previews(&self, start: &Board, en: bool) -> HashMap<String, String> {
        let mut previews = HashMap::new();
        let before = self.taken(start);
        for (ci, card) in self.cards.iter().enumerate() {
            let targets: Vec<_> = if card.targeted {
                card.valid_targets.iter().copied().map(Some).collect()
            } else {
                vec![None]
            };
            let mut lines = Vec::new();
            for target in targets {
                let Some(next) = self.play(start, ci, target) else {
                    continue;
                };
                let outcome = self.outcome(&next);
                let mut parts = Vec::new();
                let why = step_reason(self, start, &next, card, target, en);
                if !why.is_empty() {
                    parts.push(why);
                }
                if next.block > start.block {
                    parts.push(format!(
                        "{} +{}",
                        tr(en, "방어", "Block"),
                        next.block - start.block
                    ));
                }
                if !outcome.estimated && outcome.expected_kills > 0 {
                    parts.push(format!(
                        "{} {}",
                        tr(en, "처치", "Kills"),
                        outcome.expected_kills
                    ));
                }
                if before != outcome.expected_damage_taken {
                    parts.push(format!(
                        "HP {} {}→{}",
                        tr(en, "손실", "loss"),
                        before,
                        outcome.expected_damage_taken
                    ));
                }
                if !parts.is_empty() {
                    let prefix = if outcome.estimated { "≈ " } else { "" };
                    lines.push(format!("{prefix}{}", parts.join(" · ")));
                }
            }
            if !lines.is_empty() {
                previews.insert(card.key.clone(), lines.join("\n"));
            }
        }
        previews
    }

    fn outcome(&self, board: &Board) -> CombatOutcome {
        CombatOutcome {
            estimated: !self.player_known || self.enemies.iter().any(|e| e.guard.untrusted),
            expected_block: board.block,
            expected_damage_taken: self.taken(board),
            expected_kills: board
                .enemies
                .iter()
                .zip(&self.enemies)
                .filter(|(b, e)| b.dies_this_round(e))
                .count(),
            energy_left: board.energy,
        }
    }
}

pub(super) fn project_steps(
    frame: &Value,
    steps: &[CombatStep],
) -> (Vec<PlayImpact>, Option<CombatOutcome>) {
    let sim = build_sim(frame, 31);
    let mut board = sim.start_frame(frame);
    let mut impacts = Vec::new();
    if sim.enemies.is_empty() {
        return (impacts, None);
    }
    for step in steps.iter().take_while(|s| s.key != "END_TURN") {
        let Some(next) = sim.play_step(&board, step) else {
            return (impacts, None);
        };
        impacts.push(sim.impact(&board, &next));
        board = next;
    }
    let outcome = Some(sim.outcome(&board));
    (impacts, outcome)
}

fn simulate_steps(frame: &Value, steps: &[CombatStep]) -> Option<CombatOutcome> {
    project_steps(frame, steps).1
}

fn build_safety_warning(
    analysis: &TacticalAnalysis,
    hp: i64,
    energy: i64,
    has_playable_block: bool,
    has_free_benign: bool,
    en: bool,
) -> Option<String> {
    if analysis.lethal_plan.is_some() || !analysis.lethal_choices.is_empty() {
        return None;
    }
    if analysis.unblocked_incoming > 0 && analysis.min_damage_taken < analysis.unblocked_incoming {
        let saved = analysis.unblocked_incoming - analysis.min_damage_taken;
        // A budget-limited search may have missed better lines, so its figures are marked as estimates.
        let approx = if analysis.truncated || analysis.uncertain_effects { "≈" } else { "" };
        return Some(if en {
            format!(
                "Incoming {} unblocked — can reduce by {approx}{} (min taken {approx}{})",
                analysis.unblocked_incoming, saved, analysis.min_damage_taken
            )
        } else {
            format!(
                "예고 피해 {} 무방비 — 최대 {approx}{} 경감 가능 (최소 피격 {approx}{})",
                analysis.unblocked_incoming, saved, analysis.min_damage_taken
            )
        });
    }
    if analysis.unblocked_incoming > 0 && has_playable_block {
        return Some(
            tr(
                en,
                "남은 에너지로 방어 카드를 낼 수 있습니다",
                "Playable block card still available",
            )
            .to_owned(),
        );
    }
    if energy == 0 && has_free_benign {
        return Some(
            tr(
                en,
                "0코스트 사용 가능 카드가 손에 남아 있습니다",
                "Playable 0-cost card still in hand",
            )
            .to_owned(),
        );
    }
    if analysis.next_turn_guaranteed_damage >= 20
        || (analysis.next_turn_guaranteed_damage >= 12
            && analysis.next_turn_guaranteed_damage * 3 >= hp)
    {
        return Some(if en {
            format!(
                "Next turn guaranteed {} dmg — consider killing or prepping defense",
                analysis.next_turn_guaranteed_damage
            )
        } else {
            format!(
                "다음 턴 확정 피해 {} 예고 — 사전 처치 또는 방어 준비 고려",
                analysis.next_turn_guaranteed_damage
            )
        });
    }
    None
}

#[allow(dead_code)]
pub fn local_lethal_advice(analysis: &TacticalAnalysis, en: bool) -> Option<Advice> {
    let plan = analysis.lethal_plan.clone()?;
    let choice = plan.steps.first().map(|s| s.key.clone());
    let kills = plan
        .outcome
        .as_ref()
        .map(|o| o.expected_kills)
        .unwrap_or(1);
    let lost = plan.outcome.as_ref()?.expected_damage_taken;
    let detail = if en {
        format!(
            "Guaranteed lethal in {} step(s) — eliminates all {} enemies with {lost} HP lost.",
            plan.steps.len(),
            kills
        )
    } else {
        format!(
            "{}수 확정 킬각 — 적 {}마리 전원 처치 (HP 손실 {lost}).",
            plan.steps.len(),
            kills
        )
    };
    Some(Advice {
        title: tr(en, "확정 킬각", "Guaranteed Lethal").to_owned(),
        detail,
        source: tr(en, "로컬 킬각 계산기", "Local Lethal Solver").to_owned(),
        choice,
        combat_plan: Some(plan),
        ..Default::default()
    })
}

pub fn is_dangerous_turn(frame: &Value, analysis: &TacticalAnalysis) -> bool {
    if !analysis.lethal_choices.is_empty() { return true; }
    let run = &frame["run"];
    let room = s(run, "roomType").to_ascii_lowercase();
    // Elite and boss fights get an opening briefing and one whenever damage or a heavy blow is coming,
    // not a paid call on every quiet turn.
    if (room.contains("boss") || room.contains("elite"))
        && (number(run, "turn").is_none_or(|t| t <= 1)
            || analysis.unblocked_incoming > 0
            || !analysis.next_turn_heavy_threat_enemies.is_empty())
    {
        return true;
    }
    let hp = number(run, "hp").unwrap_or(50).max(1);
    if analysis.next_turn_guaranteed_damage >= hp || analysis.next_turn_guaranteed_damage >= 20 {
        return true;
    }
    if analysis.unblocked_incoming <= 0 {
        return false;
    }
    // Dangerous if unblocked incoming is lethal or >= 20% of current HP or >= 15 damage
    analysis.unblocked_incoming >= hp
        || analysis.unblocked_incoming * 5 >= hp
        || analysis.unblocked_incoming >= 15
}

// ---------------------------------------------------------------------------
// Step-by-step Tracking with Copy-Equivalence Matching
// ---------------------------------------------------------------------------

#[derive(PartialEq, Eq)]
struct OptionSig<'a> {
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

fn option_signature<'a>(opt: &'a Value, run: &Value) -> OptionSig<'a> {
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
pub(super) struct Tracking {
    settled: Value,
    advice: Advice,
}

pub(super) enum Progress {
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
            if super::decision::remote_input(frame) == super::decision::remote_input(&self.settled)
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

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::coach) fn frame() -> Value {
        json!({
            "session":"game","screen":"combat","run":{"turn":1,"energy":3,"stars":0,"block":0,"hp":60},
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
        json!({
            "reason":"Block before attacking.",
            "steps":[
                {"ref":"hand:a","target":"","why":"Mitigate incoming"},
                {"ref":"hand:c","target":"slug:2","why":"Chip slug 2"},
                {"ref":"hand:b","target":"slug:1","why":"Chip slug 1"}
            ],
            "outcome":{"expectedBlock":5,"expectedDamageTaken":0,"expectedKills":0},
            "alternative":null
        })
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
    fn allows_swapping_identical_card_copies_and_remaps_remaining_steps() {
        let initial = frame();
        let mut f = initial.clone();
        let mut tracker = Tracking::start(&f, &accepted(&f)).unwrap();
        play(&mut f, "hand:a", "");
        // Player plays identical copy hand:b -> slug:2 instead of hand:c -> slug:2
        play(&mut f, "hand:b", "slug:2");
        let Progress::Show(advice) = tracker.observe(&f) else {
            panic!("identical copy swap should preserve plan")
        };
        // Step 3 should seamlessly remap to the remaining copy hand:c -> slug:1!
        assert_eq!(advice.choice.as_deref(), Some("hand:c"));
        assert_eq!(advice.combat_target(), Some("slug:1"));
        assert_eq!(advice.combat_plan.unwrap().next, 2);
    }

    #[test]
    fn rejects_non_identical_copy_swap() {
        let mut initial = frame();
        initial["options"][1]["upgrade"] = json!(1); // hand:b is upgraded, hand:c is not
        let mut f = initial.clone();
        let mut tracker = Tracking::start(&f, &accepted(&f)).unwrap();
        play(&mut f, "hand:a", "");
        play(&mut f, "hand:b", "slug:2");
        assert!(matches!(tracker.observe(&f), Progress::Stop));
    }

    #[test]
    fn discards_unverified_or_divergent_sequences() {
        let initial = frame();
        for variant in [
            "discard",
            "wrong target",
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
                "wrong target" => play(&mut f, "hand:c", "slug:1"),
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
        // Draw interruption is signaled distinctly for optional auto-continue
        let mut tracker = Tracking::start(&initial, &accepted(&initial)).unwrap();
        let mut f = initial.clone();
        play(&mut f, "hand:a", "");
        f["combatTurn"]["interruptions"] = json!(1);
        assert!(matches!(tracker.observe(&f), Progress::DrawInterrupted));

        let mut legacy = initial;
        legacy.as_object_mut().unwrap().remove("combatTurn");
        assert!(Tracking::start(&legacy, &accepted(&legacy)).is_none());
    }

    #[test]
    fn validates_sequence_boundaries_energy_and_future_actions() {
        let mut f = frame();
        f["options"][2]["playable"] = json!(false);
        // A future card can become playable after an earlier card resolves.
        assert!(parse(&f, reply()).is_ok());
        let mut r = reply();
        r["steps"][0]["ref"] = json!("hand:c");
        assert!(parse(&f, r).is_err());
        for invalid in [
            json!([{"ref":"hand:a","target":"","why":""},{"ref":"hand:a","target":"","why":""}]),
            json!([{"ref":"END_TURN","target":"","why":""},{"ref":"hand:b","target":"slug:2","why":""}]),
            json!([{"ref":"missing","target":"","why":""}]),
            json!([{"ref":"hand:a","target":"slug:1","why":""}]),
            json!([{"ref":"hand:b","target":"missing","why":""}]),
        ] {
            assert!(parse(&f, json!({"steps":invalid,"reason":"test"})).is_err());
        }
        // Cumulative energy validation rejects 4 energy spent when only 3 available
        f["options"][1]["cost"] = json!(2);
        f["options"][2]["cost"] = json!(2);
        assert!(parse(&f, reply()).is_err());

        // Restore cost and test draw stop
        f["options"][1]["cost"] = json!(1);
        f["options"][2]["cost"] = json!(1);
        f["options"][0]["draw"] = json!(1);
        assert!(parse(&f, reply()).is_err());
        assert!(parse(&f, json!({"steps":[],"reason":"Wait for the draw."})).is_ok());
    }

    #[test]
    fn local_solver_finds_guaranteed_lethal_and_safety_warnings() {
        let lethal_frame = json!({
            "session":"game","screen":"combat",
            "run":{"turn":2,"energy":3,"stars":0,"block":0,"hp":50},
            "combatTurn":{"combatId":1,"playerTurn":true,"ready":true,"interruptions":0,"plays":[]},
            "enemies":[
                {"id":"e:1","name":"Cultist","hp":12,"block":0,"damage":11,"hits":1,"powers":[]}
            ],
            "options":[
                {"key":"hand:1","id":"STRIKE","name":"타격","kind":"card","cardType":"Attack","cost":1,"damage":6,"hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true},
                {"key":"hand:2","id":"STRIKE","name":"타격","kind":"card","cardType":"Attack","cost":1,"damage":6,"hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true},
                {"key":"hand:3","id":"DEFEND","name":"수비","kind":"card","cardType":"Skill","cost":1,"block":5,"target":"Self","targets":[],"playable":true},
                {"key":"END_TURN","kind":"endTurn","name":"턴 종료"}
            ]
        });
        let analysis = analyze(&lethal_frame, false);
        let lethal = analysis.lethal_plan.as_ref().expect("should find 2-card lethal");
        assert!(lethal.is_local_lethal);
        assert_eq!(lethal.steps.len(), 2);
        assert_eq!(lethal.outcome.as_ref().unwrap().expected_kills, 1);
        assert_eq!(lethal.outcome.as_ref().unwrap().expected_damage_taken, 0);
        assert!(analysis.safety_warning.is_none());

        // Non-lethal incoming attack with playable block triggers safety warning
        let mut defend_frame = lethal_frame;
        defend_frame["enemies"][0]["hp"] = json!(40);
        let analysis2 = analyze(&defend_frame, false);
        assert!(analysis2.lethal_plan.is_none());
        assert_eq!(analysis2.min_damage_taken, 6);
        assert!(analysis2.safety_warning.is_some());
    }

    #[test]
    fn enemy_pattern_feeds_next_turn_tactics_and_semantic_snapshot() {
        let f = json!({
            "session":"game","screen":"combat",
            "run":{"turn":1,"energy":3,"stars":0,"block":0,"hp":50,"roomType":"Monster"},
            "combatTurn":{"combatId":1,"playerTurn":true,"ready":true,"interruptions":0,"plays":[]},
            "enemies":[
                {
                    "id":"e:1","name":"Brute","hp":60,"block":0,"intent":"Buff","powers":[],
                    "pattern":{
                        "currentStateId":"CHARGE",
                        "next":[{"stateId":"SMASH","kind":"Attack","damage":24,"hits":1,"prob":100}],
                        "threat":{"nextMaxDamage":24,"nextGuaranteedAttack":true,"nextNoAttack":false,"nextHeavyDebuff":false}
                    }
                },
                {
                    "id":"e:2","name":"Buffer","hp":30,"block":0,"intent":"Attack","damage":6,"hits":1,"powers":[],
                    "pattern":{
                        "currentStateId":"POKE",
                        "next":[{"stateId":"GUARD","kind":"Defend","prob":100}],
                        "threat":{"nextMaxDamage":0,"nextGuaranteedAttack":false,"nextNoAttack":true,"nextHeavyDebuff":false}
                    }
                }
            ],
            "options":[
                {"key":"hand:1","id":"DEFEND","name":"수비","kind":"card","cardType":"Skill","cost":1,"block":6,"target":"Self","targets":[],"playable":true},
                {"key":"END_TURN","kind":"endTurn","name":"턴 종료"}
            ]
        });

        let sem = super::super::decision::semantic(&f);
        assert_eq!(sem["enemies"][0]["pattern"]["threat"]["nextMaxDamage"], json!(24));

        // After blocking the current 6 damage, next-turn guaranteed 24 still triggers warning and danger flag.
        let mut blocked = f;
        blocked["run"]["block"] = json!(6);
        let analysis = analyze(&blocked, false);
        assert_eq!(analysis.next_turn_guaranteed_damage, 24);
        assert_eq!(analysis.next_turn_max_damage, 24);
        assert_eq!(analysis.next_turn_no_attack_enemies, vec!["e:2"]);
        assert_eq!(analysis.next_turn_heavy_threat_enemies, vec!["e:1"]);
        assert!(is_dangerous_turn(&blocked, &analysis));
        assert!(analysis.safety_warning.as_deref().unwrap_or("").contains("24"));
        let prompt = analysis.to_prompt_json();
        assert_eq!(prompt["nextTurnGuaranteedDamage"], json!(24));
        assert_eq!(prompt["nextTurnNoAttackEnemies"], json!(["e:2"]));
    }

    #[test]
    fn briefing_parses_reconciles_out_of_order_plays_draws_and_enemy_deaths() {
        let f = frame();
        let briefing_reply = json!({
            "headline": "슬러그 #2 우선 처치 + 수비 확보",
            "planStyle": "aggressive",
            "summary": "슬러그 #2를 먼저 정리하고 남은 에너지로 방어를 채웁니다.",
            "priorityTarget": "slug:2",
            "targetReason": "먼저 정리해 피격 감소",
            "cardGuides": [
                {"ref": "hand:c", "role": "opener", "priority": 1, "target": "slug:2", "note": "슬러그 #2 선공"},
                {"ref": "hand:a", "role": "defend", "priority": 2, "target": "", "note": "예고 피해 차단"},
                {"ref": "hand:b", "role": "core", "priority": 3, "target": "slug:1", "note": "잔여 딜"}
            ],
            "contingencies": ["드로우 시 방어 카드 우선"],
            "coopNote": "",
            "openingSteps": [
                {"ref": "hand:c", "target": "slug:2", "why": "선공"},
                {"ref": "hand:a", "target": "", "why": "방어"}
            ]
        });
        let (plan, detail) = parse_with_focus(&f, briefing_reply, "aggressive").unwrap();
        assert_eq!(detail, "슬러그 #2를 먼저 정리하고 남은 에너지로 방어를 채웁니다.");
        let b = plan.briefing.as_ref().expect("briefing parsed");
        assert_eq!(b.focus, "aggressive");
        assert_eq!(b.card_guides.len(), 3);
        assert_eq!(b.priority_target, "slug:2");

        // Player plays hand:a OUT OF ORDER (before hand:c), ally kills slug:2, and a new card is drawn!
        let initial = card_keys(&f);
        let mut f2 = f.clone();
        play(&mut f2, "hand:a", "");
        f2["enemies"].as_array_mut().unwrap().retain(|e| e["id"] != "slug:2");
        for opt in f2["options"].as_array_mut().unwrap() {
            if opt["targets"].is_array() {
                opt["targets"] = json!(["slug:1"]);
            }
        }
        f2["options"]
            .as_array_mut()
            .unwrap()
            .push(json!({"key":"hand:new","id":"CLEAVE","name":"절단","kind":"card","cost":1,"playable":true}));

        let (reconciled, choice, _target) = b.reconcile(&f2, &initial, 0, false);
        // Briefing survives! Remaining hand cards keep their guides, dead target clears, drawn card is noted.
        assert_eq!(reconciled.headline, "슬러그 #2 우선 처치 + 수비 확보");
        assert_eq!(reconciled.card_guides.len(), 2);
        assert!(reconciled.card_guides.iter().all(|g| g.key != "hand:a"));
        assert!(reconciled.priority_target.is_empty());
        assert_eq!(reconciled.drawn_since, 1);
        assert!(reconciled.stale_hint.as_deref().unwrap_or("").contains("+1"));
        assert_eq!(choice.as_deref(), Some("hand:b"));
    }

    #[test]
    fn local_solver_distrusts_thorns_for_lethal_and_tracks_multiplayer_allies() {
        let mut f = json!({
            "session":"game","screen":"combat",
            "run":{"turn":1,"energy":3,"stars":0,"block":0,"hp":10},
            "combatTurn":{"combatId":1,"playerTurn":true,"ready":true,"interruptions":0,"plays":[]},
            "allies":[
                {"id":"p:me","name":"Me","hp":10,"isSelf":true,"ready":false},
                {"id":"p:a1","name":"Ally1","hp":50,"isSelf":false,"ready":false},
                {"id":"p:a2","name":"Ally2","hp":50,"isSelf":false,"ready":true}
            ],
            "enemies":[
                {"id":"e:1","name":"Spiker","hp":6,"block":0,"damage":5,"hits":1,"powers":[{"id":"THORNS","amount":12}]}
            ],
            "options":[
                {"key":"hand:1","id":"STRIKE","name":"타격","kind":"card","cardType":"Attack","cost":1,"damage":6,"hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true},
                {"key":"END_TURN","kind":"endTurn","name":"턴 종료"}
            ]
        });
        let a = analyze(&f, false);
        assert!(a.lethal_plan.is_none(), "thorns must suppress naive lethal");
        assert_eq!(a.allies_total, 2);
        assert_eq!(a.allies_acting, 1);
        let hud = a.to_hud_json();
        assert_eq!(hud["alliesTotal"], json!(2));
        assert_eq!(hud["alliesActing"], json!(1));

        // Removing thorns enables 0ms lethal
        f["enemies"][0]["powers"] = json!([]);
        let a2 = analyze(&f, false);
        assert!(a2.lethal_plan.is_some());
    }

    /// Combat frame with the given enemies and options, energy 3 and 50 HP unless overridden.
    fn solver_frame(enemies: Value, options: Value) -> Value {
        json!({
            "session":"game","screen":"combat",
            "run":{"turn":2,"energy":3,"stars":0,"block":0,"hp":50},
            "combatTurn":{"combatId":1,"playerTurn":true,"ready":true,"interruptions":0,"plays":[]},
            "enemies":enemies,
            "options":options
        })
    }

    fn strike(key: &str, damage: i64, targets: Value) -> Value {
        json!({"key":key,"id":"STRIKE","name":"Strike","kind":"card","cardType":"Attack","cost":1,
            "damage":damage,"hits":1,"target":"AnyEnemy","targets":targets,"playable":true})
    }

    fn lethal_keys(a: &TacticalAnalysis) -> Vec<String> {
        a.lethal_plan
            .as_ref()
            .map(|p| p.steps.iter().map(|s| s.key.clone()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn solver_finds_the_shortest_lethal_behind_many_stronger_cards() {
        let mut options: Vec<Value> = (0..9)
            .map(|i| json!({"key":format!("b:{i}"),"id":"DEF","name":"Defend","kind":"card","cardType":"Skill",
                "cost":0,"block":20,"target":"Self","targets":[],"playable":true}))
            .collect();
        options.push(json!({"key":"aoe","id":"CLEAVE","name":"Cleave","kind":"card","cardType":"Attack",
            "cost":1,"damage":8,"hits":1,"target":"AllEnemies","targets":[],"playable":true}));
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"A","hp":8,"block":0,"damage":5,"hits":1,"powers":[]},
                   {"id":"e:2","name":"B","hp":8,"block":0,"damage":5,"hits":1,"powers":[]}]),
            json!(options),
        );
        f["run"]["energy"] = json!(1);
        let a = analyze(&f, false);
        assert_eq!(lethal_keys(&a), vec!["aoe"]);
        assert!(!a.truncated);
    }

    #[test]
    fn solver_search_stays_exact_on_wide_hands() {
        let targets = json!(["e:1", "e:2", "e:3"]);
        let options: Vec<Value> = (0..12)
            .map(|i| {
                let mut c = strike(&format!("s:{i}"), 6 + i, targets.clone());
                c["cost"] = json!(0);
                c
            })
            .collect();
        let f = solver_frame(
            json!([{"id":"e:1","name":"A","hp":200,"block":0,"damage":5,"hits":1,"powers":[]},
                   {"id":"e:2","name":"B","hp":200,"block":0,"damage":5,"hits":1,"powers":[]},
                   {"id":"e:3","name":"C","hp":200,"block":0,"damage":5,"hits":1,"powers":[]}]),
            json!(options),
        );
        let started = std::time::Instant::now();
        let a = analyze(&f, false);
        // Release builds (what ships) finish this worst case in tens of milliseconds; debug is ~10x slower.
        let budget = if cfg!(debug_assertions) { 3000 } else { 200 };
        assert!(started.elapsed() < std::time::Duration::from_millis(budget));
        assert!(a.lethal_plan.is_none());
        // Truncation is reported rather than silently returning partial figures.
        assert_eq!(a.to_hud_json()["estimated"], json!(a.truncated));
    }

    #[test]
    fn lethal_accounts_for_hp_and_leaves_potion_tradeoffs_to_the_briefing() {
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Thorns","hp":6,"damage":0,
            "powers":[{"id":"THORNS_POWER","amount":3}]}]),
            json!([strike("hit", 6, json!(["e:1"]))]),
        );
        let single = analyze(&f, false);
        assert_eq!(
            single.to_hud_json()["lethalOutcome"]["expectedDamageTaken"],
            3
        );
        assert!(single.card_previews["hit"].contains("HP 손실 0→3"));
        let mut potion = strike("fire", 6, json!(["e:1"]));
        potion["kind"] = json!("potion");
        potion["cost"] = json!(0);
        f["options"].as_array_mut().unwrap().push(potion);
        let alternatives = analyze(&f, false);
        assert!(alternatives.lethal_plan.is_none());
        let costs: Vec<_> = alternatives.to_prompt_json()["clearChoices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                (
                    p["hpLoss"].as_i64().unwrap(),
                    p["potions"].as_u64().unwrap(),
                )
            })
            .collect();
        assert!(costs.contains(&(0, 1)) && costs.contains(&(3, 0)));
        f["enemies"][0]["powers"] = json!([{"id":"CUSTOM_THORNS_DEFLECT","amount":1}]);
        let unknown = analyze(&f, false);
        assert!(unknown.killable_enemies.is_empty() && unknown.lethal_plan.is_none());
        assert!(unknown.card_previews["hit"].starts_with("≈"));
    }

    #[test]
    fn a_resource_word_or_a_potion_cannot_pay_for_a_later_card() {
        let mut f = frame();
        f["run"]["energy"] = json!(1);
        f["enemies"][0]["hp"] = json!(20);
        f["options"][0]["block"] = json!(3);
        f["options"][1]["damage"] = json!(6);
        f["options"][0]["description"] = json!("별 에너지 비용이 0 / free energy");
        let steps = json!([{"ref":"hand:a","target":""},{"ref":"hand:b","target":"slug:1"}]);
        let plan = |f: &Value| {
            parse(
                f,
                json!({"headline":"Play","summary":"Use the hand","openingSteps":steps}),
            )
            .unwrap()
            .0
        };
        assert_eq!(plan(&f).steps.len(), 1);
        f["options"][0]["kind"] = json!("potion");
        assert_eq!(plan(&f).steps.len(), 1);
        f["options"][0]["energyGain"] = json!(1);
        assert_eq!(plan(&f).steps.len(), 2);
        f["options"][1]["starCost"] = json!(1);
        assert_eq!(plan(&f).steps.len(), 1);
        f["options"][0]["starGain"] = json!(1);
        assert_eq!(plan(&f).steps.len(), 2);
        f["options"][0]["effectsIncomplete"] = json!(true);
        assert_eq!(plan(&f).steps.len(), 1);
    }

    #[test]
    fn canonical_combat_input_preserves_resources_damage_and_health_costs() {
        let mut f = solver_frame(
            one_enemy(6, 4),
            json!([modeled_attack(
                "hit",
                6,
                &["e:1"],
                json!({"powered":true,"selfHpLoss":3,"xHits":true,"xBonus":2,"effectsIncomplete":false,"starGain":1})
            )]),
        );
        f["run"]["hp"] = json!(3);
        f["run"]["endTurnBlock"] = json!(2);
        f["run"]["enemyVulnerableMultiplier"] = json!(1.75);
        f["run"]["enemyWeakMultiplier"] = json!(0.6);
        let canonical = super::super::decision::semantic(&f);
        for k in [
            "damageModel",
            "powered",
            "selfHpLoss",
            "xHits",
            "xBonus",
            "effectsIncomplete",
            "starGain",
        ] {
            assert_eq!(canonical["options"][0][k], f["options"][0][k], "{k}");
        }
        for k in [
            "endTurnBlock",
            "enemyWeakMultiplier",
            "enemyVulnerableMultiplier",
        ] {
            assert_eq!(canonical["run"][k], f["run"][k], "{k}");
        }
        assert_eq!(
            analyze(&f, false).to_hud_json(),
            analyze(&canonical, false).to_hud_json()
        );
        assert!(analyze(&canonical, false).lethal_plan.is_none());
    }

    #[test]
    fn solver_prefers_card_lines_over_spending_potions() {
        let f = solver_frame(
            json!([{"id":"e:1","name":"A","hp":10,"block":0,"damage":5,"hits":1,"powers":[]}]),
            json!([
                strike("s:1", 6, json!(["e:1"])),
                strike("s:2", 6, json!(["e:1"])),
                {"key":"potion:fire","id":"FIRE","name":"Fire Potion","kind":"potion","cost":0,"damage":20,
                 "hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true}
            ]),
        );
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["s:1", "s:2"]);

        // With only one Strike the potion is the sole kill line.
        let mut f2 = f.clone();
        f2["options"].as_array_mut().unwrap().remove(1);
        assert_eq!(lethal_keys(&analyze(&f2, false)), vec!["potion:fire"]);
    }

    #[test]
    fn solver_models_intangible_curl_up_and_survivable_thorns() {
        let intangible = solver_frame(
            json!([{"id":"e:1","name":"Ghost","hp":2,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"INTANGIBLE_POWER","amount":1}]}]),
            json!([strike("s:1", 30, json!(["e:1"])), strike("s:2", 30, json!(["e:1"]))]),
        );
        assert_eq!(lethal_keys(&analyze(&intangible, false)).len(), 2);

        // Curl Up blocks only after the first damaging card resolves: one 12 kills, two 6s do not (6, then 6 - 5).
        let curl = solver_frame(
            json!([{"id":"e:1","name":"Louse","hp":10,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"CURL_UP_POWER","amount":5}]}]),
            json!([strike("s:1", 12, json!(["e:1"]))]),
        );
        assert!(analyze(&curl, false).lethal_plan.is_some());
        let curl_two = solver_frame(
            json!([{"id":"e:1","name":"Louse","hp":10,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"CURL_UP_POWER","amount":5}]}]),
            json!([strike("s:1", 6, json!(["e:1"])), strike("s:2", 6, json!(["e:1"]))]),
        );
        assert!(analyze(&curl_two, false).lethal_plan.is_none());

        let thorns = solver_frame(
            json!([{"id":"e:1","name":"Spiker","hp":6,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"THORNS_POWER","amount":3}]}]),
            json!([strike("s:1", 6, json!(["e:1"]))]),
        );
        let a = analyze(&thorns, false);
        assert_eq!(lethal_keys(&a), vec!["s:1"]);

        let split = solver_frame(
            json!([{"id":"e:1","name":"Slime","hp":6,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"SPLIT_POWER","amount":1}]}]),
            json!([strike("s:1", 6, json!(["e:1"]))]),
        );
        assert!(analyze(&split, false).lethal_plan.is_none());
    }

    #[test]
    fn lethal_line_reaches_the_prompt() {
        let f = solver_frame(
            json!([{"id":"e:1","name":"A","hp":6,"block":0,"damage":5,"hits":1,"powers":[]}]),
            json!([strike("s:1", 6, json!(["e:1"]))]),
        );
        let prompt = analyze(&f, false).to_prompt_json();
        assert_eq!(prompt["clearSteps"][0]["ref"], json!("s:1"));
        assert_eq!(prompt["clearSteps"][0]["target"], json!("e:1"));
    }

    #[test]
    fn elite_rooms_only_count_as_dangerous_when_something_threatens() {
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Elite","hp":80,"block":0,"powers":[]}]),
            json!([strike("s:1", 6, json!(["e:1"]))]),
        );
        f["run"]["roomType"] = json!("Elite");
        f["run"]["turn"] = json!(1);
        assert!(is_dangerous_turn(&f, &analyze(&f, false)));
        f["run"]["turn"] = json!(3);
        assert!(!is_dangerous_turn(&f, &analyze(&f, false)));
        f["enemies"][0]["damage"] = json!(4);
        assert!(is_dangerous_turn(&f, &analyze(&f, false)));
    }

    #[test]
    fn solver_uses_per_enemy_damage_from_the_bridge() {
        // Strike shows 6 untargeted; the Vulnerable enemy takes 9, the Flutter enemy only 3.
        let mut card = strike("s:1", 6, json!(["e:vuln", "e:flutter"]));
        card["damageByTarget"] = json!({"e:vuln": 9, "e:flutter": 3});
        let f = solver_frame(
            json!([{"id":"e:vuln","name":"V","hp":9,"block":0,"damage":5,"hits":1,"powers":[]},
                   {"id":"e:flutter","name":"F","hp":5,"block":0,"damage":5,"hits":1,"powers":[]}]),
            json!([card]),
        );
        let a = analyze(&f, false);
        assert!(a.lethal_plan.is_none(), "one Strike cannot kill both");
        assert_eq!(a.killable_enemies, vec!["e:vuln"], "6 untargeted would wrongly kill the Flutter enemy");
    }

    #[test]
    fn solver_caps_hp_loss_and_counts_reactive_damage() {
        let mut multi = strike("s:1", 10, json!(["e:1"]));
        multi["hits"] = json!(3);
        let hard = solver_frame(
            json!([{"id":"e:1","name":"Tough","hp":20,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"HARD_TO_KILL_POWER","amount":5}]}]),
            json!([multi.clone()]),
        );
        assert!(analyze(&hard, false).lethal_plan.is_none(), "3 hits capped at 5 deal 15 < 20");

        let slippery = solver_frame(
            json!([{"id":"e:1","name":"Eel","hp":3,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"SLIPPERY_POWER","amount":1}]}]),
            json!([multi]),
        );
        assert!(analyze(&slippery, false).lethal_plan.is_some(), "3 hits of 1 kill a 3 HP enemy");

        let mut low = solver_frame(
            json!([{"id":"e:1","name":"Burner","hp":6,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"FLAME_BARRIER_POWER","amount":4}]}]),
            json!([strike("s:1", 6, json!(["e:1"]))]),
        );
        low["run"]["hp"] = json!(4);
        assert!(analyze(&low, false).lethal_plan.is_none(), "Flame Barrier would kill the player first");

        // Skittish blocks after the first card that deals unblocked damage.
        let skittish = solver_frame(
            json!([{"id":"e:1","name":"Gardener","hp":9,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"SKITTISH_POWER","amount":4}]}]),
            json!([strike("s:1", 6, json!(["e:1"])), strike("s:2", 6, json!(["e:1"]))]),
        );
        assert!(analyze(&skittish, false).lethal_plan.is_none(), "9 - 6 = 3, then 6 - 4 block = 2 leaves 1 HP");
    }

    #[test]
    fn enrage_raises_incoming_damage_for_each_skill() {
        let f = solver_frame(
            json!([{"id":"e:1","name":"Nob","hp":80,"block":0,"damage":10,"hits":2,
                    "powers":[{"id":"ENRAGE_POWER","amount":2}]}]),
            json!([{"key":"d:1","id":"DEF","name":"Defend","kind":"card","cardType":"Skill","cost":1,
                    "block":5,"target":"Self","targets":[],"playable":true}]),
        );
        // Without Enrage, Defend leaves 20 - 5 = 15; the Skill also adds 2 Strength to both hits: 24 - 5 = 19.
        let a = analyze(&f, false);
        assert_eq!(a.min_damage_taken, 19);
    }

    /// Hand card with the bridge's per-enemy damage breakdown (additive, multiplier, no cap).
    fn modeled_attack(key: &str, damage: i64, targets: &[&str], extra: Value) -> Value {
        let mut card = strike(key, damage, json!(targets));
        let model: serde_json::Map<String, Value> = targets
            .iter()
            .map(|t| ((*t).to_owned(), json!([damage as f64, 1.0, null])))
            .collect();
        card["damageModel"] = Value::Object(model);
        card["powered"] = json!(true);
        if let Value::Object(extra) = extra {
            for (k, v) in extra {
                card[k] = v;
            }
        }
        card
    }

    #[test]
    fn vulnerable_applied_first_raises_later_hits() {
        // Bash (8, applies Vulnerable) then Strike (6 -> 9) kills 17 HP; Strike first only reaches 14.
        let mut bash = modeled_attack("bash", 8, &["e:1"], json!({
            "applies":[{"power":"VULNERABLE_POWER","amount":2,"to":"target"}]
        }));
        bash["cost"] = json!(2);
        let f = solver_frame(
            json!([{"id":"e:1","name":"Cultist","hp":17,"block":0,"damage":6,"hits":1,"powers":[]}]),
            json!([modeled_attack("strike", 6, &["e:1"], json!({})), bash]),
        );
        let a = analyze(&f, false);
        assert_eq!(lethal_keys(&a), vec!["bash", "strike"]);
        assert!(a.lethal_plan.unwrap().steps[0].why.contains("취약"));
    }

    #[test]
    fn strength_and_energy_setup_cards_are_played_before_attacks() {
        let inflame = json!({"key":"inflame","id":"INFLAME","name":"Inflame","kind":"card","cardType":"Power",
            "cost":1,"target":"Self","targets":[],"playable":true,
            "applies":[{"power":"STRENGTH_POWER","amount":2,"to":"self"}]});
        let f = solver_frame(
            json!([{"id":"e:1","name":"Jaw","hp":16,"block":0,"damage":6,"hits":1,"powers":[]}]),
            json!([modeled_attack("s:1", 6, &["e:1"], json!({})), modeled_attack("s:2", 6, &["e:1"], json!({})), inflame]),
        );
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["inflame", "s:1", "s:2"]);

        // A 0-cost energy card unlocks a third Strike that 2 energy could not pay for.
        let mut f2 = solver_frame(
            json!([{"id":"e:1","name":"Jaw","hp":18,"block":0,"damage":6,"hits":1,"powers":[]}]),
            json!([
                modeled_attack("s:1", 6, &["e:1"], json!({})),
                modeled_attack("s:2", 6, &["e:1"], json!({})),
                modeled_attack("s:3", 6, &["e:1"], json!({})),
                {"key":"spark","id":"SPARK","name":"Spark","kind":"card","cardType":"Skill","cost":0,
                 "target":"Self","targets":[],"playable":true,"energyGain":1}
            ]),
        );
        f2["run"]["energy"] = json!(2);
        let keys = lethal_keys(&analyze(&f2, false));
        assert_eq!(keys.len(), 4);
        let spark = keys.iter().position(|k| k == "spark").unwrap();
        assert!(spark < 3, "the energy card has to come before the third Strike: {keys:?}");
    }

    #[test]
    fn reflect_damage_hits_block_first() {
        let mut card = modeled_attack("s:1", 3, &["e:1"], json!({}));
        card["hits"] = json!(2);
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Spiker","hp":6,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"THORNS_POWER","amount":3}]}]),
            json!([card]),
        );
        f["run"]["hp"] = json!(5);
        // 2 hits x 3 Thorns = 6 would kill a 5 HP player...
        assert!(analyze(&f, false).lethal_plan.is_none());
        // ...unless 4 block soaks part of it (2 HP lost).
        f["run"]["block"] = json!(4);
        assert!(analyze(&f, false).lethal_plan.is_some());
    }

    #[test]
    fn ai_opening_outcome_follows_step_order() {
        let mut bash = modeled_attack("bash", 8, &["e:1"], json!({
            "applies":[{"power":"VULNERABLE_POWER","amount":2,"to":"target"}]
        }));
        bash["cost"] = json!(2);
        let f = solver_frame(
            json!([{"id":"e:1","name":"Cultist","hp":40,"block":0,"damage":6,"hits":1,"powers":[]}]),
            json!([modeled_attack("strike", 6, &["e:1"], json!({})), bash]),
        );
        let step = |k: &str| CombatStep { key: k.into(), target: "e:1".into(), label: k.into(), why: String::new() };
        let after_bash = simulate_steps(&f, &[step("bash"), step("strike")]).unwrap();
        let after_strike = simulate_steps(&f, &[step("strike"), step("bash")]).unwrap();
        assert_eq!(after_bash.energy_left, 0);
        // Same cards, different order: Bash first leaves the Cultist 3 HP lower.
        let hp = |o: &CombatOutcome| o.expected_kills;
        assert_eq!(hp(&after_bash), hp(&after_strike));
        let sim = build_sim(&f, 31);
        let start = sim.start(3, 0, 0);
        let bash = sim.cards.iter().position(|c| c.key == "bash").unwrap();
        let strike = sim.cards.iter().position(|c| c.key == "strike").unwrap();
        let order_a = sim.play(&sim.play(&start, bash, Some(0)).unwrap(), strike, Some(0)).unwrap();
        let order_b = sim.play(&sim.play(&start, strike, Some(0)).unwrap(), bash, Some(0)).unwrap();
        assert_eq!(order_a.enemies[0].hp, 40 - 8 - 9);
        assert_eq!(order_b.enemies[0].hp, 40 - 6 - 8);
    }

    fn one_enemy(hp: i64, damage: i64) -> Value {
        json!([{"id":"e:1","name":"Jaw","hp":hp,"block":0,"damage":damage,"hits":1,"powers":[]}])
    }

    #[test]
    fn conditional_benefits_are_dropped_but_drawbacks_kept() {
        // Bash whose Vulnerable sits behind a branch: 8 + 6 = 14 cannot promise a 17 HP kill.
        let mut bash = modeled_attack("bash", 8, &["e:1"], json!({
            "applies":[{"power":"VULNERABLE_POWER","amount":2,"to":"target","conditional":true}]
        }));
        bash["cost"] = json!(2);
        let f = solver_frame(one_enemy(17, 6), json!([modeled_attack("strike", 6, &["e:1"], json!({})), bash]));
        assert!(analyze(&f, false).lethal_plan.is_none());

        let weak = json!({"power":"WEAK_POWER","amount":1,"to":"self","conditional":true});
        assert_eq!(effect_of(&weak, false, false, false), Some((Effect::SelfWeak, ApplyTo::Player)));
        let other = json!({"power":"VULNERABLE_POWER","amount":1,"to":"other"});
        assert_eq!(effect_of(&other, true, false, false), None);
    }

    #[test]
    fn x_cost_attack_hits_once_per_energy_spent() {
        let mut whirl = modeled_attack("whirl", 5, &["e:1"], json!({"xHits":true,"costX":true,"xBonus":0}));
        whirl["cost"] = json!(-2);
        whirl["target"] = json!("AllEnemies");
        whirl["targets"] = json!([]);
        let f = solver_frame(one_enemy(15, 6), json!([whirl.clone()]));
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["whirl"]);
        // A Strike first leaves 2 energy: 6 + 2 x 5 = 16 still kills; 3 x 5 alone does not reach 16.
        let f = solver_frame(one_enemy(16, 6), json!([whirl, modeled_attack("strike", 6, &["e:1"], json!({}))]));
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["strike", "whirl"]);
    }

    #[test]
    fn vigor_is_spent_by_the_first_attack() {
        // The game's current values already include 5 Vigor (11 per Strike); only the first one keeps it.
        let mut f = solver_frame(one_enemy(17, 6), json!([
            modeled_attack("s:1", 11, &["e:1"], json!({})),
            modeled_attack("s:2", 11, &["e:1"], json!({}))
        ]));
        f["run"]["powers"] = json!([{"id":"VIGOR_POWER","amount":5}]);
        assert!(analyze(&f, false).lethal_plan.is_some());
        f["enemies"][0]["hp"] = json!(18);
        assert!(analyze(&f, false).lethal_plan.is_none());

        // Vigor gained mid-turn lands on the next attack.
        let rally = json!({"key":"rally","id":"RALLY","name":"Rally","kind":"card","cardType":"Skill","cost":1,
            "target":"Self","targets":[],"playable":true,"applies":[{"power":"VIGOR_POWER","amount":4,"to":"self"}]});
        let f = solver_frame(one_enemy(10, 6), json!([modeled_attack("s:1", 6, &["e:1"], json!({})), rally]));
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["rally", "s:1"]);
    }

    #[test]
    fn enemy_strength_loss_lowers_incoming_damage() {
        let wail = json!({"key":"wail","id":"WAIL","name":"Wail","kind":"card","cardType":"Skill","cost":1,
            "target":"AnyEnemy","targets":["e:1"],"playable":true,
            "applies":[{"power":"STRENGTH_POWER","amount":-3,"to":"target"}]});
        let f = solver_frame(one_enemy(40, 10), json!([wail]));
        assert_eq!(analyze(&f, false).min_damage_taken, 7);
    }

    #[test]
    fn hp_payment_cannot_kill_the_player() {
        let mut f = solver_frame(one_enemy(40, 0), json!([
            {"key":"blood","id":"BLOODLETTING","name":"Bloodletting","kind":"card","cardType":"Skill","cost":0,
             "target":"Self","targets":[],"playable":true,"selfHpLoss":3,"energyGain":2},
            modeled_attack("s:1", 6, &["e:1"], json!({}))
        ]));
        f["run"]["hp"] = json!(3);
        let sim = build_sim(&f, 31);
        let blood = sim.cards.iter().position(|c| c.key == "blood").unwrap();
        assert!(sim.play(&sim.start(1, 0, 0), blood, None).is_none());
        f["run"]["hp"] = json!(4);
        let sim = build_sim(&f, 31);
        let after = sim.play(&sim.start(1, 0, 0), blood, None).unwrap();
        assert_eq!((after.energy, after.hp_lost), (3, 3));
    }

    #[test]
    fn random_target_is_simulated_only_against_a_single_enemy() {
        let mut flick = modeled_attack("flick", 10, &["e:1"], json!({}));
        flick["target"] = json!("RandomEnemy");
        flick["targets"] = json!([]);
        let f = solver_frame(one_enemy(10, 6), json!([flick.clone()]));
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["flick"]);
        let f = solver_frame(
            json!([{"id":"e:1","name":"A","hp":10,"block":0,"damage":5,"hits":1,"powers":[]},
                   {"id":"e:2","name":"B","hp":1,"block":0,"damage":5,"hits":1,"powers":[]}]),
            json!([flick]),
        );
        let sim = build_sim(&f, 31);
        assert!(sim.cards.is_empty());
        assert_eq!(sim.excluded, vec!["Strike".to_owned()]);
    }

    #[test]
    fn player_side_potion_buffs_the_player() {
        let potion = json!({"key":"potion:1:STRENGTH_POTION","id":"STRENGTH_POTION","name":"Strength Potion",
            "kind":"potion","cost":0,"target":"AnyPlayer","targets":[],"playable":true,
            "applies":[{"power":"STRENGTH_POWER","amount":2,"to":"target"}]});
        let mut f = solver_frame(one_enemy(8, 6), json!([potion, modeled_attack("s:1", 6, &["e:1"], json!({}))]));
        f["options"][0]["targets"] = json!(["IRONCLAD:1"]);
        f["allies"] = json!([{"id":"IRONCLAD:1","isSelf":true}]);
        let a = analyze(&f, false);
        assert_eq!(lethal_keys(&a), vec!["potion:1:STRENGTH_POTION", "s:1"]);
        assert_eq!(a.lethal_plan.unwrap().steps[0].target, "IRONCLAD:1");
    }

    #[test]
    fn buffer_and_end_turn_block_soften_incoming_hits() {
        // 3 hits of 6: Plating 4 + Frost 2 soak the first hit, Buffer cancels the second, the third lands.
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Jaw","hp":40,"block":0,"damage":6,"hits":3,"powers":[]}]),
            json!([]),
        );
        f["run"]["powers"] = json!([{"id":"PLATING_POWER","amount":4},{"id":"BUFFER_POWER","amount":1}]);
        f["run"]["endTurnBlock"] = json!(2);
        assert_eq!(analyze(&f, false).min_damage_taken, 6);
    }

    #[test]
    fn reflect_and_explosive_hurt_the_attacker() {
        // Reflect: 5 block on the enemy sends 5 back to a 5 HP player.
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Mirror","hp":20,"block":5,"damage":0,"hits":1,
                    "powers":[{"id":"REFLECT_POWER","amount":1}]}]),
            json!([modeled_attack("s:1", 8, &["e:1"], json!({}))]),
        );
        f["run"]["hp"] = json!(5);
        let sim = build_sim(&f, 31);
        assert!(sim.play(&sim.start(3, 0, 0), 0, Some(0)).is_none());
        assert_eq!(sim.play(&sim.start(3, 0, 2), 0, Some(0)).unwrap().hp_lost, 3);

        // Explosive: killing it costs 10 HP, so a 10 HP player cannot take that line.
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Bomb","hp":6,"block":0,"damage":0,"hits":1,
                    "powers":[{"id":"EXPLOSIVE_POWER","amount":10}]}]),
            json!([modeled_attack("s:1", 6, &["e:1"], json!({}))]),
        );
        f["run"]["hp"] = json!(10);
        assert!(analyze(&f, false).lethal_plan.is_none());
        f["run"]["hp"] = json!(11);
        assert!(analyze(&f, false).lethal_plan.is_some());
    }

    #[test]
    fn next_turn_estimate_adds_ritual_and_drops_expiring_weak() {
        let pattern = json!({"threat":{"nextGuaranteedAttack":true,"nextMaxDamage":6},
            "next":[{"damage":6,"hits":1}]});
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Cultist","hp":40,"block":0,"damage":6,"hits":1,
                    "powers":[{"id":"RITUAL_POWER","amount":3}],"pattern":pattern}]),
            json!([]),
        );
        assert_eq!(analyze(&f, false).next_turn_guaranteed_damage, 9);
        // Weak with one stack wears off after this enemy turn: 6 shown now is 8 next turn (+3 Ritual).
        f["enemies"][0]["powers"] = json!([{"id":"RITUAL_POWER","amount":3},{"id":"WEAK_POWER","amount":1}]);
        assert_eq!(analyze(&f, false).next_turn_guaranteed_damage, 11);
    }

    #[test]
    fn untargeted_pick_has_no_play_target_but_keeps_the_focus_enemy() {
        let guide = |key: &str, role: &str, target: &str| CardGuide {
            key: key.into(), label: key.into(), role: role.into(), target: target.into(), playable: true,
            ..Default::default()
        };
        let briefing = CombatBriefing {
            priority_target: "slug:1".into(),
            card_guides: vec![guide("hand:defend", "defend", ""), guide("hand:strike", "core", "slug:2")],
            ..Default::default()
        };
        let advice = |choice: &str| crate::coach::Advice {
            choice: Some(choice.into()),
            combat_plan: Some(CombatPlan { briefing: Some(briefing.clone()), ..Default::default() }),
            ..Default::default()
        };
        // Defend picks no creature: the focus enemy must not be shown as its target.
        assert_eq!(advice("hand:defend").combat_target(), None);
        assert_eq!(advice("hand:defend").combat_focus(), Some("slug:1"));
        // An aimed card keeps its own target, even when it differs from the focus enemy.
        assert_eq!(advice("hand:strike").combat_target(), Some("slug:2"));
        assert_eq!(pick_from_guides(&briefing.card_guides), (Some("hand:defend".into()), None));
    }

    #[test]
    fn common_sts2_powers_keep_local_lethal_active_and_pen_nib_is_consumed() {
        // Demon Form + Focus on player and Impaled on enemy must not turn off local lethal.
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Cultist","hp":12,"block":0,"damage":6,"hits":1,
                    "powers":[{"id":"IMPALED_POWER","amount":1}]}]),
            json!([modeled_attack("s:1", 6, &["e:1"], json!({})), modeled_attack("s:2", 6, &["e:1"], json!({}))]),
        );
        f["run"]["powers"] = json!([{"id":"DEMON_FORM_POWER","amount":2},{"id":"FOCUS_POWER","amount":2}]);
        assert_eq!(lethal_keys(&analyze(&f, false)).len(), 2);

        // Pen Nib active: bridge sends 12 (2x) on both strikes; only the first gets 2x (12 + 6 = 18, not 24).
        let mut nib = solver_frame(
            one_enemy(19, 6),
            json!([
                {"key":"s:1","id":"STRIKE","name":"Strike","kind":"card","cardType":"Attack","cost":1,
                 "damage":12,"damageByTarget":{"e:1":12},"damageModel":{"e:1":[6.0,2.0,null]},"powered":true,
                 "hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true},
                {"key":"s:2","id":"STRIKE","name":"Strike","kind":"card","cardType":"Attack","cost":1,
                 "damage":12,"damageByTarget":{"e:1":12},"damageModel":{"e:1":[6.0,2.0,null]},"powered":true,
                 "hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true}
            ]),
        );
        nib["run"]["penNibActive"] = json!(true);
        assert!(analyze(&nib, false).lethal_plan.is_none(), "second strike must not reuse Pen Nib 2x");
        nib["enemies"][0]["hp"] = json!(18);
        assert_eq!(lethal_keys(&analyze(&nib, false)).len(), 2);
    }

    #[test]
    fn solver_models_poison_doom_minions_osty_artifact_slippery_hardened_shell_and_replay() {
        // Poison ticks before enemy attacks: 6 dmg + 6 poison kills a 12 HP attacker with 0 HP lost.
        let poison_card = json!({"key":"p:1","id":"POISON_STAB","name":"Poison Stab","kind":"card","cardType":"Attack",
            "cost":1,"damage":6,"damageByTarget":{"e:1":6},"damageModel":{"e:1":[6.0,1.0,null]},"powered":true,
            "hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true,
            "applies":[{"power":"POISON_POWER","amount":6,"to":"target"}]});
        let f = solver_frame(one_enemy(12, 15), json!([poison_card]));
        let a = analyze(&f, false);
        assert_eq!(lethal_keys(&a), vec!["p:1"]);
        assert_eq!(a.lethal_plan.unwrap().outcome.unwrap().expected_damage_taken, 0);

        // Doom kills at end of enemy turn (after attacking), so blocking still reduces HP loss to 0.
        let doom_card = json!({"key":"d:1","id":"DOOM_CARD","name":"Doom","kind":"card","cardType":"Skill",
            "cost":1,"target":"AnyEnemy","targets":["e:1"],"playable":true,
            "applies":[{"power":"DOOM_POWER","amount":10,"to":"target"}]});
        let defend = json!({"key":"b:1","id":"DEFEND","name":"Defend","kind":"card","cardType":"Skill",
            "cost":1,"block":10,"target":"Self","targets":[],"playable":true});
        let f = solver_frame(one_enemy(10, 10), json!([doom_card, defend.clone()]));
        let a = analyze(&f, false);
        let plan = a.lethal_plan.expect("Doom + Defend should find a 0-HP-loss clear");
        assert_eq!(plan.steps.len(), 2);
        assert_eq!(plan.outcome.unwrap().expected_damage_taken, 0);

        // Secondary minion does not block lethal once the primary enemy dies.
        let f = solver_frame(
            json!([
                {"id":"boss:1","name":"Leader","hp":6,"block":0,"damage":10,"hits":1,"powers":[]},
                {"id":"min:1","name":"Minion","hp":50,"block":0,"damage":5,"hits":1,"isSecondary":true,"powers":[{"id":"MINION_POWER","amount":1}]}
            ]),
            json!([modeled_attack("s:1", 6, &["boss:1", "min:1"], json!({}))]),
        );
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["s:1"]);

        // Osty soak + Tungsten Rod + Orichalcum reduce incoming HP loss in hook order.
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Jaw","hp":40,"block":0,"damage":15,"hits":1,"powers":[]}]),
            json!([]),
        );
        f["run"]["orichalcumBlock"] = json!(6); // 15 - 6 = 9 unblocked
        f["run"]["ostySoak"] = json!(5);        // 9 - 5 = 4 after Osty
        f["run"]["tungstenRod"] = json!(1);     // 4 - 1 = 3 player HP lost
        assert_eq!(analyze(&f, false).min_damage_taken, 3);

        // Artifact blocks Vulnerable, preventing a false Vulnerable lethal.
        let bash = json!({"key":"bash","id":"BASH","name":"Bash","kind":"card","cardType":"Attack","cost":2,
            "damage":8,"damageByTarget":{"e:1":8},"damageModel":{"e:1":[8.0,1.0,null]},"powered":true,
            "hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true,
            "applies":[{"power":"VULNERABLE_POWER","amount":2,"to":"target"}]});
        let f = solver_frame(
            json!([{"id":"e:1","name":"Sentry","hp":17,"block":0,"damage":9,"hits":1,
                    "powers":[{"id":"ARTIFACT_POWER","amount":1}]}]),
            json!([bash, modeled_attack("s:1", 6, &["e:1"], json!({}))]),
        );
        assert!(analyze(&f, false).lethal_plan.is_none(), "Artifact blocks Vulnerable so 8 + 6 = 14 < 17");

        // Slippery 1 caps only the first hit to 1; the second hit deals full damage (1 + 10 = 11).
        let mut two_hit = modeled_attack("s:1", 10, &["e:1"], json!({}));
        two_hit["hits"] = json!(2);
        let f = solver_frame(
            json!([{"id":"e:1","name":"Eel","hp":11,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"SLIPPERY_POWER","amount":1}]}]),
            json!([two_hit]),
        );
        assert!(analyze(&f, false).lethal_plan.is_some());

        // Hardened Shell caps cumulative turn HP loss to its amount.
        let f = solver_frame(
            json!([{"id":"e:1","name":"Shell","hp":15,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"HARDENED_SHELL_POWER","amount":10}]}]),
            json!([modeled_attack("s:1", 10, &["e:1"], json!({})), modeled_attack("s:2", 10, &["e:1"], json!({}))]),
        );
        assert!(analyze(&f, false).lethal_plan.is_none(), "Hardened Shell caps turn HP loss at 10 < 15");

        // Replay multiplies Skill block too (Defend 5 with replay 1 gives 10 block).
        let mut replayed_defend = defend;
        replayed_defend["block"] = json!(5);
        replayed_defend["replay"] = json!(1);
        let f = solver_frame(one_enemy(40, 10), json!([replayed_defend]));
        assert_eq!(analyze(&f, false).min_damage_taken, 0);

        // NoBlock prevents card block gain.
        let mut f = solver_frame(one_enemy(40, 10), json!([
            {"key":"b:1","id":"DEFEND","name":"Defend","kind":"card","cardType":"Skill","cost":1,"block":8,"target":"Self","targets":[],"playable":true}
        ]));
        f["run"]["powers"] = json!([{"id":"NO_BLOCK_POWER","amount":1}]);
        assert_eq!(analyze(&f, false).min_damage_taken, 10);

        // Regent payEnergyWithStars lets excess energy cost be paid with Stars.
        let mut f = solver_frame(one_enemy(12, 6), json!([
            {"key":"big","id":"BIG","name":"Big","kind":"card","cardType":"Attack","cost":3,"starCost":1,
             "damage":12,"damageByTarget":{"e:1":12},"damageModel":{"e:1":[12.0,1.0,null]},"powered":true,
             "hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true}
        ]));
        f["run"]["energy"] = json!(1);
        f["run"]["stars"] = json!(3); // 1 starCost + 2 excess energy = 3 stars
        f["run"]["payEnergyWithStars"] = json!(true);
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["big"]);
    }

    #[test]
    fn unsafe_player_powers_block_local_lethal_while_no_energy_gain_and_constrict_are_modeled() {
        for power in ["VOID_FORM_POWER", "RINGING_POWER", "SMOGGY_POWER", "CHAINS_OF_BINDING_POWER", "STRETCH_POWER"] {
            let mut f = solver_frame(one_enemy(6, 5), json!([modeled_attack("s:1", 6, &["e:1"], json!({}))]));
            f["run"]["powers"] = json!([{"id": power, "amount": 1}]);
            let a = analyze(&f, false);
            assert!(a.uncertain_effects, "{power} must mark solver uncertain");
            assert!(a.lethal_plan.is_none(), "{power} must suppress local lethal");
        }

        // NO_ENERGY_GAIN blocks energyGain from skills/potions.
        let gain_e = json!({"key":"e:1","id":"ADRENALINE","name":"Energy","kind":"card","cardType":"Skill",
            "cost":0,"energyGain":2,"target":"Self","targets":[],"playable":true});
        let mut big = modeled_attack("a:1", 10, &["e:1"], json!({}));
        big["cost"] = json!(2);
        let mut f = solver_frame(one_enemy(10, 5), json!([gain_e, big]));
        f["run"]["energy"] = json!(0);
        f["run"]["powers"] = json!([{"id":"NO_ENERGY_GAIN_POWER","amount":1}]);
        assert!(analyze(&f, false).lethal_plan.is_none(), "NO_ENERGY_GAIN must block energyGain");

        // CONSTRICT hurts the player at player turn end even when Poison kills the enemy on enemy turn start,
        // unless the player directly kills all primary enemies this turn.
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Jaw","hp":6,"block":0,"damage":10,"hits":1,
                    "powers":[{"id":"POISON_POWER","amount":6}]}]),
            json!([]),
        );
        f["run"]["powers"] = json!([{"id":"CONSTRICT_POWER","amount":5}]);
        assert_eq!(analyze(&f, false).min_damage_taken, 5);
        // Direct kill ends combat before Constrict fires.
        let mut f2 = f.clone();
        f2["options"] = json!([modeled_attack("s:1", 6, &["e:1"], json!({}))]);
        assert_eq!(analyze(&f2, false).min_damage_taken, 0);
    }

    #[test]
    fn hardened_shell_zero_secondary_minions_and_unhittable_enemies_are_accurate() {
        // Hardened Shell with amount=0 (cap already exhausted this turn) stays trusted and blocks all damage.
        let f = solver_frame(
            json!([{"id":"e:1","name":"Shell","hp":5,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"HARDENED_SHELL_POWER","amount":0,"cap":15}]}]),
            json!([modeled_attack("s:1", 10, &["e:1"], json!({}))]),
        );
        let a = analyze(&f, false);
        assert!(!a.uncertain_effects, "explicit 0 remaining HardenedShell is known, not untrusted");
        assert!(a.lethal_plan.is_none());

        // Killing the only primary enemy stops surviving secondary minions from dealing incoming damage.
        let mut f = solver_frame(
            json!([
                {"id":"boss:1","name":"Leader","hp":6,"block":0,"damage":0,"hits":1,"powers":[]},
                {"id":"min:1","name":"Minion","hp":30,"block":0,"damage":25,"hits":1,"isSecondary":true,"powers":[]}
            ]),
            json!([modeled_attack("s:1", 6, &["boss:1"], json!({}))]),
        );
        f["run"]["hp"] = json!(10); // Would die to minion's 25 damage if minion attack weren't cleared on boss kill!
        let a = analyze(&f, false);
        assert_eq!(lethal_keys(&a), vec!["s:1"]);
        assert_eq!(a.lethal_plan.unwrap().outcome.unwrap().expected_damage_taken, 0);

        // Unhittable enemy ignores AoE damage and debuffs; RandomEnemy sees 1 hittable enemy.
        let aoe = json!({"key":"c:1","id":"CLEAVE","name":"Cleave","kind":"card","cardType":"Attack","cost":1,
            "damage":10,"damageByTarget":{"e:1":10,"e:2":10},"damageModel":{"e:1":[10.0,1.0,null],"e:2":[10.0,1.0,null]},
            "powered":true,"hits":1,"target":"AllEnemies","targets":[],"playable":true});
        let f = solver_frame(
            json!([
                {"id":"e:1","name":"Alive","hp":10,"block":0,"damage":5,"hits":1,"hittable":true,"powers":[]},
                {"id":"e:2","name":"Hidden","hp":10,"block":0,"damage":0,"hits":1,"hittable":false,"powers":[]}
            ]),
            json!([aoe]),
        );
        let a = analyze(&f, false);
        assert_eq!(a.killable_enemies, vec!["e:1"]);
        assert!(a.lethal_plan.is_none(), "AoE cannot kill unhittable enemy e:2");
    }

    #[test]
    fn regen_before_doom_depth0_poison_zero_now_buff_floor_weak_and_schema_fixes() {
        // REGEN heals before DOOM checks at enemy turn end.
        let doom = json!({"key":"d:1","id":"DOOM","name":"Doom","kind":"card","cardType":"Skill","cost":1,
            "target":"AnyEnemy","targets":["e:1"],"playable":true,
            "applies":[{"power":"DOOM_POWER","amount":10,"to":"target"}]});
        let f = solver_frame(
            json!([{"id":"e:1","name":"RegenFoe","hp":10,"maxHp":20,"block":0,"damage":0,"hits":1,
                    "powers":[{"id":"REGEN_POWER","amount":4}]}]),
            json!([doom]),
        );
        assert!(analyze(&f, false).lethal_plan.is_none(), "10 HP + 4 Regen = 14 > 10 Doom");

        // Depth-0 already-lethal Poison still emits END_TURN lethal AND computes max_total_block.
        let defend = json!({"key":"b:1","id":"DEFEND","name":"Defend","kind":"card","cardType":"Skill","cost":1,
            "block":7,"target":"Self","targets":[],"playable":true});
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Poisoned","hp":6,"block":0,"damage":10,"hits":1,
                    "powers":[{"id":"POISON_POWER","amount":6}]}]),
            json!([defend]),
        );
        f["options"].as_array_mut().unwrap().push(json!({"key":"END_TURN","kind":"endTurn","name":"End Turn","enabled":true}));
        let a = analyze(&f, false);
        assert_eq!(lethal_keys(&a), vec!["END_TURN"]);
        assert_eq!(a.max_total_block, 7, "depth-0 lethal must not skip exploring hand stats");

        // Attack reduced to 0 damage by negative Strength still keeps hit_models so Strength buff enables lethal.
        let inflame = json!({"key":"inf","id":"INFLAME","name":"Inflame","kind":"card","cardType":"Power","cost":1,
            "target":"Self","targets":[],"playable":true,
            "applies":[{"power":"STRENGTH_POWER","amount":6,"to":"self"}]});
        let zero_strike = json!({"key":"s:0","id":"STRIKE","name":"Strike","kind":"card","cardType":"Attack","cost":1,
            "damage":0,"damageByTarget":{"e:1":0},"damageModel":{"e:1":[-1.0,1.0,null]},"powered":true,
            "hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true});
        let f = solver_frame(one_enemy(5, 5), json!([inflame, zero_strike]));
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["inf", "s:0"]);

        // Enemy Weak mid-turn uses floor (5 * 0.75 = 3.75 -> 3 per hit, 3 * 3 = 9), not ceil (4 * 3 = 12).
        let weaken = json!({"key":"w:1","id":"WEAK","name":"Neutralize","kind":"card","cardType":"Skill","cost":0,
            "target":"AnyEnemy","targets":["e:1"],"playable":true,
            "applies":[{"power":"WEAK_POWER","amount":1,"to":"target"}]});
        let f = solver_frame(
            json!([{"id":"e:1","name":"Multi","hp":40,"block":0,"damage":5,"hits":3,"powers":[]}]),
            json!([weaken]),
        );
        assert_eq!(analyze(&f, false).min_damage_taken, 9);

        // WuppysLoyalty redirects pre-block attack hits to Osty (even overkill on the hit that kills Osty).
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Heavy","hp":40,"block":0,"damage":20,"hits":1,"powers":[]}]),
            json!([]),
        );
        f["run"]["ostyPreBlockSoak"] = json!(5);
        assert_eq!(analyze(&f, false).min_damage_taken, 0);

        // Skittish triggered=true does not grant block again this turn.
        let f = solver_frame(
            json!([{"id":"e:1","name":"Bug","hp":10,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"SKITTISH_POWER","amount":8,"triggered":true}]}]),
            json!([modeled_attack("s:1", 5, &["e:1"], json!({})), modeled_attack("s:2", 5, &["e:1"], json!({}))]),
        );
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["s:1", "s:2"]);

        // Expiring player Vulnerable lowers next-turn damage instead of clamping to nextMaxDamage; totalHits scales Ritual.
        let pattern = json!({"threat":{"nextGuaranteedAttack":true,"nextMaxDamage":15},
            "next":[{"damage":15,"hits":1,"totalHits":3}]});
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Foe","hp":40,"block":0,"damage":15,"hits":1,
                    "powers":[{"id":"RITUAL_POWER","amount":2}],"pattern":pattern}]),
            json!([]),
        );
        f["run"]["powers"] = json!([{"id":"VULNERABLE_POWER","amount":1}]);
        // 15 / 1.5 = 10 base, + 2 Ritual * 3 totalHits = 16; without Ritual (0), 10 < nextMaxDamage(15).
        assert_eq!(analyze(&f, false).next_turn_max_damage, 16);
        f["enemies"][0]["powers"] = json!([]);
        assert_eq!(analyze(&f, false).next_turn_max_damage, 10);

        // Schema excludes END_TURN from cardGuides[].ref and validate_steps rejects unplayable Curse at step > 0.
        let mut sf = frame();
        sf["options"].as_array_mut().unwrap().push(json!({"key":"curse:1","id":"DOUBT","name":"Doubt",
            "kind":"card","cardType":"Curse","cost":0,"target":"Self","targets":[],"playable":false,"enabled":false}));
        let sc = schema(&sf);
        let guide_enum = sc["properties"]["cardGuides"]["items"]["properties"]["ref"]["enum"].as_array().unwrap();
        assert!(!guide_enum.iter().any(|v| v == "END_TURN"));
        assert!(parse(&sf, json!({"reason":"test","steps":[
            {"ref":"hand:a","target":"","why":""},
            {"ref":"curse:1","target":"","why":""}
        ]})).is_err());
    }
}
