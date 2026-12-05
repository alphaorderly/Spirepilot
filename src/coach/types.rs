use super::card_tier;
use super::combat;
use super::decision::tr;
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

    /// Short grade-only label for in-game badges (e.g. `D` instead of `티어 D`).
    /// Keeps the first graded entry per card ID so in-game pill coloring stays unambiguous.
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
    /// Statistical notes for the screen as a whole, such as potion discard candidates.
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
    #[serde(default)]
    pub routes: Vec<Route>,
    #[serde(default)]
    pub insights: Vec<OptionInsight>,
    #[serde(default)]
    pub meta: Option<CodexMeta>,
}
impl Advice {
    pub fn recommended_route(&self) -> Option<&Route> {
        let choice = self.choice.as_deref()?;
        self.routes.iter().find(|route| route.option_key == choice)
    }

    /// Where the recommended play is aimed. It always comes from the entry for the chosen card itself, so a
    /// card that picks no creature (Defend, AoE, self buffs) has no target. The briefing's strategic focus
    /// enemy is a separate value: see [`Advice::combat_focus`].
    pub fn combat_target(&self) -> Option<&str> {
        let choice = self.choice.as_deref()?;
        let non_empty = |t: &'_ str| !t.is_empty();
        if let Some(plan) = &self.combat_plan {
            if let Some(b) = &plan.briefing {
                let opening = (!b.opening_stale)
                    .then(|| b.opening_steps.get(b.opening_next))
                    .flatten()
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
        self.insights.iter().find(|i| i.key == choice)?.target_id.as_deref()
    }

    /// The enemy the briefing wants focused this turn, independent of which card is recommended.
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
    Idle,
    NeedsSetup,
    CombatReady,
    Waiting,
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
