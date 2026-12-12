//! The UI hands over snapshots here. Only the worker performs TCP and disk writes.
use crate::platform::bridge::{live_snapshot_path, BridgeFeed, IpcServer};
use crate::protocol::hud;
use eframe::egui::{self, ViewportId};
use serde_json::Value;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Condvar, Mutex,
};
use std::{thread, time::Duration};

struct Outgoing {
    settings: Value,
    reply: Option<Value>,
}

impl Outgoing {
    fn current_reply(&self, frame: Option<&Value>) -> Option<&Value> {
        let frame = frame.filter(|f| hud::integrated(f))?;
        self.reply.as_ref().filter(|reply| {
            frame["session"] == reply["session"]
                && frame["hudRevision"] == reply["revision"]
                && frame["screen"] == reply["screen"]
                && frame["hudRequest"]["number"] == reply["request"]
                && frame["combatState"] == reply["combatState"]
        })
    }
}

#[derive(Default)]
pub(super) struct Live {
    pub(super) frame: Option<Arc<Value>>,
    pub(super) status: String,
}

#[derive(Default)]
pub(super) struct Updates {
    pub(super) live: Option<Live>,
    pub(super) obs: Option<crate::rl::SpireNetObsPacket>,
}

pub(super) struct Watch {
    outgoing: Arc<Mutex<Option<Arc<Outgoing>>>>,
    latest: Arc<Mutex<Updates>>,
    wake: Arc<(Mutex<bool>, Condvar)>,
    stop: Arc<AtomicBool>,
}
impl Watch {
    pub(super) fn start(
        ctx: egui::Context,
        replay_file: Option<std::path::PathBuf>,
        replay: bool,
        smoke: bool,
    ) -> Self {
        let latest = Arc::new(Mutex::new(Updates::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let wake = Arc::new((Mutex::new(false), Condvar::new()));
        let inbox = Arc::clone(&latest);
        let stopped = Arc::clone(&stop);
        let outgoing = Arc::new(Mutex::new(None::<Arc<Outgoing>>));
        let outbox = Arc::clone(&outgoing);

        let wake_bg = Arc::clone(&wake);
        thread::spawn(move || {
            let path = live_snapshot_path();
            let ipc = if replay || smoke {
                None
            } else {
                let wake_cb = Arc::clone(&wake_bg);
                IpcServer::start(&path, move || {
                    let (lock, cvar) = &*wake_cb;
                    *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    cvar.notify_one();
                })
            };
            let mut writer = hud::Writer::new(path.with_file_name("hud-v2.json"));
            let mut settings_writer = hud::Writer::new(path.with_file_name("hud-settings-v2.json"));
            let mut hud_error = None;
            let mut feed = BridgeFeed::open(replay_file);
            let mut frame = None;
            let mut first = true;
            while !stopped.load(Ordering::Relaxed) {
                let pushed = ipc.as_ref().and_then(IpcServer::take_frame);
                let obs = ipc.as_ref().and_then(IpcServer::take_spirenet_obs);
                let changed = pushed.is_some_and(|raw| feed.accept_push(raw)) || feed.poll();
                if changed || first {
                    frame = feed.snapshot().cloned().map(Arc::new);
                }
                let previous_error = hud_error.clone();
                if !replay && !smoke {
                    let pending = outbox.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    if let Some(pending) = pending {
                        let current = pending.current_reply(frame.as_deref());
                        if let Some(server) = &ipc {
                            server.send_updates(&pending.settings, current);
                        }
                        let settings_result = settings_writer.poll(Some(&pending.settings));
                        let hud_result = writer.poll(current);
                        hud_error = settings_result.and(hud_result).err();
                        if let Some(error) = &hud_error {
                            if previous_error.as_ref() != Some(error) {
                                eprintln!("[spire-visor] HUD snapshot write failed: {error}");
                            }
                        }
                    }
                }
                let publish_frame = first || changed || previous_error != hud_error;
                if publish_frame || obs.is_some() {
                    // Keep a pending OBS when a frame arrives separately, and vice versa.
                    let mut updates = inbox.lock().unwrap_or_else(|e| e.into_inner());
                    if publish_frame {
                        updates.live = Some(Live {
                            frame: frame.clone(),
                            status: hud_error
                                .as_ref()
                                .map(|e| format!("HUD: {e}"))
                                .unwrap_or_else(|| feed.status().to_owned()),
                        });
                        if frame.is_none() {
                            updates.obs = None;
                        }
                        first = false;
                    }
                    if obs.is_some() {
                        updates.obs = obs;
                    }
                    drop(updates);
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
                let wait = Duration::from_millis(if frame.is_some() { 20 } else { 250 });
                let (lock, cvar) = &*wake_bg;
                let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                if !*guard {
                    let (g, _) = cvar
                        .wait_timeout(guard, wait)
                        .unwrap_or_else(|e| e.into_inner());
                    guard = g;
                }
                *guard = false;
            }
        });
        Self {
            latest,
            stop,
            outgoing,
            wake,
        }
    }

    pub(super) fn take_updates(&self) -> Updates {
        std::mem::take(&mut *self.latest.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub(super) fn push_outgoing(&self, settings: Value, reply: Option<Value>) {
        // Publish settings and HUD together, without holding the lock during I/O.
        let next = Arc::new(Outgoing { settings, reply });
        *self.outgoing.lock().unwrap_or_else(|e| e.into_inner()) = Some(next);
        let (lock, cvar) = &*self.wake;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        cvar.notify_one();
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let (lock, cvar) = &*self.wake;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        cvar.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pending_reply_must_match_the_current_board_and_request() {
        let frame = json!({
            "session": "s", "hudOwner": "mod", "hudProtocol": 2,
            "screen": "combat", "hudRevision": 4, "hudRequest": {"number": 3},
            "combatState": 10
        });
        let pending = Outgoing {
            settings: json!({}),
            reply: Some(json!({
                "session": "s", "screen": "combat", "revision": 4,
                "request": 3, "combatState": 10
            })),
        };
        assert!(pending.current_reply(Some(&frame)).is_some());
        assert!(pending.current_reply(None).is_none());
        for (key, changed) in [
            ("session", json!("new")),
            ("screen", json!("map")),
            ("hudRevision", json!(5)),
            ("hudRequest", json!({"number":4})),
            ("combatState", json!(11)),
            ("hudOwner", json!("desktop")),
        ] {
            let mut next = frame.clone();
            next[key] = changed;
            assert!(pending.current_reply(Some(&next)).is_none(), "{key}");
        }
    }
}
