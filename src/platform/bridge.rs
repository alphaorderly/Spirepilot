use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const MAX_BYTES: u64 = 4 * 1024 * 1024;
const STALE: Duration = Duration::from_secs(6);

pub fn validate_frame(frame: Value) -> Result<Value, String> {
    if frame["protocol"].as_u64() != Some(1) {
        return Err("Incompatible bridge protocol".into());
    }
    if frame["session"].as_str().is_none()
        || frame["seq"].as_u64().is_none()
        || frame["screen"].as_str().is_none()
        || !frame["run"].is_object()
        || !frame["options"].is_array()
    {
        return Err("Incomplete bridge frame".into());
    }
    Ok(frame)
}

pub fn read_snapshot(path: &Path) -> Result<Value, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > MAX_BYTES {
        return Err("Bridge frame is too large".into());
    }
    let frame: Value = serde_json::from_reader(BufReader::new(file.take(MAX_BYTES + 1)))
        .map_err(|e| e.to_string())?;
    validate_frame(frame)
}

pub struct BridgeFeed {
    path: PathBuf,
    replay: bool,
    frame: Option<Value>,
    stamp: Option<(SystemTime, u64)>,
    last_poll: Option<Instant>,
    message: String,
    titles: super::art::ItemTitles,
}

pub fn live_snapshot_path() -> PathBuf {
    std::env::var_os("SPIRE_VISOR_BRIDGE_FILE")
        .or_else(|| std::env::var_os("SPIREPILOT_BRIDGE_FILE"))
        .or_else(|| std::env::var_os("SPIRESMITH_BRIDGE_FILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("SPIRE_VISOR_BRIDGE_DIR")
                .or_else(|| std::env::var_os("SPIREPILOT_BRIDGE_DIR"))
                .or_else(|| std::env::var_os("SPIRESMITH_BRIDGE_DIR"))
                .map(PathBuf::from)
                .unwrap_or_else(|| super::game::home_dir().join(".spire-visor"))
                .join("bridge-v1.json")
        })
}

impl BridgeFeed {
    pub fn open(replay_file: Option<PathBuf>) -> Self {
        let replay = replay_file.or_else(|| {
            std::env::var_os("SPIRE_VISOR_REPLAY_FILE")
                .or_else(|| std::env::var_os("SPIREPILOT_REPLAY_FILE"))
                .or_else(|| std::env::var_os("SPIRESMITH_REPLAY_FILE"))
                .map(PathBuf::from)
        });
        let path = replay.clone().unwrap_or_else(live_snapshot_path);
        Self {
            path,
            replay: replay.is_some(),
            frame: None,
            stamp: None,
            last_poll: None,
            message: "Waiting for game".into(),
            titles: Default::default(),
        }
    }

    pub fn snapshot(&self) -> Option<&Value> {
        self.frame.as_ref()
    }
    pub fn status(&self) -> &str {
        &self.message
    }

    /// Ingest a live frame pushed directly over low-latency localhost IPC.
    pub fn accept_push(&mut self, raw: Value) -> bool {
        if self.replay {
            return false;
        }
        let Ok(mut frame) = validate_frame(raw) else {
            return false;
        };
        if frame["connected"] == false {
            return self.disconnected("Game disconnected");
        }
        self.message = "Connected".into();
        if self.frame.as_ref().is_some_and(|old| {
            old["session"] == frame["session"] && old["seq"] == frame["seq"]
        }) {
            return false;
        }
        if let Some(run) = frame["run"].as_object_mut() {
            run.remove("savePath");
        }
        self.titles.fill_missing(&mut frame);
        self.frame = Some(frame);
        true
    }

