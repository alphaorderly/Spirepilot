use super::decision::{items, key, legal, model, name, number, s, tr};
use super::Advice;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const MAX_COMBAT_STEPS: usize = 6;
pub const MAX_OPENING_STEPS: usize = 4;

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
                    out.push(format!("🎯 {}", b.priority_target_name));
                } else {
                    out.push(format!("🎯 {} — {}", b.priority_target_name, b.target_reason));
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
                out.push(format!("🤝 {}", b.coop_note));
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
                    "✓ "
                } else if i == self.next {
                    "▸ "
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
            "ref": { "type": "string", "enum": refs },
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

fn might_generate_resource(option: &Value) -> bool {
    if s(option, "kind") == "potion" || option["costX"] == true || option["costsX"] == true {
        return true;
    }
    let desc = s(option, "description").to_ascii_lowercase();
    desc.contains('⚡')
        || desc.contains('★')
        || desc.contains("energy")
        || desc.contains("에너지")
        || desc.contains("star")
        || desc.contains("별")
        || desc.contains("[e]")
        || desc.contains("gain [")
        || desc.contains("cost 0")
        || desc.contains("비용이 0")
        || desc.contains("비용을 0")
        || desc.contains("free")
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
    let mut resource_uncertain = false;

    for (i, step) in raw_steps.iter().enumerate() {
        let option = items(frame, "options")
            .iter()
            .find(|o| key(o) == step.key)
            .ok_or("Unknown combat action")?;
        if !seen.insert(&step.key) || (i == 0 && !legal(option, run, "combat")) {
            return Err("Unavailable combat action".into());
        }
        if !valid_target(option, &step.target) {
            return Err("Target no longer available".into());
        }
        if i + 1 < raw_steps.len()
            && (step.key == "END_TURN" || number(option, "draw").is_some_and(|n| n > 0))
        {
            return Err("Plan continues beyond a turn end or draw".into());
        }
        if step.key != "END_TURN" && !resource_uncertain {
            if let (Some(rem), Some(cost)) = (energy_budget, number(option, "cost")) {
                if cost > 0 {
                    if cost > rem {
                        return Err("Plan exceeds available energy".into());
                    }
                    energy_budget = Some(rem - cost);
                }
            }
            if let (Some(rem), Some(scost)) = (star_budget, number(option, "starCost")) {
                if scost > 0 {
                    if scost > rem {
                        return Err("Plan exceeds available stars".into());
                    }
                    star_budget = Some(rem - scost);
                }
            }
            if might_generate_resource(option) {
                resource_uncertain = true;
            }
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
    let enemies = items(frame, "enemies");
    if enemies.is_empty() && fallback.is_none() {
        return None;
    }
    let run = &frame["run"];
    let mut block = number(run, "block").unwrap_or(0);
    let mut energy = number(run, "energy").unwrap_or(0);
    let mut hp_map: HashMap<&str, (i64, i64, i64)> = HashMap::new();
    for e in enemies {
        let id = s(e, "id");
        if id.is_empty() {
            continue;
        }
        let hp = number(e, "hp").unwrap_or(0);
        let eblock = number(e, "block").unwrap_or(0);
        let dmg = number(e, "damage").unwrap_or(0).max(0);
        let hits = number(e, "hits").unwrap_or(1).max(1);
        hp_map.insert(id, (hp, eblock, dmg * hits));
    }
    let mut deterministic = true;
    for step in steps {
        if step.key == "END_TURN" {
            break;
        }
        let Some(opt) = items(frame, "options").iter().find(|o| key(o) == step.key) else {
            deterministic = false;
            continue;
        };
        if s(opt, "kind") == "potion" || opt["costX"] == true || opt["costsX"] == true {
            deterministic = false;
        }
        if let Some(cost) = number(opt, "cost") {
            if cost >= 0 {
                energy = (energy - cost).max(0);
            }
        }
        if let Some(b) = number(opt, "block") {
            if b > 0 {
                block += b;
            }
        }
        let dmg = number(opt, "damage").unwrap_or(0).max(0);
        let hits = number(opt, "hits").unwrap_or(1).max(1);
        if dmg > 0 {
            let total = dmg * hits;
            if s(opt, "target") == "AllEnemies" {
                for entry in hp_map.values_mut() {
                    apply_damage(entry, total);
                }
            } else if !step.target.is_empty() {
                if let Some(entry) = hp_map.get_mut(step.target.as_str()) {
                    apply_damage(entry, total);
                }
            } else {
                deterministic = false;
            }
        }
    }
    let kills = hp_map
        .values()
        .filter(|(hp, _, _)| *hp <= 0)
        .count();
    let incoming: i64 = hp_map
        .values()
        .filter(|(hp, _, _)| *hp > 0)
        .map(|(_, _, inc)| *inc)
        .sum();
    let local_taken = (incoming - block).max(0);

    if let Some(fb) = fallback.filter(|_| !deterministic) {
        Some(CombatOutcome {
            expected_block: fb.expected_block.max(0),
            expected_damage_taken: fb.expected_damage_taken.max(0),
            expected_kills: fb.expected_kills.min(enemies.len()),
            energy_left: energy,
        })
    } else {
        Some(CombatOutcome {
            expected_block: block,
            expected_damage_taken: local_taken,
            expected_kills: kills,
            energy_left: energy,
        })
    }
}

fn apply_damage(enemy: &mut (i64, i64, i64), damage: i64) {
    let absorbed = enemy.1.min(damage);
    enemy.1 -= absorbed;
    enemy.0 = (enemy.0 - (damage - absorbed)).max(0);
}

fn format_actor_label(frame: &Value, target: &str) -> String {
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

fn actor_alive(frame: &Value, id: &str) -> bool {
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
    pub fn reconcile(
        &self,
        frame: &Value,
        initial_keys: &HashSet<String>,
        en: bool,
    ) -> (CombatBriefing, Option<String>, Option<String>) {
        let run = &frame["run"];
        let options = items(frame, "options");
        let by_key: HashMap<&str, &Value> = options.iter().map(|o| (key(o), o)).collect();

        let mut guides = Vec::with_capacity(self.card_guides.len());
        for g in &self.card_guides {
            let Some(opt) = by_key.get(g.key.as_str()) else {
                continue;
            };
            let target_ok = !g.target.is_empty() && valid_target(opt, &g.target);
            let target = if target_ok { g.target.clone() } else { String::new() };
            let target_label = if target_ok {
                format_actor_label(frame, &target)
            } else {
                String::new()
            };
            guides.push(CardGuide {
                key: g.key.clone(),
                label: name(opt).to_owned(),
                role: g.role.clone(),
                priority: g.priority,
                target,
                target_label,
                note: g.note.clone(),
                playable: legal(opt, run, "combat"),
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

        // Reconcile optional opening steps: advance past steps already played, tolerate out-of-order
        // execution or copy swaps without discarding the briefing.
        let mut opening_steps = self.opening_steps.clone();
        let mut opening_next = self.opening_next.min(opening_steps.len());
        let mut opening_stale = self.opening_stale;
        if !opening_steps.is_empty() && !opening_stale {
            while opening_next < opening_steps.len()
                && !by_key.contains_key(opening_steps[opening_next].key.as_str())
            {
                opening_next += 1;
            }
            if let Some(step) = opening_steps.get(opening_next) {
                let valid = by_key.get(step.key.as_str()).is_some_and(|opt| {
                    legal(opt, run, "combat") && valid_target(opt, &step.target)
                });
                if !valid {
                    opening_stale = true;
                }
            }
            for step in &mut opening_steps[opening_next..] {
                if let Some(opt) = by_key.get(step.key.as_str()) {
                    if !step.target.is_empty() && !valid_target(opt, &step.target) {
                        opening_stale = true;
                    }
                }
            }
        }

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
                pick_from_guides(&guides, &priority_target)
            }
        } else {
            pick_from_guides(&guides, &priority_target)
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
                drawn_since,
                stale_hint,
            },
            choice,
            target,
        )
    }
}

fn pick_from_guides(
    guides: &[CardGuide],
    priority_target: &str,
) -> (Option<String>, Option<String>) {
    let best = guides
        .iter()
        .find(|g| g.playable && g.role != "hold")
        .or_else(|| guides.iter().find(|g| g.playable));
    let choice = best.map(|g| g.key.clone());
    let target = best
        .and_then(|g| (!g.target.is_empty()).then(|| g.target.clone()))
        .or_else(|| (!priority_target.is_empty()).then(|| priority_target.to_owned()));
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
            playable: legal(opt, run, "combat"),
        });
    }
    card_guides.sort_by_key(|g| (g.priority, g.role == "hold"));

    let opening_raw: Vec<StepRef> = reply
        .opening_steps
        .into_iter()
        .take(MAX_OPENING_STEPS)
        .collect();
    let opening_steps = if opening_raw.is_empty() {
        Vec::new()
    } else {
        validate_steps(frame, &opening_raw).unwrap_or_default()
    };
    let outcome = if opening_steps.is_empty() {
        None
    } else {
        project_outcome(frame, &opening_steps, None)
    };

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

#[derive(Clone, Debug)]
struct SimCard {
    key: String,
    label_base: String,
    cost: i64,
    star_cost: i64,
    damage: i64,
    block: i64,
    aoe: bool,
    targeted: bool,
    valid_targets: Vec<usize>,
}

#[derive(Clone, Debug)]
struct SimEnemy {
    id: String,
    name: String,
    hp: i64,
    block: i64,
    incoming: i64,
    protected: bool,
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
    pub safety_warning: Option<String>,
}

impl TacticalAnalysis {
    pub fn to_prompt_json(&self) -> Value {
        let mut obj = json!({
            "incomingDamage": self.incoming_damage,
            "currentBlock": self.current_block,
            "unblockedIncoming": self.unblocked_incoming,
            "lethalFound": self.lethal_plan.is_some(),
            "minDamageTaken": self.min_damage_taken,
            "maxTotalBlock": self.max_total_block,
            "maxSingleTargetDamage": self.max_single_target_damage,
            "killableEnemies": self.killable_enemies,
        });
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
            "safetyWarning": self.safety_warning,
        })
    }
}

