//! When the coach calls a model on its own during combat: per-turn budgets, and which mid-turn board
//! changes need a new briefing instead of a local repair of the current one.

use super::combat::CombatBriefing;
use super::decision::s;
use super::settings::Settings;
use serde_json::Value;
use std::time::Duration;

/// Quiet period after the last board change before an automatic re-brief, so a burst of ally plays
/// costs one call. Provisional until multiplayer traces measure real ally-play spacing.
pub const SETTLE: Duration = Duration::from_millis(500);
/// Rise in enemy intent damage, since the briefing was made, that is worth a new briefing.
/// Provisional, like `SETTLE`.
pub const DANGER_DELTA: i64 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    ChangedPlan,
    /// The player drew or generated cards the briefing never saw.
    Draw,
    /// Incoming damage rose past `DANGER_DELTA`.
    Danger,
    /// Allies removed the briefing's priority target and no strategy fallback exists.
    Allies,
}

/// Why the current board needs a fresh briefing, if it does.
pub fn classify(
    settings: &Settings,
    frame: &Value,
    briefing: &CombatBriefing,
    had_priority_target: bool,
    baseline_incoming: i64,
    incoming: i64,
    local_draw: bool,
) -> Option<Reason> {
    let mode = settings.combat_auto_mode;
    if local_draw && settings.combat_auto_continue && mode != super::settings::AutoMode::Off {
        return Some(Reason::Draw);
    }
    if !mode.automatic() {
        return None;
    }
    if briefing.needs_reassessment {
        return Some(Reason::ChangedPlan);
    }
    if incoming - baseline_incoming >= DANGER_DELTA {
        return Some(Reason::Danger);
    }
    if settings.auto_reanalyze_allies
        && has_teammates(frame)
        && had_priority_target
        && briefing.priority_target.is_empty()
    {
        return Some(Reason::Allies);
    }
    None
}

/// Delay before an automatic re-brief: none once every teammate has ended their turn, since the board
/// can no longer change under the player, otherwise `SETTLE`.
pub fn settle_delay(frame: &Value) -> Duration {
    let teammates = frame["allies"]
        .as_array()
        .map(|a| a.iter().filter(|x| x["isSelf"] == false).collect::<Vec<_>>())
        .unwrap_or_default();
    if teammates.iter().all(|x| x["ready"] == true) {
        Duration::ZERO
    } else {
        SETTLE
    }
}

pub fn has_teammates(frame: &Value) -> bool {
    frame["allies"].as_array().is_some_and(|a| {
        a.iter()
            .any(|x| x["isSelf"] == false && x["hp"].as_i64().is_none_or(|hp| hp > 0))
    })
}

/// Counts automatic calls per player turn so they stop at the configured limit.
#[derive(Default)]
pub struct TurnBudget {
    turn: String,
    used: u8,
}
impl TurnBudget {
    /// Spend one automatic call for the frame's player turn; false once the limit is reached.
    pub fn claim(&mut self, frame: &Value, limit: u8) -> bool {
        let turn = format!(
            "{}|{}|{}",
            s(frame, "session"),
            frame["combatTurn"]["combatId"],
            frame["run"]["turn"]
        );
        if self.turn != turn {
            self.turn = turn;
            self.used = 0;
        }
        if self.used >= limit {
            return false;
        }
        self.used += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coach::settings::AutoMode;
    use serde_json::json;

    fn briefing(target: &str) -> CombatBriefing {
        CombatBriefing {
            priority_target: target.into(),
            ..Default::default()
        }
    }

    #[test]
    fn mid_turn_changes_only_rebrief_when_the_plan_breaks() {
        let solo = json!({"allies":[{"id":"p:me","isSelf":true}]});
        let coop = json!({"allies":[{"id":"p:me","isSelf":true},{"id":"p:ally","isSelf":false,"hp":40,"ready":false}]});
        let settings = Settings::default();
        let classify = |frame: &Value, b: &CombatBriefing, had, incoming, draw| {
            classify(&settings, frame, b, had, 10, incoming, draw)
        };

        assert_eq!(classify(&coop, &briefing("slug:1"), true, 12, false), None, "small damage shifts are repaired locally");
        assert_eq!(classify(&coop, &briefing("slug:1"), true, 16, false), Some(Reason::Danger));
        assert_eq!(classify(&coop, &briefing(""), true, 10, false), Some(Reason::Allies), "ally killed the target");
        assert_eq!(classify(&solo, &briefing(""), true, 10, false), None, "solo target deaths are the player's own plays");
        assert_eq!(classify(&solo, &briefing("slug:1"), true, 10, true), Some(Reason::Draw));
    }

    #[test]
    fn manual_and_off_modes_never_rebrief_on_their_own() {
        let coop = json!({"allies":[{"id":"p:me","isSelf":true},{"id":"p:ally","isSelf":false,"hp":40}]});
        for mode in [AutoMode::Manual, AutoMode::Off] {
            let settings = Settings { combat_auto_mode: mode, ..Settings::default() };
            assert_eq!(classify(&settings, &coop, &briefing(""), true, 0, 50, false), None);
        }
        let manual = Settings { combat_auto_mode: AutoMode::Manual, ..Settings::default() };
        assert_eq!(classify(&manual, &coop, &briefing("x"), true, 0, 0, true), Some(Reason::Draw), "draw continuation keeps its own toggle");
        let off = Settings { combat_auto_mode: AutoMode::Off, ..Settings::default() };
        assert_eq!(classify(&off, &coop, &briefing("x"), true, 0, 0, true), None);
    }

    #[test]
    fn rebrief_fires_at_once_when_every_teammate_is_done() {
        let acting = json!({"allies":[{"isSelf":true},{"isSelf":false,"ready":false}]});
        let done = json!({"allies":[{"isSelf":true,"ready":false},{"isSelf":false,"ready":true}]});
        assert_eq!(settle_delay(&acting), SETTLE);
        assert_eq!(settle_delay(&done), Duration::ZERO);
    }

    #[test]
    fn turn_budget_resets_each_player_turn() {
        let mut budget = TurnBudget::default();
        let mut frame = json!({"session":"s","combatTurn":{"combatId":1},"run":{"turn":1}});
        assert!(budget.claim(&frame, 2));
        assert!(budget.claim(&frame, 2));
        assert!(!budget.claim(&frame, 2));
        frame["run"]["turn"] = json!(2);
        assert!(budget.claim(&frame, 2));
        assert!(!budget.claim(&frame, 0));
    }
}
