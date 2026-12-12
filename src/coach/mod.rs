mod cache;
mod card_tier;
mod catalog;
mod combat;
mod decision;
mod downloads;
mod events;
mod explanation;
mod inference;
mod map;
mod preferences;
mod profiles;
mod remote;
mod reward;
mod settings;
mod spirenet;
mod tier_pack;
mod trackers;
mod types;
mod workers;

pub(crate) fn summarize_combat(frame: &Value) -> combat::CombatSummary {
    combat::summarize(&decision::semantic(frame))
}
pub(crate) use decision::{in_combat, is_multiplayer, plain, screen_name, tr};
pub(crate) use map::entry_label_in_context as map_entry_label_in_context;
pub(crate) use settings::atomic_write;
pub use settings::{CodexBracket, Profile, Settings, TierDisplayMode, PROVIDERS};
pub use tier_pack::{sample_template as sample_tier_pack_template, ImportReport, TierPackSummary};
pub use types::{
    Advice, AiExplanation, CodexConnection, CodexMeta, LiveState, OptionInsight, ProfileConnection,
    Purchase, Route, RouteStats, TierImportState,
};

use crate::rl::{
    RlEngineKind, RlRecommendation, SpireNetEvalKey, SpireNetObsPacket, SpireNetStatus,
    WeightPaths, WeightStatus,
};
use decision::s;
use serde_json::Value;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use trackers::{local_map_preview, AdviceCacheKey, MultiSelectTracking, ShopTracking};
use workers::{
    codex_worker, explain_worker, rl_worker, Event, ExplainJob, JobQueue, RlJob, StatsJob,
};

const PREFS: &str = "native-settings-v1.json";
const AUTO_AI_DEBOUNCE: Duration = Duration::from_millis(350);

// Inference rows are stable for one decision. Their UI keys may arrive later.
struct CachedSpireNet {
    key: SpireNetEvalKey,
    inference: workers::SpireNetInference,
    applied_rev: Option<u64>,
}

pub struct Coach {
    pub settings: Settings,
    pub advice: Option<Advice>,
    pub live_state: LiveState,
    pub weight_status: WeightStatus,
    pub spirenet_status: SpireNetStatus,
    pub spirenet_downloading: bool,
    pub spirenet_download_note: String,
    pub spirenet_logs: VecDeque<String>,
    pub spirenet_log_path: PathBuf,
    pub spireadvisor_conflict: bool,
    pub status: String,
    pub codex_connection: CodexConnection,
    pub tier_import: TierImportState,
    pub profile_connection: ProfileConnection,
    pub models: Vec<String>,
    weight_paths: WeightPaths,
    weight_sync_running: bool,
    latest_spirenet_obs: Option<SpireNetObsPacket>,
    spirenet_in_flight: Option<SpireNetEvalKey>,
    spirenet_cache: Option<CachedSpireNet>,
    last_win_rate: Option<(String, String, f64)>,
    last_win_rate_delta: Option<f64>,
    tier_packs: Vec<TierPackSummary>,
    active_pack_cache: Option<tier_pack::TierPack>,
    explain_cache: VecDeque<(AdviceCacheKey, String, AiExplanation)>,
    fallback_cache: VecDeque<(AdviceCacheKey, Advice)>,
    shop_tracking: Option<ShopTracking>,
    multi_select_tracking: Option<MultiSelectTracking>,
    auto_ai_deadline: Option<(u64, Instant)>,
    auto_ai_debounce: Duration,
    dir: PathBuf,
    current: Option<Value>,
    rev: Arc<AtomicU64>,
    explain_rev: Arc<AtomicU64>,
    rl_tx: mpsc::Sender<RlJob>,
    codex_queue: JobQueue<StatsJob>,
    explain_queue: JobQueue<ExplainJob>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    wake_ui: workers::UiWake,
    rl_in_flight_rev: Option<u64>,
    stats_pending: bool,
    explain_pending: bool,
    offline: bool,
    extra_jobs: usize,
    models_version: u64,
    test_version: u64,
    codex_test_version: u64,
    tier_import_version: u64,
    protected_storage: bool,
    key_presence_cache: std::cell::RefCell<std::collections::HashMap<String, bool>>,
    key_preview_cache: std::cell::RefCell<std::collections::HashMap<String, Option<String>>>,
}