fn has_protective_power(enemy: &Value) -> bool {
    items(enemy, "powers").iter().any(|p| {
        let id = s(p, "id").to_ascii_uppercase();
        id.contains("INTANGIBLE")
            || id.contains("INVINCIBLE")
            || id.contains("BUFFER")
            || id.contains("SPLIT")
            || id.contains("REBIRTH")
            || id.contains("SPORE")
            || id.contains("UNAWAKENED")
            || id.contains("REGROW")
            || id.contains("MINION")
            || id.contains("THORNS")
            || id.contains("SHARP_HIDE")
            || id.contains("BEAT_OF_DEATH")
            || id.contains("SPIKY")
            || id.contains("CURL_UP")
            || id.contains("PLATING")
            || id.contains("SLIPPERY")
            || id.contains("HARDENED")
            || id.contains("MALLEABLE")
            || id.contains("DAMAGE_CAP")
    })
}

fn is_deterministic_sim_card(opt: &Value) -> bool {
    if s(opt, "kind") != "card" {
        return false;
    }
    if opt["costX"] == true || opt["costsX"] == true || opt["starCostX"] == true {
        return false;
    }
    if number(opt, "draw").is_some_and(|n| n > 0) {
        return false;
    }
    let target = s(opt, "target");
    if target == "RandomEnemy" {
        return false;
    }
    let desc = s(opt, "description").to_ascii_lowercase();
    if desc.contains("discard")
        || desc.contains("버립니다")
        || desc.contains("버리고")
        || desc.contains("lose ") && desc.contains("hp")
        || desc.contains("체력을") && desc.contains("잃")
    {
        return false;
    }
    let cost = number(opt, "cost").unwrap_or(-1);
    cost >= 0
}

