mod card_tier;
mod catalog;
mod combat;
mod decision;
mod map;
mod remote;
mod reward;
mod settings;
mod strategy;
mod tier_pack;
mod trackers;
mod triggers;
mod types;
mod workers;

pub(crate) fn analyze_combat(frame: &Value, en: bool) -> combat::TacticalAnalysis {
    combat::analyze(&decision::semantic(frame), en)
}
pub(crate) use decision::{plain, screen_name, tr};
pub(crate) use map::entry_label_in_context as map_entry_label_in_context;
pub(crate) use settings::atomic_write;
pub use settings::{AutoMode, CodexBracket, Profile, Settings, TierDisplayMode, PROVIDERS};
pub use tier_pack::{sample_template as sample_tier_pack_template, ImportReport, TierPackSummary};
pub use types::{
    Advice, CodexConnection, CodexMeta, LiveState, OptionInsight, ProfileConnection, Purchase,
    Route, RouteStats, TierImportState,
};

use decision::{items, s};
use serde_json::Value;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use trackers::{local_map_preview, AdviceCacheKey, BriefingAnchor, MapTracking, ShopTracking, ADVICE_CACHE_LIMIT};
use workers::{strategy_worker, worker, Event, JobQueue, LiveJob, MapReviewJob, StrategyJob};

const PREFS: &str = "native-settings-v1.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum MapJobMode {
    #[default]
    Full,
    Review,
    ForceReplan,
}

