//! Local reinforcement-learning decision engine powered by `tfriedel/spire-mentor` (`sts2-advisor`
//! + `sts2-e2e`). Runs 100% in-process in pure Rust with automatic `.e2ew` weight updates.

pub mod adapter;
pub mod sidecar;
pub mod spirenet;
pub mod spirenet_weights;
pub mod types;
pub mod weights;

#[cfg(test)]
mod tests;

pub use spirenet::{SpireNetEvalKey, SpireNetObsPacket};
#[cfg(test)]
pub use types::RlCoverage;
pub use types::{
    RlEngineKind, RlRecommendation, RlSearchMode, SpireNetDevice, SpireNetStatus, WeightStatus,
};
pub use weights::WeightPaths;

use serde_json::{Map, Value};
use std::path::Path;
use std::sync::Once;
use std::time::Instant;
use sts2_advisor::advisor_mirror::AdvisorMirror;
use sts2_advisor::display_names::Names;
use sts2_advisor::instinct_advisor::{Context, InstinctAdvisor};
use sts2_advisor::search::RecommendConfig;
use sts2_advisor::serve::{
    install_engine, HONEST_C_PUCT, HONEST_DRAW_WIDENING_C, HONEST_HIDDEN_INFO,
};

static ENGINE_INIT: Once = Once::new();

fn ensure_engine_installed() {
    ENGINE_INIT.call_once(install_engine);
}

/// Stateful per-worker RL engine wrapping `sts2-advisor::InstinctAdvisor`, combat mirror,
/// and per-run session scratch (map cache, shop removal carry).
pub struct RlEngine {
    advisor: Option<InstinctAdvisor>,
    paths: WeightPaths,
    names: Names,
    mirror: AdvisorMirror,
    session: Map<String, Value>,
    last_session_id: String,
}

impl RlEngine {
    pub fn open(data_dir: &Path) -> Self {
        ensure_engine_installed();
        let paths = weights::resolve_local_weights(data_dir);
        let advisor = Self::build_advisor(&paths);
        Self {
            advisor,
            paths,
            names: Names::default(),
            mirror: AdvisorMirror::new(true, false),
            session: Map::new(),
            last_session_id: String::new(),
        }
    }

    #[cfg(test)]
    pub fn from_paths(paths: WeightPaths) -> Self {
        ensure_engine_installed();
        let advisor = Self::build_advisor(&paths);
        Self {
            advisor,
            paths,
            names: Names::default(),
            mirror: AdvisorMirror::new(true, false),
            session: Map::new(),
            last_session_id: String::new(),
        }
    }

    fn build_advisor(paths: &WeightPaths) -> Option<InstinctAdvisor> {
        let main = paths.main.clone()?;
        let mut adv = InstinctAdvisor::new(main);
        if let Some(fool) = &paths.fool_v0113 {
            adv = adv.with_fool(fool.clone());
        }
        if let Some(fool114) = &paths.fool_v0114 {
            adv = adv.with_fool_v0114(fool114.clone());
        }
        Some(adv)
    }

    /// Hot-reload weights after an automatic or manual weight update.
    pub fn reload_weights(&mut self, paths: WeightPaths) {
        if self.paths == paths && self.advisor.is_some() {
            return;
        }
        self.advisor = Self::build_advisor(&paths);
        self.paths = paths;
        self.reset("weights reloaded");
    }

    pub fn reset(&mut self, reason: &str) {
        if let Some(adv) = &self.advisor {
            let _ = adv.reset(reason);
        }
        self.mirror = AdvisorMirror::new(true, false);
        self.session.clear();
        self.last_session_id.clear();
    }

