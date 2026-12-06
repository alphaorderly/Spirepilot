//! Lightweight combat arithmetic summary and shared combat plan/briefing data types.
//!
//! All tactical combat decisions and lethal detection are now handled by `src/rl/` (`spire-mentor`).
//! This module retains only trivial incoming-damage / block / ally counts for HUD numeric readouts
//! and the fallback combat prompt parser for RL-unsupported situations (e.g. co-op multiplayer).

mod types;

pub use types::{CardGuide, CombatAlternative, CombatBriefing, CombatPlan, CombatStep};

use super::decision::{items, key, model, name, number, s, tr};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const MAX_OPENING_STEPS: usize = 4;

/// Lightweight 0ms numeric summary for the combat HUD (no DFS simulation, no lethal override).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CombatSummary {
    pub incoming_damage: i64,
    pub current_block: i64,
    pub unblocked_incoming: i64,
    pub allies_acting: usize,
    pub allies_total: usize,
}

impl CombatSummary {
    pub fn to_hud_json(&self) -> Value {
        json!({
            "incomingDamage": self.incoming_damage,
            "currentBlock": self.current_block,
            "unblockedIncoming": self.unblocked_incoming,
            "alliesActing": self.allies_acting,
            "alliesTotal": self.allies_total,
            "lethalFound": false,
            "lethalSteps": [],
            "killableEnemies": [],
            "cardPreviews": {},
            "excludedCards": [],
        })
    }
}

/// Compute trivial incoming-damage / block / ally-status totals directly from the live frame.
pub fn summarize(frame: &Value) -> CombatSummary {
    let run = &frame["run"];
    let current_block = number(run, "block").unwrap_or(0).max(0);
    let incoming_damage: i64 = items(frame, "enemies")
        .iter()
        .filter(|e| number(e, "hp").unwrap_or(0) > 0)
        .filter_map(|e| {
            let dmg = number(e, "damage")?.max(0);
            let hits = number(e, "hits").unwrap_or(1).max(1);
            Some(dmg.saturating_mul(hits))
        })
        .fold(0i64, i64::saturating_add);
    let teammates: Vec<&Value> = items(frame, "allies")
        .iter()
        .filter(|a| a["isSelf"] == false && number(a, "hp").is_none_or(|hp| hp > 0))
        .collect();
    let allies_total = teammates.len();
    let allies_acting = teammates.iter().filter(|a| a["ready"] != true).count();
    CombatSummary {
        incoming_damage,
        current_block,
        unblocked_incoming: (incoming_damage - current_block).max(0),
        allies_acting,
        allies_total,
    }
}

pub fn format_actor_label(frame: &Value, id: &str) -> String {
    for list_key in ["enemies", "allies"] {
        if let Some(actor) = items(frame, list_key).iter().find(|a| s(a, "id") == id) {
            let n = name(actor);
            if !n.is_empty() {
                return n.to_owned();
            }
        }
    }
    id.to_owned()
}

pub fn needs_target(opt: &Value) -> bool {
    matches!(s(opt, "target"), "AnyEnemy" | "AnyAlly" | "AnyPlayer")
}

