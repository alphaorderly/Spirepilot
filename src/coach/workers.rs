use super::settings::{CodexBracket, Profile, TierDisplayMode};
use super::tier_pack::{self, ImportReport};
use super::{remote, Advice, AiExplanation};
use crate::rl::{
    sidecar::{ManagedSidecar, SidecarConfig},
    spirenet::{decode_base64, parse_infer_reply},
    RlEngine, RlEngineKind, RlRecommendation, RlSearchMode, SpireNetDevice, SpireNetObsPacket,
    SpireNetStatus, WeightPaths,
};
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
    EvaluateSpireNet {
        rev: u64,
        packet: SpireNetObsPacket,
        en: bool,
    },
    ConfigureSpireNet {
        enabled: bool,
        device: SpireNetDevice,
        share_spireadvisor_models: bool,
    },
    RestartSpireNet,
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
    SpireNetStatus(SpireNetStatus),
    SpireNetDownloadProgress(String, u8),
    SpireNetDownloadDone(Result<String, String>),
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

/// Local RL worker hosting both the embedded pure-Rust `spire-mentor` engine and the managed
/// local `SpireNet` TCP sidecar (only one active at a time based on user selection).
pub(super) fn rl_worker(
    data_dir: PathBuf,
    rev: Arc<AtomicU64>,
    tx: Sender<Event>,
) -> mpsc::Sender<RlJob> {
    let (job_tx, job_rx) = mpsc::channel::<RlJob>();
    thread::spawn(move || {
        let mut mentor = RlEngine::open(&data_dir);
        let mut sidecar: Option<ManagedSidecar> = None;
        let mut last_spirenet_game = String::new();
        let mut pending_spirenet: Option<(u64, SpireNetObsPacket, bool)> = None;

        loop {
            let first = if sidecar.is_some() {
                match job_rx.recv_timeout(Duration::from_millis(120)) {
                    Ok(job) => Some(job),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            } else {
                match job_rx.recv() {
                    Ok(job) => Some(job),
                    Err(_) => break,
                }
            };

            let mut mentor_eval: Option<(u64, Value, RlSearchMode, bool)> = None;
            let mut spirenet_eval: Option<(u64, SpireNetObsPacket, bool)> = None;

            let mut handle_job = |job: RlJob,
                                  mentor: &mut RlEngine,
                                  sidecar: &mut Option<ManagedSidecar>,
                                  last_game: &mut String,
                                  pending_sn: &mut Option<(u64, SpireNetObsPacket, bool)>| {
                match job {
                    RlJob::ReloadWeights(paths) => mentor.reload_weights(paths),
                    RlJob::Reset(reason) => {
                        mentor.reset(&reason);
                        if !last_game.is_empty() {
                            if let Some(sc) = sidecar.as_mut() {
                                if let Some(client) = sc.client_mut() {
                                    let _ = client.reset(last_game);
                                }
                            }
                            last_game.clear();
                        }
                    }
                    RlJob::ConfigureSpireNet {
                        enabled,
                        device,
                        share_spireadvisor_models,
                    } => {
                        if !enabled {
                            if let Some(mut sc) = sidecar.take() {
                                sc.stop();
                            }
                            last_game.clear();
                            *pending_sn = None;
                            let _ = tx.send(Event::SpireNetStatus(SpireNetStatus::Stopped));
                        } else {
                            let cfg = SidecarConfig {
                                data_dir: data_dir.clone(),
                                device,
                                share_spireadvisor_models,
                            };
                            let needs_start = sidecar
                                .as_ref()
                                .is_none_or(|sc| sc.config() != &cfg || matches!(sc.status(), SpireNetStatus::Stopped | SpireNetStatus::NoModels { .. } | SpireNetStatus::Failed { .. }));
                            if needs_start {
                                let sc = ManagedSidecar::start(cfg);
                                let st = sc.status().clone();
                                *sidecar = Some(sc);
                                let _ = tx.send(Event::SpireNetStatus(st));
                            }
                        }
                    }
                    RlJob::RestartSpireNet => {
                        if let Some(sc) = sidecar.as_mut() {
                            sc.restart();
                            let _ = tx.send(Event::SpireNetStatus(sc.status().clone()));
                        }
                    }
                    RlJob::Evaluate {
                        rev: r,
                        frame,
                        search_mode,
                        en,
                    } => {
                        mentor_eval = Some((r, frame, search_mode, en));
                    }
                    RlJob::EvaluateSpireNet { rev: r, packet, en } => {
                        spirenet_eval = Some((r, packet, en));
                    }
                }
            };

            if let Some(job) = first {
                handle_job(
                    job,
                    &mut mentor,
                    &mut sidecar,
                    &mut last_spirenet_game,
                    &mut pending_spirenet,
                );
            }
            while let Ok(next) = job_rx.try_recv() {
                handle_job(
                    next,
                    &mut mentor,
                    &mut sidecar,
                    &mut last_spirenet_game,
                    &mut pending_spirenet,
                );
            }

            if let Some(sc) = sidecar.as_mut() {
                if sc.poll() {
                    let st = sc.status().clone();
                    let _ = tx.send(Event::SpireNetStatus(st));
                }
            }

            if let Some((job_rev, frame, search_mode, en)) = mentor_eval {
                if rev.load(Ordering::Acquire) == job_rev {
                    let rec = mentor.evaluate(&frame, search_mode, en);
                    if rev.load(Ordering::Acquire) == job_rev {
                        let _ = tx.send(Event::Rl(job_rev, rec));
                    }
                }
            }

            if let Some(job) = spirenet_eval {
                pending_spirenet = Some(job);
            }

            if let Some((job_rev, packet, en)) = pending_spirenet.clone() {
                if rev.load(Ordering::Acquire) != job_rev {
                    pending_spirenet = None;
                } else if packet.multiplayer {
                    pending_spirenet = None;
                    let rec = RlRecommendation::unsupported_for(
                        RlEngineKind::SpireNet,
                        if en {
                            "Co-op multiplayer is not supported by SpireNet — press Ask AI."
                        } else {
                            "SpireNet은 멀티플레이(협동)를 지원하지 않습니다 — AI 설명/추천을 사용하세요."
                        },
                    );
                    let _ = tx.send(Event::Rl(job_rev, rec));
                } else if packet.state == "no_run" {
                    pending_spirenet = None;
                    if !last_spirenet_game.is_empty() {
                        if let Some(sc) = sidecar.as_mut() {
                            if let Some(client) = sc.client_mut() {
                                let _ = client.reset(&last_spirenet_game);
                            }
                        }
                        last_spirenet_game.clear();
                    }
                } else if let Some(sc) = sidecar.as_mut() {
                    match sc.status().clone() {
                        SpireNetStatus::Ready { .. } => {
                            pending_spirenet = None;
                            let t0 = Instant::now();
                            let result = decode_base64(&packet.obs_b64).and_then(|obs_bytes| {
                                let client = sc
                                    .client_mut()
                                    .ok_or_else(|| "SpireNet client unavailable".to_owned())?;
                                if !last_spirenet_game.is_empty()
                                    && !packet.game.is_empty()
                                    && last_spirenet_game != packet.game
                                {
                                    let _ = client.reset(&last_spirenet_game);
                                }
                                if !packet.game.is_empty() {
                                    last_spirenet_game = packet.game.clone();
                                }
                                client.infer(&packet, &obs_bytes)
                            });
                            let ms = t0.elapsed().as_millis().min(u32::MAX as u128) as u32;
                            let rec = match result {
                                Ok(raw) => {
                                    let parsed = parse_infer_reply(&raw, &packet, ms, en);
                                    if sc.update_active_model(
                                        parsed.model_file,
                                        parsed.model_character,
                                        parsed.server_reset_flags,
                                    ) {
                                        let _ = tx.send(Event::SpireNetStatus(sc.status().clone()));
                                    }
                                    parsed.rec
                                }
                                Err(err) => RlRecommendation::unsupported_for(
                                    RlEngineKind::SpireNet,
                                    err,
                                ),
                            };
                            if rev.load(Ordering::Acquire) == job_rev {
                                let _ = tx.send(Event::Rl(job_rev, rec));
                            }
                        }
                        SpireNetStatus::NoModels { .. } => {
                            pending_spirenet = None;
                            let rec = RlRecommendation::unsupported_for(
                                RlEngineKind::SpireNet,
                                if en {
                                    "No SpireNet .pt model found — download one in Settings > RL Engine."
                                } else {
                                    "SpireNet .pt 모델이 없습니다 — 설정 > RL 엔진에서 다운로드하거나 SpireAdvisor 모델 폴더를 연결하세요."
                                },
                            );
                            let _ = tx.send(Event::Rl(job_rev, rec));
                        }
                        SpireNetStatus::Failed { message, .. } => {
                            pending_spirenet = None;
                            let rec =
                                RlRecommendation::unsupported_for(RlEngineKind::SpireNet, message);
                            let _ = tx.send(Event::Rl(job_rev, rec));
                        }
                        SpireNetStatus::Bootstrapping { .. }
                        | SpireNetStatus::Downloading { .. }
                        | SpireNetStatus::Stopped => {
                            // Keep pending_spirenet queued until sidecar becomes Ready or rev changes.
                        }
                    }
                }
            }
        }
        if let Some(mut sc) = sidecar.take() {
            sc.stop();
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