    /// Evaluate a Spire Visor `bridge-v1` frame with the local RL engine.
    /// Never fails with a panic; unsupported screens or missing weights yield
    /// `RlRecommendation::unsupported(...)` so the UI and manual LLM fallback handle it cleanly.
    pub fn evaluate(
        &mut self,
        frame: &Value,
        search_mode: RlSearchMode,
        en: bool,
    ) -> RlRecommendation {
        if self.advisor.is_none() {
            return RlRecommendation::unsupported(if en {
                "RL model weights not downloaded yet — downloading in background or check Settings."
            } else {
                "RL 모델 가중치가 아직 없습니다 — 자동 다운로드 중이거나 설정에서 확인하세요."
            });
        }

        let sess = frame["session"].as_str().unwrap_or("");
        if !sess.is_empty() && sess != self.last_session_id {
            if let Some(advisor) = self.advisor.as_ref() {
                let _ = advisor.reset("new session");
            }
            self.mirror = AdvisorMirror::new(true, false);
            self.session.clear();
            self.last_session_id = sess.to_owned();
        }

        let req = match adapter::translate_frame(frame, en) {
            Ok(r) => r,
            Err(why) => return RlRecommendation::unsupported(why),
        };

        let t0 = Instant::now();
        let sims = search_mode.mcts_sims();
        let cfg = RecommendConfig {
            sims: sims.max(80),
            hidden_info: HONEST_HIDDEN_INFO.to_owned(),
            c_puct: Some(HONEST_C_PUCT),
            draw_widening_c: Some(HONEST_DRAW_WIDENING_C),
            ..RecommendConfig::default()
        };

        // Keep session map cache fresh across screens.
        let mut state = req.state;
        if let Some(patched_map) =
            sts2_advisor::session::apply_session_context(&state, &mut self.session)
        {
            if let Some(obj) = state.as_object_mut() {
                obj.insert("map".into(), patched_map);
            }
        }

        // Confirm-only selection screen (all required cards already chosen; only Confirm remains).
        if req.advice_for == "card_select" && req.mapping.option_keys.is_empty() {
            if let Some((key, label)) = &req.mapping.skip_key {
                let confirm_advice = serde_json::json!({
                    "brain": "instinct",
                    "note": if en { "Selection complete — confirm" } else { "선택 완료 — 확인을 누르세요" },
                    "best": {"action": "confirm", "label": label},
                    "options": [{"action": "confirm", "label": label, "prob": 1.0, "is_best": true}],
                });
                let ms = t0.elapsed().as_millis().min(u32::MAX as u128) as u32;
                let _ = key;
                if let Ok(rec) =
                    adapter::parse_advice(&confirm_advice, req.advice_for, &req.mapping, ms, false)
                {
                    return rec;
                }
            }
        }

        // In-combat selections (e.g. Turn-1 Gambling Chip / Toolbox / Choices Paradox) can arrive
        // before any `combat_action` frame has seeded `self.mirror`. Seed the mirror from the
        // embedded combat board so `AdvisorMirror::answer_card_select` can stand on it immediately.
        let is_in_combat_select = (req.advice_for == "card_select"
            && state.get("combat").is_some_and(Value::is_object))
            || (req.advice_for == "card_reward"
                && sts2_advisor::screen_advice::is_fight_offer(&state));
        if is_in_combat_select && self.mirror.live().is_none() {
            if let Some(combat) = state.get("combat").filter(|v| v.is_object()) {
                self.seed_mirror_from_combat(combat, &cfg);
            }
        }

        // In Balanced / Deep modes, run honest beliefdraw PIMC MCTS on combat actions
        // (falling back to Instinct if MCTS declines the encounter).
        if req.advice_for == "combat_action" && sims > 0 {
            if let Some(mcts) = self.try_combat_mcts(&state, &cfg) {
                if let Some(advisor) = self.advisor.as_ref() {
                    let room = match state["room_type"]
                        .as_str()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .as_str()
                    {
                        "elite" => "elite",
                        "boss" => "boss",
                        _ => "monster",
                    };
                    advisor.set_last_room(Some(room.to_owned()));
                    advisor.set_last_screen(Some("combat_action".to_owned()));
                }
                let ms = t0.elapsed().as_millis().min(u32::MAX as u128) as u32;
                let lethal = detect_plan_lethal(&mcts);
                if let Ok(rec) =
                    adapter::parse_advice(&mcts, req.advice_for, &req.mapping, ms, lethal)
                {
                    return rec;
                }
            }
        }

        let mut log = Vec::new();
        let raw_advice = {
            let advisor = self.advisor.as_ref().unwrap();
            let ctx = Context {
                names: &self.names,
                cfg: Some(&cfg),
                mirror: Some(&mut self.mirror),
                session: Some(&mut self.session),
                sims: (sims > 0).then_some(sims),
            };
            advisor.advise(&state, req.advice_for, ctx, &mut log)
        };
        let raw_advice = match raw_advice {
            Ok(a) => a,
            Err(err) => {
                // On combat screens where Instinct declines (e.g. unsupported build/character)
                // but the Rust combat simulator + MCTS can still search, try honest beliefdraw MCTS!
                if req.advice_for == "combat_action" && sims > 0 {
                    if let Some(mcts) = self.try_combat_mcts(&state, &cfg) {
                        let ms = t0.elapsed().as_millis().min(u32::MAX as u128) as u32;
                        let lethal = detect_plan_lethal(&mcts);
                        if let Ok(rec) =
                            adapter::parse_advice(&mcts, req.advice_for, &req.mapping, ms, lethal)
                        {
                            return rec;
                        }
                    }
                }
                // In-combat card_select / choose_a_card fallbacks when Instinct's mirror fork declines:
                // 1) Pure MCTS search on the fight mirror, 2) confirm if already picked,
                // 3) spire-mentor's direction-aware `hand_select::rank` (or deck-offer scoring for choose_a_card).
                if is_in_combat_select {
                    if let Some(fb) =
                        self.try_in_combat_select_fallback(&state, req.advice_for, &cfg, sims)
                    {
                        let ms = t0.elapsed().as_millis().min(u32::MAX as u128) as u32;
                        if let Ok(rec) =
                            adapter::parse_advice(&fb, req.advice_for, &req.mapping, ms, false)
                        {
                            return rec;
                        }
                    }
                }
                // Multi-relic treasure chest: score with boss_relic head (same standin as screen_advice).
                if req.advice_for == "treasure" {
                    let advisor = self.advisor.as_ref().unwrap();
                    let ctx = Context {
                        names: &self.names,
                        cfg: Some(&cfg),
                        mirror: Some(&mut self.mirror),
                        session: Some(&mut self.session),
                        sims: (sims > 0).then_some(sims),
                    };
                    if let Ok(standin) = advisor.advise(&state, "boss_relic", ctx, &mut log) {
                        let ms = t0.elapsed().as_millis().min(u32::MAX as u128) as u32;
                        if let Ok(rec) =
                            adapter::parse_advice(&standin, "boss_relic", &req.mapping, ms, false)
                        {
                            return rec;
                        }
                    }
                }
                return RlRecommendation::unsupported(err.to_string());
            }
        };

        let ms = t0.elapsed().as_millis().min(u32::MAX as u128) as u32;
        let lethal = req.advice_for == "combat_action" && detect_plan_lethal(&raw_advice);

        let rec = match adapter::parse_advice(&raw_advice, req.advice_for, &req.mapping, ms, lethal)
        {
            Ok(rec) => rec,
            Err(why) => return RlRecommendation::unsupported(why),
        };

        // Non-combat multi-card selection (`maxSelect > 1`, `!inCombat`): roll out the remaining
        // picks sequentially via `picked_indices` so all recommended cards appear at once.
        // Combat and in-combat card selections are strictly excluded and stay single-action.
        if req.advice_for == "card_select" && !is_in_combat_select {
            return self.rollout_noncombat_multi_select(
                rec,
                &raw_advice,
                &state,
                &req.mapping,
                &cfg,
                sims,
            );
        }

        rec
    }