pub struct Coach {
    pub settings: Settings,
    pub advice: Option<Advice>,
    pub live_state: LiveState,
    pub combat_focus: String,
    tracking: Option<combat::Tracking>,
    briefing_anchor: Option<BriefingAnchor>,
    pending_combat_frame: Option<Value>,
    /// Suppress automatic L1 calls for the rest of this player turn after an explicit Cancel or API failure.
    combat_auto_suppressed_turn: Option<(String, u64, i64)>,
    /// Automatic briefings spent in the current player turn.
    turn_budget: triggers::TurnBudget,
    strategy: strategy::StrategyTracker,
    strategy_rev: Arc<AtomicU64>,
    strategy_queue: JobQueue<StrategyJob>,
    shop_tracking: Option<ShopTracking>,
    map_tracking: Option<MapTracking>,
    map_job_mode: MapJobMode,
    map_review_pending: bool,
    map_replan_reason: Option<String>,
    advice_cache: VecDeque<(AdviceCacheKey, Advice)>,
    pub status: String,
    pub codex_connection: CodexConnection,
    pub tier_import: TierImportState,
    pub profile_connection: ProfileConnection,
    pub models: Vec<String>,
    tier_packs: Vec<TierPackSummary>,
    active_pack_cache: Option<tier_pack::TierPack>,
    dir: PathBuf,
    current: Option<Value>,
    rev: Arc<AtomicU64>,
    queue: JobQueue<LiveJob>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    due: Option<Instant>,
    /// The job at `due` fetches public statistics only, never the model.
    stats_only: bool,
    live_pending: bool,
    offline: bool,
    extra_jobs: usize,
    models_version: u64,
    test_version: u64,
    codex_test_version: u64,
    tier_import_version: u64,
    protected_storage: bool,
    key_presence_cache: std::cell::RefCell<std::collections::HashMap<String, bool>>,
}
impl Drop for Coach {
    fn drop(&mut self) {
        self.rev.fetch_add(1, Ordering::Release);
        self.strategy_rev.fetch_add(1, Ordering::Release);
    }
}
impl Coach {
    pub fn open(dir: PathBuf) -> Self {
        let rev = Arc::new(AtomicU64::new(0));
        let (tx, rx) = mpsc::channel();
        let queue = worker(rev.clone(), tx.clone(), || {
            (remote::Codex::default(), remote::client())
        });
        let strategy_rev = Arc::new(AtomicU64::new(0));
        let strategy_queue = strategy_worker(strategy_rev.clone(), tx.clone(), remote::client);
        let mut obj = Self {
            settings: Settings::default(),
            advice: None,
            live_state: LiveState::Idle,
            combat_focus: "balanced".into(),
            tracking: None,
            briefing_anchor: None,
            pending_combat_frame: None,
            combat_auto_suppressed_turn: None,
            turn_budget: triggers::TurnBudget::default(),
            strategy: strategy::StrategyTracker::default(),
            strategy_rev,
            strategy_queue,
            shop_tracking: None,
            map_tracking: None,
            map_job_mode: MapJobMode::Full,
            map_review_pending: false,
            map_replan_reason: None,
            advice_cache: VecDeque::new(),
            status: String::new(),
            codex_connection: CodexConnection::Idle,
            tier_import: TierImportState::Idle,
            profile_connection: ProfileConnection::Idle,
            models: vec![],
            tier_packs: vec![],
            active_pack_cache: None,
            dir,
            current: None,
            rev,
            queue,
            tx,
            rx,
            due: None,
            stats_only: false,
            live_pending: false,
            offline: false,
            extra_jobs: 0,
            models_version: 0,
            test_version: 0,
            codex_test_version: 0,
            tier_import_version: 0,
            protected_storage: false,
            key_presence_cache: std::cell::RefCell::new(std::collections::HashMap::new()),
        };
        if let Err(err) = obj.load() {
            obj.status = err;
            obj.protected_storage = true;
        }
        obj.reload_tier_packs();
        obj
    }
    fn load(&mut self) -> Result<(), String> {
        let prefs = settings::json_file(&self.dir.join(PREFS))?;
        if let Some(v) = prefs {
            let settings: Settings = serde_json::from_value(v).map_err(|e| e.to_string())?;
            settings.validate()?;
            self.settings = settings;
        } else if ["spiresmith-guide.json", "config.json"]
            .iter()
            .any(|file| self.dir.join(file).is_file())
        {
            let existing = self.dir.clone();
            self.import_legacy(&existing)?;
        } else if self.dir == crate::platform::game::default_data_dir() {
            let legacy = crate::platform::game::legacy_data_dir();
            if [PREFS, "spiresmith-guide.json", "config.json"]
                .iter()
                .any(|file| legacy.join(file).is_file())
            {
                self.import_legacy(&legacy)?;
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
                let s: Settings = serde_json::from_value(v).map_err(|e| e.to_string())?;
                s.validate()?;
                Some(s)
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
                        return Err("Previous Spiresmith / Spirepilot settings were not found".into());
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
        // Publishing prefs last also acts as a migration marker. Re-running a partial import is safe.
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
        let live = proposed.profile(&proposed.live_profile)?;
        let change = if let Some(key) = key {
            let p = proposed.profile(edited_id)?;
            Some((p, key.trim(), settings::optional_key(&self.dir, p)?))
        } else {
            None
        };
        let has_live_key = match &change {
            Some((p, k, _)) if p.key_name() == live.key_name() => !k.is_empty(),
            _ if proposed.ai_enabled => self.profile_has_key(live),
            _ => true,
        };
        if proposed.ai_enabled && !has_live_key {
            return Err("An API key is required for live AI".into());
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
        self.key_presence_cache.borrow_mut().clear();
        let old_live = self.settings.profile(&self.settings.live_profile).ok().cloned();
        let new_live = proposed.profile(&proposed.live_profile).ok().cloned();
        let key_changed = change.is_some();
        let strategy_changed = self.settings.ai_enabled != proposed.ai_enabled
            || self.settings.language != proposed.language
            || self.settings.analysis_profile != proposed.analysis_profile
            || self.settings.auto_strategy != proposed.auto_strategy
            || self.settings.auto_combat_budget != proposed.auto_combat_budget
            || self.settings.analysis() != proposed.analysis()
            || proposed.combat_auto_mode == AutoMode::Off
            || key_changed;
        let tier_changed = self.settings.codex_bracket != proposed.codex_bracket
            || self.settings.active_tier_pack != proposed.active_tier_pack
            || self.settings.tier_display != proposed.tier_display;
        let model_changed = strategy_changed
            || tier_changed
            || self.settings.show_guide != proposed.show_guide
            || self.settings.live_profile != proposed.live_profile
            || self.settings.combat_auto_mode != proposed.combat_auto_mode
            || self.settings.combat_auto_continue != proposed.combat_auto_continue
            || self.settings.decisions_use_analysis != proposed.decisions_use_analysis
            || self.settings.auto_reanalyze_allies != proposed.auto_reanalyze_allies
            || self.settings.auto_turn_budget != proposed.auto_turn_budget
            || old_live != new_live;
        self.settings = proposed;
        if tier_changed {
            self.reload_tier_packs();
        }
        if model_changed {
            if key_changed || tier_changed {
                self.advice_cache.clear();
            }
            if strategy_changed {
                self.map_tracking = None;
            }
            self.refresh_inner(strategy_changed);
        }
        Ok(())
    }
    /// Persist a new combat automation mode (the HUD's quick toggle).
    pub fn set_combat_auto_mode(&mut self, mode: AutoMode) -> Result<(), String> {
        let mut proposed = self.settings.clone();
        proposed.combat_auto_mode = mode;
        let live = proposed.live_profile.clone();
        self.apply_settings(proposed, &live, None)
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
    /// Store or, with an empty key, delete a provider's shared key.
    pub fn set_provider_key(&mut self, provider: &str, key: &str) -> Result<(), String> {
        settings::write_provider_key(&self.dir, provider, key)?;
        self.key_presence_cache.borrow_mut().clear();
        self.advice_cache.clear();
        self.refresh();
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
        self.key_presence_cache.borrow_mut().clear();
        self.advice_cache.clear();
        self.refresh();
        Ok(())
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
        self.key_presence_cache.borrow_mut().clear();
        self.advice_cache.clear();
        self.refresh();
        self.test_codex_connection("");
        Ok(())
    }
    pub fn remove_codex_key(&mut self) -> Result<(), String> {
        settings::write_codex_key(&self.dir, "")?;
        self.key_presence_cache.borrow_mut().clear();
        self.clear_codex_test();
        self.advice_cache.clear();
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
    fn persist_and_activate_pack(&mut self, pack: tier_pack::TierPack) -> Result<TierPackSummary, String> {
        tier_pack::save_pack(&self.dir, &pack)?;
        let summary = pack.summary();
        let mut proposed = self.settings.clone();
        proposed.active_tier_pack = pack.id.clone();
        if proposed.tier_display == TierDisplayMode::CodexOnly {
            proposed.tier_display = TierDisplayMode::Both;
        }
        let live = proposed.live_profile.clone();
        self.reload_tier_packs();
        self.apply_settings(proposed, &live, None)?;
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
            let live = proposed.live_profile.clone();
            self.apply_settings(proposed, &live, None)?;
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
        self.tracking = None;
        self.briefing_anchor = None;
        self.pending_combat_frame = None;
        self.combat_auto_suppressed_turn = None;
        self.shop_tracking = None;
        self.map_tracking = None;
        self.map_job_mode = MapJobMode::Full;
        self.map_review_pending = false;
        self.map_replan_reason = None;
        self.strategy.reset();
        self.rev.fetch_add(1, Ordering::Release);
        self.strategy_rev.fetch_add(1, Ordering::Release);
        self.due = None;
        self.live_pending = false;
    }
    fn cache_key(&self, current: &Value) -> Option<AdviceCacheKey> {
        let screen = s(current, "screen");
        if screen == "combat" {
            return None;
        }
        let profile_id = if screen == "map" {
            self.settings.map_planner_profile_id()
        } else {
            self.settings.decision_profile_id()
        };
        let profile = self
            .settings
            .profile(profile_id)
            .or_else(|_| self.settings.profile(&self.settings.live_profile))
            .ok()?;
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
    fn cached_advice(&mut self, current: &Value) -> Option<Advice> {
        let key = self.cache_key(current)?;
        let pos = self.advice_cache.iter().position(|(k, _)| k == &key)?;
        let entry = self.advice_cache.remove(pos)?;
        let advice = entry.1.clone();
        self.advice_cache.push_back(entry);
        Some(advice)
    }
    fn store_cache(&mut self, current: &Value, advice: &Advice) {
        let Some(key) = self.cache_key(current) else {
            return;
        };
        if let Some(pos) = self.advice_cache.iter().position(|(k, _)| k == &key) {
            self.advice_cache.remove(pos);
        }
        if self.advice_cache.len() >= ADVICE_CACHE_LIMIT {
            self.advice_cache.pop_front();
        }
        self.advice_cache.push_back((key, advice.clone()));
    }
    fn combat_turn_id(frame: &Value) -> Option<(String, u64, i64)> {
        if s(frame, "screen") != "combat" {
            return None;
        }
        Some((
            s(frame, "session").to_owned(),
            frame["combatTurn"]["combatId"].as_u64()?,
            decision::number(&frame["run"], "turn")?,
        ))
    }

    fn refresh(&mut self) {
        self.refresh_inner(true);
    }

    fn refresh_inner(&mut self, reset_strategy: bool) {
        self.models.clear();
        self.combat_auto_suppressed_turn = None;
        if reset_strategy {
            self.strategy.reset();
            self.strategy_rev.fetch_add(1, Ordering::Release);
        }
        if let Some(current) = self.current.take() {
            let reobserve = reset_strategy && s(&current, "screen") == "combat";
            let strategy_due = if reobserve {
                self.strategy.observe(&current)
            } else {
                None
            };
            self.activate(current);
            if strategy_due.is_some() {
                self.request_strategy(true);
            }
        } else {
            self.rev.fetch_add(1, Ordering::Release);
        }
    }
    pub fn scene_revision(&self) -> u64 {
        self.rev.load(Ordering::Acquire)
    }
    fn is_combat_pause(frame: &Value) -> bool {
        let screen = s(frame, "screen");
        screen != "combat"
            && (screen == "idle"
                || frame["inCombat"] == true
                || (screen == "map" && items(frame, "options").is_empty()))
    }

    pub fn update(&mut self, frame: &Value) {
        if frame["connected"] == false {
            self.clear();
            return;
        }
        let current = decision::semantic(frame);
        if self.current.as_ref() == Some(&current) {
            return;
        }
        let en = self.settings.language == "en";
        let strategy_due = self.strategy.observe(&current);
        if let Some((_, new_combat)) = &strategy_due {
            self.strategy_rev.fetch_add(1, Ordering::Release);
            if *new_combat {
                // Co-op focus is the sensible default with teammates; it means nothing solo.
                let coop = triggers::has_teammates(&current);
                if coop && self.combat_focus == "balanced" {
                    self.combat_focus = "coop".into();
                } else if !coop && self.combat_focus == "coop" {
                    self.combat_focus = "balanced".into();
                }
            }
        }
        self.update_scene(current, en);
        if strategy_due.is_some() {
            self.request_strategy(true);
        }
    }
    fn update_scene(&mut self, current: Value, en: bool) {

        // 1. Returning from a brief pile/deck/map/pause peek to the exact same combat turn restores the briefing.
        if self
            .briefing_anchor
            .as_ref()
            .is_some_and(|anchor| anchor.matches(&current))
            && self
                .current
                .as_ref()
                .is_none_or(|prev| !combat::same_combat_turn(prev, &current))
        {
            self.current = Some(current);
            if self.live_state != LiveState::Waiting {
                self.due = None;
                self.live_state = LiveState::Idle;
            }
            self.refresh_turn_briefing(en);
            return;
        }

        // 2. Within the same player combat turn: keep in-flight AI requests and Layer 2 briefings alive
        //    across ally card plays, enemy HP changes, out-of-order self plays, and draws!
        if self
            .current
            .as_ref()
            .is_some_and(|prev| combat::same_combat_turn(prev, &current))
            && self.tracking.is_none()
        {
            if self.briefing_anchor.as_ref().is_some_and(|a| a.matches(&current)) {
                self.current = Some(current);
                self.refresh_turn_briefing(en);
                return;
            }
            if self.live_state == LiveState::Waiting {
                self.current = Some(current);
                return;
            }
            if matches!(self.live_state, LiveState::CombatReady | LiveState::Failed(_)) {
                self.current = Some(current);
                return;
            }
        }

        let preserve_briefing =
            self.briefing_anchor.is_some() && Self::is_combat_pause(&current);
        let saved_briefing = if preserve_briefing {
            self.briefing_anchor.take()
        } else {
            None
        };

        let prev_advice = self.advice.clone();
        let mut tracking = self.tracking.take();
        let progress = tracking.as_mut().map(|t| t.observe(&current));
        let mut shop_tracking = self.shop_tracking.take();
        let shop_progress = shop_tracking.as_mut().and_then(|t| t.observe(&current));
        let shop_active = shop_progress.is_some();
        let shop_advice = shop_progress.flatten();
        if let Some(advice) = shop_advice {
            self.store_cache(&current, &advice);
            self.activate(current);
            self.due = None;
            self.live_state = LiveState::Idle;
            self.advice = Some(advice);
            self.shop_tracking = shop_tracking;
            return;
        }
        self.activate(current);
        if let Some(anchor) = saved_briefing {
            self.briefing_anchor = Some(anchor);
        }
        if shop_active {
            self.shop_tracking = shop_tracking;
        }
        match progress {
            Some(combat::Progress::Show(advice)) => {
                self.due = None;
                self.live_state = LiveState::Idle;
                self.advice = Some(advice);
                self.tracking = tracking;
            }
            Some(combat::Progress::Resolving) => {
                self.due = None;
                self.live_state = LiveState::Idle;
                self.advice = prev_advice;
                self.tracking = tracking;
            }
            Some(combat::Progress::Paused) => {
                self.tracking = tracking;
            }
            Some(combat::Progress::DrawInterrupted) => {
                if self.settings.combat_auto_continue
                    && self.settings.combat_auto_mode != AutoMode::Off
                    && self.live_state == LiveState::CombatReady
                    && self.claim_turn_budget()
                {
                    self.due = Some(Instant::now() + Duration::from_millis(300));
                    self.stats_only = false;
                    self.live_state = LiveState::Waiting;
                }
            }
            _ => {}
        }
    }
    fn refresh_turn_briefing(&mut self, en: bool) {
        let (Some(frame), Some(anchor)) = (&self.current, &mut self.briefing_anchor) else {
            return;
        };
        let current_turn = &frame["combatTurn"];
        let now_int = current_turn["interruptions"].as_u64().unwrap_or(0);
        let local_draw = now_int > anchor.local_interruptions;
        if current_turn["ready"] == true {
            anchor.local_interruptions = now_int;
        }
        let advice = anchor.reconciled(frame, en, &self.strategy);
        let mut reason = advice
            .combat_plan
            .as_ref()
            .and_then(|p| p.briefing.as_ref())
            .and_then(|b| {
                triggers::classify(
                    &self.settings,
                    frame,
                    b,
                    anchor.had_priority_target,
                    anchor.baseline_incoming,
                    combat::analyze(frame, en).incoming_damage,
                    local_draw,
                )
            });
        let original = &anchor.request_frame["combatTurn"];
        if reason == Some(triggers::Reason::ChangedPlan)
            && !self.settings.auto_reanalyze_allies
            && current_turn["allyPlays"].as_u64().unwrap_or(0)
                > original["allyPlays"].as_u64().unwrap_or(0)
            && current_turn["plays"] == original["plays"]
        {
            reason = None;
        }
        self.advice = Some(advice);
        self.schedule_rebrief(reason);
    }

    /// Spend one automatic briefing from the current player turn's budget.
    fn claim_turn_budget(&mut self) -> bool {
        let Some(frame) = self.current.as_ref() else {
            return false;
        };
        self.turn_budget.claim(frame, self.settings.auto_turn_budget)
    }
    /// Queue an automatic re-brief once the board settles. Further board changes while one is
    /// queued push it back, so a burst of ally plays costs a single call.
    fn schedule_rebrief(&mut self, reason: Option<triggers::Reason>) {
        let Some(frame) = self.current.as_ref() else {
            return;
        };
        let delay = triggers::settle_delay(frame);
        let ready = frame["combatTurn"]["ready"] == true;
        if self.live_state == LiveState::Waiting {
            if !self.live_pending && self.due.is_some() && !self.stats_only {
                self.due = Some(Instant::now() + delay);
            }
            return;
        }
        let Some(reason) = reason else {
            return;
        };
        if !ready || !self.has_live_ai() || !self.claim_turn_budget() {
            return;
        }
        let delay = match reason {
            triggers::Reason::Draw => Duration::from_millis(300),
            _ => delay,
        };
        self.due = Some(Instant::now() + delay);
        self.stats_only = false;
        self.live_state = LiveState::Waiting;
    }
    /// Ask the analysis profile for the current combat's strategy if none is held or in flight.
    /// `automatic` requests also need an automatic combat mode; manual ones only need AI enabled.
    fn request_strategy(&mut self, automatic: bool) {
        let mode = self.settings.combat_auto_mode;
        if mode == AutoMode::Off
            || (automatic && !mode.automatic())
            || !self.settings.ai_enabled
            || !self.settings.auto_strategy
            || !self.strategy.needs_request()
        {
            return;
        }
        let (Some(frame), Some(key)) = (self.current.clone(), self.strategy.key().cloned()) else {
            return;
        };
        let Some(id) = self.settings.analysis().map(|p| p.id.clone()) else {
            return;
        };
        let Ok((profile, secret)) = self.credentials(&id) else {
            return;
        };
        if !self.strategy.claim(self.settings.auto_combat_budget) {
            return;
        }
        let submitted = self.strategy_queue.submit(StrategyJob {
            rev: self.strategy_rev.load(Ordering::Acquire),
            key,
            input: frame,
            profile,
            secret,
            en: self.settings.language == "en",
        });
        if !submitted {
            self.strategy.pending = false;
        }
    }
    /// Whether the analysis profile is still planning the current combat.
    pub fn strategy_pending(&self) -> bool {
        self.strategy.pending
    }
    /// Whether the fast AI is currently checking in the background if the tracked map plan needs replanning.
    pub fn map_review_pending(&self) -> bool {
        self.map_review_pending
    }
    /// Short reason why the map route is being re-planned, when triggered by the fast AI or the player.
    pub fn map_replan_reason(&self) -> Option<&str> {
        self.map_replan_reason.as_deref()
    }
    fn has_live_ai(&self) -> bool {
        self.settings.ai_enabled
            && self
                .settings
                .profile(&self.settings.live_profile)
                .is_ok_and(|p| self.profile_has_key(p))
    }
    fn activate(&mut self, current: Value) {
        self.tracking = None;
        self.briefing_anchor = None;
        self.pending_combat_frame = None;
        self.shop_tracking = None;
        self.map_job_mode = MapJobMode::Full;
        self.map_review_pending = false;
        self.map_replan_reason = None;
        if self.map_tracking.as_ref().is_some_and(|mt| !mt.matches(&current)) {
            self.map_tracking = None;
        }
        self.rev.fetch_add(1, Ordering::Release);
        self.due = None;
        self.live_pending = false;
        self.advice = None;
        self.live_state = LiveState::Idle;
        let en = self.settings.language == "en";
        let screen = s(&current, "screen");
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
        ) && !items(&current, "options").is_empty();
        let legal_options: Vec<_> = items(&current, "options")
            .iter()
            .filter(|o| decision::legal(o, &current["run"], screen))
            .collect();
        let can_choose = !legal_options.is_empty();
        let trivial_choice = match screen {
            "shop" => legal_options
                .iter()
                .all(|o| matches!(s(o, "kind"), "leave" | "pass")),
            "reward" => {
                legal_options.len() == 1
                    && (s(legal_options[0], "kind") == "skip"
                        || decision::model(legal_options[0]).eq_ignore_ascii_case("skip"))
            }
            "map" | "rest" | "event" | "ancient" | "upgrade" | "selection" => {
                legal_options.len() <= 1
            }
            _ => false,
        };
        let combat = screen == "combat";
        let turn = &current["combatTurn"];
        let in_combat_menu = !combat && current["inCombat"].as_bool().unwrap_or_else(|| {
            matches!(screen, "selection" | "reward" | "upgrade")
                && decision::number(&current["run"], "turn").is_some_and(|n| n > 0)
        });
        // Leaving combat completely cancels any in-flight strategy and clears cached combat strategy.
        if !combat && !Self::is_combat_pause(&current) && !in_combat_menu {
            if self.strategy.key().is_some() || self.strategy.pending || self.strategy.strategy.is_some() {
                self.strategy.reset();
                self.strategy_rev.fetch_add(1, Ordering::Release);
            }
            self.combat_auto_suppressed_turn = None;
        }
        let actionable = !combat
            || turn.is_null()
            || (turn["ready"] == true && turn["playerTurn"] == true);
        self.current = Some(current);
        if !self.settings.show_guide {
            return;
        }
        // Peeking at the map (IsTravelEnabled == false -> empty options): keep showing the tracked act route!
        if is_map && !is_decision {
            if let (Some(mt), Some(frame)) = (&self.map_tracking, &self.current) {
                self.advice = mt.preview_advice(frame, en, true);
            }
            return;
        }
        if !is_decision || self.offline || in_combat_menu {
            if is_map && self.offline {
                if let Some(frame) = &self.current {
                    self.advice = self
                        .map_tracking
                        .as_ref()
                        .and_then(|mt| mt.preview_advice(frame, en, true))
                        .or_else(|| local_map_preview(frame, en));
                }
            }
            return;
        }
        if !actionable || !can_choose || trivial_choice {
            if is_map && trivial_choice {
                if let Some(frame) = &self.current {
                    self.advice = self
                        .map_tracking
                        .as_ref()
                        .and_then(|mt| mt.preview_advice(frame, en, true))
                        .or_else(|| local_map_preview(frame, en));
                }
            }
            // Forced single-option screens carry statistics without needing an AI call.
            if trivial_choice && !combat {
                self.schedule_stats();
            }
            return;
        }
        if combat {
            let Some(current_ref) = self.current.as_ref() else {
                return;
            };
            let tactics = combat::analyze(current_ref, en);
            // Layer 1 local lethal is surfaced continuously via hud::combatTactics (0ms)
            // without hijacking the turn or blocking AI briefing / details.
            if !self.settings.ai_enabled {
                self.live_state = LiveState::NeedsSetup;
                self.schedule_stats();
            } else if self.settings.combat_auto_mode == AutoMode::Off {
                self.live_state = LiveState::Idle;
                self.schedule_stats();
            } else if self.has_live_ai() {
                let suppressed = self.combat_auto_suppressed_turn.is_some()
                    && self.combat_auto_suppressed_turn == Self::combat_turn_id(current_ref);
                let wants = !suppressed
                    && match self.settings.combat_auto_mode {
                        AutoMode::Always => true,
                        AutoMode::Danger => combat::is_dangerous_turn(current_ref, &tactics),
                        _ => false,
                    };
                if wants && self.claim_turn_budget() {
                    self.due = Some(Instant::now() + Duration::from_millis(350));
                    self.stats_only = false;
                    self.live_state = LiveState::Waiting;
                } else {
                    self.live_state = LiveState::CombatReady;
                    // Encounter statistics show before the player asks for a briefing.
                    self.schedule_stats();
                }
            } else {
                self.live_state = LiveState::NeedsSetup;
                self.schedule_stats();
            }
        } else if !self.settings.ai_enabled {
            self.live_state = LiveState::NeedsSetup;
            if is_map {
                if let Some(frame) = &self.current {
                    self.advice = self
                        .map_tracking
                        .as_ref()
                        .and_then(|mt| mt.preview_advice(frame, en, false))
                        .or_else(|| local_map_preview(frame, en));
                }
            }
            // Public statistics need no AI profile.
            self.schedule_stats();
        } else if let Some(cached) = self.current.clone().and_then(|c| self.cached_advice(&c)) {
            self.shop_tracking = self
                .current
                .as_ref()
                .and_then(|frame| ShopTracking::start(frame, &cached));
            if self.map_tracking.is_none() {
                if let Some(mt) = self
                    .current
                    .as_ref()
                    .and_then(|frame| MapTracking::from_advice(frame, &cached))
                {
                    self.map_tracking = Some(mt);
                }
            }
            self.advice = Some(cached);
            self.live_state = LiveState::Idle;
        } else if is_map {
            // On a branching map node:
            // - If still on the tracked act route and fast AI is ready, show the kept route immediately
            //   (0ms, non-blocking) and run a lightweight fast-AI gatekeeper in the background.
            // - Otherwise (first floor of act or diverged off-route), go straight to the slow map planner.
            let kept = self
                .current
                .as_ref()
                .and_then(|frame| self.map_tracking.as_ref()?.preview_advice(frame, en, true));
            if let Some(kept_advice) = kept.filter(|_| self.has_live_ai()) {
                self.advice = Some(kept_advice);
                self.live_state = LiveState::Idle;
                self.map_job_mode = MapJobMode::Review;
                self.map_review_pending = true;
                self.due = Some(Instant::now() + Duration::from_millis(80));
                self.stats_only = false;
            } else {
                if let Some(frame) = &self.current {
                    self.advice = local_map_preview(frame, en);
                }
                self.map_job_mode = MapJobMode::Full;
                self.due = Some(Instant::now() + Duration::from_millis(150));
                self.stats_only = false;
                self.live_state = LiveState::Waiting;
            }
        } else {
            self.due = Some(Instant::now() + Duration::from_millis(350));
            self.stats_only = false;
            self.live_state = LiveState::Waiting;
        }
    }
    fn schedule_stats(&mut self) {
        self.due = Some(Instant::now() + Duration::from_millis(350));
        self.stats_only = true;
    }
    pub fn request_combat(&mut self) {
        self.request_combat_with_focus(None, false);
    }
    pub fn request_combat_with_focus(&mut self, focus: Option<&str>, force: bool) {
        if let Some(f) = focus {
            self.combat_focus = combat::normalize_focus(f).to_owned();
        }
        let is_combat_turn = self.current.as_ref().is_some_and(|frame| {
            s(frame, "screen") == "combat" && frame["combatTurn"]["playerTurn"] != false
        });
        if !is_combat_turn
            || !self.has_live_ai()
            || self.settings.combat_auto_mode == AutoMode::Off
        {
            return;
        }
        self.combat_auto_suppressed_turn = None;
        self.request_strategy(false);
        let local_lethal = self
            .advice
            .as_ref()
            .and_then(|a| a.combat_plan.as_ref())
            .is_some_and(|p| p.is_local_lethal);
        let allowed = force
            || self.live_state == LiveState::CombatReady
            || matches!(self.live_state, LiveState::Failed(_))
            || local_lethal;
        if !allowed {
            return;
        }
        if force && (self.live_state == LiveState::Waiting || self.live_pending) {
            self.rev.fetch_add(1, Ordering::Release);
            self.live_pending = false;
        }
        self.tracking = None;
        self.due = Some(Instant::now());
        self.stats_only = false;
        self.live_state = LiveState::Waiting;
    }
    pub fn cancel_combat(&mut self) {
        if self.live_state != LiveState::Waiting && !self.live_pending {
            return;
        }
        self.rev.fetch_add(1, Ordering::Release);
        self.due = None;
        self.live_pending = false;
        self.pending_combat_frame = None;
        let en = self.settings.language == "en";
        if let (Some(anchor), Some(frame)) = (&self.briefing_anchor, &self.current) {
            if anchor.matches(frame) {
                self.advice = Some(anchor.reconciled(frame, en, &self.strategy));
                self.live_state = LiveState::Idle;
                return;
            }
        }
        if self
            .current
            .as_ref()
            .is_some_and(|f| s(f, "screen") == "combat" && f["combatTurn"]["playerTurn"] != false)
        {
            self.combat_auto_suppressed_turn =
                self.current.as_ref().and_then(Self::combat_turn_id);
            self.live_state = if self.has_live_ai() {
                LiveState::CombatReady
            } else {
                LiveState::NeedsSetup
            };
        } else {
            self.live_state = LiveState::Idle;
        }
    }
    /// Force a full slow-AI map re-plan immediately (0ms debounce), bypassing cache and fast-AI review.
    pub fn request_map_replan(&mut self) {
        if !self.settings.ai_enabled || self.offline {
            return;
        }
        let is_branching_map = self.current.as_ref().is_some_and(|frame| {
            s(frame, "screen") == "map"
                && items(frame, "options")
                    .iter()
                    .filter(|o| decision::legal(o, &frame["run"], "map"))
                    .count()
                    >= 2
        });
        if !is_branching_map {
            return;
        }
        let has_planner = self
            .credentials(self.settings.map_planner_profile_id())
            .or_else(|_| self.credentials(&self.settings.live_profile))
            .is_ok();
        if !has_planner {
            self.live_state = LiveState::NeedsSetup;
            return;
        }
        self.rev.fetch_add(1, Ordering::Release);
        self.live_pending = false;
        self.map_review_pending = false;
        self.map_replan_reason = Some(
            tr(
                self.settings.language == "en",
                "수동 재계산 요청",
                "Manual re-plan requested",
            )
            .into(),
        );
        self.map_job_mode = MapJobMode::ForceReplan;
        self.due = Some(Instant::now());
        self.stats_only = false;
        self.live_state = LiveState::Waiting;
    }
    pub fn retry_live(&mut self) {
        if matches!(self.live_state, LiveState::Failed(_)) {
            if self
                .current
                .as_ref()
                .is_some_and(|f| s(f, "screen") == "map")
            {
                self.request_map_replan();
                return;
            }
            if let Some(current) = self.current.take() {
                self.combat_auto_suppressed_turn = None;
                self.activate(current);
                self.request_combat();
            }
        }
    }
    pub fn busy(&self) -> bool {
        self.due.is_some() || self.live_pending || self.strategy.pending || self.extra_jobs > 0
    }
    pub fn poll(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            self.handle(event);
        }
        let now = Instant::now();
        if self.due.is_some_and(|due| now >= due) {
            if !self.stats_only && self.current.as_ref().is_some_and(|frame|
                s(frame, "screen") == "combat" && frame["combatTurn"]["ready"] == false) {
                return;
            }
            self.due = None;
            let Some(input) = self.current.as_ref() else {
                return;
            };
            if self.offline {
                if self.settings.tier_display != TierDisplayMode::CodexOnly {
                    if let Some(pack) = &self.active_pack_cache {
                        let stats = remote::custom_only_stats(input, pack);
                        if !stats.is_null() {
                            if let Some(preview) =
                                remote::preview(input, &stats, self.settings.language == "en")
                            {
                                if self.advice.is_none() {
                                    self.advice = Some(preview);
                                }
                            }
                        }
                    }
                }
                return;
            }
            let screen = s(input, "screen");
            let combat = screen == "combat";
            let is_map = screen == "map";
            let en = self.settings.language == "en";
            // Combat turns use fast realtime; map full plans use analysis (slow AI) when assigned;
            // other decisions follow `decision_profile_id()`, falling back to realtime.
            let profile = if self.settings.ai_enabled && !self.stats_only {
                let routed = if combat {
                    &self.settings.live_profile
                } else if is_map {
                    self.settings.map_planner_profile_id()
                } else {
                    self.settings.decision_profile_id()
                };
                self.credentials(routed)
                    .or_else(|_| self.credentials(&self.settings.live_profile))
                    .ok()
            } else {
                None
            };
            if profile.is_none() && !self.stats_only {
                self.map_review_pending = false;
                self.live_state = LiveState::NeedsSetup;
                if combat {
                    return;
                }
            }
            let (map_review, map_context) = if is_map && !self.stats_only && profile.is_some() {
                match self.map_job_mode {
                    MapJobMode::Review => {
                        let fast = self.credentials(&self.settings.live_profile).ok();
                        let plan = self
                            .map_tracking
                            .as_ref()
                            .and_then(|mt| mt.plan_context(input, en, None));
                        match (fast, plan) {
                            (Some(fast_profile), Some(plan)) => {
                                (Some(MapReviewJob { fast_profile, plan }), None)
                            }
                            _ => {
                                self.map_review_pending = false;
                                return;
                            }
                        }
                    }
                    MapJobMode::Full | MapJobMode::ForceReplan => {
                        let ctx = self.map_tracking.as_ref().map(|mt| {
                            mt.plan_context(input, en, self.map_replan_reason.clone())
                                .unwrap_or_else(|| mt.off_route_context())
                        });
                        (None, ctx)
                    }
                }
            } else {
                (None, None)
            };
            let model = profile.is_some();
            if model && combat {
                self.pending_combat_frame = Some(input.clone());
            }
            let is_review = map_review.is_some();
            self.live_pending = self.queue.submit(LiveJob {
                rev: self.rev.load(Ordering::Acquire),
                input: input.clone(),
                profile,
                codex_key: self.codex_request_key("").ok().flatten(),
                codex_bracket: self.settings.codex_bracket,
                tier_display: self.settings.tier_display,
                custom_pack: self.active_pack_cache.clone(),
                combat_focus: self.combat_focus.clone(),
                strategy: combat.then(|| self.strategy.strategy.clone()).flatten(),
                map_review,
                map_context,
                en,
            });
            if !self.live_pending && model {
                self.map_review_pending = false;
                if !is_review {
                    self.live_state = LiveState::Failed("AI worker unavailable".into());
                }
            }
        }
    }
    fn handle(&mut self, event: Event) {
        let current_rev = self.rev.load(Ordering::Acquire);
        match event {
            Event::MapReviewKept(r) if r == current_rev => {
                self.live_pending = false;
                self.map_review_pending = false;
                self.map_replan_reason = None;
                if let (Some(frame), Some(advice)) = (self.current.clone(), self.advice.clone()) {
                    self.store_cache(&frame, &advice);
                }
            }
            Event::MapReviewReplan(r, reason) if r == current_rev => {
                self.map_review_pending = false;
                self.map_replan_reason = (!reason.is_empty()).then_some(reason);
                self.live_state = LiveState::Waiting;
            }
            Event::MapReviewFailed(r, _err) if r == current_rev => {
                self.live_pending = false;
                self.map_review_pending = false;
                // Keep the already-displayed tracked route intact on transient fast-AI failures.
            }
            Event::Live(r, result) if r == current_rev => {
                self.live_pending = false;
                self.map_review_pending = false;
                self.map_replan_reason = None;
                let request_frame = self.pending_combat_frame.take();
                match result {
                    Ok(a) => {
                        self.live_state = LiveState::Idle;
                        let en = self.settings.language == "en";
                        if let Some(frame) = self.current.clone() {
                            if let Some(original) = &request_frame {
                                if original != &frame && !combat::same_combat_turn(original, &frame) { return; }
                            }
                            self.store_cache(&frame, &a);
                            if let Some(anchor) = BriefingAnchor::start(request_frame.as_ref().unwrap_or(&frame), &a) {
                                self.briefing_anchor = Some(anchor);
                                self.tracking = None;
                                self.refresh_turn_briefing(en);
                                return;
                            }
                            self.tracking = combat::Tracking::start(&frame, &a);
                            self.shop_tracking = ShopTracking::start(&frame, &a);
                            if let Some(mt) = MapTracking::from_advice(&frame, &a) {
                                self.map_tracking = Some(mt);
                            }
                        }
                        self.advice = Some(a);
                    }
                    Err(e) => {
                        // Keep the statistics preview (or existing briefing) on failure.
                        if let (Some(anchor), Some(frame)) = (&self.briefing_anchor, &self.current)
                        {
                            if anchor.matches(frame) {
                                self.advice = Some(
                                    anchor.reconciled(
                                        frame,
                                        self.settings.language == "en",
                                        &self.strategy,
                                    ),
                                );
                                self.live_state = LiveState::Failed(e);
                                return;
                            }
                        }
                        self.combat_auto_suppressed_turn =
                            self.current.as_ref().and_then(Self::combat_turn_id);
                        self.advice = self.advice.take().filter(|a| a.choice.is_none() && a.combat_plan.is_none());
                        self.live_state = LiveState::Failed(e);
                    }
                }
            }
            Event::Strategy(r, key, result) => {
                if r != self.strategy_rev.load(Ordering::Acquire) {
                    return;
                }
                if let Err(e) = &result {
                    self.status = e.clone();
                }
                if !self.strategy.accept(&key, result) {
                    return;
                }
                let en = self.settings.language == "en";
                if let (Some(anchor), Some(frame)) = (&self.briefing_anchor, &self.current) {
                    if anchor.matches(frame) {
                        self.advice = Some(anchor.reconciled(frame, en, &self.strategy));
                    }
                }
            }
            Event::Stats(r, preview, last) if r == current_rev => {
                // A model request queued meanwhile for this scene keeps the worker busy.
                if last && self.live_state != LiveState::Waiting {
                    self.live_pending = false;
                }
                if self.advice.is_none() {
                    self.advice = preview;
                } else if let Some(mut stats_preview) = preview {
                    // Enrich a 0ms local map preview with Codex stats/risks while keeping any tracked route.
                    if let Some(existing) = self.advice.as_mut() {
                        if existing.choice.is_none() && existing.meta.is_none() {
                            if !existing.routes.is_empty() {
                                stats_preview.routes = existing.routes.clone();
                            }
                            *existing = stats_preview;
                        } else if existing.meta.is_none() && stats_preview.meta.is_some() {
                            existing.meta = stats_preview.meta;
                        }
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
                                    format!("Loaded '{}' ({} cards matched)", summary.name, report.matched)
                                } else {
                                    format!("'{}' 불러옴 ({}장 매칭)", summary.name, report.matched)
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
}


#[cfg(test)]
mod tests;
