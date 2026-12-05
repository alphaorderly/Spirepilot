mod briefing;
mod sim;
mod tracking;
mod types;

pub const MAX_COMBAT_STEPS: usize = 6;
pub const MAX_OPENING_STEPS: usize = 4;
/// Hand entries the local solver simulates; the rest are too weak to change its answers.
pub(self) const MAX_SIM_CARDS: usize = 12;
/// Search budget per analysis; repeated boards are merged, so normal hands stay far below it.
pub(self) const MAX_NODES: usize = 40_000;
/// Longest play sequence the simulator explores in one turn.
pub(self) const MAX_SIM_STEPS: usize = 8;

pub(crate) use briefing::{
    actor_alive, card_keys, enemy_conditions_changed, enemy_intents_changed, format_actor_label,
    needs_target, normalize_focus, parse_with_focus, same_combat_turn, schema,
};
#[cfg(test)]
pub(crate) use briefing::parse;
pub(crate) use sim::{analyze, is_dangerous_turn, project_steps, PlayImpact, TacticalAnalysis};
pub(crate) use tracking::{Progress, Tracking};
pub use types::{
    CombatBriefing, CombatPlan, CombatStep,
};

#[cfg(test)]
pub(super) mod tests;