impl Drop for Coach {
    fn drop(&mut self) {
        self.rev.fetch_add(1, Ordering::Release);
        self.explain_rev.fetch_add(1, Ordering::Release);
    }
}

impl Coach {
    pub fn open(dir: PathBuf) -> Self {
        let rev = Arc::new(AtomicU64::new(0));
        let explain_rev = Arc::new(AtomicU64::new(0));
        let (tx, rx) = mpsc::channel();
        let wake_ui: workers::UiWake = Arc::new(Mutex::new(None));
        let rl_tx = rl_worker(dir.clone(), rev.clone(), tx.clone(), Arc::clone(&wake_ui));
        let codex_queue = codex_worker(rev.clone(), tx.clone(), || {
            (remote::Codex::default(), remote::client())
        });
        let explain_queue = explain_worker(explain_rev.clone(), tx.clone(), || {
            (remote::Codex::default(), remote::client())
        });
        let weight_paths = crate::rl::weights::resolve_local_weights(&dir);
        let weight_status = if weight_paths.any_available() {
            WeightStatus::Ready {
                installed_nets: weight_paths.installed_ids(),
                manifest_tag: weight_paths.manifest_tag.clone(),
            }
        } else {
            WeightStatus::Idle
        };
        let spirenet_log_path = dir.join("logs").join("spirenet-server.log");
        let mut obj = Self {
            settings: Settings::default(),
            advice: None,
            live_state: LiveState::Idle,
            weight_status,
            spirenet_status: SpireNetStatus::Stopped,
            spirenet_downloading: false,
            spirenet_download_note: String::new(),
            spirenet_logs: VecDeque::with_capacity(256),
            spirenet_log_path,
            spireadvisor_conflict: false,
            status: String::new(),
            codex_connection: CodexConnection::Idle,
            tier_import: TierImportState::Idle,
            profile_connection: ProfileConnection::Idle,
            models: vec![],
            weight_paths,
            weight_sync_running: false,
            latest_spirenet_obs: None,
            spirenet_in_flight: None,
            spirenet_cache: None,
            last_win_rate: None,
            last_win_rate_delta: None,
            tier_packs: vec![],
            active_pack_cache: None,
            explain_cache: VecDeque::new(),
            fallback_cache: VecDeque::new(),
            shop_tracking: None,
            multi_select_tracking: None,
            auto_ai_deadline: None,
            auto_ai_debounce: AUTO_AI_DEBOUNCE,
            dir,
            current: None,
            rev,
            explain_rev,
            rl_tx,
            codex_queue,
            explain_queue,
            tx,
            rx,
            wake_ui,
            rl_in_flight_rev: None,
            stats_pending: false,
            explain_pending: false,
            offline: false,
            extra_jobs: 0,
            models_version: 0,
            test_version: 0,
            codex_test_version: 0,
            tier_import_version: 0,
            protected_storage: false,
            key_presence_cache: std::cell::RefCell::new(std::collections::HashMap::new()),
            key_preview_cache: std::cell::RefCell::new(std::collections::HashMap::new()),
        };
        if let Err(err) = obj.load() {
            obj.status = err;
            obj.protected_storage = true;
        }
        obj.reload_tier_packs();
        obj.sync_spirenet_sidecar();
        obj
    }

    pub fn set_wake_callback(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut guard) = self.wake_ui.lock() {
            *guard = Some(wake);
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.dir
    }

    pub fn is_offline(&self) -> bool {
        self.offline
    }

    pub fn set_offline(&mut self, offline: bool) {
        if self.offline != offline {
            self.offline = offline;
            self.refresh();
        }
    }

    pub fn clear(&mut self) {
        self.current = None;
        self.advice = None;
        self.live_state = LiveState::Idle;
        self.rev.fetch_add(1, Ordering::Release);
        self.explain_rev.fetch_add(1, Ordering::Release);
        self.rl_in_flight_rev = None;
        self.spirenet_in_flight = None;
        self.spirenet_cache = None;
        self.latest_spirenet_obs = None;
        self.stats_pending = false;
        self.explain_pending = false;
        self.shop_tracking = None;
        self.multi_select_tracking = None;
        self.auto_ai_deadline = None;
        let _ = self.rl_tx.send(RlJob::Reset("disconnected".into()));
    }

