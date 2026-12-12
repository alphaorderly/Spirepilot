//! Background model downloads and weight updates.

use super::workers::Event;
use super::{workers, Coach};
use crate::rl::{SpireNetStatus, WeightStatus};
use std::sync::Arc;
use std::thread;

impl Coach {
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
}
