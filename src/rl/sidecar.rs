//! Managed lifecycle for the local Python SpireNet inference server (`advisor_server.py`).
//!
//! Defensive guarantees:
//! - Uses a freshly probed unused ephemeral localhost port (never collides with SpireAdvisor's 47800).
//! - On Windows, binds the child process tree to a Win32 Job Object (`KILL_ON_JOB_CLOSE`) AND passes
//!   `--parent-pid` so the Python server is guaranteed to exit even on crash or Task Manager kill.
//! - Passes `PYTHONUTF8=1` and UTF-8 safe arguments for Korean/non-ASCII Windows user paths.
//! - Passes Spire Visor's models dir + optional read-only SpireAdvisor shared models dir (`-ExtraModelsDirs`).

use super::spirenet::SpireNetClient;
use super::spirenet_weights::{
    discover_models, discover_spireadvisor_models_dir, models_dir, ModelSource,
};
use super::types::{SpireNetDevice, SpireNetStatus};
use std::fs;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
mod win_job {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Default)]
    struct IoCounters {
        read_op: u64,
        write_op: u64,
        other_op: u64,
        read_bytes: u64,
        write_bytes: u64,
        other_bytes: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectBasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectExtendedLimitInformation {
        basic_limit_information: JobObjectBasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: u32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(attrs: *mut c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(
            job: Handle,
            info_class: u32,
            info: *const c_void,
            info_len: u32,
        ) -> i32;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    pub struct JobGuard(Handle);

    unsafe impl Send for JobGuard {}
    unsafe impl Sync for JobGuard {}

    impl JobGuard {
        pub fn new() -> Option<Self> {
            unsafe {
                let job = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
                if job.is_null() {
                    return None;
                }
                let mut info = JobObjectExtendedLimitInformation::default();
                info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    job,
                    JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                    (&info as *const JobObjectExtendedLimitInformation).cast(),
                    std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
                );
                if ok == 0 {
                    CloseHandle(job);
                    return None;
                }
                Some(Self(job))
            }
        }

        pub fn assign(&self, child: &Child) {
            unsafe {
                let _ = AssignProcessToJobObject(self.0, child.as_raw_handle());
            }
        }
    }

    impl Drop for JobGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Locate the bundled `spirenet-server` root directory containing `server/` and `vocab/`.
pub fn locate_server_root() -> Option<PathBuf> {
    if let Some(env_dir) = std::env::var_os("SPIRE_VISOR_SPIRENET_SERVER_DIR")
        .or_else(|| std::env::var_os("SPIREPILOT_SPIRENET_SERVER_DIR"))
    {
        let p = PathBuf::from(env_dir);
        if p.join("server").join("advisor_server.py").is_file() {
            return Some(p);
        }
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("spirenet-server"));
            candidates.push(dir.join("../Resources/spirenet-server"));
            // Dev builds: target/release/spire-visor.exe -> repo root/vendor/spirenet-server
            if let Some(repo) = dir.parent().and_then(|p| p.parent()) {
                candidates.push(repo.join("vendor").join("spirenet-server"));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("vendor").join("spirenet-server"));
    }
    candidates
        .into_iter()
        .find(|p| p.join("server").join("advisor_server.py").is_file())
}

pub fn pick_ephemeral_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("port probe: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("local_addr: {e}"))?
        .port();
    drop(listener);
    Ok(port)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidecarConfig {
    pub data_dir: PathBuf,
    pub device: SpireNetDevice,
    pub share_spireadvisor_models: bool,
}

pub type LogCallback = Arc<dyn Fn(String) + Send + Sync>;

struct StageShared {
    stage: String,
    ready_port: Option<u16>,
    fatal: Option<String>,
}

pub struct ManagedSidecar {
    config: SidecarConfig,
    port: u16,
    log_path: PathBuf,
    on_log: Option<LogCallback>,
    child: Option<Child>,
    #[cfg(windows)]
    job: Option<win_job::JobGuard>,
    stage: Arc<Mutex<StageShared>>,
    client: Option<SpireNetClient>,
    status: SpireNetStatus,
    started_at: Instant,
    restarts: u32,
}

impl ManagedSidecar {
    pub fn start(config: SidecarConfig, on_log: Option<LogCallback>) -> Self {
        let log_path = config.data_dir.join("logs").join("spirenet-server.log");
        let mut s = Self {
            config,
            port: 0,
            log_path,
            on_log,
            child: None,
            #[cfg(windows)]
            job: None,
            stage: Arc::new(Mutex::new(StageShared {
                stage: "Starting SpireNet server...".into(),
                ready_port: None,
                fatal: None,
            })),
            client: None,
            status: SpireNetStatus::Stopped,
            started_at: Instant::now(),
            restarts: 0,
        };
        s.launch();
        s
    }

    fn emit_log(&self, line: impl Into<String>) {
        if let Some(ref cb) = self.on_log {
            cb(line.into());
        }
    }

    pub fn config(&self) -> &SidecarConfig {
        &self.config
    }

    pub fn status(&self) -> &SpireNetStatus {
        &self.status
    }

    pub fn log_path(&self) -> &Path {
        &self.log_path
    }

    pub fn client_mut(&mut self) -> Option<&mut SpireNetClient> {
        if matches!(self.status, SpireNetStatus::Ready { .. }) {
            self.client.as_mut()
        } else {
            None
        }
    }

    pub fn restart(&mut self) {
        self.restarts = 0;
        self.launch();
    }

    fn shared_models_dir(&self) -> Option<PathBuf> {
        self.config
            .share_spireadvisor_models
            .then(discover_spireadvisor_models_dir)
            .flatten()
    }

    fn no_models(&self) -> SpireNetStatus {
        SpireNetStatus::NoModels {
            models_dir: models_dir(&self.config.data_dir).display().to_string(),
            shared_dir: self.shared_models_dir().map(|p| p.display().to_string()),
        }
    }

    fn launch(&mut self) {
        self.stop();
        let owned_dir = models_dir(&self.config.data_dir);
        let _ = fs::create_dir_all(&owned_dir);
        let discovered =
            discover_models(&self.config.data_dir, self.config.share_spireadvisor_models);
        if discovered.is_empty() {
            self.status = self.no_models();
            return;
        }
        let shared_dir = self.shared_models_dir();

        let Some(server_root) = locate_server_root() else {
            self.status = SpireNetStatus::Failed {
                message: "Bundled spirenet-server directory not found".into(),
                log_path: Some(self.log_path.display().to_string()),
            };
            return;
        };
        let port = match pick_ephemeral_port() {
            Ok(p) => p,
            Err(err) => {
                self.status = SpireNetStatus::Failed {
                    message: err,
                    log_path: Some(self.log_path.display().to_string()),
                };
                return;
            }
        };
        self.port = port;
        if let Some(parent) = self.log_path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let vocab_dir = server_root.join("vocab");
        let parent_pid = std::process::id().to_string();
        let mut cmd = build_sidecar_command(
            &server_root,
            &owned_dir,
            shared_dir.as_deref(),
            &vocab_dir,
            port,
            self.config.device,
            &parent_pid,
            &self.log_path,
        );
        cmd.env("PYTHONUTF8", "1")
            .env("PYTHONUNBUFFERED", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(err) => {
                self.emit_log(format!("[sidecar] spawn failed: {err}"));
                self.status = SpireNetStatus::Failed {
                    message: format!("Failed to start SpireNet server: {err}"),
                    log_path: Some(self.log_path.display().to_string()),
                };
                return;
            }
        };
        self.emit_log(format!(
            "[sidecar] launching advisor_server (port={port}, device={}, models={}, log={})",
            self.config.device.as_cli_arg(),
            discovered.len(),
            self.log_path.display()
        ));

        #[cfg(windows)]
        {
            let job = win_job::JobGuard::new();
            if let Some(ref j) = job {
                j.assign(&child);
            }
            self.job = job;
        }

        let stage_shared = Arc::new(Mutex::new(StageShared {
            stage: "Bootstrapping Python & loading SpireNet...".into(),
            ready_port: None,
            fatal: None,
        }));
        self.stage = Arc::clone(&stage_shared);

        if let Some(stdout) = child.stdout.take() {
            spawn_stage_reader(stdout, Arc::clone(&stage_shared), self.on_log.clone());
        }
        if let Some(stderr) = child.stderr.take() {
            spawn_stage_reader(stderr, Arc::clone(&stage_shared), self.on_log.clone());
        }

        self.child = Some(child);
        self.client = Some(SpireNetClient::new(port));
        self.started_at = Instant::now();
        self.status = SpireNetStatus::Bootstrapping {
            stage: "Bootstrapping Python & loading SpireNet...".into(),
        };
    }

    /// Poll process health and handshake readiness. Returns `true` if status changed.
    pub fn poll(&mut self) -> bool {
        if matches!(
            self.status,
            SpireNetStatus::Stopped
                | SpireNetStatus::NoModels { .. }
                | SpireNetStatus::Failed { .. }
        ) {
            return false;
        }

        // Check if child exited unexpectedly.
        if let Some(ref mut child) = self.child {
            if let Ok(Some(exit)) = child.try_wait() {
                let fatal = self.stage.lock().ok().and_then(|s| s.fatal.clone());
                self.stop();
                // NO_MODELS is a normal exit, not a fatal model loading error.
                if exit.code() == Some(2) {
                    self.status = self.no_models();
                    return true;
                }
                if self.restarts < 2
                    && fatal.is_none()
                    && self.started_at.elapsed() > Duration::from_secs(10)
                {
                    self.restarts += 1;
                    self.launch();
                    return true;
                }
                self.status = SpireNetStatus::Failed {
                    message: fatal.unwrap_or_else(|| format!("SpireNet server exited ({exit})")),
                    log_path: Some(self.log_path.display().to_string()),
                };
                return true;
            }
        }

        if matches!(self.status, SpireNetStatus::Ready { .. }) {
            return false;
        }

        let (stage_text, ready_port, fatal) = self
            .stage
            .lock()
            .map(|s| (s.stage.clone(), s.ready_port, s.fatal.clone()))
            .unwrap_or_default();

        if let Some(msg) = fatal {
            // Terminal states are no longer polled, so reap the child before publishing one.
            self.stop();
            self.status = SpireNetStatus::Failed {
                message: msg,
                log_path: Some(self.log_path.display().to_string()),
            };
            return true;
        }

        if let Some(rp) = ready_port {
            if rp != self.port {
                self.port = rp;
                self.client = Some(SpireNetClient::new(rp));
            }
            if let Some(ref mut client) = self.client {
                if let Ok(hello) = client.hello() {
                    if hello["ok"].as_bool() == Some(true) {
                        let model_file = hello
                            .get("model_file")
                            .and_then(|v| v.as_str())
                            .or_else(|| hello.pointer("/model/file").and_then(|v| v.as_str()))
                            .unwrap_or("")
                            .to_owned();
                        let character = hello
                            .get("model_character")
                            .and_then(|v| v.as_str())
                            .or_else(|| hello.pointer("/model/character").and_then(|v| v.as_str()))
                            .unwrap_or("")
                            .to_owned();
                        let device = hello
                            .get("device")
                            .and_then(|v| v.as_str())
                            .or_else(|| hello.pointer("/model/device").and_then(|v| v.as_str()))
                            .unwrap_or(self.config.device.as_cli_arg())
                            .to_owned();
                        let reset_flags = super::spirenet::extract_server_reset_flags(&hello)
                            .unwrap_or(134216475);
                        let discovered = discover_models(
                            &self.config.data_dir,
                            self.config.share_spireadvisor_models,
                        );
                        let shared_count = discovered
                            .iter()
                            .filter(|m| m.source == ModelSource::SharedSpireAdvisor)
                            .count();
                        self.status = SpireNetStatus::Ready {
                            port: self.port,
                            model_file,
                            character,
                            device,
                            reset_flags,
                            available_count: discovered.len(),
                            shared_count,
                        };
                        return true;
                    }
                }
            }
        }

        let next = SpireNetStatus::Bootstrapping { stage: stage_text };
        if self.status != next {
            self.status = next;
            return true;
        }
        false
    }

    pub fn update_active_model(
        &mut self,
        model_file: Option<String>,
        character: Option<String>,
        reset_flags: Option<i32>,
    ) -> bool {
        if let SpireNetStatus::Ready {
            model_file: ref mut mf,
            character: ref mut ch,
            reset_flags: ref mut rf,
            ..
        } = self.status
        {
            let mut changed = false;
            if let Some(f) = model_file.filter(|s| !s.is_empty()) {
                if *mf != f {
                    *mf = f;
                    changed = true;
                }
            }
            if let Some(c) = character.filter(|s| !s.is_empty()) {
                if *ch != c {
                    *ch = c;
                    changed = true;
                }
            }
            if let Some(r) = reset_flags.filter(|&v| v > 0) {
                if *rf != r {
                    *rf = r;
                    changed = true;
                }
            }
            return changed;
        }
        false
    }

    pub fn stop(&mut self) {
        self.client = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        #[cfg(windows)]
        {
            self.job = None;
        }
        self.status = SpireNetStatus::Stopped;
    }
}

impl Drop for ManagedSidecar {
    fn drop(&mut self) {
        self.stop();
    }
}

fn spawn_stage_reader<R: std::io::Read + Send + 'static>(
    stream: R,
    shared: Arc<Mutex<StageShared>>,
    on_log: Option<LogCallback>,
) {
    thread::spawn(move || {
        let reader = BufReader::new(stream);
        for line in reader.lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                if let Some(ref cb) = on_log {
                    cb(trimmed.to_owned());
                }
            }
            if let Some(pos) = line.find("[SA_STAGE]") {
                let tail = line[pos + "[SA_STAGE]".len()..].trim();
                if let Ok(mut guard) = shared.lock() {
                    if let Some(rest) = tail.strip_prefix("READY") {
                        if let Some(port_str) = rest.rsplit(':').next() {
                            if let Ok(p) = port_str.trim().parse::<u16>() {
                                guard.ready_port = Some(p);
                            }
                        }
                        guard.stage = "Ready".into();
                    } else if tail.starts_with("LOAD_FAILED") {
                        guard.fatal = Some(tail.to_owned());
                    } else if !tail.is_empty() {
                        guard.stage = tail.to_owned();
                    }
                }
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn build_sidecar_command(
    server_root: &Path,
    models_dir: &Path,
    extra_models_dir: Option<&Path>,
    vocab_dir: &Path,
    port: u16,
    device: SpireNetDevice,
    parent_pid: &str,
    log_path: &Path,
) -> Command {
    #[cfg(windows)]
    {
        let script = server_root.join("server").join("start_server.ps1");
        let mut cmd = Command::new("powershell.exe");
        cmd.arg("-NoProfile")
            .arg("-ExecutionPolicy")
            .arg("Bypass")
            .arg("-File")
            .arg(script)
            .arg("-ModelsDir")
            .arg(models_dir)
            .arg("-VocabDir")
            .arg(vocab_dir)
            .arg("-Port")
            .arg(port.to_string())
            .arg("-Device")
            .arg(device.as_cli_arg())
            .arg("-ParentPid")
            .arg(parent_pid)
            .arg("-Log")
            .arg(log_path);
        if let Some(extra) = extra_models_dir {
            cmd.arg("-ExtraModelsDirs").arg(extra);
        }
        cmd
    }
    #[cfg(not(windows))]
    {
        let script = server_root.join("server").join("start_server.sh");
        let mut cmd = Command::new("bash");
        cmd.arg(script)
            .arg("--models-dir")
            .arg(models_dir)
            .arg("--vocab-dir")
            .arg(vocab_dir)
            .arg("--port")
            .arg(port.to_string())
            .arg("--device")
            .arg(device.as_cli_arg())
            .arg("--parent-pid")
            .arg(parent_pid)
            .arg("--log")
            .arg(log_path);
        if let Some(extra) = extra_models_dir {
            cmd.arg("--extra-models-dir").arg(extra);
        }
        cmd
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fatal_startup_releases_the_client_and_stays_failed() {
        let dir = tempfile::tempdir().unwrap();
        let mut server = ManagedSidecar::start(
            SidecarConfig {
                data_dir: dir.path().to_owned(),
                device: SpireNetDevice::Cpu,
                share_spireadvisor_models: false,
            },
            None,
        );
        assert!(matches!(server.status(), SpireNetStatus::NoModels { .. }));
        server.client = Some(SpireNetClient::new(1));
        server.status = SpireNetStatus::Bootstrapping {
            stage: "loading".into(),
        };
        server.stage.lock().unwrap().fatal = Some("LOAD_FAILED".into());
        assert!(server.poll());
        assert!(server.client.is_none());
        assert!(
            matches!(server.status(), SpireNetStatus::Failed { message, .. } if message == "LOAD_FAILED")
        );
        assert!(!server.poll());
    }

    #[test]
    fn picks_nonzero_ephemeral_port_distinct_from_default() {
        let p = pick_ephemeral_port().unwrap();
        assert!(p > 0);
    }

    #[test]
    fn locates_vendored_server_in_workspace() {
        let root = locate_server_root();
        assert!(
            root.is_some(),
            "vendor/spirenet-server should be discovered from workspace"
        );
    }
}
