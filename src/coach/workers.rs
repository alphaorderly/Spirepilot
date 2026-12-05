use super::settings::{CodexBracket, Profile, TierDisplayMode};
use super::strategy::{self, CombatStrategy};
use super::tier_pack::{self, ImportReport};
use super::{remote, Advice};
use serde_json::Value;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc::{self, Sender},
    Arc, Mutex,
};
use std::thread;
use std::time::{Duration, Instant};

pub(super) struct LiveJob {
    pub(super) rev: u64,
    pub(super) input: Value,
    /// None fetches public statistics only, for a scene without a usable AI profile.
    pub(super) profile: Option<(Profile, String)>,
    pub(super) codex_key: Option<String>,
    pub(super) codex_bracket: CodexBracket,
    pub(super) tier_display: TierDisplayMode,
    pub(super) custom_pack: Option<tier_pack::TierPack>,
    pub(super) combat_focus: String,
    pub(super) strategy: Option<CombatStrategy>,
    pub(super) en: bool,
}
pub(super) struct StrategyJob {
    pub(super) rev: u64,
    pub(super) key: strategy::StrategyKey,
    pub(super) input: Value,
    pub(super) profile: Profile,
    pub(super) secret: String,
    pub(super) en: bool,
}
pub(super) enum Event {
    Live(u64, Result<Advice, String>),
    Strategy(u64, strategy::StrategyKey, Result<CombatStrategy, String>),
    /// Public statistics ahead of the model. `true` when no model reply follows.
    Stats(u64, Option<Advice>, bool),
    Models(u64, Result<Vec<String>, String>),
    Test(u64, Result<(), String>),
    CodexTest(u64, Result<String, String>),
    TierImport(u64, Result<(tier_pack::TierPack, ImportReport), String>),
}
/// Latest-wins hand-off to one worker thread: a newer job replaces one the worker has not started.
pub(super) struct JobQueue<T> {
    latest: Arc<Mutex<Option<T>>>,
    wake: mpsc::SyncSender<()>,
}
impl<T> JobQueue<T> {
    pub(super) fn new() -> (Self, Arc<Mutex<Option<T>>>, mpsc::Receiver<()>) {
        let (wake, rx) = mpsc::sync_channel::<()>(1);
        let latest = Arc::new(Mutex::new(None));
        (Self { wake, latest: latest.clone() }, latest, rx)
    }
    pub(super) fn submit(&self, job: T) -> bool {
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
pub(super) fn worker(
    rev: Arc<AtomicU64>,
    tx: Sender<Event>,
    connect: impl FnOnce() -> (remote::Codex, Result<remote::Client, String>) + Send + 'static,
) -> JobQueue<LiveJob> {
    let (queue, pending, rx) = JobQueue::<LiveJob>::new();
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
            let combat = job.input["screen"] == "combat";
            let model = job.profile.is_some();
            // Combat plans use the live hand only; combat statistics come from a separate stats-only job.
            let data = if combat && model {
                Value::Null
            } else {
                codex.data_with_tiers(
                    http,
                    &job.input,
                    model,
                    job.en,
                    remote::TierQuery {
                        bracket: job.codex_bracket,
                        display: job.tier_display,
                        custom_pack: job.custom_pack.as_ref(),
                    },
                    || current() && Instant::now() < deadline,
                )
            };
            if !current() {
                continue;
            }
            // Statistics arrive in well under the model's latency, so show them first.
            if !combat || !model {
                let early = remote::preview(&job.input, &data, job.en);
                let _ = tx.send(Event::Stats(job.rev, early, job.profile.is_none()));
            }
            let Some((profile, secret)) = &job.profile else {
                continue;
            };
            let answer = remote::advise_with_focus(
                http,
                profile,
                secret,
                &job.input,
                &data,
                &job.combat_focus,
                job.strategy.as_ref(),
                job.en,
                &current,
            );
            let _ = tx.send(Event::Live(job.rev, answer));
        }
    });
    queue
}

/// Second worker for whole-combat strategy, so a slow analysis model never delays turn briefings.
/// `rev` changes only when the combat or its phase does, not on every board change.
pub(super) fn strategy_worker(
    rev: Arc<AtomicU64>,
    tx: Sender<Event>,
    connect: impl FnOnce() -> Result<remote::Client, String> + Send + 'static,
) -> JobQueue<StrategyJob> {
    let (queue, pending, rx) = JobQueue::<StrategyJob>::new();
    thread::spawn(move || {
        let client = connect();
        while rx.recv().is_ok() {
            let Some(job) = pending.lock().ok().and_then(|mut slot| slot.take()) else {
                continue;
            };
            let current = || rev.load(Ordering::Acquire) == job.rev;
            if !current() {
                continue;
            }
            let answer = match &client {
                Ok(http) => strategy::request(http, &job.profile, &job.secret, &job.input, job.en, &current),
                Err(e) => Err(e.clone()),
            };
            let _ = tx.send(Event::Strategy(job.rev, job.key, answer));
        }
    });
    queue
}
