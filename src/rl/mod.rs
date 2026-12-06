//! Local reinforcement-learning decision engine powered by `tfriedel/spire-mentor` (`sts2-advisor`
//! + `sts2-e2e`). Runs 100% in-process in pure Rust with automatic `.e2ew` weight updates.

pub mod adapter;
pub mod types;
pub mod weights;

#[cfg(test)]
mod tests;

pub use types::{RlCoverage, RlRecommendation, RlSearchMode, WeightStatus};
pub use weights::WeightPaths;

use serde_json::{Map, Value};
use std::path::Path;
use std::sync::Once;
use std::time::Instant;
use sts2_advisor::advisor_mirror::AdvisorMirror;
use sts2_advisor::display_names::Names;
use sts2_advisor::instinct_advisor::{Context, InstinctAdvisor};
use sts2_advisor::search::RecommendConfig;
use sts2_advisor::serve::{install_engine, HONEST_C_PUCT, HONEST_DRAW_WIDENING_C, HONEST_HIDDEN_INFO};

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

    pub fn weight_paths(&self) -> &WeightPaths {
        &self.paths
    }

    pub fn has_weights(&self) -> bool {
        self.advisor.is_some()
    }

    pub fn reset(&mut self, reason: &str) {
        if let Some(adv) = &self.advisor {
            let _ = adv.reset(reason);
        }
        self.mirror = AdvisorMirror::new(true, false);
        self.session.clear();
        self.last_session_id.clear();
    }

    /// Evaluate a Spirepilot `bridge-v1` frame with the local RL engine.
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
        if let Some(patched_map) = sts2_advisor::session::apply_session_context(&state, &mut self.session) {
            if let Some(obj) = state.as_object_mut() {
                obj.insert("map".into(), patched_map);
            }
        }

        // In Balanced / Deep modes, run honest beliefdraw PIMC MCTS on combat actions
        // (falling back to Instinct if MCTS declines the encounter).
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
                return RlRecommendation::unsupported(err.to_string());
            }
        };

        let ms = t0.elapsed().as_millis().min(u32::MAX as u128) as u32;
        let lethal = req.advice_for == "combat_action" && detect_plan_lethal(&raw_advice);

        match adapter::parse_advice(&raw_advice, req.advice_for, &req.mapping, ms, lethal) {
            Ok(rec) => rec,
            Err(why) => RlRecommendation::unsupported(why),
        }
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
