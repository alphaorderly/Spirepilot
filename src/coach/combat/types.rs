use serde::{Deserialize, Serialize};

pub(super) fn default_true() -> bool {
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
