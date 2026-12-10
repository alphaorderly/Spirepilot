mod card_tier;
mod catalog;
mod combat;
mod decision;
mod map;
mod remote;
mod reward;
mod settings;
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
use decision::{items, s};
use serde_json::Value;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use trackers::{
    local_map_preview, AdviceCacheKey, MultiSelectTracking, ShopTracking, ADVICE_CACHE_LIMIT,
};
use workers::{
    codex_worker, explain_worker, rl_worker, Event, ExplainJob, JobQueue, RlJob, StatsJob,
};

const PREFS: &str = "native-settings-v1.json";
const AUTO_AI_DEBOUNCE: Duration = Duration::from_millis(350);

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
    spirenet_cache: Option<(SpireNetEvalKey, RlRecommendation)>,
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

fn mask_secret_key(raw: &str) -> String {
    let trimmed = raw.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if let Some(rest) = trimmed.strip_prefix("sk-codex-") {
        let rest_chars: Vec<char> = rest.chars().collect();
        if rest_chars.len() >= 6 {
            let tail: String = rest_chars[rest_chars.len() - 4..].iter().collect();
            return format!("sk-codex-••••{tail}");
        }
    }
    if chars.len() >= 10 {
        let head: String = chars[..4].iter().collect();
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("{head}••••{tail}")
    } else {
        "••••".to_owned()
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

    /// Synchronize the managed SpireNet sidecar with current `Settings` (stops it cleanly when
    /// `SpireMentor` is selected so zero Python RAM/CPU is used in lightweight mode).
    pub fn sync_spirenet_sidecar(&mut self) {
        let enabled = !self.offline && self.settings.rl_engine == RlEngineKind::SpireNet;
        let _ = self.rl_tx.send(RlJob::ConfigureSpireNet {
            enabled,
            device: self.settings.spirenet_device,
            share_spireadvisor_models: self.settings.share_spireadvisor_models,
        });
        if !enabled {
            self.spirenet_status = SpireNetStatus::Stopped;
            self.latest_spirenet_obs = None;
            self.spirenet_in_flight = None;
            self.spirenet_cache = None;
        }
    }

    pub fn restart_spirenet(&mut self) {
        if self.settings.rl_engine == RlEngineKind::SpireNet && !self.offline {
            self.spirenet_in_flight = None;
            self.spirenet_cache = None;
            let _ = self.rl_tx.send(RlJob::RestartSpireNet);
        }
    }

    /// Stop managed background sidecars cleanly right before exiting (e.g. for app auto-update).
    pub fn prepare_for_exit(&mut self) {
        let _ = self.rl_tx.send(RlJob::ConfigureSpireNet {
            enabled: false,
            device: self.settings.spirenet_device,
            share_spireadvisor_models: self.settings.share_spireadvisor_models,
        });
    }

    pub fn set_wake_callback(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut guard) = self.wake_ui.lock() {
            *guard = Some(wake);
        }
    }

    pub fn push_spirenet_log(&mut self, line: String) {
        const MAX_SPIRENET_LOGS: usize = 250;
        if self.spirenet_logs.len() >= MAX_SPIRENET_LOGS {
            self.spirenet_logs.pop_front();
        }
        self.spirenet_logs.push_back(line);
    }

    pub fn clear_spirenet_logs(&mut self) {
        self.spirenet_logs.clear();
    }

    pub fn spirenet_reset_flags(&self) -> Option<i32> {
        if self.settings.rl_engine == RlEngineKind::SpireNet {
            self.spirenet_status.reset_flags()
        } else {
            None
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.dir
    }

    pub fn is_offline(&self) -> bool {
        self.offline
    }

    /// Download one character's official SpireNet `.pt` checkpoint in a background thread.
    pub fn download_spirenet_character(&mut self, character: &str) {
        if self.spirenet_downloading {
            return;
        }
        if self.offline {
            let msg = if self.settings.language == "en" {
                "Offline mode: model downloads are disabled."
            } else {
                "오프라인 모드에서는 모델을 다운로드할 수 없습니다."
            };
            self.spirenet_download_note = msg.to_owned();
            self.push_spirenet_log(format!("[download] {msg}"));
            return;
        }
        let Some(norm) = crate::rl::spirenet_weights::normalize_character_id(character) else {
            return;
        };
        let char_owned = norm.to_owned();
        self.spirenet_downloading = true;
        self.spirenet_status = SpireNetStatus::Downloading {
            character: char_owned.clone(),
            progress_pct: 0,
        };
        self.spirenet_download_note = format!("Downloading {char_owned} v2.2 (0%)...");
        self.push_spirenet_log(format!(
            "[download] Starting SpireNet v2.2 download: {char_owned}"
        ));
        self.extra_jobs += 1;
        let dir = self.dir.clone();
        let tx = self.tx.clone();
        let wake = Arc::clone(&self.wake_ui);
        thread::spawn(move || {
            let res = crate::rl::spirenet_weights::download_character_model(
                &dir,
                &char_owned,
                |ch, pct| {
                    let _ = tx.send(Event::SpireNetDownloadProgress(ch.to_owned(), pct));
                    workers::notify_ui(&wake);
                },
            )
            .map(|p| p.display().to_string());
            let _ = tx.send(Event::SpireNetDownloadDone(res));
            workers::notify_ui(&wake);
        });
    }

    /// Download all missing official SpireNet v2.2 `.pt` checkpoints sequentially in the background.
    pub fn download_all_spirenet_models(&mut self, share_spireadvisor: bool) {
        if self.spirenet_downloading {
            return;
        }
        if self.offline {
            let msg = if self.settings.language == "en" {
                "Offline mode: model downloads are disabled."
            } else {
                "오프라인 모드에서는 모델을 다운로드할 수 없습니다."
            };
            self.spirenet_download_note = msg.to_owned();
            self.push_spirenet_log(format!("[download] {msg}"));
            return;
        }
        let missing =
            crate::rl::spirenet_weights::missing_v22_characters(&self.dir, share_spireadvisor);
        if missing.is_empty() {
            let msg = if self.settings.language == "en" {
                "All 6 SpireNet v2.2 models are already installed."
            } else {
                "SpireNet v2.2 모델 6종이 이미 모두 설치되어 있습니다."
            };
            self.spirenet_download_note = msg.to_owned();
            self.push_spirenet_log(format!("[download] {msg}"));
            return;
        }
        let total = missing.len();
        let first_label = format!("{} (1/{total})", missing[0].character);
        self.spirenet_downloading = true;
        self.spirenet_status = SpireNetStatus::Downloading {
            character: first_label.clone(),
            progress_pct: 0,
        };
        self.spirenet_download_note = format!("Downloading {first_label} v2.2 (0%)...");
        self.push_spirenet_log(format!(
            "[download] Starting SpireNet v2.2 download ({total} model(s): {})",
            missing
                .iter()
                .map(|e| e.character)
                .collect::<Vec<_>>()
                .join(", ")
        ));
        self.extra_jobs += 1;
        let dir = self.dir.clone();
        let tx = self.tx.clone();
        let wake = Arc::clone(&self.wake_ui);
        thread::spawn(move || {
            let mut last_ok = String::new();
            for (idx, entry) in missing.into_iter().enumerate() {
                let step = idx + 1;
                let _ = tx.send(Event::SpireNetLog(format!(
                    "[download] ({step}/{total}) Fetching {}...",
                    entry.file
                )));
                workers::notify_ui(&wake);
                match crate::rl::spirenet_weights::download_character_model(
                    &dir,
                    entry.character,
                    |c, pct| {
                        let label = format!("{c} ({step}/{total})");
                        let _ = tx.send(Event::SpireNetDownloadProgress(label, pct));
                        workers::notify_ui(&wake);
                    },
                ) {
                    Ok(p) => {
                        let _ = tx.send(Event::SpireNetLog(format!(
                            "[download] ({step}/{total}) Installed {}",
                            entry.file
                        )));
                        workers::notify_ui(&wake);
                        last_ok = p.display().to_string();
                    }
                    Err(err) => {
                        let _ = tx.send(Event::SpireNetDownloadDone(Err(err)));
                        workers::notify_ui(&wake);
                        return;
                    }
                }
            }
            let _ = tx.send(Event::SpireNetDownloadDone(Ok(last_ok)));
            workers::notify_ui(&wake);
        });
    }

    fn spirenet_screen_matches(pkt: &SpireNetObsPacket, screen: &str) -> bool {
        if pkt.screen.is_empty() || pkt.screen == screen {
            return true;
        }
        matches!(
            (pkt.screen.as_str(), screen),
            ("event" | "ancient", "event" | "ancient")
                | ("selection" | "upgrade", "selection" | "upgrade")
                | ("reward" | "potion_swap", "reward" | "potion_swap")
                | ("treasure" | "relic", "treasure" | "relic")
        )
    }

    /// Store a freshly arrived SpireNet OBS packet right before `update(frame)` runs in the same tick,
    /// avoiding a redundant stale-packet inference followed by an immediate re-inference.
    pub fn stage_spirenet_obs(&mut self, pkt: SpireNetObsPacket) {
        self.spireadvisor_conflict = pkt.spireadvisor_conflict;
        if self.settings.rl_engine != RlEngineKind::SpireNet {
            return;
        }
        if pkt.state == "no_run" {
            self.latest_spirenet_obs = None;
            self.spirenet_in_flight = None;
            self.spirenet_cache = None;
            self.last_win_rate = None;
            self.last_win_rate_delta = None;
            let key = pkt.eval_key();
            let _ = self.rl_tx.send(RlJob::EvaluateSpireNet {
                key,
                packet: pkt,
                en: self.settings.language == "en",
            });
            return;
        }
        self.latest_spirenet_obs = Some(pkt);
    }

    /// Ingest a decision-driven SpireNet binary OBS packet pushed over the dedicated IPC side-channel.
    pub fn observe_spirenet_obs(&mut self, pkt: SpireNetObsPacket) {
        self.stage_spirenet_obs(pkt);
        self.ensure_spirenet_evaluated();
    }

    /// Ensure the latest staged SpireNet OBS packet is either applied from cache, already in flight,
    /// or dispatched for inference on the active decision screen.
    pub fn ensure_spirenet_evaluated(&mut self) {
        if self.offline
            || !self.settings.show_guide
            || self.settings.rl_engine != RlEngineKind::SpireNet
        {
            return;
        }
        let Some(frame) = self.current.as_ref() else {
            return;
        };
        if decision::is_multiplayer(frame) {
            return;
        }
        let screen = s(frame, "screen");
        let is_decision = matches!(
            screen,
            "combat"
                | "reward"
                | "shop"
                | "map"
                | "event"
                | "ancient"
                | "rest"
                | "upgrade"
                | "selection"
                | "relic"
                | "treasure"
                | "potion_swap"
        ) && !items(frame, "options").is_empty();
        if !is_decision {
            return;
        }
        let combat = screen == "combat";
        let turn = &frame["combatTurn"];
        let actionable = !combat
            || turn.is_null()
            || (turn["ready"] == true && turn["playerTurn"] == true);
        if !actionable {
            return;
        }
        let need_rl = self.settings.rl_active_for(combat) || self.settings.show_topbar_winrate;
        if !need_rl {
            return;
        }
        let Some(pkt) = self.latest_spirenet_obs.clone() else {
            return;
        };
        if pkt.multiplayer || pkt.state == "busy" || pkt.state == "no_run" {
            return;
        }
        if !Self::spirenet_screen_matches(&pkt, screen) {
            return;
        }
        let key = pkt.eval_key();
        if let Some((cached_key, cached_rec)) = self.spirenet_cache.as_ref() {
            if cached_key == &key {
                let already_applied = self
                    .advice
                    .as_ref()
                    .and_then(|a| a.rl.as_ref())
                    .is_some_and(|r| r.fingerprint == cached_rec.fingerprint);
                if !already_applied {
                    let rec = cached_rec.clone();
                    self.apply_rl(rec);
                }
                return;
            }
        }
        let current_rev = self.rev.load(Ordering::Acquire);
        if self.spirenet_in_flight.as_ref() == Some(&key) {
            self.rl_in_flight_rev = Some(current_rev);
            return;
        }
        self.spirenet_in_flight = Some(key.clone());
        if self
            .rl_tx
            .send(RlJob::EvaluateSpireNet {
                key,
                packet: pkt,
                en: self.settings.language == "en",
            })
            .is_ok()
        {
            self.rl_in_flight_rev = Some(current_rev);
        } else {
            self.spirenet_in_flight = None;
        }
    }

    /// Start background weight check/update when enabled and online (called once by Desktop after open).
    pub fn start_auto_weight_update(&mut self) {
        if self.settings.rl_enabled && self.settings.rl_auto_update_weights && !self.offline {
            self.check_weight_updates();
        }
    }

    /// Trigger a non-blocking check/download of upstream `spire-mentor` `.e2ew` weights.
    pub fn check_weight_updates(&mut self) {
        if self.weight_sync_running || self.offline {
            return;
        }
        self.weight_sync_running = true;
        self.weight_status = WeightStatus::Checking;
        self.extra_jobs += 1;
        let dir = self.dir.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                crate::rl::weights::sync_weights(&dir, None, None, |net_id, pct| {
                    let _ = tx.send(Event::WeightProgress(net_id.to_owned(), pct));
                })
            }))
            .unwrap_or_else(|_| Err("Weight update worker panicked".into()));
            let _ = tx.send(Event::WeightsUpdated(res));
        });
    }

    fn load(&mut self) -> Result<(), String> {
        let prefs = settings::json_file(&self.dir.join(PREFS))?;
        if let Some(v) = prefs {
            self.settings = Settings::from_saved_value(v)?;
        } else if ["spiresmith-guide.json", "config.json"]
            .iter()
            .any(|file| self.dir.join(file).is_file())
        {
            let existing = self.dir.clone();
            self.import_legacy(&existing)?;
        } else if self.dir == crate::platform::game::default_data_dir() {
            for legacy in crate::platform::game::legacy_data_dirs() {
                if [PREFS, "spiresmith-guide.json", "config.json"]
                    .iter()
                    .any(|file| legacy.join(file).is_file())
                {
                    self.import_legacy(&legacy)?;
                    break;
                }
            }
        }
        Ok(())
    }

    pub fn import_legacy(&mut self, path: &Path) -> Result<(), String> {
        if self.protected_storage {
            return Err("Existing settings could not be read".into());
        }
        let proposed = if path != self.dir {
            if let Some(v) = settings::json_file(&path.join(PREFS))? {
                Some(Settings::from_saved_value(v)?)
            } else {
                None
            }
        } else {
            None
        };
        let proposed = match proposed {
            Some(s) => s,
            None => {
                let saved = settings::json_file(&path.join("spiresmith-guide.json"))?;
                let config = settings::json_file(&path.join("config.json"))?;
                if saved.is_none() {
                    let has_settings = config.as_ref().and_then(Value::as_object).is_some_and(|cfg| {
                        path == self.dir
                            || cfg.keys().any(|key| key == "sts2" || key.starts_with("sts2."))
                    });
                    if !has_settings {
                        return Err("Previous Spirepilot / Spiresmith settings were not found".into());
                    }
                }
                Settings::from_legacy(
                    &saved.unwrap_or(Value::Null),
                    &config.unwrap_or(Value::Null),
                )?
            }
        };
        if path != self.dir {
            for p in &proposed.profiles {
                if settings::optional_key(&self.dir, p)?.is_none() {
                    if let Some(secret) = settings::optional_key(path, p)? {
                        settings::write_key(&self.dir, p, &secret)?;
                    }
                }
            }
            if settings::optional_codex_key(&self.dir)?.is_none() {
                if let Some(secret) = settings::optional_codex_key(path)? {
                    settings::write_codex_key(&self.dir, &secret)?;
                }
            }
        }
        settings::atomic_write(
            &self.dir.join(PREFS),
            &serde_json::to_vec_pretty(&proposed).map_err(|e| e.to_string())?,
        )?;
        self.settings = proposed;
        self.refresh();
        Ok(())
    }

    pub fn apply_settings(
        &mut self,
        proposed: Settings,
        edited_id: &str,
        key: Option<&str>,
    ) -> Result<(), String> {
        if self.protected_storage {
            return Err("Existing settings could not be read".into());
        }
        proposed.validate()?;
        let bytes = serde_json::to_vec_pretty(&proposed).map_err(|e| e.to_string())?;
        let active = proposed.profile(&proposed.ai_profile)?;
        let change = if let Some(key) = key {
            let p = proposed.profile(edited_id)?;
            Some((p, key.trim(), settings::optional_key(&self.dir, p)?))
        } else {
            None
        };
        let has_active_key = match &change {
            Some((p, k, _)) if p.key_name() == active.key_name() => !k.is_empty(),
            _ if proposed.ai_enabled => self.profile_has_key(active),
            _ => true,
        };
        if proposed.ai_enabled && !has_active_key {
            return Err("An API key is required to enable manual AI explanations".into());
        }
        if let Some((p, secret, _)) = &change {
            settings::write_key(&self.dir, p, secret)?;
        }
        if let Err(err) = settings::atomic_write(&self.dir.join(PREFS), &bytes) {
            if let Some((p, _, old)) = change {
                let _ = settings::write_key(&self.dir, p, old.as_deref().unwrap_or(""));
            }
            return Err(err);
        }
        self.clear_key_caches();
        let old_profile = self.settings.profile(&self.settings.ai_profile).ok().cloned();
        let new_profile = proposed.profile(&proposed.ai_profile).ok().cloned();
        let key_changed = change.is_some();
        let tier_changed = self.settings.codex_bracket != proposed.codex_bracket
            || self.settings.active_tier_pack != proposed.active_tier_pack
            || self.settings.tier_display != proposed.tier_display;
        let rl_changed = self.settings.rl_enabled != proposed.rl_enabled
            || self.settings.rl_engine != proposed.rl_engine
            || self.settings.combat_rl_enabled != proposed.combat_rl_enabled
            || self.settings.rl_search_mode != proposed.rl_search_mode
            || self.settings.spirenet_device != proposed.spirenet_device
            || self.settings.share_spireadvisor_models != proposed.share_spireadvisor_models
            || self.settings.show_guide != proposed.show_guide
            || self.settings.language != proposed.language;
        let sidecar_changed = self.settings.rl_engine != proposed.rl_engine
            || self.settings.spirenet_device != proposed.spirenet_device
            || self.settings.share_spireadvisor_models != proposed.share_spireadvisor_models;
        let ai_changed = self.settings.ai_enabled != proposed.ai_enabled
            || self.settings.coop_auto_ai != proposed.coop_auto_ai
            || self.settings.ai_profile != proposed.ai_profile
            || old_profile != new_profile
            || key_changed;
        let should_sync_weights = proposed.rl_enabled
            && proposed.rl_engine == RlEngineKind::SpireMentor
            && proposed.rl_auto_update_weights
            && !self.settings.rl_auto_update_weights;
        let lang_changed = self.settings.language != proposed.language;
        self.settings = proposed;
        if sidecar_changed {
            self.spirenet_in_flight = None;
            self.spirenet_cache = None;
            self.sync_spirenet_sidecar();
        }
        if lang_changed {
            self.spirenet_cache = None;
        }
        if tier_changed {
            self.reload_tier_packs();
        }
        if key_changed || ai_changed || tier_changed {
            self.explain_cache.clear();
            self.fallback_cache.clear();
            self.shop_tracking = None;
            self.multi_select_tracking = None;
        }
        if rl_changed || tier_changed || ai_changed {
            self.refresh();
        }
        if should_sync_weights {
            self.check_weight_updates();
        }
        Ok(())
    }

    pub fn set_rl_enabled(&mut self, enabled: bool) -> Result<(), String> {
        if self.protected_storage {
            return Err("Existing settings could not be read".into());
        }
        if self.settings.rl_enabled == enabled {
            return Ok(());
        }
        let mut proposed = self.settings.clone();
        proposed.rl_enabled = enabled;
        let bytes = serde_json::to_vec_pretty(&proposed).map_err(|e| e.to_string())?;
        settings::atomic_write(&self.dir.join(PREFS), &bytes)?;
        self.settings.rl_enabled = enabled;
        self.refresh();
        Ok(())
    }

    pub fn set_app_auto_update(&mut self, enabled: bool) -> Result<(), String> {
        if self.protected_storage {
            return Err("Existing settings could not be read".into());
        }
        if self.settings.app_auto_update == enabled {
            return Ok(());
        }
        let mut proposed = self.settings.clone();
        proposed.app_auto_update = enabled;
        let bytes = serde_json::to_vec_pretty(&proposed).map_err(|e| e.to_string())?;
        settings::atomic_write(&self.dir.join(PREFS), &bytes)?;
        self.settings.app_auto_update = enabled;
        Ok(())
    }

    pub fn set_combat_rl_enabled(&mut self, enabled: bool) -> Result<(), String> {
        if self.protected_storage {
            return Err("Existing settings could not be read".into());
        }
        let next_rl = self.settings.rl_enabled || enabled;
        if self.settings.combat_rl_enabled == enabled && self.settings.rl_enabled == next_rl {
            return Ok(());
        }
        let mut proposed = self.settings.clone();
        proposed.combat_rl_enabled = enabled;
        proposed.rl_enabled = next_rl;
        let bytes = serde_json::to_vec_pretty(&proposed).map_err(|e| e.to_string())?;
        settings::atomic_write(&self.dir.join(PREFS), &bytes)?;
        self.settings.combat_rl_enabled = enabled;
        self.settings.rl_enabled = next_rl;
        self.refresh();
        Ok(())
    }

    pub fn set_coop_auto_ai(&mut self, enabled: bool) -> Result<(), String> {
        if self.protected_storage {
            return Err("Existing settings could not be read".into());
        }
        if self.settings.coop_auto_ai == enabled {
            return Ok(());
        }
        let mut proposed = self.settings.clone();
        proposed.coop_auto_ai = enabled;
        let bytes = serde_json::to_vec_pretty(&proposed).map_err(|e| e.to_string())?;
        settings::atomic_write(&self.dir.join(PREFS), &bytes)?;
        self.settings.coop_auto_ai = enabled;
        self.refresh();
        Ok(())
    }

    fn clear_key_caches(&self) {
        self.key_presence_cache.borrow_mut().clear();
        self.key_preview_cache.borrow_mut().clear();
    }

    pub fn key_storage_display(&self, filename: &str) -> String {
        let full = self.dir.join("spire-visor-keys").join(filename);
        let raw = full.display().to_string();
        if let Ok(home) = std::env::var("HOME") {
            if !home.is_empty() {
                if let Some(rest) = raw.strip_prefix(&home) {
                    return format!("~{rest}");
                }
            }
        }
        raw
    }

    pub fn masked_provider_key(&self, provider: &str) -> Option<String> {
        let cache_key = format!("provider:{provider}");
        if let Some(cached) = self.key_preview_cache.borrow().get(&cache_key) {
            return cached.clone();
        }
        let preview = settings::optional_provider_key(&self.dir, provider)
            .ok()
            .flatten()
            .map(|k| mask_secret_key(&k));
        self.key_preview_cache
            .borrow_mut()
            .insert(cache_key, preview.clone());
        preview
    }

    pub fn masked_codex_key(&self) -> Option<String> {
        if let Some(cached) = self.key_preview_cache.borrow().get("codex") {
            return cached.clone();
        }
        let preview = settings::optional_codex_key(&self.dir)
            .ok()
            .flatten()
            .map(|k| mask_secret_key(&k));
        self.key_preview_cache
            .borrow_mut()
            .insert("codex".into(), preview.clone());
        preview
    }

    pub fn provider_has_key(&self, provider: &str) -> bool {
        let cache_key = format!("provider:{provider}");
        if let Some(&cached) = self.key_presence_cache.borrow().get(&cache_key) {
            return cached;
        }
        let present = settings::optional_provider_key(&self.dir, provider).is_ok_and(|k| k.is_some());
        self.key_presence_cache.borrow_mut().insert(cache_key, present);
        present
    }

    pub fn set_provider_key(&mut self, provider: &str, key: &str) -> Result<(), String> {
        settings::write_provider_key(&self.dir, provider, key)?;
        self.clear_key_caches();
        self.explain_cache.clear();
        self.fallback_cache.clear();
        Ok(())
    }

    pub fn profile_has_key(&self, p: &Profile) -> bool {
        let cache_key = format!("profile:{}:{}", p.key_name(), p.provider);
        if let Some(&cached) = self.key_presence_cache.borrow().get(&cache_key) {
            return cached;
        }
        let present = settings::optional_key(&self.dir, p).is_ok_and(|k| k.is_some());
        self.key_presence_cache.borrow_mut().insert(cache_key, present);
        present
    }

    pub fn remove_profile_key(&mut self, p: &Profile) -> Result<(), String> {
        settings::write_key(&self.dir, p, "")?;
        self.clear_key_caches();
        self.explain_cache.clear();
        self.fallback_cache.clear();
        Ok(())
    }

    pub fn has_ai_explainer(&self) -> bool {
        self.settings.ai_enabled
            && !self.offline
            && self
                .settings
                .active_ai_profile()
                .is_ok_and(|p| self.profile_has_key(p))
    }

    pub fn codex_has_key(&self) -> Result<bool, String> {
        if let Some(&cached) = self.key_presence_cache.borrow().get("codex") {
            return Ok(cached);
        }
        let present = settings::optional_codex_key(&self.dir)?.is_some();
        self.key_presence_cache.borrow_mut().insert("codex".into(), present);
        Ok(present)
    }

    fn validate_codex_key(&self, key: &str) -> Result<(), String> {
        if key.strip_prefix("sk-codex-").is_some_and(|token| {
            !token.is_empty()
                && token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        }) && settings::valid_key_format(key)
        {
            Ok(())
        } else {
            Err(tr(
                self.settings.language == "en",
                "Spire Codex 프로필에서 발급받은 sk-codex- 키 전체를 입력하세요.",
                "Enter the full sk-codex- key issued on your Spire Codex profile.",
            )
            .into())
        }
    }

    pub fn save_codex_key_and_test(&mut self, key: &str) -> Result<(), String> {
        let key = key.trim();
        self.validate_codex_key(key)?;
        settings::write_codex_key(&self.dir, key)?;
        self.clear_key_caches();
        self.refresh();
        self.test_codex_connection("");
        Ok(())
    }

    pub fn remove_codex_key(&mut self) -> Result<(), String> {
        settings::write_codex_key(&self.dir, "")?;
        self.clear_key_caches();
        self.clear_codex_test();
        self.refresh();
        Ok(())
    }

    pub fn clear_codex_test(&mut self) {
        self.codex_test_version += 1;
        self.codex_connection = CodexConnection::Idle;
    }

    fn codex_request_key(&self, entered: &str) -> Result<Option<String>, String> {
        let key = match entered.trim() {
            "" => settings::optional_codex_key(&self.dir)?,
            draft => Some(draft.to_owned()),
        };
        if let Some(value) = &key {
            self.validate_codex_key(value)?;
        }
        Ok(key)
    }

    pub fn test_codex_connection(&mut self, entered: &str) {
        self.clear_codex_test();
        let en = self.settings.language == "en";
        if self.offline {
            self.codex_connection = CodexConnection::Finished(Err(tr(
                en,
                "오프라인 모드에서는 연결을 확인할 수 없습니다.",
                "Connection testing is unavailable in offline mode.",
            )
            .into()));
            return;
        }
        let key = match self.codex_request_key(entered) {
            Ok(key) => key,
            Err(err) => {
                self.codex_connection = CodexConnection::Finished(Err(err));
                return;
            }
        };
        let tx = self.tx.clone();
        let version = self.codex_test_version;
        self.codex_connection = CodexConnection::Checking;
        self.extra_jobs += 1;
        thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                remote::client().and_then(|h| remote::test_codex(&h, key.as_deref(), en))
            }))
            .unwrap_or_else(|_| Err("Connection test worker panicked".into()));
            let _ = tx.send(Event::CodexTest(version, r));
        });
    }

    pub fn reload_tier_packs(&mut self) {
        self.tier_packs = tier_pack::list_packs(&self.dir);
        self.active_pack_cache = if self.settings.active_tier_pack.is_empty() {
            None
        } else {
            tier_pack::load_pack(&self.dir, &self.settings.active_tier_pack)
                .ok()
                .flatten()
        };
    }

    pub fn tier_packs(&self) -> &[TierPackSummary] {
        &self.tier_packs
    }

    pub fn clear_tier_import(&mut self) {
        self.tier_import_version += 1;
        self.tier_import = TierImportState::Idle;
    }

    fn persist_and_activate_pack(
        &mut self,
        pack: tier_pack::TierPack,
    ) -> Result<TierPackSummary, String> {
        tier_pack::save_pack(&self.dir, &pack)?;
        let summary = pack.summary();
        let mut proposed = self.settings.clone();
        proposed.active_tier_pack = pack.id.clone();
        if proposed.tier_display == TierDisplayMode::CodexOnly {
            proposed.tier_display = TierDisplayMode::Both;
        }
        let active = proposed.ai_profile.clone();
        self.reload_tier_packs();
        self.apply_settings(proposed, &active, None)?;
        Ok(summary)
    }

    pub fn import_tier_pack_text(
        &mut self,
        raw: &str,
        name_hint: &str,
        author_hint: &str,
        version_hint: &str,
    ) -> Result<(TierPackSummary, ImportReport), String> {
        let (pack, report) =
            tier_pack::parse_pack_input(raw, name_hint, author_hint, version_hint)?;
        let summary = self.persist_and_activate_pack(pack)?;
        Ok((summary, report))
    }

    pub fn import_tier_pack_file(
        &mut self,
        path: &Path,
    ) -> Result<(TierPackSummary, ImportReport), String> {
        let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if meta.len() > 512 * 1024 {
            return Err("Tier pack file is too large (max 512 KB)".into());
        }
        let raw = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Custom Tier Pack");
        self.import_tier_pack_text(&raw, stem, "", "")
    }

    pub fn import_codex_shared_tierlist(&mut self, input: &str) {
        self.clear_tier_import();
        let en = self.settings.language == "en";
        let Some(share_id) = tier_pack::extract_codex_share_id(input) else {
            self.tier_import = TierImportState::Finished(Err(tr(
                en,
                "Spire Codex 공유 링크 또는 공유 ID를 입력하세요.",
                "Enter a Spire Codex shared tier list URL or share ID.",
            )
            .into()));
            return;
        };
        if self.offline {
            self.tier_import = TierImportState::Finished(Err(tr(
                en,
                "오프라인 모드에서는 공유 티어리스트를 불러올 수 없습니다.",
                "Cannot fetch shared tier lists in offline mode.",
            )
            .into()));
            return;
        }
        let key = self.codex_request_key("").ok().flatten();
        let tx = self.tx.clone();
        let version = self.tier_import_version;
        self.tier_import = TierImportState::Fetching;
        self.extra_jobs += 1;
        thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                remote::client()
                    .and_then(|h| remote::fetch_shared_tierlist(&h, key.as_deref(), &share_id, en))
                    .and_then(|payload| tier_pack::parse_codex_shared_tierlist(&share_id, &payload))
            }))
            .unwrap_or_else(|_| Err("Tier list import worker panicked".into()));
            let _ = tx.send(Event::TierImport(version, r));
        });
    }

    pub fn delete_tier_pack(&mut self, id: &str) -> Result<(), String> {
        tier_pack::delete_pack(&self.dir, id)?;
        let was_active = self.settings.active_tier_pack == id;
        self.reload_tier_packs();
        if was_active {
            let mut proposed = self.settings.clone();
            proposed.active_tier_pack.clear();
            let active = proposed.ai_profile.clone();
            self.apply_settings(proposed, &active, None)?;
        }
        Ok(())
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

    fn cache_key(&self, current: &Value) -> Option<AdviceCacheKey> {
        if decision::in_combat(current) {
            return None;
        }
        let profile = self.settings.active_ai_profile().ok()?;
        Some(AdviceCacheKey {
            input: decision::remote_input(current).to_string(),
            profile_id: profile.id.clone(),
            provider: profile.provider.clone(),
            model: profile.model.clone(),
            effort: profile.effort.clone(),
            thinking: profile.thinking.clone(),
            max_tokens: profile.max_tokens,
            codex_bracket: self.settings.codex_bracket,
            tier_display: self.settings.tier_display,
            active_tier_pack: self.settings.active_tier_pack.clone(),
            en: self.settings.language == "en",
        })
    }

    fn cached_explanation(&mut self, current: &Value, fp: &str) -> Option<AiExplanation> {
        let key = self.cache_key(current)?;
        let pos = self
            .explain_cache
            .iter()
            .position(|(k, f, _)| k == &key && f == fp)?;
        let entry = self.explain_cache.remove(pos)?;
        let exp = entry.2.clone();
        self.explain_cache.push_back(entry);
        Some(exp)
    }

    fn store_explanation_cache(&mut self, current: &Value, exp: &AiExplanation) {
        let Some(key) = self.cache_key(current) else {
            return;
        };
        if let Some(pos) = self
            .explain_cache
            .iter()
            .position(|(k, f, _)| k == &key && f == &exp.rl_fingerprint)
        {
            self.explain_cache.remove(pos);
        }
        if self.explain_cache.len() >= ADVICE_CACHE_LIMIT {
            self.explain_cache.pop_front();
        }
        self.explain_cache
            .push_back((key, exp.rl_fingerprint.clone(), exp.clone()));
    }

    fn cached_fallback(&mut self, current: &Value) -> Option<Advice> {
        let key = self.cache_key(current)?;
        let pos = self.fallback_cache.iter().position(|(k, _)| k == &key)?;
        let entry = self.fallback_cache.remove(pos)?;
        let advice = entry.1.clone();
        self.fallback_cache.push_back(entry);
        Some(advice)
    }

    fn store_fallback_cache(&mut self, current: &Value, advice: &Advice) {
        let Some(key) = self.cache_key(current) else {
            return;
        };
        if let Some(pos) = self.fallback_cache.iter().position(|(k, _)| k == &key) {
            self.fallback_cache.remove(pos);
        }
        if self.fallback_cache.len() >= ADVICE_CACHE_LIMIT {
            self.fallback_cache.pop_front();
        }
        self.fallback_cache.push_back((key, advice.clone()));
    }

    fn should_auto_ai_frame(frame: &Value) -> bool {
        if decision::in_combat(frame) {
            return false;
        }
        // Never auto-fire while mid-pick or on a confirm-only selection screen.
        if decision::number(frame, "selectedCount").unwrap_or(0) > 0 {
            return false;
        }
        // Avoid spending an LLM call on trivial 1-option screens (Confirm / Continue / single node).
        decision::legal_option_count(frame) >= 2
    }

    /// Synthesize zero-latency local `Leave shop` advice when no shop items remain affordable.
    fn local_shop_leave_advice(frame: &Value, en: bool) -> Option<Advice> {
        if s(frame, "screen") != "shop" {
            return None;
        }
        let legal: Vec<&Value> = items(frame, "options")
            .iter()
            .filter(|v| !decision::key(v).is_empty() && decision::legal(v, &frame["run"], "shop"))
            .collect();
        if legal.len() != 1 {
            return None;
        }
        let only = legal[0];
        if !matches!(s(only, "kind"), "leave" | "pass")
            && !s(only, "id").eq_ignore_ascii_case("LEAVE")
        {
            return None;
        }
        let leave_key = decision::key(only).to_owned();
        let detail = tr(
            en,
            "구매 가능한 상품이 없습니다. 상점을 나가세요.",
            "No affordable items remain. Leave the shop.",
        )
        .to_owned();
        Some(Advice {
            title: decision::screen_name("shop", en).to_owned(),
            detail: detail.clone(),
            source: tr(en, "로컬 규칙", "Local").to_owned(),
            choice: Some(leave_key.clone()),
            insights: vec![OptionInsight {
                key: leave_key,
                id: decision::model(only).to_owned(),
                name: tr(en, "상점 나가기", "Leave shop").to_owned(),
                summary: detail,
                ..Default::default()
            }],
            ..Default::default()
        })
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
        let is_decision = matches!(
            screen,
            "combat"
                | "reward"
                | "shop"
                | "map"
                | "event"
                | "ancient"
                | "rest"
                | "upgrade"
                | "selection"
                | "relic"
                | "treasure"
                | "potion_swap"
        ) && !items(&current, "options").is_empty();
        let combat = screen == "combat";
        let in_combat = decision::in_combat(&current);
        let multiplayer = decision::is_multiplayer(&current);
        let turn = &current["combatTurn"];
        let actionable = !combat
            || turn.is_null()
            || (turn["ready"] == true && turn["playerTurn"] == true);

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
        if !self.settings.show_guide || !is_decision || !actionable {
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

        let coop_auto_ai = self.settings.coop_auto_ai_active(multiplayer, in_combat)
            && self.has_ai_explainer();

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

    fn dispatch_auto_ai(&mut self) {
        let Some(frame) = self.current.clone() else {
            self.live_state = LiveState::Idle;
            return;
        };
        let in_combat = decision::in_combat(&frame);
        let multiplayer = decision::is_multiplayer(&frame);
        if !self.settings.coop_auto_ai_active(multiplayer, in_combat)
            || !Self::should_auto_ai_frame(&frame)
        {
            self.live_state = LiveState::Idle;
            return;
        }
        let Ok((profile, secret)) = self.credentials(&self.settings.ai_profile) else {
            self.live_state = LiveState::Idle;
            return;
        };
        if let Some(cached) = self.cached_fallback(&frame) {
            self.apply_fallback_advice(cached);
            self.live_state = LiveState::Idle;
            return;
        }
        let en = self.settings.language == "en";
        let rl = self.advice.as_ref().and_then(|a| a.rl.clone());
        let ex_rev = self.explain_rev.fetch_add(1, Ordering::AcqRel) + 1;
        self.explain_pending = self.explain_queue.submit(ExplainJob {
            rev: ex_rev,
            input: frame,
            rl,
            profile,
            secret,
            codex_key: self.codex_request_key("").ok().flatten(),
            codex_bracket: self.settings.codex_bracket,
            tier_display: self.settings.tier_display,
            custom_pack: self.active_pack_cache.clone(),
            en,
        });
        if self.explain_pending {
            self.live_state = LiveState::Waiting;
        } else {
            self.live_state = LiveState::Failed("AI worker unavailable".into());
        }
    }

    /// Manually request an AI natural-language explanation of the RL model's choice (or direct
    /// LLM fallback when RL does not cover the current position).
    pub fn request_explain(&mut self) {
        self.auto_ai_deadline = None;
        let Some(frame) = self.current.clone() else {
            return;
        };
        if decision::is_multiplayer(&frame) && decision::in_combat(&frame) {
            return;
        }
        let screen = s(&frame, "screen");
        let is_decision = matches!(
            screen,
            "combat"
                | "reward"
                | "shop"
                | "map"
                | "event"
                | "ancient"
                | "rest"
                | "upgrade"
                | "selection"
                | "relic"
                | "treasure"
                | "potion_swap"
        ) && !items(&frame, "options").is_empty();
        if !is_decision {
            return;
        }
        let en = self.settings.language == "en";
        if !self.settings.ai_enabled {
            self.live_state = LiveState::Failed(
                tr(
                    en,
                    "설정 > AI 탭에서 AI 설명을 활성화하세요.",
                    "Enable AI explanations in Settings > AI.",
                )
                .into(),
            );
            return;
        }
        let Ok((profile, secret)) = self.credentials(&self.settings.ai_profile) else {
            self.live_state = LiveState::Failed(
                tr(
                    en,
                    "AI 프로필에 사용할 API 키가 없습니다. 설정 > AI에서 등록하세요.",
                    "No API key configured for the AI profile. Add one in Settings > AI.",
                )
                .into(),
            );
            return;
        };

        let rl = self.advice.as_ref().and_then(|a| a.rl.clone());
        if let Some(ref rec) = rl {
            if rec.coverage.is_supported() {
                if let Some(cached) = self.cached_explanation(&frame, &rec.fingerprint) {
                    self.apply_explanation(cached);
                    self.live_state = LiveState::Idle;
                    return;
                }
            }
        }
        if !self.rl_supported() && !self.has_fallback_advice() {
            if let Some(cached) = self.cached_fallback(&frame) {
                self.apply_fallback_advice(cached);
                self.live_state = LiveState::Idle;
                return;
            }
        }

        let ex_rev = self.explain_rev.fetch_add(1, Ordering::AcqRel) + 1;
        self.explain_pending = self.explain_queue.submit(ExplainJob {
            rev: ex_rev,
            input: frame,
            rl,
            profile,
            secret,
            codex_key: self.codex_request_key("").ok().flatten(),
            codex_bracket: self.settings.codex_bracket,
            tier_display: self.settings.tier_display,
            custom_pack: self.active_pack_cache.clone(),
            en,
        });
        if self.explain_pending {
            self.live_state = LiveState::Waiting;
        } else {
            self.live_state = LiveState::Failed("AI worker unavailable".into());
        }
    }

    pub fn cancel_explain(&mut self) {
        if self.live_state != LiveState::Waiting
            && !self.explain_pending
            && self.auto_ai_deadline.is_none()
        {
            return;
        }
        self.explain_rev.fetch_add(1, Ordering::Release);
        self.explain_pending = false;
        self.auto_ai_deadline = None;
        self.live_state = LiveState::Idle;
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

    pub fn poll(&mut self) {
        if let Some((rev, deadline)) = self.auto_ai_deadline {
            if rev != self.rev.load(Ordering::Acquire) {
                self.auto_ai_deadline = None;
            } else if Instant::now() >= deadline {
                self.auto_ai_deadline = None;
                self.dispatch_auto_ai();
            }
        }
        while let Ok(event) = self.rx.try_recv() {
            self.handle(event);
        }
    }

    fn merge_stats_preview(&mut self, stats_preview: Advice) {
        let Some(existing) = self.advice.as_mut() else {
            self.advice = Some(stats_preview);
            return;
        };
        if existing.meta.is_none() && stats_preview.meta.is_some() {
            existing.meta = stats_preview.meta;
        }
        if existing.routes.is_empty() && !stats_preview.routes.is_empty() {
            existing.routes = stats_preview.routes;
        }
        // Merge Codex auxiliary fields into matching RL insights without overriding RL's pick/prob.
        for s_ins in stats_preview.insights {
            if let Some(target) = existing.insights.iter_mut().find(|i| i.key == s_ins.key) {
                if target.card_tiers.is_empty() {
                    target.card_tiers = s_ins.card_tiers;
                }
                if target.win_rate.is_none() {
                    target.win_rate = s_ins.win_rate;
                }
                if target.pick_or_buy_rate.is_none() {
                    target.pick_or_buy_rate = s_ins.pick_or_buy_rate;
                }
                if target.lift.is_none() {
                    target.lift = s_ins.lift;
                }
                if target.sample.is_none() {
                    target.sample = s_ins.sample;
                }
                if target.taken.is_none() {
                    target.taken = s_ins.taken;
                }
                if target.lift_sample.is_none() {
                    target.lift_sample = s_ins.lift_sample;
                }
                if target.fatal_rate.is_none() {
                    target.fatal_rate = s_ins.fatal_rate;
                }
                if target.avg_damage.is_none() {
                    target.avg_damage = s_ins.avg_damage;
                }
                if target.hint.is_none() {
                    target.hint = s_ins.hint;
                }
                if target.scope.is_empty() {
                    target.scope = s_ins.scope;
                }
                if target.drivers.is_empty() {
                    target.drivers = s_ins.drivers;
                }
                target.free_relic_offer |= s_ins.free_relic_offer;
            } else {
                existing.insights.push(s_ins);
            }
        }
    }

    fn apply_rl(&mut self, mut rl: RlRecommendation) {
        let Some(frame) = self.current.as_ref() else {
            return;
        };
        let en = self.settings.language == "en";
        let screen = s(frame, "screen");
        let existing_stats = self.advice.take();

        // SpireNet's `hp_pred` head predicts normalized post-combat HP fraction (0..1);
        // scale by maxHp so UI and top bar show actual expected HP instead of `0` or `1`.
        if rl.engine_kind == RlEngineKind::SpireNet {
            if let Some(hp) = rl.expected_hp {
                if hp <= 1.5 {
                    if let Some(max_hp) = frame["run"]["maxHp"].as_f64().filter(|&m| m > 1.0) {
                        rl.expected_hp = Some((hp * max_hp).clamp(0.0, max_hp));
                    }
                }
            }
        }

        // Track per-run win-rate delta across distinct decisions (never drifts on duplicate refreshes).
        if let Some(wr) = rl.win_rate {
            let run_key = format!(
                "{}:{}",
                s(frame, "session"),
                s(&frame["run"], "seed")
            );
            match &self.last_win_rate {
                Some((prev_run, prev_fp, prev_wr)) if *prev_run == run_key => {
                    if *prev_fp == rl.fingerprint {
                        rl.win_rate_delta = self.last_win_rate_delta;
                    } else {
                        let delta = ((wr - prev_wr) * 10.0).round() / 10.0;
                        rl.win_rate_delta = Some(delta);
                        self.last_win_rate_delta = Some(delta);
                        self.last_win_rate = Some((run_key, rl.fingerprint.clone(), wr));
                    }
                }
                _ => {
                    rl.win_rate_delta = None;
                    self.last_win_rate_delta = None;
                    self.last_win_rate = Some((run_key, rl.fingerprint.clone(), wr));
                }
            }
        }

        if !rl.coverage.is_supported() {
            let mut base = existing_stats.unwrap_or_else(|| Advice {
                title: decision::screen_name(screen, en).to_owned(),
                ..Default::default()
            });
            if base.detail.is_empty() {
                base.detail = rl.note.clone();
            }
            base.rl = Some(rl);
            self.advice = Some(base);
            return;
        }

        let engine_title = if !rl.model_label.is_empty() {
            rl.model_label.clone()
        } else if rl.engine_kind == RlEngineKind::SpireNet {
            "SpireNet RL".into()
        } else {
            "Spire Mentor RL".into()
        };
        let mut source = format!("{engine_title} · {}ms", rl.latency_ms);
        if let Some(wr) = rl.win_rate {
            source.push_str(&format!(
                " · {} {wr:.1}%",
                tr(en, "예상 승률", "Est. WR")
            ));
            if let Some(d) = rl.win_rate_delta.filter(|d| d.abs() >= 0.05) {
                source.push_str(&format!(" ({d:+.1}%)"));
            }
        }
        if let Some(hp) = rl.expected_hp {
            source.push_str(&format!(" · {} {hp:.0}", tr(en, "예상 HP", "Est. HP")));
        }

        let mut insights: Vec<OptionInsight> = Vec::new();
        for (rank, cand) in rl.candidates.iter().enumerate() {
            let opt = items(frame, "options")
                .iter()
                .find(|o| decision::key(o) == cand.key);
            let id = opt.map(decision::model).unwrap_or("").to_owned();
            let display_name = opt
                .map(decision::name)
                .filter(|n| !n.is_empty())
                .unwrap_or(cand.label.as_str())
                .to_owned();
            let pct = (cand.prob * 1000.0).round() / 10.0;
            insights.push(OptionInsight {
                key: cand.key.clone(),
                id,
                name: display_name,
                rank: Some(rank + 1),
                rl_prob: Some(pct),
                rl_delta_wr: cand.delta_wr,
                rl_delta_logit: cand.delta_logit,
                rl_banned: cand.banned,
                target_id: cand.target.clone(),
                ..Default::default()
            });
        }
        // Ensure every chosen key in a non-combat multi-select has an insight entry for badges.
        for chosen_key in &rl.choices {
            if !insights.iter().any(|i| &i.key == chosen_key) {
                let opt = items(frame, "options")
                    .iter()
                    .find(|o| decision::key(o) == chosen_key);
                let id = opt.map(decision::model).unwrap_or("").to_owned();
                let display_name = opt.map(decision::name).unwrap_or(chosen_key.as_str()).to_owned();
                insights.push(OptionInsight {
                    key: chosen_key.clone(),
                    id,
                    name: display_name,
                    ..Default::default()
                });
            }
        }

        let combat_plan = if screen == "combat" {
            // Surface ONLY the single next recommended action rather than a multi-step rollout
            // sequence, because RL re-evaluates immediately after every single card/potion play.
            let single_step = rl
                .choice
                .as_deref()
                .map(|choice_key| {
                    let target = rl.target.clone().unwrap_or_default();
                    let base_label = items(frame, "options")
                        .iter()
                        .find(|o| decision::key(o) == choice_key)
                        .map(decision::name)
                        .filter(|n| !n.is_empty())
                        .map(str::to_owned)
                        .or_else(|| {
                            rl.pv
                                .first()
                                .filter(|s| s.key == choice_key && !s.label.is_empty())
                                .map(|s| s.label.clone())
                        })
                        .or_else(|| {
                            rl.candidates
                                .iter()
                                .find(|c| c.key == choice_key && !c.label.is_empty())
                                .map(|c| c.label.clone())
                        })
                        .unwrap_or_else(|| choice_key.to_owned());
                    let label = if target.is_empty()
                        || base_label.contains("→")
                        || base_label.contains("->")
                    {
                        base_label
                    } else {
                        format!(
                            "{base_label} → {}",
                            combat::format_actor_label(frame, &target)
                        )
                    };
                    combat::CombatStep {
                        key: choice_key.to_owned(),
                        target,
                        label,
                        why: String::new(),
                    }
                })
                .or_else(|| {
                    rl.pv.first().map(|st| {
                        let label = if st.target.is_empty() {
                            st.label.clone()
                        } else {
                            format!(
                                "{} → {}",
                                st.label,
                                combat::format_actor_label(frame, &st.target)
                            )
                        };
                        combat::CombatStep {
                            key: st.key.clone(),
                            target: st.target.clone(),
                            label,
                            why: String::new(),
                        }
                    })
                });
            let steps: Vec<combat::CombatStep> = single_step.into_iter().collect();
            let alternative = rl
                .candidates
                .iter()
                .find(|c| !c.is_best)
                .map(|alt| {
                    let target = alt.target.clone().unwrap_or_default();
                    let label = if target.is_empty()
                        || alt.label.contains("→")
                        || alt.label.contains("->")
                    {
                        alt.label.clone()
                    } else {
                        format!(
                            "{} → {}",
                            alt.label,
                            combat::format_actor_label(frame, &target)
                        )
                    };
                    combat::CombatAlternative {
                        label: format!("{} ({:.0}%)", tr(en, "2순위", "#2"), alt.prob * 100.0),
                        reason: alt
                            .delta_wr
                            .map(|d| format!("{d:+.1}%p"))
                            .unwrap_or_else(|| format!("{:.0}%", alt.prob * 100.0)),
                        steps: vec![combat::CombatStep {
                            key: alt.key.clone(),
                            target,
                            label,
                            why: String::new(),
                        }],
                        outcome: None,
                    }
                });
            Some(combat::CombatPlan {
                steps,
                next: 0,
                outcome: None,
                alternative,
                is_local_lethal: rl.is_lethal,
                safety_warning: None,
                briefing: None,
            })
        } else {
            None
        };

        let mut routes = existing_stats
            .as_ref()
            .map(|a| a.routes.clone())
            .unwrap_or_default();
        if screen == "map" && !rl.route_nodes.is_empty() {
            if let Some(choice_key) = rl.choice.as_deref() {
                let graph = map::rooms(&frame["map"]);
                let damage = map::RoomDamage::from_context(&Value::Null, &frame["map"], &frame["run"]);
                let no_rest_heal = map::rest_heal_blocked(&frame["run"]);
                let path_ids: Vec<String> = rl
                    .route_nodes
                    .iter()
                    .map(|(c, r)| format!("{c},{r}"))
                    .collect();
                let uses_boots = items(frame, "options")
                    .iter()
                    .find(|o| decision::key(o) == choice_key)
                    .is_some_and(|o| o["usesBoots"] == true);
                let stats = map::compute_route_stats(
                    &graph,
                    &path_ids,
                    damage,
                    uses_boots,
                    no_rest_heal,
                );
                let rl_route = Route {
                    name: tr(en, "RL 추천 경로", "RL recommended route").into(),
                    option_key: choice_key.to_owned(),
                    nodes: rl.route_nodes.clone(),
                    stats,
                };
                routes.retain(|r| r.option_key != choice_key);
                routes.insert(0, rl_route);
            }
        }

        let title = if let Some(first) = combat_plan.as_ref().and_then(|p| p.steps.first()) {
            first.label.clone()
        } else if rl.is_lethal {
            tr(en, "이번 턴 처치 (RL)", "Lethal line (RL)").to_owned()
        } else {
            decision::screen_name(screen, en).to_owned()
        };

        let detail = if rl.choices.len() > 1 {
            let names: Vec<String> = rl
                .choices
                .iter()
                .map(|ck| {
                    items(frame, "options")
                        .iter()
                        .find(|o| decision::key(o) == ck)
                        .map(decision::name)
                        .filter(|n| !n.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| ck.clone())
                })
                .collect();
            let count = names.len();
            let joined = names.join(" + ");
            if en {
                format!(
                    "RL picks ({count}): {joined}. Press AI Explain for natural-language reasoning."
                )
            } else {
                format!(
                    "RL 추천 ({count}장): {joined}. 이유가 궁금하면 'AI 설명'을 누르세요."
                )
            }
        } else if let Some(first) = rl.candidates.first() {
            let pct = (first.prob * 100.0).round();
            if en {
                format!(
                    "RL recommendation: {} ({pct:.0}% confidence). Press AI Explain for natural-language reasoning.",
                    first.label
                )
            } else {
                format!(
                    "RL 추천: {} (신뢰도 {pct:.0}%). 이유가 궁금하면 'AI 설명'을 누르세요.",
                    first.label
                )
            }
        } else {
            String::new()
        };

        let advice = Advice {
            combat_plan,
            purchases: Vec::new(),
            title,
            detail,
            source,
            options: Vec::new(),
            choice: rl.choice.clone(),
            choices: rl.choices.clone(),
            routes,
            insights,
            meta: None,
            rl: Some(rl),
            explanation: None,
        };
        self.advice = Some(advice);
        if let Some(stats_prev) = existing_stats {
            self.merge_stats_preview(stats_prev);
        }
    }

    fn apply_explanation(&mut self, exp: AiExplanation) {
        let Some(advice) = self.advice.as_mut() else {
            return;
        };
        // Never overwrite RL's choice, target, or step order — attach natural-language prose only!
        if !exp.summary.is_empty() {
            advice.detail = exp.summary.clone();
        }
        if let Some(plan) = advice.combat_plan.as_mut() {
            for (step, note) in plan.steps.iter_mut().zip(exp.step_notes.iter()) {
                if !note.is_empty() {
                    step.why = note.clone();
                }
            }
            let mut contingencies = Vec::new();
            if !exp.alternative_note.is_empty() {
                contingencies.push(exp.alternative_note.clone());
            }
            if !exp.caveat.is_empty() {
                contingencies.push(exp.caveat.clone());
            }
            plan.briefing = Some(combat::CombatBriefing {
                headline: if exp.headline.is_empty() {
                    advice.title.clone()
                } else {
                    exp.headline.clone()
                },
                plan_style: "balanced".into(),
                focus: String::new(),
                summary: exp.summary.clone(),
                priority_target: String::new(),
                priority_target_name: String::new(),
                target_reason: String::new(),
                card_guides: Vec::new(),
                contingencies,
                opening_steps: plan.steps.clone(),
                opening_next: 0,
                opening_stale: false,
                needs_reassessment: false,
                drawn_since: 0,
                stale_hint: None,
            });
        }
        for (opt_key, reason) in &exp.option_notes {
            if let Some(ins) = advice.insights.iter_mut().find(|i| &i.key == opt_key) {
                ins.summary = reason.clone();
            }
        }
        advice.explanation = Some(exp);
    }

    fn apply_fallback_advice(&mut self, mut fallback: Advice) {
        let existing = self.advice.take();
        fallback.rl = existing.as_ref().and_then(|a| a.rl.clone());
        self.advice = Some(fallback);
        if let Some(prev) = existing {
            self.merge_stats_preview(prev);
        }
        if let (Some(frame), Some(advice)) = (&self.current, &self.advice) {
            if let Some(tracking) = ShopTracking::start(frame, advice) {
                self.shop_tracking = Some(tracking);
            }
            if let Some(tracking) = MultiSelectTracking::start(frame, advice) {
                self.multi_select_tracking = Some(tracking);
            }
        }
    }

    fn handle(&mut self, event: Event) {
        let current_rev = self.rev.load(Ordering::Acquire);
        let current_ex_rev = self.explain_rev.load(Ordering::Acquire);
        match event {
            Event::Rl(r, rec) => {
                if self.rl_in_flight_rev == Some(r) {
                    self.rl_in_flight_rev = None;
                }
                if r == current_rev {
                    self.apply_rl(rec);
                }
            }
            Event::SpireNetRl(key, rec) => {
                if self.spirenet_in_flight.as_ref() == Some(&key) {
                    self.spirenet_in_flight = None;
                    self.rl_in_flight_rev = None;
                }
                let is_supported = rec.coverage.is_supported();
                if is_supported {
                    self.spirenet_cache = Some((key.clone(), rec.clone()));
                } else {
                    self.spirenet_cache = None;
                }
                let matches_latest = self
                    .latest_spirenet_obs
                    .as_ref()
                    .is_some_and(|pkt| pkt.eval_key() == key);
                if matches_latest {
                    if is_supported {
                        self.ensure_spirenet_evaluated();
                    } else {
                        self.apply_rl(rec);
                    }
                } else {
                    self.ensure_spirenet_evaluated();
                }
            }
            Event::SpireNetLog(line) => {
                self.push_spirenet_log(line);
            }
            Event::SpireNetLogPath(path) => {
                self.spirenet_log_path = path;
            }
            Event::SpireNetStatus(st) => {
                if self.spirenet_downloading {
                    return;
                }
                let became_ready = matches!(st, SpireNetStatus::Ready { .. })
                    && !matches!(self.spirenet_status, SpireNetStatus::Ready { .. });
                self.spirenet_status = st;
                if became_ready {
                    self.spirenet_in_flight = None;
                    self.spirenet_cache = None;
                    self.refresh();
                }
            }
            Event::SpireNetDownloadProgress(ch, pct) => {
                self.spirenet_download_note = format!("{ch} {pct}%");
                self.spirenet_status = SpireNetStatus::Downloading {
                    character: ch,
                    progress_pct: pct,
                };
            }
            Event::SpireNetDownloadDone(res) => {
                self.spirenet_downloading = false;
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                match res {
                    Ok(_) => {
                        let msg = if self.settings.language == "en" {
                            "SpireNet v2.2 model download complete."
                        } else {
                            "SpireNet v2.2 모델 다운로드를 완료했습니다."
                        };
                        self.spirenet_download_note = msg.to_owned();
                        self.push_spirenet_log(format!("[download] {msg}"));
                        self.sync_spirenet_sidecar();
                        self.restart_spirenet();
                    }
                    Err(err) => {
                        self.push_spirenet_log(format!("[download] Failed: {err}"));
                        self.spirenet_download_note = err.clone();
                        self.spirenet_status = SpireNetStatus::Failed {
                            message: err,
                            log_path: None,
                        };
                    }
                }
            }
            Event::Stats(r, preview) if r == current_rev => {
                self.stats_pending = false;
                if let Some(stats_preview) = preview {
                    self.merge_stats_preview(stats_preview);
                }
            }
            Event::Explanation(r, fp, result) if r == current_ex_rev => {
                self.explain_pending = false;
                match result {
                    Ok(exp) => {
                        let matches_current = self
                            .advice
                            .as_ref()
                            .and_then(|a| a.rl.as_ref())
                            .is_some_and(|rl| rl.fingerprint == fp);
                        if matches_current {
                            if let Some(frame) = self.current.clone() {
                                self.store_explanation_cache(&frame, &exp);
                            }
                            self.apply_explanation(exp);
                        }
                        self.live_state = LiveState::Idle;
                    }
                    Err(e) => {
                        self.live_state = LiveState::Failed(e);
                    }
                }
            }
            Event::FallbackAdvice(r, result) if r == current_ex_rev => {
                self.explain_pending = false;
                match result {
                    Ok(fallback) => {
                        if let Some(frame) = self.current.clone() {
                            self.store_fallback_cache(&frame, &fallback);
                        }
                        self.apply_fallback_advice(fallback);
                        self.live_state = LiveState::Idle;
                    }
                    Err(e) => {
                        self.live_state = LiveState::Failed(e);
                    }
                }
            }
            Event::WeightProgress(net_id, pct) => {
                self.weight_status = WeightStatus::Downloading {
                    net_id,
                    progress_pct: pct,
                };
            }
            Event::WeightsUpdated(result) => {
                self.weight_sync_running = false;
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                match result {
                    Ok(outcome) => {
                        self.weight_paths = outcome.paths.clone();
                        self.weight_status = WeightStatus::Ready {
                            installed_nets: outcome.paths.installed_ids(),
                            manifest_tag: outcome.paths.manifest_tag.clone(),
                        };
                        if !outcome.updated.is_empty() {
                            let _ = self.rl_tx.send(RlJob::ReloadWeights(outcome.paths));
                            self.refresh();
                        }
                    }
                    Err(err) => {
                        self.weight_status = WeightStatus::Failed(err);
                    }
                }
            }
            Event::Models(version, result) => {
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                if self.models_version == version {
                    match result {
                        Ok(m) => {
                            self.models = m;
                            let msg = format!(
                                "{} {}",
                                self.models.len(),
                                tr(self.settings.language == "en", "개 모델", "models")
                            );
                            self.status = msg.clone();
                            self.profile_connection = ProfileConnection::Finished(Ok(msg));
                        }
                        Err(e) => {
                            self.status = e.clone();
                            self.profile_connection = ProfileConnection::Finished(Err(e));
                        }
                    }
                }
            }
            Event::Test(version, result) => {
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                if self.test_version == version {
                    match result {
                        Ok(()) => {
                            let msg: String = tr(
                                self.settings.language == "en",
                                "연결 성공",
                                "Connected",
                            )
                            .into();
                            self.status = msg.clone();
                            self.profile_connection = ProfileConnection::Finished(Ok(msg));
                        }
                        Err(e) => {
                            self.status = e.clone();
                            self.profile_connection = ProfileConnection::Finished(Err(e));
                        }
                    }
                }
            }
            Event::CodexTest(version, result) => {
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                if self.codex_test_version == version {
                    self.codex_connection = CodexConnection::Finished(result);
                }
            }
            Event::TierImport(version, result) => {
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                if self.tier_import_version == version {
                    let en = self.settings.language == "en";
                    self.tier_import = TierImportState::Finished(match result {
                        Ok((pack, report)) => match self.persist_and_activate_pack(pack) {
                            Ok(summary) => {
                                let mut msg = if en {
                                    format!(
                                        "Loaded '{}' ({} cards matched)",
                                        summary.name, report.matched
                                    )
                                } else {
                                    format!(
                                        "'{}' 불러옴 ({}장 매칭)",
                                        summary.name, report.matched
                                    )
                                };
                                if !report.unmatched.is_empty() {
                                    msg.push_str(&if en {
                                        format!(" · {} unmatched", report.unmatched.len())
                                    } else {
                                        format!(" · 미인식 {}건", report.unmatched.len())
                                    });
                                }
                                Ok(msg)
                            }
                            Err(e) => Err(e),
                        },
                        Err(e) => Err(e),
                    });
                }
            }
            _ => {}
        }
    }

    fn credentials(&self, id: &str) -> Result<(Profile, String), String> {
        if self.offline {
            return Err("Network is disabled in replay".into());
        }
        let p = self.settings.profile(id)?.clone();
        let key = settings::read_key(&self.dir, &p)?;
        if key.is_empty() {
            return Err("API key unavailable".into());
        }
        Ok((p, key))
    }

    pub fn clear_profile_test(&mut self) {
        self.test_version += 1;
        self.models_version += 1;
        self.profile_connection = ProfileConnection::Idle;
    }

    fn draft_credentials(&self, p: &Profile, entered: &str) -> Result<(Profile, String), String> {
        if self.offline {
            return Err("Network is disabled in replay".into());
        }
        p.validate()?;
        let key = if entered.trim().is_empty() {
            settings::read_key(&self.dir, p)?
        } else {
            entered.trim().to_owned()
        };
        if !settings::valid_key_format(&key) {
            return Err("Invalid API key".into());
        }
        Ok((p.clone(), key))
    }

    pub fn test_draft(&mut self, draft: &Profile, entered: &str) -> Result<(), String> {
        self.status.clear();
        let (p, key) = match self.draft_credentials(draft, entered) {
            Ok(creds) => creds,
            Err(err) => {
                self.profile_connection = ProfileConnection::Finished(Err(err.clone()));
                return Err(err);
            }
        };
        let tx = self.tx.clone();
        self.test_version += 1;
        let version = self.test_version;
        self.extra_jobs += 1;
        self.profile_connection = ProfileConnection::Testing;
        thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                remote::client().and_then(|h| remote::test(&h, &p, &key))
            }))
            .unwrap_or_else(|_| Err("Profile test worker panicked".into()));
            let _ = tx.send(Event::Test(version, r));
        });
        Ok(())
    }

    pub fn list_draft(&mut self, draft: &Profile, entered: &str) -> Result<(), String> {
        self.status.clear();
        let (p, key) = match self.draft_credentials(draft, entered) {
            Ok(creds) => creds,
            Err(err) => {
                self.profile_connection = ProfileConnection::Finished(Err(err.clone()));
                return Err(err);
            }
        };
        let tx = self.tx.clone();
        self.models_version += 1;
        let version = self.models_version;
        self.extra_jobs += 1;
        self.models.clear();
        self.profile_connection = ProfileConnection::FetchingModels;
        thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                remote::client().and_then(|h| remote::models(&h, &p, &key))
            }))
            .unwrap_or_else(|_| Err("Model list worker panicked".into()));
            let _ = tx.send(Event::Models(version, r));
        });
        Ok(())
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
