mod combat;
mod decision;
mod history;
mod map;
mod remote;
mod reward;
mod settings;

pub(crate) use decision::{plain, screen_name};
pub(crate) use map::entry_label as map_entry_label;
use decision::{items, s, tr};
pub use history::HistoryRow;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
pub use settings::{Profile, Settings};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hasher},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

const PREFS: &str = "native-settings-v1.json";
const HISTORY: &str = "native-history-v1.json";
const HISTORY_LIMIT: usize = 24;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub name: String,
    pub option_key: String,
    pub nodes: Vec<(i32, i32)>,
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
    #[serde(default)]
    pub tier: Option<String>,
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
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EntityHistoryStat {
    pub entity_type: String,
    pub entity_id: String,
    pub name: String,
    pub win_rate: Option<f64>,
    pub pick_rate: Option<f64>,
    pub elo: Option<f64>,
    pub sample: Option<i64>,
    pub trend: Vec<(String, f64)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SimilarWinRun {
    pub id: String,
    pub label: String,
    pub summary: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReviewStats {
    pub entries: Vec<EntityHistoryStat>,
    pub similar_runs: Vec<SimilarWinRun>,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Advice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combat_plan: Option<combat::CombatPlan>,
    pub id: String,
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

    pub fn combat_target(&self) -> Option<&str> {
        if let Some(plan) = &self.combat_plan {
            return plan.steps.get(plan.next).map(|s| s.target.as_str()).filter(|t| !t.is_empty());
        }
        let choice = self.choice.as_deref()?;
        self.insights.iter().find(|i| i.key == choice)?.target_id.as_deref()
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
fn signature(v: &Value) -> String {
    let mut h = DefaultHasher::new();
    h.write(v.to_string().as_bytes());
    format!("{:016x}", h.finish())
}
fn row_id(input: &Value) -> String {
    let run = &input["run"];
    let identity = run
        .get("startTime")
        .filter(|v| !v.is_null())
        .or_else(|| run.get("runStartTime"))
        .unwrap_or(&input["session"]);
    let options: Vec<_> = items(input, "options")
        .iter()
        .map(|o| {
            json!([
                o["id"],
                o["key"],
                o["upgrades"],
                o["upgrade"],
                o["upgradeLevel"],
                o["enchantment"]
            ])
        })
        .collect();
    signature(&json!([
        identity,
        run["floor"],
        run["act"],
        input["screen"],
        input["eventId"],
        input["screenId"],
        input["turn"],
        run["turn"],
        options
    ]))
}

#[derive(Debug, PartialEq)]
pub enum LiveState {
    Idle,
    NeedsSetup,
    CombatReady,
    Waiting,
    Failed(String),
}

struct LiveJob {
    rev: u64,
    input: Value,
    id: String,
    profile: (Profile, String),
    codex_key: Option<String>,
    en: bool,
}
enum Event {
    Live(u64, Result<Advice, String>),
    Review(String, u64, Result<Advice, String>),
    HistoryStats(String, u64, Result<ReviewStats, String>),
    Models(u64, Result<Vec<String>, String>),
    Test(u64, Result<(), String>),
    CodexTest(u64, Result<String, String>),
    Save(Option<Value>),
    Storage(String),
}
enum HistoryTask {
    Write(Vec<HistoryRow>),
    Flush(mpsc::SyncSender<Result<(), String>>),
}
struct HistoryWriter(Sender<HistoryTask>);
impl HistoryWriter {
    fn open(path: PathBuf, tx: Sender<Event>) -> Self {
        let (send, rx) = mpsc::channel::<HistoryTask>();
        thread::spawn(move || {
            let mut last = Ok(());
            while let Ok(task) = rx.recv() {
                let mut pending = None;
                let mut batch = vec![task];
                batch.extend(rx.try_iter());
                for action in batch {
                    match action {
                        HistoryTask::Write(rows) => pending = Some(rows),
                        HistoryTask::Flush(ack) => {
                            if let Some(rows) = pending.take() {
                                last = store_history(&path, &rows);
                            }
                            let _ = ack.send(last.clone());
                        }
                    }
                }
                if let Some(rows) = pending {
                    last = store_history(&path, &rows);
                    if let Err(e) = &last {
                        let _ = tx.send(Event::Storage(e.clone()));
                    }
                }
            }
        });
        Self(send)
    }
    fn flush(&self) -> Result<(), String> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.0
            .send(HistoryTask::Flush(tx))
            .map_err(|_| "History writer stopped".to_string())?;
        rx.recv()
            .map_err(|_| "History writer stopped".to_string())?
    }
}
fn store_history(path: &Path, rows: &[HistoryRow]) -> Result<(), String> {
    settings::atomic_write(path, &serde_json::to_vec(rows).map_err(|e| e.to_string())?)
}
struct LiveQueue {
    latest: Arc<Mutex<Option<LiveJob>>>,
    wake: mpsc::SyncSender<()>,
}
impl LiveQueue {
    fn submit(&self, job: LiveJob) -> bool {
        let Ok(mut slot) = self.latest.lock() else {
            return false;
        };
        *slot = Some(job);
        !matches!(
            self.wake.try_send(()),
            Err(mpsc::TrySendError::Disconnected(_))
        )
    }
}
fn worker(
    rev: Arc<AtomicU64>,
    tx: Sender<Event>,
    connect: impl FnOnce() -> (remote::Codex, Result<remote::Client, String>) + Send + 'static,
) -> LiveQueue {
    let (wake, rx) = mpsc::sync_channel::<()>(1);
    let latest = Arc::new(Mutex::new(None::<LiveJob>));
    let pending = latest.clone();
    thread::spawn(move || {
        let (mut codex, client) = connect();
        while rx.recv().is_ok() {
            let Some(job) = pending.lock().ok().and_then(|mut slot| slot.take()) else {
                continue;
            };
            let current = || rev.load(Ordering::Acquire) == job.rev;
            if !current() {
                continue;
            }
            let Ok(http) = &client else {
                let _ = tx.send(Event::Live(
                    job.rev,
                    Err("Network client unavailable".into()),
                ));
                continue;
            };
            let deadline = Instant::now() + Duration::from_secs(7);
            codex.set_api_key(job.codex_key.clone());
            let data = if job.input["screen"] == "combat" {
                Value::Null
            } else {
                codex.data(http, &job.input, true, job.en, || current() && Instant::now() < deadline)
            };
            if !current() {
                continue;
            }
            let (profile, secret) = &job.profile;
            let answer = remote::advise(
                http, profile, secret, &job.input, &data, &job.id, job.en, false, &current,
            );
            let _ = tx.send(Event::Live(job.rev, answer));
        }
    });
    LiveQueue { wake, latest }
}

pub struct Coach {
    pub settings: Settings,
    pub advice: Option<Advice>,
    pub live_state: LiveState,
    tracking: Option<combat::Tracking>,
    pub history: Vec<HistoryRow>,
    pub review_stats: HashMap<String, ReviewStats>,
    pub status: String,
    pub models: Vec<String>,
    dir: PathBuf,
    current: Option<Value>,
    current_id: String,
    rev: Arc<AtomicU64>,
    queue: LiveQueue,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    due: Option<Instant>,
    live_pending: bool,
    offline: bool,
    reviews: HashMap<String, u64>,
    stats_jobs: HashMap<String, u64>,
    extra_jobs: usize,
    utility_version: u64,
    models_version: u64,
    test_version: u64,
    save_path: Option<PathBuf>,
    writer: HistoryWriter,
    save_time: Option<(SystemTime, u64)>,
    next_save_check: Instant,
    save_pending: bool,
    last_run: Option<i64>,
    finished_check: Option<(i64, Instant, u8)>,
    protected_storage: bool,
}
impl Drop for Coach {
    fn drop(&mut self) {
        self.rev.fetch_add(1, Ordering::Release);
        let _ = self.writer.flush();
    }
}
impl Coach {
    pub fn open(dir: PathBuf) -> Self {
        let rev = Arc::new(AtomicU64::new(0));
        let (tx, rx) = mpsc::channel();
        let queue = worker(rev.clone(), tx.clone(), || {
            (remote::Codex::default(), remote::client())
        });
        let writer = HistoryWriter::open(dir.join(HISTORY), tx.clone());
        let mut obj = Self {
            settings: Settings::default(),
            advice: None,
            live_state: LiveState::Idle,
            tracking: None,
            history: vec![],
            review_stats: HashMap::new(),
            status: String::new(),
            models: vec![],
            dir,
            current: None,
            current_id: String::new(),
            rev,
            queue,
            tx,
            rx,
            due: None,
            live_pending: false,
            offline: false,
            reviews: HashMap::new(),
            stats_jobs: HashMap::new(),
            extra_jobs: 0,
            utility_version: 0,
            models_version: 0,
            test_version: 0,
            save_path: None,
            writer,
            save_time: None,
            next_save_check: Instant::now(),
            save_pending: false,
            last_run: None,
            finished_check: None,
            protected_storage: false,
        };
        if let Err(err) = obj.load() {
            obj.status = err;
            obj.protected_storage = true;
        }
        obj
    }
    fn load(&mut self) -> Result<(), String> {
        let prefs = settings::json_file(&self.dir.join(PREFS))?;
        let archive = settings::json_file(&self.dir.join(HISTORY))?;
        if let Some(v) = archive.as_ref() {
            self.history = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        }
        if let Some(v) = prefs {
            let settings: Settings = serde_json::from_value(v).map_err(|e| e.to_string())?;
            settings.validate()?;
            self.settings = settings;
        } else if [
            "spiresmith-guide.json",
            "spiresmith-rewards.json",
            "config.json",
        ]
        .iter()
        .any(|file| self.dir.join(file).is_file())
        {
            let existing = self.dir.clone();
            self.import_legacy(&existing)?;
        }
        Ok(())
    }
    fn persist_history(&mut self) {
        if self.protected_storage {
            return;
        }
        if self
            .writer
            .0
            .send(HistoryTask::Write(self.history.clone()))
            .is_err()
        {
            self.status = "History writer stopped".into();
        }
    }
    pub fn import_legacy(&mut self, path: &Path) -> Result<(), String> {
        if self.protected_storage {
            return Err("Existing settings or history could not be read".into());
        }
        let saved = settings::json_file(&path.join("spiresmith-guide.json"))?;
        let rows = settings::json_file(&path.join("spiresmith-rewards.json"))?;
        if saved.is_none()
            && rows.is_none()
            && (path != self.dir || !path.join("config.json").is_file())
        {
            return Err("Spiresmith settings or history were not found".into());
        }
        let config = settings::json_file(&path.join("config.json"))?.unwrap_or(Value::Null);
        let proposed = Settings::from_legacy(&saved.unwrap_or_else(|| json!({})), &config)?;
        let mut history = self.history.clone();
        if let Some(rows) = rows {
            for row in history::from_legacy(&rows) {
                if history.iter().all(|old| old.id != row.id) {
                    history.push(row);
                }
            }
            history.truncate(HISTORY_LIMIT);
        }
        if path != self.dir {
            for p in &proposed.profiles {
                if settings::optional_key(&self.dir, p)?.is_none() {
                    if let Some(secret) = settings::optional_key(path, p)? {
                        settings::write_key(&self.dir, p, &secret)?;
                    }
                }
            }
        }
        // Publishing prefs last also acts as a migration marker. Re-running a partial import is safe.
        self.writer.flush()?;
        store_history(&self.dir.join(HISTORY), &history)?;
        settings::atomic_write(
            &self.dir.join(PREFS),
            &serde_json::to_vec_pretty(&proposed).map_err(|e| e.to_string())?,
        )?;
        self.history = history;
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
            return Err("Existing settings or history could not be read".into());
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
                settings::write_key(&self.dir, p, old.as_deref().unwrap_or(""))?;
            }
            return Err(err);
        }
        self.settings = proposed;
        self.reviews.clear();
        self.refresh();
        Ok(())
    }
    pub fn profile_has_key(&self, p: &Profile) -> bool {
        settings::optional_key(&self.dir, p).is_ok_and(|k| k.is_some())
    }
    pub fn remove_profile_key(&mut self, p: &Profile) -> Result<(), String> {
        settings::write_key(&self.dir, p, "")?;
        self.refresh();
        Ok(())
    }
    pub fn codex_has_key(&self) -> bool {
        settings::optional_codex_key(&self.dir).is_ok_and(|k| k.is_some())
    }
    pub fn set_codex_key(&mut self, key: &str) -> Result<(), String> {
        settings::write_codex_key(&self.dir, key)?;
        self.refresh();
        Ok(())
    }
    pub fn remove_codex_key(&mut self) -> Result<(), String> {
        settings::write_codex_key(&self.dir, "")?;
        self.refresh();
        Ok(())
    }
    pub fn test_codex_connection(&mut self, entered: &str) -> Result<(), String> {
        if self.offline {
            return Err("Network is disabled in replay".into());
        }
        let key = if entered.trim().is_empty() {
            settings::optional_codex_key(&self.dir)?
        } else {
            Some(entered.trim().to_owned())
        };
        let en = self.settings.language == "en";
        let tx = self.tx.clone();
        self.test_version += 1;
        let version = self.test_version;
        self.extra_jobs += 1;
        thread::spawn(move || {
            let r = remote::client().and_then(|h| remote::test_codex(&h, key.as_deref(), en));
            let _ = tx.send(Event::CodexTest(version, r));
        });
        Ok(())
    }
    pub fn set_offline(&mut self, offline: bool) {
        if self.offline != offline {
            self.offline = offline;
            self.refresh();
        }
    }
    pub fn clear(&mut self) {
        self.queue_finished();
        self.current = None;
        self.advice = None;
        self.live_state = LiveState::Idle;
        self.tracking = None;
        self.current_id.clear();
        self.rev.fetch_add(1, Ordering::Release);
        self.due = None;
        self.live_pending = false;
    }
    fn queue_finished(&mut self) {
        if let Some(start) = self.last_run.take() {
            self.finished_check = Some((start, Instant::now(), 0));
        }
    }
    fn refresh(&mut self) {
        self.models.clear();
        if let Some(current) = self.current.take() {
            self.activate(current);
        } else {
            self.rev.fetch_add(1, Ordering::Release);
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
        if let Some(path) = frame["run"]["savePath"].as_str().filter(|s| !s.is_empty()) {
            let file = PathBuf::from(path);
            if self.save_path.as_ref() != Some(&file) {
                self.save_path = Some(file);
                self.save_time = None;
            }
        }
        if let Some(start) = frame["run"]["startTime"].as_i64().filter(|n| *n > 0) {
            if self.last_run.is_some_and(|last| last != start) {
                self.queue_finished();
            }
            self.last_run = Some(start);
        } else if s(frame, "screen") == "idle" {
            self.queue_finished();
        }
        let current = decision::semantic(frame);
        if self.current.as_ref() == Some(&current) {
            return;
        }
        let mut tracking = self.tracking.take();
        let progress = tracking.as_mut().map(|t| t.observe(&current));
        self.activate(current);
        match progress {
            Some(combat::Progress::Show(mut advice)) => {
                advice.id = self.current_id.clone();
                self.live_state = LiveState::Idle;
                self.advice = Some(advice);
                self.tracking = tracking;
                self.remember();
            }
            Some(combat::Progress::Resolving) => self.tracking = tracking,
            _ => {}
        }
    }
    fn activate(&mut self, current: Value) {
        self.tracking = None;
        self.rev.fetch_add(1, Ordering::Release);
        self.due = None;
        self.live_pending = false;
        self.current_id = row_id(&current);
        self.advice = None;
        self.live_state = LiveState::Idle;
        let screen = s(&current, "screen");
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
        let can_choose = items(&current, "options")
            .iter()
            .any(|o| decision::legal(o, &current["run"], screen));
        let combat = screen == "combat";
        let turn = &current["combatTurn"];
        let in_combat_menu = !combat && current["inCombat"].as_bool().unwrap_or_else(|| {
            matches!(screen, "selection" | "reward" | "upgrade")
                && decision::number(&current["run"], "turn").is_some_and(|n| n > 0)
        });
        let actionable = !combat
            || turn.is_null()
            || (turn["ready"] == true && turn["playerTurn"] == true);
        self.current = Some(current);
        if is_decision && actionable {
            self.remember();
            if self.settings.show_guide && !self.offline && can_choose && !in_combat_menu {
                if !self.settings.ai_enabled {
                    self.live_state = LiveState::NeedsSetup;
                } else if combat {
                    self.live_state = if self.settings.profile(&self.settings.live_profile)
                        .is_ok_and(|p| self.profile_has_key(p))
                    {
                        LiveState::CombatReady
                    } else {
                        LiveState::NeedsSetup
                    };
                } else {
                    self.due = Some(Instant::now() + Duration::from_millis(350));
                    self.live_state = LiveState::Waiting;
                }
            }
        }
    }
    fn remember(&mut self) {
        let Some(input) = &self.current else { return };
        let id = self.current_id.clone();
        let floor = decision::number(&input["run"], "floor").unwrap_or(0);
        let screen = screen_name(s(input, "screen"), self.settings.language == "en");
        let title = format!("{floor}F · {screen}");
        if let Some(prior) = self.history.iter_mut().find(|h| h.id == id) {
            if prior.input != *input {
                prior.review = None;
                self.reviews.remove(&id);
                self.stats_jobs.remove(&id);
                self.review_stats.remove(&id);
            } else if self.advice.is_none() || prior.advice == self.advice {
                return;
            }
            prior.advice = self.advice.clone();
            prior.input = input.clone();
            prior.title = title;
        } else {
            self.history.insert(
                0,
                HistoryRow {
                    id,
                    title,
                    advice: self.advice.clone(),
                    review: None,
                    actual: None,
                    input: input.clone(),
                },
            );
            self.history.truncate(HISTORY_LIMIT);
        }
        self.persist_history();
    }
    pub fn request_combat(&mut self) {
        if self.live_state == LiveState::CombatReady {
            self.due = Some(Instant::now());
            self.live_state = LiveState::Waiting;
        }
    }
    pub fn retry_live(&mut self) {
        if matches!(self.live_state, LiveState::Failed(_)) {
            if let Some(current) = self.current.take() {
                self.activate(current);
                self.request_combat();
            }
        }
    }
    pub fn busy(&self) -> bool {
        self.due.is_some() || self.live_pending || self.extra_jobs > 0 || self.save_pending
    }
    pub fn poll(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            self.handle(event);
        }
        let now = Instant::now();
        if self.due.is_some_and(|due| now >= due) {
            self.due = None;
            let Some(input) = self.current.as_ref() else {
                return;
            };
            match self.credentials(&self.settings.live_profile) {
                Ok(profile) => {
                    self.live_pending = self.queue.submit(LiveJob {
                        rev: self.rev.load(Ordering::Acquire),
                        input: input.clone(),
                        id: self.current_id.clone(),
                        profile,
                        codex_key: settings::optional_codex_key(&self.dir).ok().flatten(),
                        en: self.settings.language == "en",
                    });
                    if !self.live_pending {
                        self.live_state = LiveState::Failed("AI worker unavailable".into());
                    }
                }
                Err(_) => self.live_state = LiveState::NeedsSetup,
            }
        }
        if !self.save_pending && now >= self.next_save_check {
            self.next_save_check = now + Duration::from_secs(1);
            self.check_save(now);
        }
    }
    fn check_save(&mut self, now: Instant) {
        let mut current = None;
        if let Some(path) = &self.save_path {
            let valid = path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| matches!(n, "current_run.save" | "current_run_mp.save"));
            if valid {
                if let Ok(meta) = path.metadata() {
                    if meta.is_file() && meta.len() <= 16_777_216 {
                        let stamp = meta.modified().ok().map(|m| (m, meta.len()));
                        if stamp != self.save_time {
                            current = Some(path.clone());
                            self.save_time = stamp;
                        }
                    }
                }
            }
        }
        let finished = self
            .finished_check
            .and_then(|(start, due, _)| (now >= due).then_some(start));
        if let Some((start, _, attempt)) = self.finished_check {
            if finished.is_some() {
                self.finished_check =
                    (attempt < 2).then_some((start, now + Duration::from_secs(4), attempt + 1));
            }
        }
        if current.is_none() && finished.is_none() {
            return;
        }
        let tx = self.tx.clone();
        self.save_pending = true;
        thread::spawn(move || {
            let files = current
                .into_iter()
                .chain(finished.and_then(crate::game::finished_run));
            let mut found = false;
            for path in files {
                if path.metadata().is_ok_and(|m| m.len() <= 16_777_216) {
                    if let Ok(Some(v)) = settings::json_file(&path) {
                        found = true;
                        let _ = tx.send(Event::Save(Some(v)));
                    }
                }
            }
            if !found {
                let _ = tx.send(Event::Save(None));
            }
        });
    }
    fn handle(&mut self, event: Event) {
        let current_rev = self.rev.load(Ordering::Acquire);
        match event {
            Event::Storage(error) => self.status = error,
            Event::Live(r, result) if r == current_rev => {
                self.live_pending = false;
                match result {
                    Ok(a) => {
                        self.live_state = LiveState::Idle;
                        self.tracking = self.current.as_ref().and_then(|frame| combat::Tracking::start(frame, &a));
                        self.advice = Some(a);
                        self.remember();
                    }
                    Err(e) => {
                        self.advice = None;
                        self.live_state = LiveState::Failed(e);
                    }
                }
            }
            Event::Review(id, rev, result) => {
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                if self.reviews.get(&id) != Some(&rev) {
                    return;
                }
                self.reviews.remove(&id);
                match result {
                    Ok(advice) => {
                        if let Some(r) = self.history.iter_mut().find(|r| r.id == id) {
                            r.review = Some(advice);
                            self.persist_history();
                        }
                    }
                    Err(e) => self.status = e,
                }
            }
            Event::HistoryStats(id, rev, result) => {
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                if self.stats_jobs.get(&id) != Some(&rev) {
                    return;
                }
                self.stats_jobs.remove(&id);
                match result {
                    Ok(stats) => {
                        self.review_stats.insert(id, stats);
                    }
                    Err(e) => self.status = e,
                }
            }
            Event::Models(version, result) => {
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                if self.models_version == version {
                    match result {
                        Ok(m) => {
                            self.models = m;
                            self.status = format!(
                                "{} {}",
                                self.models.len(),
                                tr(self.settings.language == "en", "개 모델", "models")
                            );
                        }
                        Err(e) => self.status = e,
                    }
                }
            }
            Event::Test(version, result) => {
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                if self.test_version == version {
                    self.status = result.err().unwrap_or_else(|| {
                        tr(self.settings.language == "en", "연결 성공", "Connected").into()
                    });
                }
            }
            Event::CodexTest(version, result) => {
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                if self.test_version == version {
                    self.status = match result {
                        Ok(msg) => msg,
                        Err(err) => err,
                    };
                }
            }
            Event::Save(data) => {
                self.save_pending = false;
                if let Some(save) = data {
                    let mut changed = false;
                    for row in &mut self.history {
                        if row.actual.is_none() {
                            if let Some(p) = history::saved_choice(&row.input, &save) {
                                row.actual = Some(p);
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        self.persist_history();
                    }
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
        Ok((p.clone(), key))
    }
    pub fn test_draft(&mut self, draft: &Profile, entered: &str) -> Result<(), String> {
        let (p, key) = self.draft_credentials(draft, entered)?;
        let tx = self.tx.clone();
        self.test_version += 1;
        let version = self.test_version;
        self.extra_jobs += 1;
        thread::spawn(move || {
            let r = remote::client().and_then(|h| remote::test(&h, &p, &key));
            let _ = tx.send(Event::Test(version, r));
        });
        Ok(())
    }
    pub fn list_draft(&mut self, draft: &Profile, entered: &str) -> Result<(), String> {
        let (p, key) = self.draft_credentials(draft, entered)?;
        let tx = self.tx.clone();
        self.models_version += 1;
        let version = self.models_version;
        self.extra_jobs += 1;
        self.models.clear();
        thread::spawn(move || {
            let r = remote::client().and_then(|h| remote::models(&h, &p, &key));
            let _ = tx.send(Event::Models(version, r));
        });
        Ok(())
    }
    pub fn history_stats_loading(&self, id: &str) -> bool {
        self.stats_jobs.contains_key(id)
    }
    pub fn request_history_stats(&mut self, id: &str) -> Result<(), String> {
        if self.offline {
            return Err(tr(
                self.settings.language == "en",
                "오프라인/리플레이 모드에서는 커뮤니티 통계를 조회할 수 없습니다.",
                "Community stats are disabled in offline/replay mode.",
            )
            .into());
        }
        let row = self
            .history
            .iter()
            .find(|h| h.id == id)
            .ok_or("History entry not found")?
            .clone();
        if self.stats_jobs.contains_key(id) {
            return Ok(());
        }
        self.utility_version += 1;
        let rev = self.utility_version;
        self.stats_jobs.insert(id.to_owned(), rev);
        let en = self.settings.language == "en";
        let codex_key = settings::optional_codex_key(&self.dir).ok().flatten();
        let tx = self.tx.clone();
        let id_owned = id.to_owned();
        self.extra_jobs += 1;
        thread::spawn(move || {
            let r = remote::client().map(|http| {
                let deadline = Instant::now() + Duration::from_secs(10);
                let mut codex = remote::Codex::default();
                codex.set_api_key(codex_key);
                codex.review_stats(
                    &http,
                    &row.input,
                    row.advice.as_ref().and_then(|a| a.choice.as_deref()),
                    row.actual.as_deref(),
                    en,
                    || Instant::now() < deadline,
                )
            });
            let _ = tx.send(Event::HistoryStats(id_owned, rev, r));
        });
        Ok(())
    }
    pub fn request_review(&mut self, id: &str) -> Result<(), String> {
        if !self.settings.ai_enabled {
            return Err(tr(
                self.settings.language == "en",
                "복기하려면 AI 추천을 켜세요.",
                "Enable AI recommendations to request a review.",
            )
            .into());
        }
        let (p, secret) = self.credentials(&self.settings.review_profile)?;
        let row = self
            .history
            .iter()
            .find(|h| h.id == id)
            .ok_or("History entry not found")?
            .clone();
        if self.reviews.contains_key(id) {
            return Ok(());
        }
        self.utility_version += 1;
        let rev = self.utility_version;
        self.reviews.insert(id.to_owned(), rev);
        let en = self.settings.language == "en";
        let codex_key = settings::optional_codex_key(&self.dir).ok().flatten();
        let tx = self.tx.clone();
        self.extra_jobs += 1;
        thread::spawn(move || {
            let r = remote::client().and_then(|http| {
                let deadline = Instant::now() + Duration::from_secs(12);
                let mut codex = remote::Codex::default();
                codex.set_api_key(codex_key);
                let data = codex.data(&http, &row.input, true, en, || Instant::now() < deadline);
                remote::advise(
                    &http,
                    &p,
                    &secret,
                    &row.input,
                    &data,
                    &row.id,
                    en,
                    true,
                    &|| true,
                )
            });
            let _ = tx.send(Event::Review(row.id, rev, r));
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn disabled_ai_records_the_scene_without_advice_or_a_live_job() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        let mut frame = reward_frame("v0.111.1");
        frame["run"]["floor"] = json!(1);
        frame["run"]["startTime"] = json!(1234);
        coach.update(&frame);
        assert!(coach.advice.is_none());
        assert!(coach.due.is_none());
        coach.poll();
        assert!(!coach.live_pending);
        let choices: Vec<_> = items(&frame, "options")
            .iter()
            .filter(|o| o["kind"] == "card")
            .map(|o| json!({"card": o["id"], "was_picked": o["id"] == "BODY_SLAM"}))
            .collect();
        coach.handle(Event::Save(Some(json!({
            "start_time":1234,"players":[{}],"map_point_history":[[{"player_stats":[{"card_choices":choices}]}]]
        }))));
        drop(coach);
        let restored = Coach::open(dir.path().to_owned());
        assert_eq!(restored.history.len(), 1);
        let row = &restored.history[0];
        assert!(row.advice.is_none());
        assert_eq!(row.actual.as_deref(), Some("몸통 박치기"));
    }

    #[test]
    fn an_existing_recommendation_is_only_restored_in_history() {
        let dir = tempfile::tempdir().unwrap();
        let frame = reward_frame("v0.111.1");
        let input = decision::semantic(&frame);
        let id = row_id(&input);
        let archived = json!([{
            "id": id, "title":"Card reward", "input":input, "review":null, "actual":"넘기기",
            "advice":{"id":id,"title":"Card reward","detail":"Archived advice","source":"로컬 비교",
                "options":[["넘기기","Archived reason"]],"choice":"reward:3:SKIP"}
        }]);
        std::fs::write(dir.path().join(HISTORY), archived.to_string()).unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.update(&frame);
        assert!(coach.advice.is_none());
        assert_eq!(coach.history.len(), 1);
        assert_eq!(
            coach.history[0].advice.as_ref().unwrap().source,
            "로컬 비교"
        );
        assert_eq!(coach.history[0].actual.as_deref(), Some("넘기기"));
    }

    fn spawn_mock(
        handler: impl Fn(&str, &str, &str, &str) -> (u16, &'static str, String) + Send + Sync + 'static,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handler = Arc::new(handler);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let h = handler.clone();
                thread::spawn(move || {
                    let mut stream = stream;
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut reader = BufReader::new(&stream);
                    let mut head = String::new();
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        if line.trim_end().is_empty() {
                            break;
                        }
                        head.push_str(&line);
                    }
                    let size = head
                        .lines()
                        .filter_map(|l| l.split_once(':'))
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                        .and_then(|(_, n)| n.trim().parse().ok())
                        .unwrap_or(0);
                    let mut bytes = vec![0; size];
                    if reader.read_exact(&mut bytes).is_err() {
                        return;
                    }
                    let body = String::from_utf8_lossy(&bytes);
                    let mut lines = head.lines();
                    let first = lines.next().unwrap_or("");
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let target = parts.next().unwrap_or("/");
                    let (status, extra_headers, resp_body) = h(method, target, &head, &body);
                    let reason = match status {
                        200 => "OK",
                        400 => "Bad Request",
                        401 => "Unauthorized",
                        429 => "Too Many Requests",
                        _ => "Error",
                    };
                    let reply = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra_headers}Connection: close\r\n\r\n{resp_body}",
                        resp_body.len()
                    );
                    let _ = stream.write_all(reply.as_bytes());
                });
            }
        });
        format!("http://127.0.0.1:{}/api", addr.port())
    }

    fn model_reply(pick: &str, target: &str, refs: &[&str]) -> Value {
        let ratings: Vec<_> = refs
            .iter()
            .map(|r| json!({"ref":r,"reason":"Comparison"}))
            .collect();
        json!({"pick":pick,"reason":"Model reasoning","target":target,"ratings":ratings,
            "bundle":[], "alternativeBundle":[]})
    }

    fn reward_reply(pick: &str, alternative: &str, refs: &[&str]) -> Value {
        let mut reply = model_reply(pick, "", refs);
        reply["alternative"] = json!(alternative);
        for rating in reply["ratings"].as_array_mut().unwrap() {
            rating["betterWhen"] = json!(format!("Condition for {}", s(rating, "ref")));
        }
        reply
    }

    #[test]
    fn reward_uses_the_current_deck_and_preserves_conditional_comparisons() {
        let options = json!([
            {"key":"offer","kind":"card","name":"Offer","description":"Draw when a trigger fires."},
            {"key":"pass","kind":"skip","name":"Skip"}
        ]);
        let base = spawn_mock(|_, _, _, raw| {
            let body: Value = serde_json::from_str(raw).unwrap();
            let input: Value = serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
            let game = &input["game"];
            let schema = &body["output_config"]["format"]["schema"];
            assert_eq!(
                schema["properties"]["alternative"]["enum"],
                json!(["offer", "pass", ""])
            );
            assert!(items(&schema["properties"]["ratings"]["items"], "required")
                .contains(&json!("betterWhen")));
            assert_eq!(
                items(game, "options")[0]["description"],
                "Draw when a trigger fires."
            );
            let has_trigger = !items(&game["run"], "deck").is_empty();
            let reply = if has_trigger {
                reward_reply("offer", "pass", &["pass", "offer"])
            } else {
                reward_reply("uncertain", "", &["pass", "offer"])
            };
            (200, "", anthropic_response(&reply))
        });
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((base, Duration::from_secs(2)));
        for (deck, expected) in [
            (json!([]), None),
            (
                json!([{"description":"Repeat the trigger."}]),
                Some("offer"),
            ),
        ] {
            let frame = decision::semantic(
                &json!({"screen":"reward","run":{"deck":deck},"options":options}),
            );
            let advice = remote::advise(
                &http,
                &Profile::default(),
                "mock",
                &frame,
                &Value::Null,
                "test",
                true,
                false,
                &|| true,
            )
            .unwrap();
            assert_eq!(advice.choice.as_deref(), expected);
            let saved = serde_json::to_value(&advice).unwrap();
            assert_eq!(saved["insights"][0]["key"], "pass");
            assert_eq!(saved["insights"][0]["better_when"], "Condition for pass");
            assert_eq!(serde_json::from_value::<Advice>(saved).unwrap(), advice);
        }
    }

    #[test]
    fn map_advice_compares_full_routes_with_the_players_run() {
        let frame = json!({
            "screen":"map", "run":{"hp":32, "maxHp":70, "gold":115,
                "deck":[{"id":"DEFEND"}], "potions":[{"id":"BLOCK"}], "relics":[{"id":"ANCHOR"}]},
            "map":{"current":{"col":1,"row":2}, "nodes":[
                {"col":0,"row":3,"kind":"Monster","children":[[1,4]]},
                {"col":2,"row":3,"kind":"Monster","children":[[2,4]]},
                {"col":1,"row":4,"kind":"Shop","children":[[1,5]]},
                {"col":2,"row":4,"kind":"RestSite","children":[[1,5]]},
                {"col":1,"row":5,"kind":"Boss","children":[]}]},
            "options":[{"key":"0,3","col":0,"row":3,"name":"Monster"},
                       {"key":"2,3","col":2,"row":3,"name":"Monster"}]
        });
        let expected_run = frame["run"].clone();
        let base = spawn_mock(move |_, _, _, body| {
            let body: Value = serde_json::from_str(body).unwrap();
            let input: Value = serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
            assert_eq!(input["game"]["run"], expected_run);
            let nodes = &input["game"]["map"]["nodes"];
            assert_eq!(nodes["2,3"]["next"], json!(["2,4"]));
            assert_eq!(nodes["2,4"]["kind"], "RestSite");
            assert_eq!(nodes["1,5"]["next"], json!([]));
            let rating =
                &body["output_config"]["format"]["schema"]["properties"]["ratings"]["items"];
            assert!(rating["required"]
                .as_array()
                .unwrap()
                .contains(&json!("path")));
            let mut reply = model_reply("2,3", "", &["0,3", "2,3"]);
            reply["ratings"][0]["path"] = json!(["0,3", "1,4", "1,5"]);
            reply["ratings"][1]["path"] = json!(["2,3", "2,4", "1,5"]);
            (200, "", anthropic_response(&reply))
        });
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((base, Duration::from_secs(2)));
        let advice = remote::advise(
            &http,
            &Profile::default(),
            "mock",
            &decision::semantic(&frame),
            &Value::Null,
            "test",
            false,
            false,
            &|| true,
        )
        .unwrap();
        assert_eq!(advice.choice.as_deref(), Some("2,3"));
        assert_eq!(advice.routes.len(), 2);
        let route = advice
            .routes
            .iter()
            .find(|r| r.option_key == "2,3")
            .unwrap();
        assert_eq!(route.nodes, [(2, 3), (2, 4), (1, 5)]);
        assert_eq!(route.name, "전투 → 휴식 → 보스");
    }

    #[test]
    fn combat_changes_never_schedule_automatic_inference() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.settings.ai_enabled = true;
        let mut frame = json!({"screen":"combat","run":{"turn":1,"energy":3},
            "options":[{"key":"a","kind":"card","enabled":true}]});
        for energy in [3, 2, 1] {
            frame["run"]["energy"] = json!(energy);
            coach.update(&frame);
            assert!(coach.due.is_none());
            assert!(!coach.live_pending);
        }
    }

    fn anthropic_response(reply: &Value) -> String {
        json!({"stop_reason":"end_turn","content":[{"type":"text","text":reply.to_string()}]})
            .to_string()
    }

    fn finish_live(coach: &mut Coach) {
        if let Some(due) = &mut coach.due {
            *due = Instant::now();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        coach.poll();
        while coach.live_pending {
            assert!(Instant::now() < deadline, "live worker did not finish");
            thread::sleep(Duration::from_millis(5));
            coach.poll();
        }
    }

    #[test]
    fn one_manual_request_covers_three_plays_and_no_passive_frame_calls_the_model() {
        use super::combat::tests::{frame, play, reply};
        let calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let base = spawn_mock(move |_, path, _, body| {
            assert_eq!(path, "/api/model");
            count.fetch_add(1, Ordering::SeqCst);
            let body: Value = serde_json::from_str(body).unwrap();
            let input: Value = serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
            assert_eq!(items(&input["game"], "options").len(), 4);
            assert!(input["game"]["combatTurn"].is_null());
            (200, "", anthropic_response(&reply()))
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.queue = worker(coach.rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
            (remote::Codex::with_base_url(base), Ok(http))
        });
        let profile = coach.settings.profile(&coach.settings.live_profile).unwrap().clone();
        settings::write_key(&coach.dir, &profile, "test-key").unwrap();
        coach.settings.ai_enabled = true;
        let mut f = frame();
        f["combatTurn"]["playerTurn"] = json!(false);
        coach.update(&f);
        coach.request_combat();
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::Idle);
        f["combatTurn"]["playerTurn"] = json!(true);
        coach.update(&f);
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::CombatReady);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        coach.request_combat();
        coach.request_combat();
        finish_live(&mut coach);
        for (key, target) in [("hand:a", ""), ("hand:c", "slug:2"), ("hand:b", "slug:1")] {
            let advice = coach.advice.as_ref().expect("current plan");
            assert_eq!(advice.choice.as_deref(), Some(key));
            assert_eq!(advice.combat_target().unwrap_or(""), target);
            coach.request_combat();
            play(&mut f, key, target);
            coach.update(&f);
            finish_live(&mut coach);
        }
        assert!(coach.advice.is_none());
        f["inCombat"] = json!(true);
        f["screen"] = json!("selection");
        coach.update(&f);
        finish_live(&mut coach);
        assert!(coach.advice.is_none());
        assert!(coach.history.iter().any(|row| row.input["screen"] == "selection"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn only_current_model_replies_become_live_advice() {
        let calls = Arc::new(AtomicU64::new(0));
        let stats_calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let stats_count = stats_calls.clone();
        let base = spawn_mock(move |_, path, _, body| {
            if path != "/api/model" {
                stats_count.fetch_add(1, Ordering::SeqCst);
                return (429, "Retry-After: 60\r\n", "{}".into());
            }
            let body: Value = serde_json::from_str(body).unwrap();
            let data: Value = serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
            let legal = items(&data["game"], "options");
            assert_eq!(legal.len(), 1);
            assert_eq!(legal[0]["ref"], "strike");
            let call = count.fetch_add(1, Ordering::SeqCst);
            let reply = match call {
                0 => reward_reply("strike", "", &["strike"]),
                1 => reward_reply("uncertain", "", &["strike"]),
                _ => return (401, "", "{}".into()),
            };
            (200, "", anthropic_response(&reply))
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.queue = worker(coach.rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
            (remote::Codex::with_base_url(base), Ok(http))
        });
        let mut frame = json!({"screen":"reward", "run":{"character":"IRONCLAD","energy":1},
            "enemies":[{"id":"enemy:2","name":"Slug"}],
            "options":[{"id":"strike","kind":"card","cost":1,"target":"AnyEnemy","targets":["enemy:2"]},
                       {"id":"expensive","kind":"card","cost":3,"enabled":false}]});
        coach.update(&frame);
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::NeedsSetup);
        coach.settings.ai_enabled = true;
        coach.refresh();
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::NeedsSetup);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(stats_calls.load(Ordering::SeqCst), 0);
        let profile = coach
            .settings
            .profile(&coach.settings.live_profile)
            .unwrap()
            .clone();
        settings::write_key(&coach.dir, &profile, "mock-key").unwrap();
        coach.set_offline(true);
        finish_live(&mut coach);
        assert!(coach.advice.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(stats_calls.load(Ordering::SeqCst), 0);

        coach.set_offline(false);
        assert_eq!(coach.live_state, LiveState::Waiting);
        finish_live(&mut coach);
        let accepted = coach.advice.clone().unwrap();
        assert_eq!(accepted.choice.as_deref(), Some("strike"));
        assert!(stats_calls.load(Ordering::SeqCst) > 0);
        assert_eq!(coach.history[0].advice.as_ref(), Some(&accepted));
        let old_rev = coach.rev.load(Ordering::Acquire);
        frame["turn"] = json!(2);
        coach.update(&frame);
        coach.handle(Event::Live(old_rev, Ok(accepted.clone())));
        assert!(coach.advice.is_none());
        finish_live(&mut coach);
        let abstention = coach.advice.as_ref().unwrap();
        assert!(abstention.choice.is_none());
        assert_eq!(abstention.detail, "Model reasoning");
        frame["turn"] = json!(3);
        coach.update(&frame);
        finish_live(&mut coach);
        assert!(matches!(&coach.live_state, LiveState::Failed(e) if e == "HTTP 401"));
        assert!(coach.advice.is_none());
        assert!(coach.history[0].advice.is_none());
        let old_rev = coach.rev.load(Ordering::Acquire);
        let mut disabled = coach.settings.clone();
        disabled.ai_enabled = false;
        coach.apply_settings(disabled, &profile.id, None).unwrap();
        coach.handle(Event::Live(old_rev, Ok(accepted)));
        finish_live(&mut coach);
        assert!(coach.advice.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn model_validation_rejects_invalid_targets_bundles_and_incomplete_replies() {
        let combat = json!({"screen":"combat","run":{"energy":2},"options":[
            {"id":"attack","target":"AnyEnemy","targets":["enemy:1"]}]});
        let shop = json!({"screen":"shop","run":{"gold":10},"options":[
            {"id":"a","kind":"card","cost":8},{"id":"b","kind":"card","cost":8}]});
        let mut over_budget = model_reply("a", "", &["a", "b"]);
        let reward = json!({"screen":"reward","options":[{"id":"a"},{"id":"b"}]});
        let mut missing_condition = reward_reply("a", "b", &["a", "b"]);
        missing_condition["ratings"][0]["betterWhen"] = json!("   ");
        over_budget["bundle"] = json!(["a", "b"]);
        let mut incomplete = model_reply("uncertain", "", &["attack"]);
        incomplete.as_object_mut().unwrap().remove("bundle");
        for (frame, reply, expected) in [
            (
                &combat,
                json!({"steps":[{"ref":"attack","target":"enemy:2"}],"reason":"attack"}),
                "Target no longer available",
            ),
            (&shop, incomplete, "Invalid model advice format"),
            (&shop, over_budget, "Invalid purchase budget"),
            (&reward, reward_reply("a", "a", &["a","b"]), "Invalid reward alternative"),
            (&reward, reward_reply("uncertain", "b", &["a","b"]), "Invalid reward alternative"),
            (&reward, reward_reply("a", "b", &["a"]), "Missing option comparison"),
            (&reward, missing_condition, "Invalid reward condition"),
        ] {
            let base = spawn_mock(move |_, _, _, _| (200, "", anthropic_response(&reply)));
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((base, Duration::from_secs(2)));
            let result = remote::advise(
                &http,
                &Profile::default(),
                "mock",
                frame,
                &Value::Null,
                "test",
                true,
                false,
                &|| true,
            );
            assert_eq!(result.unwrap_err(), expected);
        }
        let base = spawn_mock(|_, _, _, _| {
            thread::sleep(Duration::from_millis(300));
            (200, "", "{}".into())
        });
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((base, Duration::from_millis(50)));
        assert_eq!(
            remote::advise(
                &http,
                &Profile::default(),
                "mock",
                &combat,
                &Value::Null,
                "test",
                true,
                false,
                &|| true
            )
            .unwrap_err(),
            "Request timed out"
        );
    }

    fn reward_frame(version: &str) -> Value {
        json!({
            "protocol": 1,
            "gameVersion": version,
            "session": "live-test",
            "connected": true,
            "screen": "reward",
            "run": {
                "character": "IRONCLAD",
                "players": 1,
                "floor": 4,
                "act": 1,
                "hp": 75,
                "maxHp": 80,
                "gold": 134,
                "deck": [
                    {"id": "STRIKE_IRONCLAD", "modelId": "STRIKE_IRONCLAD", "kind": "card", "name": "타격", "rarity": "Basic"},
                    {"id": "DARK_EMBRACE", "modelId": "DARK_EMBRACE", "kind": "card", "name": "어둠의 포옹", "rarity": "Rare"}
                ],
                "relics": [
                    {"id": "BURNING_BLOOD", "modelId": "BURNING_BLOOD", "kind": "relic", "name": "불타는 혈액"}
                ],
                "potions": []
            },
            "options": [
                {"id": "BODY_SLAM", "modelId": "BODY_SLAM", "kind": "card", "name": "몸통 박치기", "enabled": true, "cost": 1, "key": "reward:0:BODY_SLAM"},
                {"id": "ASHEN_STRIKE", "modelId": "ASHEN_STRIKE", "kind": "card", "name": "잿빛 타격", "enabled": true, "cost": 1, "key": "reward:1:ASHEN_STRIKE"},
                {"id": "IRON_WAVE", "modelId": "IRON_WAVE", "kind": "card", "name": "철의 파동", "enabled": true, "cost": 1, "key": "reward:2:IRON_WAVE"},
                {"id": "SKIP", "kind": "skip", "name": "넘기기", "enabled": true, "key": "reward:3:SKIP"}
            ],
            "enemies": [],
            "map": {},
            "seq": 1
        })
    }

    #[test]
    fn reward_combines_pick_coach_draft_advice_and_metrics_with_key_header() {
        let saw_key = Arc::new(AtomicBool::new(false));
        let saw_deck_field = Arc::new(AtomicBool::new(false));
        let model_calls = Arc::new(AtomicU64::new(0));
        let calls = model_calls.clone();
        let sk = saw_key.clone();
        let sd = saw_deck_field.clone();
        let base = spawn_mock(move |method, target, head, body| {
            if target == "/api/model" {
                calls.fetch_add(1, Ordering::SeqCst);
                let refs = [
                    "reward:3:SKIP",
                    "reward:1:ASHEN_STRIKE",
                    "reward:0:BODY_SLAM",
                    "reward:2:IRON_WAVE",
                ];
                return (
                    200,
                    "",
                    anthropic_response(&reward_reply("uncertain", "", &refs)),
                );
            }
            if head
                .to_ascii_lowercase()
                .contains("x-api-key: scx_live_test_key")
            {
                sk.store(true, Ordering::SeqCst);
            }
            if target.starts_with("/api/guides?search=IRONCLAD") {
                return (200, "", json!([
                    {"slug":"deck-guide","title":"Guide","summary":"Deck interactions","updated":null,"date":"2026-04-02"},
                    {"slug":"unrelated","title":"Other","summary":"Unrelated guide"}
                ]).to_string());
            }
            if target.starts_with("/api/guides/deck-guide") {
                return (200, "", json!({"content":"Unrelated text.\nAn option is [[Ashen Strike]].\nPair [[Ashen Strike]] with [[Dark Embrace]]."}).to_string());
            }
            if target.starts_with("/api/guides/unrelated") {
                return (200, "", json!({"content":"Another deck altogether."}).to_string());
            }
            if target.starts_with("/api/runs/metrics/cards") {
                return (
                    200,
                    "",
                    json!({
                        "entity_type": "cards",
                        "bracket": "solo:v0.111.1",
                        "character": "IRONCLAD",
                        "data_through": "2026-12-02",
                        "rows": [
                            {"id":"BODY_SLAM","upgraded":false,"score":69,"tier":"B","elo":1417.9,"win_rate":29.5,"pick_rate":11.7,"pick_rate_by_act":[10.9,11.1,15.9],"lift":-5.4,"picks":928,"offered":8186},
                            {"id":"ASHEN_STRIKE","upgraded":false,"score":74,"tier":"A","elo":1510.0,"win_rate":36.2,"pick_rate":18.4,"pick_rate_by_act":[18.0,19.1,17.5],"lift":2.3,"lift_n":1100,"picks":1120,"offered":6200},
                            {"id":"IRON_WAVE","upgraded":false,"score":47,"tier":"D","elo":1433.2,"win_rate":22.4,"pick_rate":13.8,"pick_rate_by_act":[15.4,13.1,8.7],"lift":-8.5,"picks":1139,"offered":8577}
                        ]
                    })
                    .to_string(),
                );
            }
            if target.starts_with("/api/runs/scores/cards") {
                return (
                    200,
                    "",
                    json!({
                        "SKIP": {"elo": 1666.6, "pick_rate": 30.2, "offered": 10000, "off_act": [5000, 3000, 2000], "pick_act": [1100, 900, 700]}
                    })
                    .to_string(),
                );
            }
            if target.starts_with("/api/runs/pick-coach") {
                return (
                    200,
                    "",
                    json!({
                        "available": true,
                        "character": "IRONCLAD",
                        "target": {"name": "소멸 아이언클래드", "similarity": 86.0},
                        "offers": [
                            {"id":"ASHEN_STRIKE","coach_score":14.5,"winner_support":42.0,"commitment_delta":3.2,"take_score":0.42,"take_base":0.20},
                            {"id":"BODY_SLAM","coach_score":6.0,"winner_support":15.0,"commitment_delta":-1.0,"take_score":0.14,"take_base":0.14},
                            {"id":"IRON_WAVE","coach_score":2.1,"winner_support":5.0,"commitment_delta":-2.1,"take_score":0.13,"take_base":0.13}
                        ]
                    })
                    .to_string(),
                );
            }
            if method == "POST" && target == "/api/draft-advice" {
                let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
                if parsed["deck"].is_array() && parsed["offered"].is_array() {
                    sd.store(true, Ordering::SeqCst);
                }
                return (
                    200,
                    "",
                    json!({
                        "ranked": [
                            {"id":"ASHEN_STRIKE","score":0.8236,"base":0.2038,"reasons":[{"from":"cards:DARK_EMBRACE","lift":1.92,"winrate":0.4495}]},
                            {"id":"BODY_SLAM","score":0.138,"base":0.138,"reasons":[]},
                            {"id":"IRON_WAVE","score":0.136,"base":0.136,"reasons":[]}
                        ]
                    })
                    .to_string(),
                );
            }
            (404, "", "{}".into())
        });

        let mut http = remote::client().unwrap();
        http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
        let mut codex = remote::Codex::with_base_url(base);
        codex.set_api_key(Some("scx_live_test_key".into()));
        let frame = decision::semantic(&reward_frame("v0.111.1"));
        let stats = codex.data(&http, &frame, true, false, || true);
        assert!(saw_key.load(Ordering::SeqCst));
        assert!(saw_deck_field.load(Ordering::SeqCst));
        assert_eq!(items(&stats, "guideOpinions").len(), 1);
        let guide = &stats["guideOpinions"][0];
        assert_eq!(guide["date"], "2026-04-02");
        assert_eq!(guide["excerpts"][0], "Pair [[Ashen Strike]] with [[Dark Embrace]].");
        let card = &stats["reward:1:ASHEN_STRIKE"];
        assert_eq!(card["winPct"], 36.2);
        assert_eq!(card["coachScore"], 14.5);
        assert!(items(card, "drivers")
            .iter()
            .any(|d| d.as_str().is_some_and(|text| text.contains("어둠의 포옹"))));
        assert_eq!(stats["reward:3:SKIP"]["count"], 5000);
        let advice = remote::advise(
            &http,
            &Profile::default(),
            "mock",
            &frame,
            &stats,
            "test",
            false,
            false,
            &|| true,
        )
        .unwrap();
        assert_eq!(model_calls.load(Ordering::SeqCst), 1);
        assert!(advice.choice.is_none());
        let ash = advice
            .insights
            .iter()
            .find(|i| i.key == "reward:1:ASHEN_STRIKE")
            .unwrap();
        assert_eq!((ash.lift, ash.pick_or_buy_rate), (Some(2.3), Some(18.0)));
        assert_eq!(
            (ash.sample, ash.taken, ash.rate_act, ash.lift_sample),
            (Some(6200), Some(1120), Some(1), Some(1100))
        );
        let skip = advice
            .insights
            .iter()
            .find(|i| i.key == "reward:3:SKIP")
            .unwrap();
        assert_eq!(
            (skip.sample, skip.taken, skip.rate_act, skip.lift),
            (Some(5000), Some(1100), Some(1), None)
        );
        assert_eq!(stats["_meta"]["widened"], false);
        assert_eq!(stats["_meta"]["appliedScope"], "solo:v0.111.1");
        assert!(s(&stats["_meta"], "archetype").contains("소멸 아이언클래드"));
    }

    #[test]
    fn reward_widens_scope_and_reports_fallback_when_patch_sample_is_insufficient() {
        let base = spawn_mock(|_, target, _, _| {
            if target.contains("solo%3Av0.999.0") || target.contains("solo:v0.999.0") {
                return (400, "", "{\"detail\":\"unknown bracket\"}".into());
            }
            if target.starts_with("/api/runs/metrics/cards") {
                return (
                    200,
                    "",
                    json!({
                        "bracket": "solo",
                        "data_through": "2026-12-02",
                        "rows": [
                            {"id":"BODY_SLAM","upgraded":false,"score":69,"tier":"B","win_rate":30.2,"pick_rate":10.9,"offered":50000,"picks":5000},
                            {"id":"ASHEN_STRIKE","upgraded":false,"score":85,"tier":"S","win_rate":41.0,"pick_rate":24.0,"offered":40000,"picks":8000},
                            {"id":"IRON_WAVE","upgraded":false,"score":33,"tier":"F","win_rate":22.0,"pick_rate":11.6,"offered":50000,"picks":6000}
                        ]
                    })
                    .to_string(),
                );
            }
            (404, "", "{}".into())
        });

        let http = remote::client().unwrap();
        let mut codex = remote::Codex::with_base_url(base);
        let frame = decision::semantic(&reward_frame("v0.999.0"));
        let stats = codex.data(&http, &frame, false, false, || true);
        assert_eq!(stats["_meta"]["widened"], true);
        assert_eq!(stats["_meta"]["requestedScope"], "solo:v0.999.0");
        assert_eq!(stats["_meta"]["appliedScope"], "solo");
    }

    #[test]
    fn neow_relic_offers_use_relic_pick_samples_instead_of_event_shares() {
        let base = spawn_mock(|_, target, _, body| {
            if target == "/api/model" {
                let body: Value = serde_json::from_str(body).unwrap();
                let input: Value =
                    serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
                let refs: Vec<_> = items(&input["game"], "options")
                    .iter()
                    .map(|o| s(o, "ref"))
                    .collect();
                return (
                    200,
                    "",
                    anthropic_response(&model_reply("uncertain", "", &refs)),
                );
            }
            if target.starts_with("/api/runs/metrics/relics")
                && target.contains("character=IRONCLAD")
            {
                let patch = target.contains("v0.111.1");
                let rows: Vec<_> = [("GOLDEN_PEARL", 4, 2, -4.7), ("WINGED_BOOTS", 4, 1, -5.6),
                    ("LARGE_CAPSULE", 6, 3, -1.5)].into_iter().map(|(id, offered, picked, lift)| {
                    json!({"id":id, "offered":if patch {0} else {offered}, "picked":if patch {0} else {picked},
                        "pick_rate":(!patch).then_some(100.0 * picked as f64 / offered as f64),
                        "picks":1200,"lift_n":1150,"win_rate":19.0,"lift":if patch {-11.2} else {lift}})
                }).collect();
                return (
                    200,
                    "",
                    json!({"bracket":if patch {"solo:v0.111.1"} else {"solo"},
                    "character":"IRONCLAD","entity_type":"relics","rows":rows})
                    .to_string(),
                );
            }
            (200, "", json!({"rows":[]}).to_string())
        });
        let options: Vec<_> = ["GOLDEN_PEARL","WINGED_BOOTS","LARGE_CAPSULE"].into_iter()
            .map(|id| json!({"id":format!("NEOW.pages.INITIAL.options.{id}"),"kind":"event","modelId":id}))
            .collect();
        let frame = decision::semantic(
            &json!({"screen":"ancient","eventId":"NEOW","gameVersion":"v0.111.1",
            "run":{"character":"IRONCLAD","players":1}, "options":options}),
        );
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
        let mut codex = remote::Codex::with_base_url(base);
        let stats = codex.data(&http, &frame, false, false, || true);
        let advice = remote::advise(
            &http,
            &Profile::default(),
            "mock",
            &frame,
            &stats,
            "test",
            false,
            false,
            &|| true,
        )
        .unwrap();
        for (id, rate, offered, taken, lift) in [
            ("GOLDEN_PEARL", 50.0, 4, 2, -4.7),
            ("WINGED_BOOTS", 25.0, 4, 1, -5.6),
            ("LARGE_CAPSULE", 50.0, 6, 3, -1.5),
        ] {
            let opt = &stats[format!("NEOW.pages.INITIAL.options.{id}")];
            assert_eq!(opt["rate"], rate, "{id}");
            assert_eq!(opt["count"], offered);
            assert_eq!(opt["picks"], taken);
            assert_eq!(opt["lift"], lift);
            assert_eq!(opt["liftSample"], 1150);
            assert_eq!(opt["freeRelicOffer"], true);
            assert_eq!(opt["scope"], "solo");
            let insight = advice.insights.iter().find(|i| i.id == id).unwrap();
            assert!(insight.free_relic_offer);
            assert_eq!(insight.pick_or_buy_rate, Some(rate));
            assert_eq!(
                (insight.taken, insight.sample),
                (Some(taken), Some(offered))
            );
        }
        assert_eq!(stats["_meta"]["widened"], true);
    }

    #[test]
    fn shop_event_rest_and_combat_connect_to_codex_endpoints() {
        let saw_plural_pairings = Arc::new(AtomicBool::new(false));
        let sp = saw_plural_pairings.clone();
        let base = spawn_mock(move |_, target, _, _| {
            if target.starts_with("/api/runs/metrics/shops") {
                return (
                    200,
                    "",
                    json!({"bracket":"solo","rows":[{"entity_type":"cards","id":"POMMEL_STRIKE","seen":56470,"bought":1381,"buy_rate":2.4,"win_rate":39.4,"lift":-0.8}]}).to_string(),
                );
            }
            if target.starts_with("/api/runs/deck-advisor") {
                return (
                    200,
                    "",
                    json!({"available":true,"items":[{"id":"POMMEL_STRIKE","etype":"cards","support":48.7,"name":"폼멜 타격"}]}).to_string(),
                );
            }
            if target.starts_with("/api/pairings/cards/CINDER") {
                sp.store(true, Ordering::SeqCst);
                return (
                    200,
                    "",
                    json!({"partners":{"cards":[{"id":"POMMEL_STRIKE","npmi":0.22,"winrate":0.41}],"relics":[]}}).to_string(),
                );
            }
            if target.starts_with("/api/runs/metrics/events") {
                return (
                    200,
                    "",
                    json!({"bracket":"solo:v0.111.1","rows":[
                        {"event":"SPIRALING_WHIRLPOOL","option":"OBSERVE","chosen":79282,"share":64.5,"win_rate":25.2,"lift":-0.5},
                        {"event":"SPIRALING_WHIRLPOOL","option":"DRINK","chosen":43694,"share":35.5,"win_rate":18.0,"lift":-7.1}
                    ]}).to_string(),
                );
            }
            if target.starts_with("/api/runs/metrics/campfires") {
                return (
                    200,
                    "",
                    json!({"bracket":"solo:v0.111.1","rows":[
                        {"choice":"HEAL","chosen":3991541,"share":45.4,"win_rate":29.3,"lift":-10.2,"low_hp_share":68.1},
                        {"choice":"SMITH","chosen":4500000,"share":53.0,"win_rate":41.2,"lift":2.1,"low_hp_share":18.0}
                    ]}).to_string(),
                );
            }
            if target.starts_with("/api/runs/encounter-stats") {
                return (
                    200,
                    "",
                    json!({"encounters":[{"encounter_id":"SLUDGE_SPINNER_WEAK","act":1,"room_type":"monster","total":1000,"fatal":20,"avg_damage":7.5,"avg_turns":3.5,"characters":[{"character":"IRONCLAD","total":500,"fatal":10,"avg_damage":8.4,"avg_turns":4.0}]}]}).to_string(),
                );
            }
            (404, "", "{}".into())
        });

        let http = remote::client().unwrap();
        let mut codex = remote::Codex::with_base_url(base);

        // Shop
        let shop = decision::semantic(&json!({
            "protocol":1,"gameVersion":"v0.111.1","session":"s","screen":"shop",
            "run":{"character":"IRONCLAD","players":1,"act":1,"hp":75,"maxHp":80,"gold":134,"deck":[{"id":"CINDER","modelId":"CINDER","name":"잿불","rarity":"Common"}],"relics":[],"potions":[]},
            "options":[
                {"id":"POMMEL_STRIKE","modelId":"POMMEL_STRIKE","kind":"card","name":"폼멜 타격","cost":26,"energyCost":1,"onSale":true,"enabled":true,"key":"shop:0:POMMEL_STRIKE"},
                {"id":"LEAVE","kind":"leave","name":"나가기","enabled":true,"key":"LEAVE"}
            ]
        }));
        let shop_stats = codex.data(&http, &shop, false, false, || true);
        assert_eq!(shop_stats["shop:0:POMMEL_STRIKE"]["lift"], -0.8);
        assert!(saw_plural_pairings.load(Ordering::SeqCst));
        assert!(!items(&shop_stats["_meta"], "deckSuggestions").is_empty());

        // Event
        let event = decision::semantic(&json!({
            "protocol":1,"gameVersion":"v0.111.1","session":"s","screen":"event","eventId":"SPIRALING_WHIRLPOOL",
            "run":{"character":"IRONCLAD","players":1,"act":1,"hp":78,"maxHp":80,"gold":117,"deck":[],"relics":[],"potions":[]},
            "options":[
                {"id":"SPIRALING_WHIRLPOOL.pages.INITIAL.options.OBSERVE","key":"SPIRALING_WHIRLPOOL.pages.INITIAL.options.OBSERVE","kind":"event","name":"관찰한다","description":"관찰한다\n인챈트","enabled":true},
                {"id":"SPIRALING_WHIRLPOOL.pages.INITIAL.options.DRINK","key":"SPIRALING_WHIRLPOOL.pages.INITIAL.options.DRINK","kind":"event","name":"마신다","description":"마신다\n체력을 26 회복합니다.","enabled":true}
            ]
        }));
        let ev_stats = codex.data(&http, &event, false, false, || true);
        assert_eq!(
            ev_stats["SPIRALING_WHIRLPOOL.pages.INITIAL.options.DRINK"]["lift"],
            -7.1
        );
        assert!(ev_stats["SPIRALING_WHIRLPOOL.pages.INITIAL.options.OBSERVE"]["rate"].is_number());

        // Rest
        let rest = decision::semantic(&json!({
            "protocol":1,"gameVersion":"v0.111.1","session":"s","screen":"rest",
            "run":{"character":"IRONCLAD","players":1,"act":1,"hp":65,"maxHp":80,"gold":79,"deck":[],"relics":[],"potions":[]},
            "options":[
                {"id":"HEAL","key":"HEAL","kind":"rest","name":"휴식","heal":24,"enabled":true},
                {"id":"SMITH","key":"SMITH","kind":"rest","name":"재련","enabled":true}
            ]
        }));
        let rest_stats = codex.data(&http, &rest, false, false, || true);
        assert_eq!(rest_stats["HEAL"]["lift"], -10.2);
        assert_eq!(rest_stats["HEAL"]["count"], 3991541);

        // Combat encounter danger
        let combat = decision::semantic(&json!({
            "protocol":1,"gameVersion":"v0.111.1","session":"s","screen":"combat",
            "run":{"character":"IRONCLAD","players":1,"act":1,"hp":80,"maxHp":80,"energy":3,"block":0,"encounterId":"SLUDGE_SPINNER_WEAK","deck":[],"relics":[],"potions":[]},
            "options":[{"id":"STRIKE_IRONCLAD","modelId":"STRIKE_IRONCLAD","kind":"card","name":"타격","cost":1,"damage":6,"target":"AnyEnemy","targets":["SLUDGE_SPINNER:1"],"enabled":true,"playable":true,"key":"hand:0:STRIKE_IRONCLAD"}],
            "enemies":[{"id":"SLUDGE_SPINNER:1","modelId":"SLUDGE_SPINNER","name":"오물팽이","hp":39,"maxHp":39,"hittable":true,"damage":8,"hits":1,"intent":"Attack"}]
        }));
        let combat_stats = codex.data(&http, &combat, false, false, || true);
        assert!(items(&combat_stats["_meta"], "encounterRisks")
            .iter()
            .any(|v| v
                .as_str()
                .is_some_and(|s| s.contains("SLUDGE_SPINNER_WEAK"))));
    }

    #[test]
    fn public_data_reports_rate_limit_and_cancels_stale_requests() {
        let base = spawn_mock(|_, target, _, _| {
            if target.starts_with("/api/runs/metrics/cards") {
                return (429, "Retry-After: 45\r\n", "{\"detail\":\"rate limit\"}".into());
            }
            (429, "Retry-After: 45\r\n", "{}".into())
        });
        let http = remote::client().unwrap();
        let mut codex = remote::Codex::with_base_url(base);
        let frame = decision::semantic(&reward_frame("v0.111.1"));
        let stats = codex.data(&http, &frame, false, false, || true);
        assert!(s(&stats["_meta"], "statusNote").contains("45s"));

        // Stale request: active() returns false while server sleeps
        let slow_base = spawn_mock(|_, _, _, _| {
            thread::sleep(Duration::from_millis(250));
            (200, "", "{\"rows\":[]}".into())
        });
        let mut slow_codex = remote::Codex::with_base_url(slow_base);
        let active_flag = Arc::new(AtomicBool::new(true));
        let flag_clone = active_flag.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(40));
            flag_clone.store(false, Ordering::SeqCst);
        });
        let cancelled = slow_codex.data(&http, &frame, false, false, || {
            active_flag.load(Ordering::SeqCst)
        });
        assert!(cancelled["reward:0:BODY_SLAM"].is_null());
    }

    #[test]
    fn codex_key_lifecycle_and_connection_test_distinguish_errors() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(settings::optional_codex_key(dir.path()).unwrap(), None);
        settings::write_codex_key(dir.path(), "scx_first_key_1234").unwrap();
        assert_eq!(
            settings::optional_codex_key(dir.path()).unwrap().as_deref(),
            Some("scx_first_key_1234")
        );
        assert!(dir
            .path()
            .join("spiresmith-keys/spire-codex.txt")
            .is_file());
        settings::write_codex_key(dir.path(), "scx_second_key_5678").unwrap();
        assert_eq!(
            settings::optional_codex_key(dir.path()).unwrap().as_deref(),
            Some("scx_second_key_5678")
        );
        settings::write_codex_key(dir.path(), "").unwrap();
        assert!(!dir
            .path()
            .join("spiresmith-keys/spire-codex.txt")
            .exists());

        let base = spawn_mock(|_, target, head, _| {
            if target == "/health" {
                return (200, "", "{\"ok\":true}".into());
            }
            if head.to_ascii_lowercase().contains("x-api-key: scx_bad_key") {
                return (401, "", "{\"detail\":\"invalid key\"}".into());
            }
            if head.to_ascii_lowercase().contains("x-api-key: scx_rl_key") {
                return (429, "Retry-After: 12\r\n", "{\"detail\":\"rate limited\"}".into());
            }
            (200, "X-RateLimit-Remaining: 59\r\n", "{\"versions\":[\"v0.111.1\"]}".into())
        });
        let http = remote::client().unwrap();
        let ok_pub = remote::test_codex_at(&http, &base, None, false).unwrap();
        assert!(ok_pub.contains("공개 API"));
        let ok_key = remote::test_codex_at(&http, &base, Some("scx_good_key"), false).unwrap();
        assert!(ok_key.contains("59"));
        let bad_key = remote::test_codex_at(&http, &base, Some("scx_bad_key"), false).unwrap_err();
        assert!(bad_key.contains("거부"));
        let rl_key = remote::test_codex_at(&http, &base, Some("scx_rl_key"), false).unwrap_err();
        assert!(rl_key.contains("12s"));
    }

    #[test]
    fn review_stats_fetches_entity_history_and_similar_runs_with_key_header() {
        let saw_key = Arc::new(AtomicBool::new(false));
        let saw_history = Arc::new(AtomicBool::new(false));
        let k_flag = saw_key.clone();
        let h_flag = saw_history.clone();

        let base = spawn_mock(move |_, target, head, _| {
            if head.to_ascii_lowercase().contains("x-api-key: scx_review_key") {
                k_flag.store(true, Ordering::SeqCst);
            }
            if target.starts_with("/api/runs/stats/cards/ARMAMENTS/history") {
                h_flag.store(true, Ordering::SeqCst);
                return (
                    200,
                    "",
                    json!({
                        "history": [
                            {"date": "11-01", "elo": 1490.0},
                            {"date": "11-15", "elo": 1525.0},
                            {"date": "12-01", "elo": 1545.0}
                        ]
                    })
                    .to_string(),
                );
            }
            if target.starts_with("/api/runs/stats/cards/ARMAMENTS") {
                return (
                    200,
                    "",
                    json!({"win_rate": 28.4, "pick_rate": 41.2, "elo": 1545.0, "picks": 1840})
                        .to_string(),
                );
            }
            if target.starts_with("/api/runs/list") {
                return (
                    200,
                    "",
                    json!({
                        "runs": [
                            {"run_hash": "win01", "ascension": 10, "archetype": "Strength", "deck": ["ARMAMENTS", "POMMEL_STRIKE"]}
                        ]
                    })
                    .to_string(),
                );
            }
            (404, "", "{}".into())
        });

        let http = remote::client().unwrap();
        let mut codex = remote::Codex::with_base_url(base);
        codex.set_api_key(Some("scx_review_key".into()));

        let input = decision::semantic(&json!({
            "screen": "reward",
            "run": {"character": "IRONCLAD", "act": 1, "floor": 4},
            "options": [
                {"id": "ARMAMENTS", "modelId": "ARMAMENTS", "kind": "card", "name": "전투장비", "enabled": true, "key": "reward:0:ARMAMENTS"},
                {"id": "SKIP", "kind": "skip", "name": "넘기기", "enabled": true, "key": "reward:1:SKIP"}
            ]
        }));
        let advice = Advice {
            id: "r1".into(),
            choice: Some("reward:0:ARMAMENTS".into()),
            ..Default::default()
        };
        let stats = codex.review_stats(&http, &input, advice.choice.as_deref(), Some("전투장비"), false, || true);
        assert!(saw_key.load(Ordering::SeqCst));
        assert!(saw_history.load(Ordering::SeqCst));
        assert_eq!(stats.entries.len(), 1);
        assert_eq!(stats.entries[0].trend.len(), 3);
        assert_eq!(stats.entries[0].elo, Some(1545.0));
        assert_eq!(stats.similar_runs.len(), 1);
        assert!(stats.similar_runs[0].label.contains("Strength"));
    }
}