    fn rollout_noncombat_multi_select(
        &mut self,
        rec: RlRecommendation,
        first_advice: &Value,
        state: &Value,
        mapping: &adapter::KeyMap,
        cfg: &RecommendConfig,
        sims: u32,
    ) -> RlRecommendation {
        let max_select = state
            .get("max_select")
            .and_then(Value::as_i64)
            .unwrap_or(1)
            .max(1) as usize;
        let mut picked_indices: Vec<usize> = state
            .get("picked_indices")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_u64().and_then(|u| usize::try_from(u).ok()))
                    .collect()
            })
            .unwrap_or_default();
        let initial_selected = picked_indices.len().max(
            state
                .get("selected_count")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .max(0) as usize,
        );
        let remaining_max = max_select
            .saturating_sub(initial_selected)
            .min(mapping.option_keys.len());
        if max_select <= 1 || remaining_max <= 1 {
            return rec;
        }
        let Some(first_idx) = adapter::extract_chosen_card_index(first_advice) else {
            return rec;
        };
        let Some((first_key, _)) = mapping.option_keys.get(first_idx) else {
            return rec;
        };
        if picked_indices.contains(&first_idx) {
            return rec;
        }
        picked_indices.push(first_idx);
        let mut picked_keys = vec![first_key.clone()];
        let mut extra_candidates: Vec<(String, String, f64)> = Vec::new();
        let mut rollout_state = state.clone();

        while picked_keys.len() < remaining_max {
            if let Some(obj) = rollout_state.as_object_mut() {
                obj.insert("picked_indices".into(), serde_json::json!(picked_indices));
                obj.insert(
                    "selected_count".into(),
                    serde_json::json!(initial_selected + picked_keys.len()),
                );
            }
            let mut log = Vec::new();
            let next = {
                let Some(advisor) = self.advisor.as_ref() else {
                    break;
                };
                let ctx = Context {
                    names: &self.names,
                    cfg: Some(cfg),
                    mirror: Some(&mut self.mirror),
                    session: Some(&mut self.session),
                    sims: (sims > 0).then_some(sims),
                };
                advisor.advise(&rollout_state, "card_select", ctx, &mut log)
            };
            let Ok(next_advice) = next else {
                break;
            };
            // Stop early if RL chooses skip/confirm (e.g. `min_select < max_select`).
            let Some(next_idx) = adapter::extract_chosen_card_index(&next_advice) else {
                break;
            };
            if picked_indices.contains(&next_idx) {
                break;
            }
            let Some((next_key, next_label)) = mapping.option_keys.get(next_idx) else {
                break;
            };
            let prob = adapter::extract_card_prob(&next_advice, next_idx);
            picked_indices.push(next_idx);
            picked_keys.push(next_key.clone());
            extra_candidates.push((next_key.clone(), next_label.clone(), prob));
        }

        adapter::with_multi_choices(rec, picked_keys, extra_candidates)
    }

    fn seed_mirror_from_combat(&mut self, combat: &Value, cfg: &RecommendConfig) {
        let run_state = combat.get("run_state").unwrap_or(&Value::Null);
        let character = sts2_advisor::headless::character_display_name(
            run_state.get("character").unwrap_or(&Value::Null),
        );
        let asc = sts2_advisor::board::run_ascension(run_state, cfg.ascension);
        if let Ok((wire, _)) =
            sts2_advisor::board::combat_wire(combat, character, asc, cfg.combat_id, cfg.seed)
        {
            let _ = self.mirror.on_combat_board(&wire, combat);
        }
    }

    fn try_in_combat_select_fallback(
        &mut self,
        state: &Value,
        advice_for: &str,
        cfg: &RecommendConfig,
        sims: u32,
    ) -> Option<Value> {
        let select_state =
            if advice_for == "card_reward" && sts2_advisor::screen_advice::is_fight_offer(state) {
                sts2_advisor::screen_advice::fight_offer_as_select(state)
            } else {
                state.clone()
            };
        let mut wire_of = sts2_advisor::board::wire_for;
        if let Some(mut searched) = self.mirror.answer_card_select(
            &select_state,
            Some(cfg),
            (sims > 0).then_some(sims),
            None,
            None,
            &mut wire_of,
        ) {
            searched["brain"] = serde_json::json!("mcts");
            return Some(searched);
        }
        if sts2_advisor::advisor_mirror::selected_count(&select_state) > 0 {
            let mut confirmed =
                sts2_advisor::advisor_mirror::confirm_selection_answer(&select_state);
            confirmed["brain"] = serde_json::json!("instinct");
            return Some(confirmed);
        }
        // For generated in-combat card offers (Discovery, Skill/Attack/Power/Colorless Potion, Toolbox),
        // fall back to scoring the offered cards with Instinct's card_reward head if the fight mirror declined.
        if advice_for == "card_reward" && sts2_advisor::screen_advice::is_fight_offer(state) {
            if let Some(advisor) = self.advisor.as_ref() {
                let mut deck_offer = state.clone();
                if let Some(obj) = deck_offer.as_object_mut() {
                    obj.remove("combat");
                }
                let mut log = Vec::new();
                let ctx = Context {
                    names: &self.names,
                    cfg: Some(cfg),
                    mirror: Some(&mut self.mirror),
                    session: Some(&mut self.session),
                    sims: (sims > 0).then_some(sims),
                };
                if let Ok(offer_adv) = advisor.advise(&deck_offer, "card_reward", ctx, &mut log) {
                    return Some(offer_adv);
                }
            }
        }
        // Direction-aware heuristic (Exhaust/Discard/Replace -> worst card; Copy/Retain/Retrieve/Put-on-top -> best card).
        if let Some(mut ranked) = sts2_advisor::hand_select::rank(&select_state) {
            ranked["brain"] = serde_json::json!("heuristic");
            return Some(ranked);
        }
        None
    }

    fn try_combat_mcts(&mut self, state: &Value, cfg: &RecommendConfig) -> Option<Value> {
        let mut log = Vec::new();
        let outcome = sts2_advisor::advise_combat::compute_combat_advice(
            state,
            cfg,
            cfg.sims,
            sts2_advisor::turn_plan::PLAN_BUDGET_S,
            Some(&mut self.mirror),
            &self.names,
            &mut log,
        )
        .ok()?;
        Some(outcome.advice)
    }
}

/// Detect whether the RL combat turn plan ends the fight without passing the turn.
fn detect_plan_lethal(advice: &Value) -> bool {
    let Some(plan) = advice.get("plan").and_then(Value::as_array) else {
        return false;
    };
    if plan.is_empty() {
        return false;
    }
    let last_ends_turn = plan
        .last()
        .and_then(|s| s.get("action"))
        .and_then(Value::as_str)
        == Some("end_turn");
    if last_ends_turn {
        return false;
    }
    // Check if advice note/p_win explicitly signals a kill line (p_win >= 0.999 and ends without end_turn).
    advice
        .get("p_win_raw")
        .and_then(Value::as_f64)
        .is_some_and(|p| p >= 0.999)
}
