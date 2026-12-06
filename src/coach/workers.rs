use super::settings::{CodexBracket, Profile, TierDisplayMode};
use super::tier_pack::{self, ImportReport};
use super::{remote, Advice, AiExplanation};
use crate::rl::{RlEngine, RlRecommendation, RlSearchMode, WeightPaths};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc::{self, Sender},
    Arc, Mutex,
};
use std::thread;
use std::time::{Duration, Instant};

pub(super) enum RlJob {
    Evaluate {
        rev: u64,
        frame: Value,
        search_mode: RlSearchMode,
        en: bool,
    },
    ReloadWeights(WeightPaths),
    Reset(String),
}

pub(super) struct StatsJob {
    pub(super) rev: u64,
    pub(super) input: Value,
    pub(super) codex_key: Option<String>,
    pub(super) codex_bracket: CodexBracket,
    pub(super) tier_display: TierDisplayMode,
    pub(super) custom_pack: Option<tier_pack::TierPack>,
    pub(super) en: bool,
}

pub(super) struct ExplainJob {
    pub(super) rev: u64,
    pub(super) input: Value,
    pub(super) rl: Option<RlRecommendation>,
    pub(super) profile: Profile,
    pub(super) secret: String,
    pub(super) codex_key: Option<String>,
    pub(super) codex_bracket: CodexBracket,
    pub(super) tier_display: TierDisplayMode,
    pub(super) custom_pack: Option<tier_pack::TierPack>,
    pub(super) en: bool,
}

pub(super) enum Event {
    Rl(u64, RlRecommendation),
    Stats(u64, Option<Advice>),
    Explanation(u64, String, Result<AiExplanation, String>),
    FallbackAdvice(u64, Result<Advice, String>),
    WeightProgress(String, u8),
    WeightsUpdated(Result<crate::rl::weights::UpdateOutcome, String>),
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
        (
            Self {
                wake,
                latest: latest.clone(),
            },
            latest,
            rx,
        )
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

/// Local pure-Rust `spire-mentor` RL worker. Runs automatically on every actionable frame.
pub(super) fn rl_worker(
    data_dir: PathBuf,
    rev: Arc<AtomicU64>,
    tx: Sender<Event>,
) -> mpsc::Sender<RlJob> {
    let (job_tx, job_rx) = mpsc::channel::<RlJob>();
    thread::spawn(move || {
        let mut engine = RlEngine::open(&data_dir);
        while let Ok(first) = job_rx.recv() {
            // Drain queued jobs so control commands apply in order and only the newest Evaluate runs.
            let mut eval_job: Option<(u64, Value, RlSearchMode, bool)> = None;
            let mut handle_ctrl = |job: RlJob, engine: &mut RlEngine| match job {
                RlJob::ReloadWeights(paths) => engine.reload_weights(paths),
                RlJob::Reset(reason) => engine.reset(&reason),
                RlJob::Evaluate {
                    rev: r,
                    frame,
                    search_mode,
                    en,
                } => eval_job = Some((r, frame, search_mode, en)),
            };
            handle_ctrl(first, &mut engine);
            while let Ok(next) = job_rx.try_recv() {
                handle_ctrl(next, &mut engine);
            }
            if let Some((job_rev, frame, search_mode, en)) = eval_job {
                if rev.load(Ordering::Acquire) != job_rev {
                    continue;
                }
                let rec = engine.evaluate(&frame, search_mode, en);
                if rev.load(Ordering::Acquire) == job_rev {
                    let _ = tx.send(Event::Rl(job_rev, rec));
                }
            }
        }
    });
    job_tx
}

/// Auxiliary Spire Codex statistics & custom tier-pack worker (never invokes LLM).
pub(super) fn codex_worker(
    rev: Arc<AtomicU64>,
    tx: Sender<Event>,
    connect: impl FnOnce() -> (remote::Codex, Result<remote::Client, String>) + Send + 'static,
) -> JobQueue<StatsJob> {
    let (queue, pending, rx) = JobQueue::<StatsJob>::new();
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
                let _ = tx.send(Event::Stats(job.rev, None));
                continue;
            };
            let deadline = Instant::now() + Duration::from_secs(7);
            codex.set_api_key(job.codex_key.clone());
            let tier_query = remote::TierQuery {
                bracket: job.codex_bracket,
                display: job.tier_display,
                custom_pack: job.custom_pack.as_ref(),
            };
            let data = codex.data_with_tiers(
                http,
                &job.input,
                false,
                job.en,
                tier_query,
                || current() && Instant::now() < deadline,
            );
            if !current() {
                continue;
            }
            let preview = remote::preview(&job.input, &data, job.en);
            let _ = tx.send(Event::Stats(job.rev, preview));
        }
    });
    queue
}

/// Manual-only AI explanation worker (and fallback advisor when RL does not cover a frame).
pub(super) fn explain_worker(
    rev: Arc<AtomicU64>,
    tx: Sender<Event>,
    connect: impl FnOnce() -> (remote::Codex, Result<remote::Client, String>) + Send + 'static,
) -> JobQueue<ExplainJob> {
    let (queue, pending, rx) = JobQueue::<ExplainJob>::new();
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
                if let Some(rl) = &job.rl {
                    if rl.coverage.is_supported() {
                        let _ = tx.send(Event::Explanation(
                            job.rev,
                            rl.fingerprint.clone(),
                            Err("Network client unavailable".into()),
                        ));
                        continue;
                    }
                }
                let _ = tx.send(Event::FallbackAdvice(
                    job.rev,
                    Err("Network client unavailable".into()),
                ));
                continue;
            };
            let combat = job.input["screen"] == "combat";
            let data = if combat {
                Value::Null
            } else {
                let deadline = Instant::now() + Duration::from_secs(5);
                codex.set_api_key(job.codex_key.clone());
                let tier_query = remote::TierQuery {
                    bracket: job.codex_bracket,
                    display: job.tier_display,
                    custom_pack: job.custom_pack.as_ref(),
                };
                codex.data_with_tiers(
                    http,
                    &job.input,
                    true,
                    job.en,
                    tier_query,
                    || current() && Instant::now() < deadline,
                )
            };
            if !current() {
                continue;
            }
            match job.rl {
                Some(ref rl) if rl.coverage.is_supported() => {
                    let res = remote::explain_rl(
                        http,
                        &job.profile,
                        &job.secret,
                        &job.input,
                        rl,
                        &data,
                        job.en,
                        &current,
                    );
                    let _ = tx.send(Event::Explanation(job.rev, rl.fingerprint.clone(), res));
                }
                _ => {
                    let res = remote::advise_fallback(
                        http,
                        &job.profile,
                        &job.secret,
                        &job.input,
                        &data,
                        job.en,
                        &current,
                    );
                    let _ = tx.send(Event::FallbackAdvice(job.rev, res));
                }
            }
        }
    });
    queue
}
