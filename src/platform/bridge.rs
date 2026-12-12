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
    // Keep the sequence watermark even after disconnect so a delayed file cannot revive it.
    last_seq: Option<(String, u64)>,
    last_push: Option<Instant>,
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
            last_seq: None,
            last_push: None,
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
        let Ok(frame) = validate_frame(raw) else {
            return false;
        };
        self.accept_frame(frame, None)
    }

    fn recent_push(&self) -> bool {
        self.last_push.is_some_and(|at| at.elapsed() <= STALE)
    }

    // Both transports carry the same validated frames. Only a file from the current
    // session can take over while TCP is fresh. Replay files may seek backwards.
    fn accept_frame(&mut self, mut frame: Value, stamp: Option<(SystemTime, u64)>) -> bool {
        let session = frame["session"].as_str().unwrap_or_default();
        let seq = frame["seq"].as_u64().unwrap_or_default();
        if !self.replay {
            if let Some((previous, last)) = &self.last_seq {
                if previous == session {
                    if seq < *last {
                        return stamp.is_some() && self.file_unavailable("Game disconnected");
                    }
                } else if stamp.is_some() && self.recent_push() {
                    return false;
                } else {
                    self.last_push = None;
                }
            }
            if stamp.is_none() {
                self.last_push = Some(Instant::now());
            }
            self.last_seq = Some((session.to_owned(), seq));
        }
        self.stamp = stamp;
        if self
            .frame
            .as_ref()
            .is_some_and(|old| old["session"] == frame["session"] && old["seq"] == frame["seq"])
        {
            return false;
        }
        if frame["connected"] == false {
            return self.disconnected("Game disconnected");
        }
        self.message = if self.replay { "Replay" } else { "Connected" }.into();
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
            return self.file_unavailable("Waiting for game");
        };
        let Ok(modified) = meta.modified() else {
            return self.file_unavailable("Cannot read bridge timestamp");
        };
        if !self.replay && modified.elapsed().is_ok_and(|age| age > STALE) {
            return self.file_unavailable("Game disconnected");
        }
        let stamp = (modified, meta.len());
        if self.stamp == Some(stamp) {
            return false;
        }
        match read_snapshot(&self.path) {
            Ok(frame) => self.accept_frame(frame, Some(stamp)),
            Err(error) => self.file_unavailable(&error),
        }
    }

    fn file_unavailable(&mut self, status: &str) -> bool {
        let recent_file = self
            .stamp
            .is_some_and(|(modified, _)| modified.elapsed().is_ok_and(|age| age <= STALE));
        if !self.replay && (self.recent_push() || recent_file) {
            return false;
        }
        self.stamp = None;
        self.disconnected(status)
    }

    fn disconnected(&mut self, status: &str) -> bool {
        let changed = self.frame.take().is_some() || self.message != status;
        self.message = status.into();
        changed
    }
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
enum BridgeMessage {
    Frame(Value),
    SpirenetObs(Box<crate::rl::SpireNetObsPacket>),
}

// Keep bytes across read timeouts, even when they split a UTF-8 code point.
// The one extra byte is for the required newline, never part of the payload.
fn read_ipc_line(reader: &mut impl BufRead, line: &mut Vec<u8>) -> std::io::Result<bool> {
    let remaining = MAX_BYTES + 1 - line.len() as u64;
    if reader.take(remaining).read_until(b'\n', line)? == 0 {
        return Ok(false);
    }
    if line.pop() != Some(b'\n') {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Oversized or truncated IPC message",
        ));
    }
    Ok(true)
}

/// Low-latency localhost NDJSON TCP IPC server alongside the file-polling fallback.
/// Writes its ephemeral port to `<bridge_dir>/ipc-v1.port` so the C# mod can push frames
/// and receive `hud-v2` / `hud-settings-v2` replies without waiting for disk polling.
pub struct IpcServer {
    port_file: PathBuf,
    stop: Arc<AtomicBool>,
    inbound: Arc<Mutex<Option<Value>>>,
    inbound_spirenet_obs: Arc<Mutex<Option<crate::rl::SpireNetObsPacket>>>,
    writer: Arc<Mutex<Option<IpcWriter>>>,
}

