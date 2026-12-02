use serde_json::Value;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const MAX_BYTES: u64 = 4 * 1024 * 1024;
const STALE: Duration = Duration::from_secs(6);

pub fn read_snapshot(path: &Path) -> Result<Value, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > MAX_BYTES {
        return Err("Bridge frame is too large".into());
    }
    let frame: Value = serde_json::from_reader(BufReader::new(file.take(MAX_BYTES + 1)))
        .map_err(|e| e.to_string())?;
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

pub struct BridgeFeed {
    path: PathBuf,
    replay: bool,
    frame: Option<Value>,
    stamp: Option<(SystemTime, u64)>,
    last_poll: Option<Instant>,
    message: String,
    save: Option<(i64, Option<PathBuf>, Instant)>,
    titles: crate::art::ItemTitles,
}

impl BridgeFeed {
    pub fn new() -> Self {
        let replay = std::env::var_os("SPIRESMITH_REPLAY_FILE");
        let path = replay
            .clone()
            .or_else(|| std::env::var_os("SPIRESMITH_BRIDGE_FILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|| crate::game::home_dir().join(".spiresmith/bridge-v1.json"));
        Self {
            path,
            replay: replay.is_some(),
            frame: None,
            stamp: None,
            last_poll: None,
            message: "Waiting for game".into(),
            save: None,
            titles: Default::default(),
        }
    }

    pub fn snapshot(&self) -> Option<&Value> {
        self.frame.as_ref()
    }
    pub fn status(&self) -> &str {
        &self.message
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
                // Only paths resolved from the game's own local profile can reach the coach.
                if let Some(run) = frame["run"].as_object_mut() {
                    run.remove("savePath");
                    if !self.replay {
                        if let Some(start) = run
                            .get("startTime")
                            .and_then(Value::as_i64)
                            .filter(|s| *s > 0)
                        {
                            if self.save.as_ref().is_none_or(|(id, path, checked)| {
                                *id != start
                                    || (path.is_none()
                                        && checked.elapsed() > Duration::from_secs(3))
                            }) {
                                self.save = Some((start, crate::game::current_run(start), now));
                            }
                            if let Some((_, Some(path), _)) = &self.save {
                                run.insert(
                                    "savePath".into(),
                                    path.to_string_lossy().into_owned().into(),
                                );
                            }
                        }
                    }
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