    pub fn poll(&mut self) -> bool {
        let now = Instant::now();
        if self
            .last_poll
            .is_some_and(|last| now.duration_since(last) < Duration::from_millis(60))
        {
            return false;
        }
        self.last_poll = Some(now);
        let Ok(meta) = fs::metadata(&self.path) else {
            self.stamp = None;
            return self.disconnected("Waiting for game");
        };
        let Ok(modified) = meta.modified() else {
            return self.disconnected("Cannot read bridge timestamp");
        };
        if !self.replay && modified.elapsed().is_ok_and(|age| age > STALE) {
            self.stamp = None;
            return self.disconnected("Game disconnected");
        }
        let stamp = (modified, meta.len());
        if self.stamp == Some(stamp) {
            return false;
        }
        self.stamp = Some(stamp);
        match read_snapshot(&self.path) {
            Ok(frame) if frame["connected"] == false => self.disconnected("Game disconnected"),
            Ok(mut frame) => {
                self.message = if self.replay { "Replay" } else { "Connected" }.into();
                if self.frame.as_ref().is_some_and(|old| {
                    old["session"] == frame["session"] && old["seq"] == frame["seq"]
                }) {
                    return false;
                }
                if let Some(run) = frame["run"].as_object_mut() {
                    run.remove("savePath");
                }
                self.titles.fill_missing(&mut frame);
                self.frame = Some(frame);
                true
            }
            Err(error) => self.disconnected(&error),
        }
    }

    fn disconnected(&mut self, status: &str) -> bool {
        let changed = self.frame.take().is_some() || self.message != status;
        self.message = status.into();
        changed
    }
}

/// Low-latency localhost NDJSON TCP IPC server alongside the file-polling fallback.
/// Writes its ephemeral port to `<bridge_dir>/ipc-v1.port` so the C# mod can push frames
/// and receive `hud-v2` / `hud-settings-v2` replies with <5ms round-trip latency.
pub struct IpcServer {
    port_file: PathBuf,
    stop: Arc<AtomicBool>,
    inbound: Arc<Mutex<Option<Value>>>,
    inbound_spirenet_obs: Arc<Mutex<Option<crate::rl::SpireNetObsPacket>>>,
    writer: Arc<Mutex<Option<TcpStream>>>,
    last_settings: Arc<Mutex<Option<Value>>>,
    last_hud: Arc<Mutex<Option<Value>>>,
    last_tx: Arc<Mutex<Instant>>,
}

impl IpcServer {
    pub fn start(
        snapshot_path: &Path,
        on_frame: impl Fn() + Send + Sync + 'static,
    ) -> Option<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").ok()?;
        let port = listener.local_addr().ok()?.port();
        listener.set_nonblocking(true).ok()?;

        let port_file = snapshot_path.with_file_name("ipc-v1.port");
        if let Some(parent) = port_file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = crate::coach::atomic_write(&port_file, port.to_string().as_bytes());

        let stop = Arc::new(AtomicBool::new(false));
        let inbound = Arc::new(Mutex::new(None::<Value>));
        let inbound_spirenet_obs = Arc::new(Mutex::new(None::<crate::rl::SpireNetObsPacket>));
        let writer = Arc::new(Mutex::new(None::<TcpStream>));
        let last_settings = Arc::new(Mutex::new(None::<Value>));
        let last_hud = Arc::new(Mutex::new(None::<Value>));
        let last_tx = Arc::new(Mutex::new(Instant::now()));

        let stop_bg = Arc::clone(&stop);
        let inbound_bg = Arc::clone(&inbound);
        let inbound_obs_bg = Arc::clone(&inbound_spirenet_obs);
        let writer_bg = Arc::clone(&writer);
        let last_settings_bg = Arc::clone(&last_settings);
        let last_hud_bg = Arc::clone(&last_hud);
        let last_tx_bg = Arc::clone(&last_tx);
        let on_frame = Arc::new(on_frame);

        thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nodelay(true);
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
                        if let Ok(mut w) = stream.try_clone() {
                            if let Some(settings) = last_settings_bg
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .clone()
                            {
                                let _ = write_ndjson(&mut w, "settings", &settings);
                            }
                            if let Some(hud) = last_hud_bg
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .clone()
                            {
                                let _ = write_ndjson(&mut w, "hud", &hud);
                            }
                            *last_tx_bg.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
                            *writer_bg.lock().unwrap_or_else(|e| e.into_inner()) = Some(w);
                        }
                        let mut reader = BufReader::new(stream);
                        let mut line = String::new();
                        while !stop_bg.load(Ordering::Relaxed) {
                            match reader.read_line(&mut line) {
                                Ok(0) => break,
                                Ok(n) if n as u64 <= MAX_BYTES => {
                                    let trimmed = line.trim();
                                    if !trimmed.is_empty() {
                                        match serde_json::from_str::<Value>(trimmed) {
                                            Ok(env) => {
                                                if env["kind"] == "frame" && env["data"].is_object() {
                                                    *inbound_bg.lock().unwrap_or_else(|e| e.into_inner()) =
                                                        Some(env["data"].clone());
                                                    on_frame();
                                                } else if env["kind"] == "spirenet_obs"
                                                    && env["data"].is_object()
                                                {
                                                    match serde_json::from_value::<
                                                        crate::rl::SpireNetObsPacket,
                                                    >(
                                                        env["data"].clone()
                                                    ) {
                                                        Ok(pkt) => {
                                                            *inbound_obs_bg
                                                                .lock()
                                                                .unwrap_or_else(|e| e.into_inner()) =
                                                                Some(pkt);
                                                            on_frame();
                                                        }
                                                        Err(err) => {
                                                            eprintln!(
                                                                "[spire-visor] failed to parse spirenet_obs IPC packet: {err}"
                                                            );
                                                        }
                                                    }
                                                }
                                            }
                                            Err(err) => {
                                                eprintln!(
                                                    "[spire-visor] failed to parse IPC JSON line ({} bytes): {err}",
                                                    trimmed.len()
                                                );
                                            }
                                        }
                                    }
                                    line.clear();
                                }
                                Ok(_) => break,
                                Err(e)
                                    if matches!(
                                        e.kind(),
                                        std::io::ErrorKind::WouldBlock
                                            | std::io::ErrorKind::TimedOut
                                    ) =>
                                {
                                    if line.len() as u64 > MAX_BYTES {
                                        break;
                                    }
                                    continue;
                                }
                                Err(_) => break,
                            }
                        }
                        *writer_bg.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(40));
                    }
                    Err(_) => {
                        thread::sleep(Duration::from_millis(120));
                    }
                }
            }
        });

        Some(Self {
            port_file,
            stop,
            inbound,
            inbound_spirenet_obs,
            writer,
            last_settings,
            last_hud,
            last_tx,
        })
    }

    pub fn take_frame(&self) -> Option<Value> {
        self.inbound.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    pub fn has_spirenet_obs(&self) -> bool {
        self.inbound_spirenet_obs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    pub fn take_spirenet_obs(&self) -> Option<crate::rl::SpireNetObsPacket> {
        self.inbound_spirenet_obs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    pub fn send_settings(&self, settings: &Value) {
        {
            let mut slot = self.last_settings.lock().unwrap_or_else(|e| e.into_inner());
            if slot.as_ref() == Some(settings) {
                return;
            }
            *slot = Some(settings.clone());
        }
        self.send_raw("settings", settings);
    }

    pub fn send_hud(&self, hud: &Value) {
        {
            let mut slot = self.last_hud.lock().unwrap_or_else(|e| e.into_inner());
            if slot.as_ref() == Some(hud) {
                return;
            }
            *slot = Some(hud.clone());
        }
        self.send_raw("hud", hud);
    }

    /// Periodic keepalive so the C# mod refreshes `HudReply.Recent` while connected over TCP.
    pub fn heartbeat(&self) {
        {
            let last = self.last_tx.lock().unwrap_or_else(|e| e.into_inner());
            if last.elapsed() < Duration::from_millis(1500) {
                return;
            }
        }
        let has_client = self.writer.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        if has_client {
            self.send_raw("ping", &json!({}));
        }
    }

    fn send_raw(&self, kind: &str, data: &Value) {
        let mut guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(stream) = guard.as_mut() {
            if write_ndjson(stream, kind, data).is_err() {
                *guard = None;
            } else {
                *self.last_tx.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
            }
        }
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = fs::remove_file(&self.port_file);
    }
}

fn write_ndjson(stream: &mut TcpStream, kind: &str, data: &Value) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(&json!({"kind": kind, "data": data}))
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    bytes.push(b'\n');
    stream.write_all(&bytes)?;
    stream.flush()
}
