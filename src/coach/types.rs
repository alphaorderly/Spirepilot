use super::card_tier;
use super::combat;
use super::decision::tr;
use crate::rl::RlRecommendation;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteStats {
    #[serde(default)]
    pub fights: u32,
    #[serde(default)]
    pub elites: u32,
    #[serde(default)]
    pub rests: u32,
    #[serde(default)]
    pub shops: u32,
    #[serde(default)]
    pub unknowns: u32,
    #[serde(default)]
    pub quests: u32,
    #[serde(default)]
    pub max_no_rest_combats: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_no_rest_est_damage: Option<f64>,
    #[serde(default)]
    pub uses_boots: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub name: String,
    pub option_key: String,
    pub nodes: Vec<(i32, i32)>,
    #[serde(default)]
    pub stats: RouteStats,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OptionInsight {
    pub key: String,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub rank: Option<usize>,
    /// RL model policy probability / visit share (0.0..=100.0%).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rl_prob: Option<f64>,
    /// RL model win-rate delta vs best option (percentage points), when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rl_delta_wr: Option<f64>,
    /// RL model logit delta vs best option (0.0 for best, negative for runner-ups; SpireNet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rl_delta_logit: Option<f64>,
    /// True when CycleBan / UXGuard masked this action (SpireNet).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rl_banned: bool,
    #[serde(default)]
    pub win_rate: Option<f64>,
    #[serde(default)]
    pub pick_or_buy_rate: Option<f64>,
    #[serde(default)]
    pub free_relic_offer: bool,
    #[serde(default)]
    pub codex_score: Option<f64>,
    #[serde(default)]
    pub coach_score: Option<f64>,
    #[serde(default)]
    pub draft_score: Option<f64>,
    #[serde(default)]
    pub lift: Option<f64>,
    #[serde(default)]
    pub sample: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_act: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lift_sample: Option<i64>,
    /// Map nodes: share of fights of this room type that ended the run, in percent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fatal_rate: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avg_damage: Option<f64>,
    /// A short statistical pointer shown on the badge, such as removal candidates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default)]
    pub tier: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub card_tiers: Vec<card_tier::CardTier>,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub drivers: Vec<String>,
    #[serde(default)]
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub better_when: Option<String>,
    #[serde(default)]
    pub target_id: Option<String>,
}

impl OptionInsight {
    pub fn tier_label(&self, en: bool) -> Option<String> {
        if self.card_tiers.is_empty() {
            return self
                .tier
                .as_ref()
                .map(|grade| format!("{} {grade}", tr(en, "티어", "Tier")));
        }
        let has_custom = self.card_tiers.iter().any(|c| c.is_custom());
        if !has_custom {
            return Some(
                self.card_tiers
                    .iter()
                    .map(|c| c.label(en))
                    .collect::<Vec<_>>()
                    .join(" / "),
            );
        }
        Some(
            self.card_tiers
                .iter()
                .map(|c| c.compact_source_label(en))
                .collect::<Vec<_>>()
                .join(" · "),
        )
    }

    pub fn badge_tier(&self) -> Option<String> {
        if self.card_tiers.is_empty() {
            return self.tier.clone();
        }
        let mut seen = std::collections::HashSet::new();
        let labels: Vec<String> = self
            .card_tiers
            .iter()
            .filter_map(|c| {
                let grade = c.grade.as_deref()?;
                if !c.id.is_empty() && !seen.insert(c.id.as_str()) {
                    return None;
                }
                Some(match &c.name {
                    Some(name) => format!("{name} {grade}"),
                    None => grade.to_owned(),
                })
            })
            .collect();
        (!labels.is_empty()).then(|| labels.join(" / "))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CodexMeta {
    pub source: String,
    #[serde(default)]
    pub requested_scope: String,
    #[serde(default)]
    pub applied_scope: String,
    #[serde(default)]
    pub widened: bool,
    #[serde(default)]
    pub sample_note: String,
    #[serde(default)]
    pub data_through: Option<String>,
    #[serde(default)]
    pub archetype: Option<String>,
    #[serde(default)]
    pub status_note: Option<String>,
    #[serde(default)]
    pub deck_suggestions: Vec<String>,
    #[serde(default)]
    pub encounter_risks: Vec<String>,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Purchase {
    pub alternative: bool,
    pub keys: Vec<String>,
    pub cost: i64,
    pub remaining: i64,
}

/// Natural-language explanation generated on demand by the manually invoked AI model,
/// strictly explaining the RL model's chosen decision without overriding it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiExplanation {
    pub headline: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub step_notes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub option_notes: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub alternative_note: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub caveat: String,
    pub model: String,
    pub rl_fingerprint: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Advice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combat_plan: Option<combat::CombatPlan>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub purchases: Vec<Purchase>,
    pub title: String,
    pub detail: String,
    pub source: String,
    pub options: Vec<(String, String)>,
    pub choice: Option<String>,
    /// Ordered list of recommended option keys for non-combat multi-select screens (`maxSelect > 1`).
    /// Always empty on combat and single-select screens so combat stays strictly single-action.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    #[serde(default)]
    pub routes: Vec<Route>,
    #[serde(default)]
    pub insights: Vec<OptionInsight>,
    #[serde(default)]
    pub meta: Option<CodexMeta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rl: Option<RlRecommendation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explanation: Option<AiExplanation>,
}

impl Advice {
    pub fn is_chosen(&self, key: &str) -> bool {
        if !self.choices.is_empty() {
            self.choices.iter().any(|k| k == key)
        } else {
            self.choice.as_deref() == Some(key)
        }
    }

    pub fn pick_order(&self, key: &str) -> Option<usize> {
        if self.choices.len() > 1 {
            self.choices.iter().position(|k| k == key).map(|i| i + 1)
        } else {
            None
        }
    }

    pub fn recommended_route(&self) -> Option<&Route> {
        let choice = self.choice.as_deref()?;
        self.routes.iter().find(|route| route.option_key == choice)
    }

    pub fn combat_target(&self) -> Option<&str> {
        if let Some(rl) = &self.rl {
            if rl.choice.as_deref() == self.choice.as_deref() {
                if let Some(t) = rl.target.as_deref().filter(|t| !t.is_empty()) {
                    return Some(t);
                }
            }
        }
        let choice = self.choice.as_deref()?;
        let non_empty = |t: &'_ str| !t.is_empty();
        if let Some(plan) = &self.combat_plan {
            if let Some(b) = &plan.briefing {
                let opening = b
                    .opening_steps
                    .get(b.opening_next)
                    .filter(|step| step.key == choice);
                return match opening {
                    Some(step) => Some(step.target.as_str()).filter(|t| non_empty(t)),
                    None => b
                        .card_guides
                        .iter()
                        .find(|g| g.key == choice)
                        .map(|g| g.target.as_str())
                        .filter(|t| non_empty(t)),
                };
            }
            return plan
                .steps
                .get(plan.next)
                .filter(|step| step.key == choice)
                .map(|step| step.target.as_str())
                .filter(|t| non_empty(t));
        }
        self.insights
            .iter()
            .find(|i| i.key == choice)?
            .target_id
            .as_deref()
    }

    pub fn combat_focus(&self) -> Option<&str> {
        self.combat_plan
            .as_ref()?
            .briefing
            .as_ref()
            .map(|b| b.priority_target.as_str())
            .filter(|t| !t.is_empty())
    }

    pub fn option_reason(&self, key: &str, name: &str) -> &str {
        let insight = self.insights.iter().find(|i| i.key == key);
        if !self.insights.is_empty() && insight.is_none() {
            return "";
        }
        let mut matches = self.options.iter().filter(|(label, _)| label == name);
        match (matches.next(), matches.next()) {
            (Some((_, reason)), None) => reason,
            _ => insight.map(|i| i.summary.as_str()).unwrap_or(""),
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum LiveState {
    /// Default idle state (RL advice shows automatically; AI explanation is manual on demand).
    Idle,
    /// Manual AI explanation (or unsupported fallback) request is in flight.
    Waiting,
    /// Manual AI explanation request failed (RL advice remains intact).
    Failed(String),
}

#[derive(Debug, PartialEq)]
pub enum CodexConnection {
    Idle,
    Checking,
    Finished(Result<String, String>),
}

#[derive(Debug, PartialEq)]
pub enum TierImportState {
    Idle,
    Fetching,
    Finished(Result<String, String>),
}

#[derive(Debug, PartialEq)]
pub enum ProfileConnection {
    Idle,
    Testing,
    FetchingModels,
    Finished(Result<String, String>),
}