    fn refresh(&mut self) {
        self.models.clear();
        self.spirenet_in_flight = None;
        if let Some(current) = self.current.take() {
            self.activate(current);
        } else {
            self.rev.fetch_add(1, Ordering::Release);
            self.explain_rev.fetch_add(1, Ordering::Release);
            self.rl_in_flight_rev = None;
            self.auto_ai_deadline = None;
        }
    }

    pub fn scene_revision(&self) -> u64 {
        self.rev.load(Ordering::Acquire)
    }

    pub fn update(&mut self, frame: &Value) {
        if frame["connected"] == false {
            self.clear();
            return;
        }
        let current = decision::semantic(frame);
        if let Some(prev) = &self.current {
            if prev == &current {
                return;
            }
            // Ignore volatile co-op teammate telemetry (allies HP/gold, map votes) on non-combat
            // screens so active advice and in-flight requests are not wiped, while keeping `current`
            // fresh for manual re-requests.
            if decision::decision_identity(prev) == decision::decision_identity(&current) {
                self.current = Some(current);
                return;
            }
        }
        self.activate(current);
    }

    fn activate(&mut self, current: Value) {
        let next_rev = self.rev.fetch_add(1, Ordering::AcqRel) + 1;
        self.explain_rev.fetch_add(1, Ordering::Release);
        self.rl_in_flight_rev = None;
        self.stats_pending = false;
        self.explain_pending = false;
        self.auto_ai_deadline = None;
        self.advice = None;
        self.live_state = LiveState::Idle;

        let en = self.settings.language == "en";
        let screen = s(&current, "screen").to_owned();
        let screen = screen.as_str();
        let is_map = screen == "map";
        let can_infer = decision::can_infer(&current);
        let combat = screen == "combat";
        let in_combat = decision::in_combat(&current);
        let multiplayer = decision::is_multiplayer(&current);

        let tracked_shop = match self.shop_tracking.take() {
            Some(mut tracking) => match tracking.observe(&current, en) {
                Some(Some(updated)) => {
                    self.shop_tracking = Some(tracking);
                    Some(updated)
                }
                Some(None) => {
                    self.shop_tracking = Some(tracking);
                    None
                }
                None => None,
            },
            None => None,
        };
        let tracked_multi = match self.multi_select_tracking.take() {
            Some(mut tracking) => match tracking.observe(&current) {
                Some(Some(updated)) => {
                    self.multi_select_tracking = Some(tracking);
                    Some(updated)
                }
                Some(None) => {
                    self.multi_select_tracking = Some(tracking);
                    None
                }
                None => None,
            },
            None => None,
        };

        self.current = Some(current);
        // Multiplayer combat AI recommendations are intentionally disabled; keep HUD vitals/party UI only.
        if multiplayer && in_combat {
            return;
        }
        if !self.settings.show_guide || !can_infer {
            if is_map {
                if let Some(frame) = &self.current {
                    self.advice = local_map_preview(frame, en);
                }
            }
            return;
        }

        if is_map {
            if let Some(frame) = &self.current {
                self.advice = local_map_preview(frame, en);
            }
        }

        let coop_auto_ai =
            self.settings.coop_auto_ai_active(multiplayer, in_combat) && self.has_ai_explainer();

        // 1. Local RL for solo play; in co-op multiplayer, mark RL unsupported synchronously
        // without dispatching to the RL worker thread.
        let need_rl = self.settings.rl_active_for(combat)
            || (self.settings.rl_engine == RlEngineKind::SpireNet
                && self.settings.show_topbar_winrate
                && !multiplayer);
        if need_rl {
            if multiplayer {
                let reason = if coop_auto_ai {
                    tr(
                        en,
                        "멀티플레이(협동) 비전투 화면 — 자동 AI 추천을 사용합니다.",
                        "Co-op non-combat screen — using automatic AI advice.",
                    )
                } else {
                    tr(
                        en,
                        "멀티플레이(협동) 모드는 RL 미지원 — AI 직접 추천을 누르거나 설정에서 비전투 자동 AI를 켜세요.",
                        "Co-op multiplayer is not covered by RL — press Ask AI or enable Co-op Auto AI in Settings.",
                    )
                };
                self.apply_rl(RlRecommendation::unsupported_for(
                    self.settings.rl_engine,
                    reason,
                ));
            } else if self.settings.rl_engine == RlEngineKind::SpireNet {
                self.ensure_spirenet_evaluated();
            } else if let Some(frame) = self.current.clone() {
                if self
                    .rl_tx
                    .send(RlJob::Evaluate {
                        rev: next_rev,
                        frame,
                        search_mode: self.settings.rl_search_mode,
                        en,
                    })
                    .is_ok()
                {
                    self.rl_in_flight_rev = Some(next_rev);
                }
            }
        }

        // Apply tracked multi-item shop bundle or multi-select picks locally without re-invoking the LLM.
        let reused_tracked_plan = if let Some(updated) = tracked_shop.or(tracked_multi) {
            self.apply_fallback_advice(updated);
            true
        } else {
            false
        };

        // 2. Auxiliary Spire Codex public statistics & custom tier packs (never invokes LLM;
        // skipped during combat and in-combat card selections).
        if !in_combat {
            if self.offline {
                if self.settings.tier_display != TierDisplayMode::CodexOnly {
                    if let (Some(frame), Some(pack)) = (&self.current, &self.active_pack_cache) {
                        let stats = remote::custom_only_stats(frame, pack);
                        if !stats.is_null() {
                            if let Some(preview) = remote::preview(frame, &stats, en) {
                                self.merge_stats_preview(preview);
                            }
                        }
                    }
                }
            } else if let Some(frame) = self.current.clone() {
                self.stats_pending = self.codex_queue.submit(StatsJob {
                    rev: next_rev,
                    input: frame,
                    codex_key: self.codex_request_key("").ok().flatten(),
                    codex_bracket: self.settings.codex_bracket,
                    tier_display: self.settings.tier_display,
                    custom_pack: self.active_pack_cache.clone(),
                    en,
                });
            }
        }

        // 3. Opt-in automatic AI fallback for co-op multiplayer non-combat screens.
        if !reused_tracked_plan && coop_auto_ai {
            if let Some(frame) = self.current.clone() {
                if let Some(leave_only) = Self::local_shop_leave_advice(&frame, en) {
                    self.apply_fallback_advice(leave_only);
                } else if Self::should_auto_ai_frame(&frame) {
                    if let Some(cached) = self.cached_fallback(&frame) {
                        self.apply_fallback_advice(cached);
                    } else if self.auto_ai_debounce.is_zero() {
                        self.dispatch_auto_ai();
                    } else {
                        self.auto_ai_deadline =
                            Some((next_rev, Instant::now() + self.auto_ai_debounce));
                        self.live_state = LiveState::Waiting;
                    }
                }
            }
        }
    }

    pub fn rl_pending(&self) -> bool {
        self.rl_in_flight_rev == Some(self.rev.load(Ordering::Acquire))
    }

    pub fn auto_ai_pending(&self) -> bool {
        self.auto_ai_deadline.is_some()
    }

    pub fn busy(&self) -> bool {
        self.rl_pending()
            || self.stats_pending
            || self.explain_pending
            || self.auto_ai_deadline.is_some()
            || self.weight_sync_running
            || self.spirenet_downloading
            || self.extra_jobs > 0
    }

    /// True if the current screen is covered by RL (as opposed to Unsupported fallback).
    pub fn rl_supported(&self) -> bool {
        self.advice
            .as_ref()
            .and_then(|a| a.rl.as_ref())
            .is_some_and(|r| r.coverage.is_supported())
    }

    /// True if an RL-unsupported screen currently holds a direct AI fallback recommendation.
    pub fn has_fallback_advice(&self) -> bool {
        !self.rl_supported()
            && self.advice.as_ref().is_some_and(|a| {
                a.choice.is_some() || a.combat_plan.is_some() || !a.options.is_empty()
            })
    }
}

#[cfg(test)]
mod tests;
