//! Apply worker results only while they belong to the current request.

use super::decision::tr;
use super::workers::{Event, RlJob};
use super::{
    CachedSpireNet, Coach, CodexConnection, LiveState, ProfileConnection, TierImportState,
};
use crate::rl::{RlEngineKind, RlRecommendation, SpireNetStatus, WeightStatus};
use std::sync::atomic::Ordering;
use std::time::Instant;

impl Coach {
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

    pub(super) fn handle(&mut self, event: Event) {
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
            Event::SpireNetRl(key, result) => {
                if self.spirenet_in_flight.as_ref() == Some(&key) {
                    self.spirenet_in_flight = None;
                    self.rl_in_flight_rev = None;
                }
                let matches_latest = self
                    .latest_spirenet_obs
                    .as_ref()
                    .is_some_and(|pkt| pkt.eval_key() == key);
                if !matches_latest {
                    self.ensure_spirenet_evaluated();
                    return;
                }
                match result {
                    Ok(inference) => {
                        self.spirenet_cache = Some(CachedSpireNet {
                            key,
                            inference,
                            applied_rev: None,
                        });
                        self.ensure_spirenet_evaluated();
                    }
                    Err(message) => {
                        self.spirenet_cache = None;
                        self.apply_rl(RlRecommendation::unsupported_for(
                            RlEngineKind::SpireNet,
                            message,
                        ));
                    }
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
                            let msg: String =
                                tr(self.settings.language == "en", "연결 성공", "Connected").into();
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
}