pub fn analyze(frame: &Value, en: bool) -> TacticalAnalysis {
    let run = &frame["run"];
    let hp = number(run, "hp").unwrap_or(50).max(1);
    let energy = number(run, "energy").unwrap_or(0).max(0);
    let stars = number(run, "stars").unwrap_or(0).max(0);
    let current_block = number(run, "block").unwrap_or(0).max(0);

    let enemies_raw = items(frame, "enemies");
    let mut enemies = Vec::with_capacity(enemies_raw.len());
    let mut id_to_idx = HashMap::new();
    let mut next_turn_guaranteed_damage = 0i64;
    let mut next_turn_max_damage = 0i64;
    let mut next_turn_no_attack_enemies = Vec::new();
    let mut next_turn_heavy_threat_enemies = Vec::new();
    for e in enemies_raw {
        let id = s(e, "id").to_owned();
        let ehp = number(e, "hp").unwrap_or(0);
        if id.is_empty() || ehp <= 0 {
            continue;
        }
        let eblock = number(e, "block").unwrap_or(0).max(0);
        let dmg = number(e, "damage").unwrap_or(0).max(0);
        let hits = number(e, "hits").unwrap_or(1).max(1);
        if let Some(pattern) = e.get("pattern").filter(|p| p.is_object()) {
            let threat = &pattern["threat"];
            let max_next = number(threat, "nextMaxDamage").unwrap_or(0).max(0);
            next_turn_max_damage += max_next;
            let guaranteed_atk = threat["nextGuaranteedAttack"] == true;
            if guaranteed_atk {
                let min_atk = items(pattern, "next")
                    .iter()
                    .filter_map(|m| {
                        let d = number(m, "damage")?;
                        let h = number(m, "hits").unwrap_or(1).max(1);
                        Some(d.max(0) * h)
                    })
                    .min()
                    .unwrap_or(max_next);
                next_turn_guaranteed_damage += min_atk;
            }
            if threat["nextNoAttack"] == true {
                next_turn_no_attack_enemies.push(id.clone());
            }
            if (guaranteed_atk && max_next >= 16) || threat["nextHeavyDebuff"] == true {
                next_turn_heavy_threat_enemies.push(id.clone());
            }
        }
        id_to_idx.insert(id.clone(), enemies.len());
        enemies.push(SimEnemy {
            id,
            name: name(e).to_owned(),
            hp: ehp,
            block: eblock,
            incoming: dmg * hits,
            protected: has_protective_power(e),
        });
    }

    let incoming_damage: i64 = enemies.iter().map(|e| e.incoming).sum();
    let unblocked_incoming = (incoming_damage - current_block).max(0);

    let mut cards = Vec::new();
    let mut has_free_benign_card = false;
    let mut has_playable_block_card = false;

    for opt in items(frame, "options") {
        if s(opt, "kind") != "card" || !legal(opt, run, "combat") {
            continue;
        }
        let cost = number(opt, "cost").unwrap_or(-1);
        let star_cost = number(opt, "starCost").unwrap_or(0).max(0);
        let block = number(opt, "block").unwrap_or(0).max(0);
        if block > 0 && cost <= energy && star_cost <= stars {
            has_playable_block_card = true;
        }
        if cost == 0 && star_cost == 0 && opt["costX"] != true {
            let ct = s(opt, "cardType");
            if ct != "Curse" && ct != "Status" {
                has_free_benign_card = true;
            }
        }
        if !is_deterministic_sim_card(opt) {
            continue;
        }
        let dmg = number(opt, "damage").unwrap_or(0).max(0);
        let hits = number(opt, "hits").unwrap_or(1).max(1);
        let total_dmg = dmg * hits;
        if total_dmg == 0 && block == 0 {
            continue;
        }
        let target_type = s(opt, "target");
        let aoe = target_type == "AllEnemies";
        let targeted = target_type == "AnyEnemy";
        let valid_targets: Vec<usize> = if targeted {
            items(opt, "targets")
                .iter()
                .filter_map(|t| t.as_str().and_then(|id| id_to_idx.get(id).copied()))
                .collect()
        } else {
            Vec::new()
        };
        if targeted && valid_targets.is_empty() && block == 0 {
            continue;
        }
        cards.push(SimCard {
            key: key(opt).to_owned(),
            label_base: name(opt).to_owned(),
            cost,
            star_cost,
            damage: total_dmg,
            block,
            aoe,
            targeted,
            valid_targets,
        });
    }

    // Limit branch count for sub-millisecond guarantee
    cards.sort_by(|a, b| {
        (b.damage + b.block)
            .cmp(&(a.damage + a.block))
            .then_with(|| a.cost.cmp(&b.cost))
    });
    cards.truncate(10);

    let allies_raw = items(frame, "allies");
    let has_is_self = allies_raw.iter().any(|a| a.get("isSelf").is_some());
    let (allies_total, allies_acting) = if has_is_self {
        let mut total = 0usize;
        let mut acting = 0usize;
        for a in allies_raw {
            if a["isSelf"] == true {
                continue;
            }
            if number(a, "hp").unwrap_or(1) <= 0 {
                continue;
            }
            total += 1;
            if a["ready"] != true {
                acting += 1;
            }
        }
        (total, acting)
    } else if allies_raw.len() > 1 {
        let total = allies_raw.len() - 1;
        let acting = allies_raw
            .iter()
            .filter(|a| a["ready"] != true)
            .count()
            .saturating_sub(1);
        (total, acting)
    } else {
        (0, 0)
    };

    let mut analysis = TacticalAnalysis {
        incoming_damage,
        current_block,
        unblocked_incoming,
        min_damage_taken: unblocked_incoming,
        max_total_block: current_block,
        next_turn_guaranteed_damage,
        next_turn_max_damage,
        next_turn_no_attack_enemies,
        next_turn_heavy_threat_enemies,
        allies_acting,
        allies_total,
        ..Default::default()
    };

    if enemies.is_empty() || cards.is_empty() {
        analysis.safety_warning = build_safety_warning(
            &analysis,
            hp,
            energy,
            has_playable_block_card,
            has_free_benign_card,
            en,
        );
        return analysis;
    }

    // 1. Compute max single-target damage & max total block (simple subset DFS)
    struct SearchState<'a> {
        cards: &'a [SimCard],
        enemies: &'a [SimEnemy],
        best_lethal: Option<(usize, i64, Vec<(usize, Option<usize>)>)>,
        min_taken: i64,
        max_block: i64,
        max_single_dmg: i64,
        killed_mask: u32,
        nodes: usize,
    }

    const MAX_NODES: usize = 2500;
    let can_trust_lethal = !enemies.is_empty() && enemies.iter().all(|e| !e.protected);

    fn dfs(
        st: &mut SearchState<'_>,
        used_mask: u16,
        energy: i64,
        stars: i64,
        block: i64,
        ehp: &mut [(i64, i64)],
        path: &mut Vec<(usize, Option<usize>)>,
        single_dmg: i64,
    ) {
        if st.nodes >= MAX_NODES {
            return;
        }
        st.nodes += 1;

        st.max_block = st.max_block.max(block);
        st.max_single_dmg = st.max_single_dmg.max(single_dmg);

        let mut alive_incoming = 0i64;
        let mut all_dead = true;
        for (idx, (hp, _)) in ehp.iter().enumerate() {
            if *hp > 0 {
                all_dead = false;
                alive_incoming += st.enemies[idx].incoming;
            } else if idx < 32 {
                st.killed_mask |= 1u32 << idx;
            }
        }
        let taken = (alive_incoming - block).max(0);
        st.min_taken = st.min_taken.min(taken);

        if all_dead {
            let better = match &st.best_lethal {
                None => true,
                Some((best_len, best_energy, _)) => {
                    path.len() < *best_len || (path.len() == *best_len && energy > *best_energy)
                }
            };
            if better {
                st.best_lethal = Some((path.len(), energy, path.clone()));
            }
            return;
        }

        if path.len() >= MAX_COMBAT_STEPS {
            return;
        }

        // Order-independent pruning for non-targeted/same-target exploration:
        // Try each unused affordable card.
        for ci in 0..st.cards.len() {
            if (used_mask & (1u16 << ci)) != 0 {
                continue;
            }
            let c = &st.cards[ci];
            if c.cost > energy || c.star_cost > stars {
                continue;
            }
            let next_mask = used_mask | (1u16 << ci);
            if c.targeted && c.damage > 0 {
                for &ti in &c.valid_targets {
                    if ehp[ti].0 <= 0 {
                        continue;
                    }
                    let saved = ehp[ti];
                    let mut tmp = (ehp[ti].0, ehp[ti].1, 0);
                    apply_damage(&mut tmp, c.damage);
                    ehp[ti] = (tmp.0, tmp.1);
                    path.push((ci, Some(ti)));
                    dfs(
                        st,
                        next_mask,
                        energy - c.cost,
                        stars - c.star_cost,
                        block + c.block,
                        ehp,
                        path,
                        single_dmg + c.damage,
                    );
                    path.pop();
                    ehp[ti] = saved;
                }
            } else {
                let mut saved_all: Vec<(i64, i64)> = Vec::new();
                if c.aoe && c.damage > 0 {
                    saved_all = ehp.to_vec();
                    for slot in ehp.iter_mut() {
                        if slot.0 > 0 {
                            let mut tmp = (slot.0, slot.1, 0);
                            apply_damage(&mut tmp, c.damage);
                            *slot = (tmp.0, tmp.1);
                        }
                    }
                }
                path.push((ci, None));
                dfs(
                    st,
                    next_mask,
                    energy - c.cost,
                    stars - c.star_cost,
                    block + c.block,
                    ehp,
                    path,
                    single_dmg + if c.aoe { c.damage } else { 0 },
                );
                path.pop();
                if !saved_all.is_empty() {
                    ehp.copy_from_slice(&saved_all);
                }
            }
        }
    }

    let mut ehp: Vec<(i64, i64)> = enemies.iter().map(|e| (e.hp, e.block)).collect();
    let mut path = Vec::new();
    let mut st = SearchState {
        cards: &cards,
        enemies: &enemies,
        best_lethal: None,
        min_taken: unblocked_incoming,
        max_block: current_block,
        max_single_dmg: 0,
        killed_mask: 0,
        nodes: 0,
    };
    dfs(&mut st, 0, energy, stars, current_block, &mut ehp, &mut path, 0);

    analysis.min_damage_taken = st.min_taken;
    analysis.max_total_block = st.max_block;
    analysis.max_single_target_damage = st.max_single_dmg;
    for (idx, e) in enemies.iter().enumerate() {
        if !e.protected && idx < 32 && (st.killed_mask & (1u32 << idx)) != 0 {
            analysis.killable_enemies.push(e.id.clone());
        }
    }

    if can_trust_lethal {
        if let Some((_, energy_left, seq)) = st.best_lethal {
            let mut steps = Vec::with_capacity(seq.len());
            for (ci, target_idx) in seq {
                let c = &cards[ci];
                let target_id = target_idx.map(|ti| enemies[ti].id.clone()).unwrap_or_default();
                let opt = items(frame, "options").iter().find(|o| key(o) == c.key);
                let label = opt
                    .map(|o| format_step_label(frame, o, &target_id))
                    .unwrap_or_else(|| c.label_base.clone());
                let why = if let Some(ti) = target_idx {
                    tr(
                        en,
                        &format!("{} 처치용 피해 {}", enemies[ti].name, c.damage),
                        &format!("Deal {} toward {}", c.damage, enemies[ti].name),
                    )
                    .to_owned()
                } else if c.aoe {
                    tr(
                        en,
                        &format!("전체 피해 {}", c.damage),
                        &format!("AoE {} damage", c.damage),
                    )
                    .to_owned()
                } else {
                    String::new()
                };
                steps.push(CombatStep {
                    key: c.key.clone(),
                    target: target_id,
                    label,
                    why,
                });
            }
            if !steps.is_empty() {
                analysis.lethal_plan = Some(CombatPlan {
                    steps,
                    next: 0,
                    outcome: Some(CombatOutcome {
                        expected_block: current_block,
                        expected_damage_taken: 0,
                        expected_kills: enemies.len(),
                        energy_left,
                    }),
                    alternative: None,
                    is_local_lethal: true,
                    safety_warning: None,
                    briefing: None,
                });
            }
        }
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

fn build_safety_warning(
    analysis: &TacticalAnalysis,
    hp: i64,
    energy: i64,
    has_playable_block: bool,
    has_free_benign: bool,
    en: bool,
) -> Option<String> {
    if analysis.lethal_plan.is_some() {
        return None;
    }
    if analysis.unblocked_incoming > 0 && analysis.min_damage_taken < analysis.unblocked_incoming {
        let saved = analysis.unblocked_incoming - analysis.min_damage_taken;
        return Some(if en {
            format!(
                "Incoming {} unblocked — can reduce by {} (min taken {})",
                analysis.unblocked_incoming, saved, analysis.min_damage_taken
            )
        } else {
            format!(
                "예고 피해 {} 무방비 — 최대 {} 경감 가능 (최소 피격 {})",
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
    let detail = if en {
        format!(
            "Guaranteed lethal in {} step(s) — eliminates all {} enemies with 0 damage taken.",
            plan.steps.len(),
            kills
        )
    } else {
        format!(
            "{}수 확정 킬각 — 적 {}마리 전원 처치 (피격 0).",
            plan.steps.len(),
            kills
        )
    };
    Some(Advice {
        title: tr(en, "★ 확정 킬각", "★ Guaranteed Lethal").to_owned(),
        detail,
        source: tr(en, "로컬 킬각 계산기", "Local Lethal Solver").to_owned(),
        choice,
        combat_plan: Some(plan),
        ..Default::default()
    })
}

pub fn is_dangerous_turn(frame: &Value, analysis: &TacticalAnalysis) -> bool {
    let run = &frame["run"];
    let room = s(run, "roomType").to_ascii_lowercase();
    if room.contains("boss") || room.contains("elite") {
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

        let (reconciled, choice, _target) = b.reconcile(&f2, &initial, false);
        // Briefing survives! Remaining hand cards keep their guides, dead target clears, drawn card is noted.
        assert_eq!(reconciled.headline, "슬러그 #2 우선 처치 + 수비 확보");
        assert_eq!(reconciled.card_guides.len(), 2);
        assert!(reconciled.card_guides.iter().all(|g| g.key != "hand:a"));
        assert!(reconciled.priority_target.is_empty());
        assert_eq!(reconciled.drawn_since, 1);
        assert!(reconciled.stale_hint.as_deref().unwrap_or("").contains("+1"));
        assert_eq!(choice.as_deref(), Some("hand:c"));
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
}
