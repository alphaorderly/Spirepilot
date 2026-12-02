mod decision;
mod history;
mod remote;
mod settings;

pub(crate) use decision::plain;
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Advice {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub source: String,
    pub options: Vec<(String, String)>,
    pub choice: Option<String>,
    #[serde(default)]
    pub routes: Vec<Route>,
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

pub(crate) fn replay_local(frame: &Value, en: bool) -> Option<Advice> {
    let input = decision::semantic(frame);
    decision::local(&input, en, &row_id(&input), &Value::Null)
}

struct LiveJob {
    rev: u64,
    input: Value,
    id: String,
    profile: Option<(Profile, String)>,
    en: bool,
}
enum Event {
    Public(u64, Advice),
    Live(u64, Result<Advice, String>),
    Review(String, u64, Result<Advice, String>),
    Models(u64, Result<Vec<String>, String>),
    Test(u64, Result<(), String>),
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
fn worker(rev: Arc<AtomicU64>, tx: Sender<Event>) -> LiveQueue {
    let (wake, rx) = mpsc::sync_channel::<()>(1);
    let latest = Arc::new(Mutex::new(None::<LiveJob>));
    let pending = latest.clone();
    thread::spawn(move || {
        let mut codex = remote::Codex::default();
        let mut cache: HashMap<String, (Instant, Advice)> = HashMap::new();
        let client = remote::client();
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
            let data = codex.data(http, &job.input, job.profile.is_some(), || {
                current() && Instant::now() < deadline
            });
            if !current() {
                continue;
            }
            let Some(local) = decision::local(&job.input, job.en, &job.id, &data) else {
                let _ = tx.send(Event::Live(job.rev, Err("No options".into())));
                continue;
            };
            let _ = tx.send(Event::Public(job.rev, local.clone()));
            let answer = if let Some((profile, secret)) = &job.profile {
                let cache_key = signature(&json!([&job.input, profile, job.en, &data]));
                cache.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(1800));
                if let Some((_, hit)) = cache.get(&cache_key) {
                    Ok(hit.clone())
                } else {
                    let result = remote::advise(
                        http, profile, secret, &job.input, &data, &local, job.en, false, &current,
                    );
                    if let Ok(advice) = &result {
                        if cache.len() > 64 {
                            cache.clear();
                        }
                        cache.insert(cache_key, (Instant::now(), advice.clone()));
                    }
                    result
                }
            } else {
                Ok(local)
            };
            let _ = tx.send(Event::Live(job.rev, answer));
        }
    });
    LiveQueue { wake, latest }
}

pub struct Coach {
    pub settings: Settings,
    pub advice: Option<Advice>,
    pub history: Vec<HistoryRow>,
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
        let queue = worker(rev.clone(), tx.clone());
        let writer = HistoryWriter::open(dir.join(HISTORY), tx.clone());
        let mut obj = Self {
            settings: Settings::default(),
            advice: None,
            history: vec![],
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
        if self.current.as_ref() != Some(&current) {
            self.activate(current);
        }
    }
    fn activate(&mut self, current: Value) {
        self.rev.fetch_add(1, Ordering::Release);
        self.due = None;
        self.live_pending = false;
        self.current_id = row_id(&current);
        let en = self.settings.language == "en";
        self.advice = if self.settings.show_guide {
            decision::local(&current, en, &self.current_id, &Value::Null)
        } else {
            None
        };
        self.current = Some(current);
        if self.advice.is_some() {
            self.remember();
            if !self.offline {
                self.due = Some(Instant::now() + Duration::from_millis(350));
            }
        }
    }
    fn remember(&mut self) {
        let (Some(advice), Some(input)) = (&self.advice, &self.current) else {
            return;
        };
        let floor = decision::number(&input["run"], "floor").unwrap_or(0);
        let title = format!("{floor}F · {}", advice.title);
        let id = self.current_id.clone();
        if let Some(prior) = self.history.iter_mut().find(|h| h.id == id) {
            if prior.input != *input {
                prior.review = None;
                self.reviews.remove(&id);
            } else if prior.advice == *advice {
                return;
            } else if prior.advice.source.contains(" · ") && !advice.source.contains(" · ") {
                // A reopened choice initially has local advice. Keep the recorded model decision.
                return;
            }
            prior.advice = advice.clone();
            prior.input = input.clone();
            prior.title = title;
        } else {
            self.history.insert(
                0,
                HistoryRow {
                    id,
                    title,
                    advice: advice.clone(),
                    review: None,
                    actual: None,
                    input: input.clone(),
                },
            );
            self.history.truncate(HISTORY_LIMIT);
        }
        self.persist_history();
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
            let profile = if self.settings.ai_enabled {
                self.settings
                    .profile(&self.settings.live_profile)
                    .ok()
                    .and_then(|p| {
                        settings::read_key(&self.dir, p)
                            .ok()
                            .map(|k| (p.clone(), k))
                    })
            } else {
                None
            };
            if profile.is_some() || matches!(s(input, "screen"), "reward" | "shop" | "event") {
                self.live_pending = self.queue.submit(LiveJob {
                    rev: self.rev.load(Ordering::Acquire),
                    input: input.clone(),
                    id: self.current_id.clone(),
                    profile,
                    en: self.settings.language == "en",
                });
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
            Event::Public(r, a) if r == current_rev => {
                self.advice = Some(a);
                self.remember();
            }
            Event::Live(r, result) if r == current_rev => {
                self.live_pending = false;
                match result {
                    Ok(a) => {
                        self.advice = Some(a);
                        self.remember()
                    }
                    Err(e) => self.status = e,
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
    pub fn request_review(&mut self, id: &str) -> Result<(), String> {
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
        let tx = self.tx.clone();
        self.extra_jobs += 1;
        thread::spawn(move || {
            let r = remote::client().and_then(|http| {
                let deadline = Instant::now() + Duration::from_secs(12);
                let data = remote::Codex::default()
                    .data(&http, &row.input, true, || Instant::now() < deadline);
                remote::advise(
                    &http,
                    &p,
                    &secret,
                    &row.input,
                    &data,
                    &row.advice,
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