// Deduplication is per connection. A reconnect starts with the watcher's
// current settings and HUD, even if the UI has not changed since the last send.
struct IpcWriter {
    stream: TcpStream,
    settings: Option<Value>,
    hud: Option<Value>,
    last_tx: Instant,
}

impl IpcWriter {
    fn new(stream: TcpStream) -> std::io::Result<Self> {
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(Duration::from_millis(250)))?;
        stream.set_write_timeout(Some(Duration::from_millis(500)))?;
        Ok(Self {
            stream,
            settings: None,
            hud: None,
            last_tx: Instant::now(),
        })
    }

    fn send_updates(&mut self, settings: &Value, hud: Option<&Value>) -> std::io::Result<()> {
        if self.settings.as_ref() != Some(settings) {
            write_ndjson(&mut self.stream, "settings", settings)?;
            self.settings = Some(settings.clone());
            self.last_tx = Instant::now();
        }
        if self.hud.as_ref() != hud {
            if let Some(reply) = hud {
                write_ndjson(&mut self.stream, "hud", reply)?;
                self.last_tx = Instant::now();
            }
            self.hud = hud.cloned();
        }
        if self.last_tx.elapsed() >= Duration::from_millis(1500) {
            write_ndjson(&mut self.stream, "ping", &json!({}))?;
            self.last_tx = Instant::now();
        }
        Ok(())
    }
}

impl IpcServer {
    pub fn start(
        snapshot_path: &Path,
        on_frame: impl Fn() + Send + Sync + 'static,
    ) -> Option<Self> {
        match Self::listen(snapshot_path, on_frame) {
            Ok(server) => Some(server),
            Err(error) => {
                eprintln!("[spire-visor] IPC unavailable, using file snapshots: {error}");
                None
            }
        }
    }

    fn listen(
        snapshot_path: &Path,
        on_frame: impl Fn() + Send + Sync + 'static,
    ) -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let port_file = snapshot_path.with_file_name("ipc-v1.port");
        crate::coach::atomic_write(&port_file, port.to_string().as_bytes())
            .map_err(std::io::Error::other)?;

        let stop = Arc::new(AtomicBool::new(false));
        let inbound = Arc::new(Mutex::new(None::<Value>));
        let inbound_spirenet_obs = Arc::new(Mutex::new(None::<crate::rl::SpireNetObsPacket>));
        let writer = Arc::new(Mutex::new(None::<IpcWriter>));

        let stop_bg = Arc::clone(&stop);
        let inbound_bg = Arc::clone(&inbound);
        let inbound_obs_bg = Arc::clone(&inbound_spirenet_obs);
        let writer_bg = Arc::clone(&writer);
        thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let writer = match stream.try_clone().and_then(IpcWriter::new) {
                            Ok(writer) => writer,
                            Err(error) => {
                                eprintln!("[spire-visor] IPC setup failed: {error}");
                                continue;
                            }
                        };
                        *writer_bg.lock().unwrap_or_else(|e| e.into_inner()) = Some(writer);
                        on_frame();
                        let mut reader = BufReader::new(stream);
                        let mut line = Vec::new();
                        while !stop_bg.load(Ordering::Relaxed) {
                            match read_ipc_line(&mut reader, &mut line) {
                                Ok(true) => {}
                                Err(e)
                                    if matches!(
                                        e.kind(),
                                        std::io::ErrorKind::WouldBlock
                                            | std::io::ErrorKind::TimedOut
                                    ) =>
                                {
                                    continue
                                }
                                Ok(false) | Err(_) => break,
                            }
                            let message = serde_json::from_slice::<BridgeMessage>(&line);
                            line.clear();
                            match message {
                                Ok(BridgeMessage::Frame(frame)) if frame.is_object() => {
                                    *inbound_bg.lock().unwrap_or_else(|e| e.into_inner()) =
                                        Some(frame);
                                }
                                Ok(BridgeMessage::SpirenetObs(packet)) => {
                                    *inbound_obs_bg.lock().unwrap_or_else(|e| e.into_inner()) =
                                        Some(*packet);
                                }
                                _ => continue,
                            }
                            on_frame();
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

        Ok(Self {
            port_file,
            stop,
            inbound,
            inbound_spirenet_obs,
            writer,
        })
    }