/// JSON schema for the RL-unsupported manual combat fallback prompt (e.g. co-op multiplayer).
pub fn fallback_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "headline": { "type": "string" },
            "summary": { "type": "string" },
            "priorityTarget": { "type": "string" },
            "targetReason": { "type": "string" },
            "cardGuides": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "ref": { "type": "string" },
                        "role": { "type": "string", "enum": ["opener", "core", "finisher", "defend", "hold", "optional"] },
                        "priority": { "type": "integer" },
                        "target": { "type": "string" },
                        "note": { "type": "string" }
                    },
                    "required": ["ref", "role", "priority", "target", "note"],
                    "additionalProperties": false
                }
            },
            "contingencies": { "type": "array", "items": { "type": "string" } },
            "coopNote": { "type": "string" },
            "openingSteps": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "ref": { "type": "string" },
                        "target": { "type": "string" },
                        "why": { "type": "string" }
                    },
                    "required": ["ref", "target", "why"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["headline", "summary", "priorityTarget", "targetReason", "cardGuides", "contingencies", "coopNote", "openingSteps"],
        "additionalProperties": false
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawCardGuide {
    r#ref: String,
    role: String,
    priority: i64,
    target: String,
    note: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawStep {
    r#ref: String,
    target: String,
    why: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawFallbackBriefing {
    headline: String,
    summary: String,
    priority_target: String,
    target_reason: String,
    card_guides: Vec<RawCardGuide>,
    contingencies: Vec<String>,
    coop_note: String,
    opening_steps: Vec<RawStep>,
}

/// Parse an LLM fallback combat briefing for RL-unsupported fights (e.g. co-op).
pub fn parse_fallback(
    input: &Value,
    reply: Value,
    source: String,
    en: bool,
) -> Result<super::Advice, String> {
    let raw: RawFallbackBriefing =
        serde_json::from_value(reply).map_err(|_| "Model returned an invalid combat briefing")?;
    let headline = raw.headline.trim();
    if headline.is_empty() {
        return Err("Empty combat briefing headline".into());
    }
    let options = items(input, "options");
    let by_key: HashMap<&str, &Value> = options
        .iter()
        .filter(|o| !key(o).is_empty())
        .map(|o| (key(o), o))
        .collect();
    let valid_actors: HashSet<&str> = items(input, "enemies")
        .iter()
        .chain(items(input, "allies").iter())
        .map(|a| s(a, "id"))
        .filter(|id| !id.is_empty())
        .collect();

    let mut seen_guides = HashSet::new();
    let mut card_guides = Vec::new();
    for g in raw.card_guides {
        let Some(opt) = by_key.get(g.r#ref.as_str()).copied() else {
            continue;
        };
        if !seen_guides.insert(g.r#ref.clone()) {
            continue;
        }
        let target = if needs_target(opt) && valid_actors.contains(g.target.as_str()) {
            g.target.clone()
        } else {
            String::new()
        };
        let target_label = if target.is_empty() {
            String::new()
        } else {
            format_actor_label(input, &target)
        };
        let label = {
            let n = name(opt);
            if n.is_empty() {
                model(opt).to_owned()
            } else {
                n.to_owned()
            }
        };
        card_guides.push(CardGuide {
            key: g.r#ref,
            label,
            role: g.role,
            priority: g.priority.max(1) as usize,
            target,
            target_label,
            note: g.note.trim().to_owned(),
            playable: opt["playable"] == true || opt["enabled"] == true,
        });
    }
    card_guides.sort_by_key(|g| g.priority);

    let mut steps = Vec::new();
    for st in raw.opening_steps.into_iter().take(MAX_OPENING_STEPS) {
        let Some(opt) = by_key.get(st.r#ref.as_str()).copied() else {
            continue;
        };
        let target = if needs_target(opt) && valid_actors.contains(st.target.as_str()) {
            st.target.clone()
        } else {
            String::new()
        };
        let base_label = {
            let n = name(opt);
            if n.is_empty() {
                model(opt).to_owned()
            } else {
                n.to_owned()
            }
        };
        let label = if target.is_empty() {
            base_label
        } else {
            format!("{base_label} → {}", format_actor_label(input, &target))
        };
        steps.push(CombatStep {
            key: st.r#ref,
            target,
            label,
            why: st.why.trim().to_owned(),
        });
    }

    let priority_target = if valid_actors.contains(raw.priority_target.as_str()) {
        raw.priority_target
    } else {
        String::new()
    };
    let priority_target_name = if priority_target.is_empty() {
        String::new()
    } else {
        format_actor_label(input, &priority_target)
    };
    let choice = steps
        .first()
        .map(|s| s.key.clone())
        .or_else(|| {
            card_guides
                .iter()
                .find(|g| g.playable && g.role != "hold")
                .map(|g| g.key.clone())
        });

    let briefing = CombatBriefing {
        headline: headline.to_owned(),
        plan_style: if !raw.coop_note.trim().is_empty() {
            "coop".into()
        } else {
            "balanced".into()
        },
        focus: String::new(),
        summary: raw.summary.trim().to_owned(),
        priority_target,
        priority_target_name,
        target_reason: raw.target_reason.trim().to_owned(),
        card_guides,
        contingencies: raw
            .contingencies
            .into_iter()
            .map(|c| c.trim().to_owned())
            .filter(|c| !c.is_empty())
            .take(3)
            .collect(),
        coop_note: raw.coop_note.trim().to_owned(),
        opening_steps: steps.clone(),
        opening_next: 0,
        opening_stale: false,
        needs_reassessment: false,
        drawn_since: 0,
        stale_hint: None,
    };

    Ok(super::Advice {
        title: tr(en, "AI 전투 조언 (폴백)", "AI Combat Advice (Fallback)").to_owned(),
        detail: briefing.summary.clone(),
        source,
        choice,
        combat_plan: Some(CombatPlan {
            steps,
            next: 0,
            outcome: None,
            alternative: None,
            is_local_lethal: false,
            safety_warning: None,
            briefing: Some(briefing),
        }),
        ..Default::default()
    })
}
