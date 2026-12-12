//! SpireNet lifecycle, observation staging and inference dispatch.

use super::decision::s;
use super::workers::RlJob;
use super::{decision, Coach};
use crate::rl::{RlEngineKind, SpireNetObsPacket, SpireNetStatus};

impl Coach {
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
        if let Some(cache) = &mut self.spirenet_cache {
            let same_mapping = self.latest_spirenet_obs.as_ref().is_some_and(|previous| {
                previous.actions == pkt.actions
                    && previous.is_combat == pkt.is_combat
                    && previous.version_warning == pkt.version_warning
            });
            if !same_mapping {
                cache.applied_rev = None;
            }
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
        if !decision::can_infer(frame) {
            return;
        }
        let combat = screen == "combat";
        let need_rl = self.settings.rl_active_for(combat) || self.settings.show_topbar_winrate;
        if !need_rl {
            return;
        }
        let Some(pkt) = self.latest_spirenet_obs.as_ref() else {
            return;
        };
        if pkt.multiplayer || pkt.state == "busy" || pkt.state == "no_run" {
            return;
        }
        if (!pkt.session.is_empty() && pkt.session != s(frame, "session"))
            || !Self::spirenet_screen_matches(pkt, screen)
        {
            return;
        }
        let key = pkt.eval_key();
        let current_rev = self.scene_revision();
        if let Some(cache) = self.spirenet_cache.as_mut().filter(|c| c.key == key) {
            if cache.applied_rev != Some(current_rev) {
                let parsed = crate::rl::spirenet::parse_infer_reply(
                    &cache.inference.raw,
                    pkt,
                    cache.inference.latency_ms,
                    self.settings.language == "en",
                );
                cache.applied_rev = Some(current_rev);
                self.apply_rl(parsed.rec);
            }
            return;
        }
        if self.spirenet_in_flight.as_ref() == Some(&key) {
            self.rl_in_flight_rev = Some(current_rev);
            return;
        }
        self.spirenet_in_flight = Some(key.clone());
        if self
            .rl_tx
            .send(RlJob::EvaluateSpireNet {
                key,
                packet: pkt.clone(),
                en: self.settings.language == "en",
            })
            .is_ok()
        {
            self.rl_in_flight_rev = Some(current_rev);
        } else {
            self.spirenet_in_flight = None;
        }
    }
}