    pub fn take_frame(&self) -> Option<Value> {
        self.inbound
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    pub fn take_spirenet_obs(&self) -> Option<crate::rl::SpireNetObsPacket> {
        self.inbound_spirenet_obs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    pub fn send_updates(&self, settings: &Value, hud: Option<&Value>) {
        let mut slot = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let Some(writer) = slot.as_mut() else { return };
        if let Err(error) = writer.send_updates(settings, hud) {
            eprintln!("[spire-visor] IPC send failed, waiting for reconnect: {error}");
            // Wake the reader so it can accept a reconnect.
            let _ = writer.stream.shutdown(std::net::Shutdown::Both);
            *slot = None;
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
    #[derive(serde::Serialize)]
    struct Envelope<'a> {
        kind: &'a str,
        data: &'a Value,
    }
    let mut bytes = serde_json::to_vec(&Envelope { kind, data })
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    bytes.push(b'\n');
    stream.write_all(&bytes)?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(session: &str, seq: u64, connected: bool) -> Value {
        json!({
            "protocol": 1, "session": session, "seq": seq, "connected": connected,
            "screen": "reward", "run": {"savePath": "private"}, "options": []
        })
    }

    fn live_feed(path: &Path) -> BridgeFeed {
        let mut feed = BridgeFeed::open(Some(path.to_owned()));
        feed.replay = false;
        feed
    }

    #[test]
    fn ipc_limits_include_partial_reads_and_require_newline() {
        let mut line = vec![b'a'; MAX_BYTES as usize - 1];
        let mut rest = &b"bcdef\n"[..];
        assert!(read_ipc_line(&mut rest, &mut line).is_err());
        assert_eq!(rest, b"def\n");
        line.clear();
        assert!(read_ipc_line(&mut &b"partial"[..], &mut line).is_err());
        line.resize(MAX_BYTES as usize, b'x');
        assert!(read_ipc_line(&mut &b"\n"[..], &mut line).unwrap());
        assert_eq!(line.len() as u64, MAX_BYTES);
    }

    #[test]
    fn ipc_handles_split_utf8_and_distinct_message_types() {
        let bytes = "{\"kind\":\"frame\",\"data\":{\"screen\":\"상점\"}}\n".as_bytes();
        let split = bytes.iter().position(|b| !b.is_ascii()).unwrap() + 1;
        let mut line = bytes[..split].to_vec();
        assert!(read_ipc_line(&mut &bytes[split..], &mut line).unwrap());
        let BridgeMessage::Frame(frame) = serde_json::from_slice(&line).unwrap() else {
            panic!()
        };
        assert_eq!(frame["screen"], "상점");
        let obs = br#"{"kind":"spirenet_obs","data":{"session":"s","decisionHash":18446744073709551615}}"#;
        let BridgeMessage::SpirenetObs(packet) = serde_json::from_slice(obs).unwrap() else {
            panic!()
        };
        assert_eq!(packet.decision_hash, u64::MAX);
        assert!(
            serde_json::from_slice::<BridgeMessage>(br#"{"kind":"unknown","data":{}}"#).is_err()
        );
    }

    #[test]
    fn ipc_short_loopback_keeps_latest_frame() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let server = IpcServer::start(&dir.path().join("snapshot.json"), move || {
            let _ = tx.send(());
        })
        .unwrap();
        let port: u16 = fs::read_to_string(&server.port_file)
            .unwrap()
            .parse()
            .unwrap();
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        client.set_nodelay(true).unwrap();
        let wait = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
        wait(); // Connection notification.
        client.write_all(b"invalid\n").unwrap();
        let mut times = Vec::new();
        for seq in 1..=128 {
            let payload = frame("loopback", seq, true);
            let start = Instant::now();
            write_ndjson(&mut client, "frame", &payload).unwrap();
            wait();
            times.push(start.elapsed());
            assert_eq!(server.take_frame().unwrap(), payload);
        }
        times.sort_unstable();
        eprintln!(
            "128 local frames: p50={:?} p95={:?} p99={:?}",
            times[63], times[121], times[126]
        );

        // A slow UI should see a single latest value after a burst.
        for seq in 129..=256 {
            write_ndjson(&mut client, "frame", &frame("loopback", seq, true)).unwrap();
        }
        for _ in 129..=256 {
            wait();
        }
        assert_eq!(server.take_frame().unwrap()["seq"], 256);
        assert!(server.take_frame().is_none());
    }

    #[test]
    fn ipc_sends_only_changed_messages_and_starts_fresh_on_reconnect() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let server = IpcServer::start(&dir.path().join("snapshot.json"), move || {
            let _ = tx.send(());
        })
        .unwrap();
        let port: u16 = fs::read_to_string(&server.port_file)
            .unwrap()
            .parse()
            .unwrap();
        let connect = || {
            let client = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let timeout = Duration::from_secs(3);
            client.set_read_timeout(Some(timeout)).unwrap();
            rx.recv_timeout(timeout).unwrap();
            BufReader::new(client).lines()
        };
        let settings = json!({"client":"test"});
        let first = json!({"revision":1});
        let next = json!({"revision":2});
        let mut lines = connect();
        server.send_updates(&settings, Some(&first));
        server.send_updates(&settings, Some(&first));
        server.send_updates(&settings, Some(&next));
        for (kind, data) in [("settings", &settings), ("hud", &first), ("hud", &next)] {
            let line = lines.next().unwrap().unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&line).unwrap(),
                json!({"kind":kind,"data":data})
            );
        }
        drop(lines);
        let mut lines = connect();
        server.send_updates(&settings, None);
        let after = json!({"revision":3});
        server.send_updates(&settings, Some(&after));
        for (kind, data) in [("settings", &settings), ("hud", &after)] {
            let line = lines.next().unwrap().unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&line).unwrap(),
                json!({"kind":kind,"data":data})
            );
        }
    }

    #[test]
    fn live_frames_never_rewind_or_revive_a_closed_session() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("snapshot.json");
        let mut feed = live_feed(&path);
        fs::write(&path, frame("s", 41, true).to_string()).unwrap();
        assert!(feed.accept_push(frame("s", 42, true)));
        assert!(!feed.poll());
        assert!(!feed.accept_push(frame("s", 41, false)));
        assert!(!feed.accept_push(frame("s", 42, true)));
        assert_eq!(feed.snapshot().unwrap()["seq"], 42);
        assert!(feed.snapshot().unwrap()["run"].get("savePath").is_none());

        fs::write(&path, frame("s", 43, true).to_string()).unwrap();
        feed.last_poll = None;
        assert!(feed.poll());
        assert!(!feed.accept_push(frame("s", 42, true)));
        assert_eq!(feed.snapshot().unwrap()["seq"], 43);
        assert!(feed.accept_push(frame("s", 44, false)));
        feed.last_poll = None;
        assert!(!feed.poll());
        assert!(feed.snapshot().is_none());
        assert!(feed.accept_push(frame("next", 1, true)));
        assert_eq!(feed.snapshot().unwrap()["session"], "next");
    }

    #[test]
    fn fresh_push_survives_missing_invalid_and_other_session_files_until_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("snapshot.json");
        let mut feed = live_feed(&path);
        assert!(feed.accept_push(frame("s", 5, true)));
        assert!(!feed.poll());
        fs::write(&path, "{").unwrap();
        feed.last_poll = None;
        assert!(!feed.poll());
        fs::write(&path, frame("old", 999, true).to_string()).unwrap();
        feed.last_poll = None;
        assert!(!feed.poll());
        assert_eq!(feed.snapshot().unwrap()["session"], "s");
        assert_eq!(feed.status(), "Connected");

        fs::remove_file(&path).unwrap();
        feed.last_push = Some(Instant::now() - STALE - Duration::from_secs(1));
        feed.last_poll = None;
        assert!(feed.poll());
        assert!(feed.snapshot().is_none());
        fs::write(&path, frame("s", 5, true).to_string()).unwrap();
        feed.last_poll = None;
        assert!(feed.poll());
        assert_eq!(feed.status(), "Connected");
    }

    #[test]
    fn replay_can_seek_backwards_and_ignores_live_input() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("replay.json");
        let mut feed = BridgeFeed::open(Some(path.clone()));
        for seq in [100, 1] {
            fs::write(&path, frame("s", seq, true).to_string()).unwrap();
            feed.last_poll = None;
            assert!(feed.poll());
            assert_eq!(feed.snapshot().unwrap()["seq"], seq);
        }
        assert!(!feed.accept_push(frame("s", 101, true)));
        assert_eq!(feed.status(), "Replay");
    }
}
