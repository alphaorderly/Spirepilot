//! Cross-platform app auto-updater backed by GitHub Releases.
//!
//! Checks `latest.json` from the latest GitHub Release (rate-limit free static redirect)
//! with automatic fallback to the GitHub Releases REST API, verifies SHA-256 checksums,
//! and launches a detached OS-native update helper that replaces and restarts Spire Visor.

use eframe::egui::{self, ViewportId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD_SHA: &str = env!("SPIRE_VISOR_BUILD_SHA");
pub const REPO: &str = "spire-visor/spire-visor";
pub const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/spire-visor/spire-visor/releases/latest/download/latest.json";
pub const DEFAULT_GITHUB_API_URL: &str =
    "https://api.github.com/repos/spire-visor/spire-visor/releases/latest";

/// Current running app version (overridable via `SPIRE_VISOR_UPDATE_CURRENT_VERSION` for testing).
pub fn current_version() -> String {
    std::env::var("SPIRE_VISOR_UPDATE_CURRENT_VERSION")
        .or_else(|_| std::env::var("SPIREPILOT_UPDATE_CURRENT_VERSION"))
        .ok()
        .map(|s| s.trim().trim_start_matches('v').to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| APP_VERSION.trim_start_matches('v').to_owned())
}

/// Short 7-char git SHA embedded during CI builds (empty on local dev builds).
pub fn short_sha() -> &'static str {
    let s = BUILD_SHA.trim();
    if s.len() >= 7 {
        &s[..7]
    } else {
        s
    }
}

/// Parse `v2.0.1` or `2.0.1` (ignoring optional `-prerelease`/`+meta`) into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches('v').trim_start_matches('V');
    let core = trimmed.split(['-', '+']).next().filter(|s| !s.is_empty())?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Returns `true` when `candidate` is strictly newer than `current`.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_semver(candidate), parse_semver(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub sha: String,
    pub published_at: String,
    pub release_url: String,
    pub notes: String,
    pub asset: Option<ReleaseAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckOutcome {
    UpToDate { current: String, latest: String },
    UpdateAvailable(UpdateInfo),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallAction {
    /// Detached installer/swapper launched; the app should close immediately to complete update.
    ExitForRestart,
    /// Verified artifact is ready on disk, but automatic in-place replacement is unavailable.
    #[allow(dead_code)]
    ManualReveal(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Checking {
        silent: bool,
    },
    UpToDate {
        latest: String,
    },
    Available(UpdateInfo),
    Downloading {
        info: UpdateInfo,
        downloaded: u64,
        total: u64,
        percent: u8,
    },
    ReadyToInstall {
        info: UpdateInfo,
        installer_path: PathBuf,
    },
    Installing {
        version: String,
    },
    ManualReady {
        version: String,
        path: PathBuf,
    },
    Error(String),
}

#[derive(Clone, Debug, Deserialize)]
struct ReleaseManifest {
    version: String,
    #[serde(default)]
    tag: String,
    #[serde(default)]
    sha: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    release_url: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    assets: HashMap<String, ReleaseAsset>,
}

#[derive(Clone, Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    target_commitish: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Clone, Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

/// Platform `(manifest_key, asset_filename)` for the current build target.
pub fn platform_asset_spec() -> Option<(&'static str, &'static str)> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        Some(("windows-x64", "SpireVisor-Windows-x64-Setup.exe"))
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        Some(("macos-arm64", "SpireVisor-macOS-arm64.zip"))
    }
    #[cfg(not(any(
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64")
    )))]
    {
        None
    }
}

fn parse_manifest_for_platform(
    manifest: ReleaseManifest,
    spec: Option<(&str, &str)>,
) -> Result<UpdateInfo, String> {
    let version = manifest.version.trim().trim_start_matches('v').to_owned();
    if parse_semver(&version).is_none() {
        return Err(format!("Invalid release version in manifest: {version}"));
    }
    let tag = if manifest.tag.trim().is_empty() {
        format!("v{version}")
    } else {
        manifest.tag.trim().to_owned()
    };
    let release_url = if manifest.release_url.trim().is_empty() {
        format!("https://github.com/{REPO}/releases/tag/{tag}")
    } else {
        manifest.release_url.trim().to_owned()
    };
    let asset = spec.and_then(|(key, name)| {
        manifest
            .assets
            .get(key)
            .cloned()
            .or_else(|| manifest.assets.values().find(|a| a.name == name).cloned())
    });
    Ok(UpdateInfo {
        version,
        tag,
        sha: manifest.sha.trim().to_owned(),
        published_at: manifest.published_at.trim().to_owned(),
        release_url,
        notes: manifest.notes.trim().to_owned(),
        asset,
    })
}

fn parse_github_release_for_platform(
    rel: GitHubRelease,
    spec: Option<(&str, &str)>,
) -> Result<UpdateInfo, String> {
    if rel.draft || rel.prerelease {
        return Err("Latest release is not a stable release".into());
    }
    let tag = rel.tag_name.trim().to_owned();
    let version = tag
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_owned();
    if parse_semver(&version).is_none() {
        return Err(format!("Invalid release tag: {tag}"));
    }
    let release_url = if rel.html_url.trim().is_empty() {
        format!("https://github.com/{REPO}/releases/tag/{tag}")
    } else {
        rel.html_url.trim().to_owned()
    };
    let asset = spec.and_then(|(_, expected_name)| {
        rel.assets
            .iter()
            .find(|a| a.name == expected_name)
            .map(|a| ReleaseAsset {
                name: a.name.clone(),
                url: a.browser_download_url.clone(),
                sha256: a
                    .digest
                    .as_deref()
                    .and_then(|d| d.strip_prefix("sha256:"))
                    .unwrap_or("")
                    .trim()
                    .to_owned(),
                size: a.size,
            })
    });
    Ok(UpdateInfo {
        version,
        tag,
        sha: rel.target_commitish.trim().to_owned(),
        published_at: rel.published_at.trim().to_owned(),
        release_url,
        notes: rel.body.trim().to_owned(),
        asset,
    })
}

fn validate_download_url(url: &str, allow_custom_origin: bool) -> Result<(), String> {
    if allow_custom_origin {
        if url.starts_with("https://")
            || url.starts_with("http://127.0.0.1:")
            || url.starts_with("http://localhost:")
        {
            return Ok(());
        }
        return Err("Unsupported update download URL scheme".into());
    }
    let allowed_prefixes = [
        format!("https://github.com/{REPO}/"),
        "https://github.com/alphaorderly/Spirepilot/".to_owned(),
        "https://objects.githubusercontent.com/".to_owned(),
        "https://release-assets.githubusercontent.com/".to_owned(),
    ];
    if allowed_prefixes.iter().any(|p| url.starts_with(p)) {
        Ok(())
    } else {
        Err("Refused update download from untrusted host".into())
    }
}

fn custom_endpoint_configured() -> bool {
    std::env::var("SPIRE_VISOR_UPDATE_MANIFEST_URL")
        .or_else(|_| std::env::var("SPIREPILOT_UPDATE_MANIFEST_URL"))
        .ok()
        .is_some_and(|s| !s.trim().is_empty())
        || std::env::var("SPIRE_VISOR_UPDATE_API_URL")
            .or_else(|_| std::env::var("SPIREPILOT_UPDATE_API_URL"))
            .ok()
            .is_some_and(|s| !s.trim().is_empty())
}

fn build_http_client(timeout: Duration) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout)
        .user_agent(format!("SpireVisor/{}", current_version()))
        .build()
        .map_err(|e| e.to_string())
}

/// Check the latest GitHub Release against `current_version()`.
pub fn check_for_update() -> Result<CheckOutcome, String> {
    let manifest_url = std::env::var("SPIRE_VISOR_UPDATE_MANIFEST_URL")
        .or_else(|_| std::env::var("SPIREPILOT_UPDATE_MANIFEST_URL"))
        .ok()
        .filter(|s| !s.trim().is_empty());
    let api_url = std::env::var("SPIRE_VISOR_UPDATE_API_URL")
        .or_else(|_| std::env::var("SPIREPILOT_UPDATE_API_URL"))
        .ok()
        .filter(|s| !s.trim().is_empty());
    check_for_update_with_urls(
        manifest_url.as_deref().unwrap_or(DEFAULT_MANIFEST_URL),
        api_url.as_deref().unwrap_or(DEFAULT_GITHUB_API_URL),
        &current_version(),
        platform_asset_spec(),
    )
}

fn check_for_update_with_urls(
    manifest_url: &str,
    api_url: &str,
    current: &str,
    spec: Option<(&str, &str)>,
) -> Result<CheckOutcome, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let http = build_http_client(Duration::from_secs(20))?;

    let info = rt.block_on(async {
        let manifest_err = match http
            .get(manifest_url)
            .header("Cache-Control", "no-cache")
            .header("Pragma", "no-cache")
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => match resp.json::<ReleaseManifest>().await {
                Ok(manifest) => return parse_manifest_for_platform(manifest, spec),
                Err(e) => format!("manifest parse: {e}"),
            },
            Ok(resp) => format!("manifest HTTP {}", resp.status().as_u16()),
            Err(e) => format!("manifest fetch: {e}"),
        };

        // Fallback to GitHub Releases API (handles older releases without `latest.json`).
        let resp = http
            .get(api_url)
            .header("Accept", "application/vnd.github+json")
            .header("Cache-Control", "no-cache")
            .header("Pragma", "no-cache")
            .send()
            .await
            .map_err(|e| format!("{manifest_err}; API: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("GitHub API HTTP {}", resp.status().as_u16()));
        }
        let release = resp
            .json::<GitHubRelease>()
            .await
            .map_err(|e| format!("GitHub API parse: {e}"))?;
        parse_github_release_for_platform(release, spec)
    })?;

    if is_newer(&info.version, current) {
        Ok(CheckOutcome::UpdateAvailable(info))
    } else {
        Ok(CheckOutcome::UpToDate {
            current: current.to_owned(),
            latest: info.version,
        })
    }
}

pub fn updates_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("updates")
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn valid_binary_header(path: &Path, expected_name: &str) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 2];
    if file.read_exact(&mut magic).is_err() {
        return false;
    }
    if expected_name.ends_with(".exe") {
        &magic == b"MZ"
    } else if expected_name.ends_with(".zip") {
        &magic == b"PK"
    } else {
        true
    }
}

fn cleanup_old_updates(dir: &Path, keep_name: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name == keep_name {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            let _ = fs::remove_dir_all(&path);
        } else {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Download and verify the platform installer for `info` into `<data_dir>/updates/`.
pub fn download_update(
    data_dir: &Path,
    info: &UpdateInfo,
    on_progress: impl FnMut(u64, u64, u8),
) -> Result<PathBuf, String> {
    download_update_inner(data_dir, info, custom_endpoint_configured(), on_progress)
}

fn download_update_inner(
    data_dir: &Path,
    info: &UpdateInfo,
    allow_custom_origin: bool,
    mut on_progress: impl FnMut(u64, u64, u8),
) -> Result<PathBuf, String> {
    let asset = info
        .asset
        .as_ref()
        .ok_or_else(|| "No automatic installer available for this platform".to_owned())?;
    validate_download_url(&asset.url, allow_custom_origin)?;

    let dir = updates_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let safe_version: String = info
        .version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
        .collect();
    let final_name = format!("{safe_version}-{}", asset.name);
    let dest = dir.join(&final_name);

    // Reuse an already-downloaded verified installer if present.
    if dest.is_file() && valid_binary_header(&dest, &asset.name) {
        let verified = if asset.sha256.is_empty() {
            asset.size > 0 && fs::metadata(&dest).is_ok_and(|m| m.len() == asset.size)
        } else {
            sha256_file(&dest)
                .map(|h| h.eq_ignore_ascii_case(&asset.sha256))
                .unwrap_or(false)
        };
        if verified {
            let total = fs::metadata(&dest).map(|m| m.len()).unwrap_or(asset.size);
            on_progress(total, total, 100);
            return Ok(dest);
        }
    }

    cleanup_old_updates(&dir, &final_name);

    let tmp = dir.join(format!(".{final_name}.{}.part", std::process::id()));
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let http = build_http_client(Duration::from_secs(300))?;

    let result = rt.block_on(async {
        let mut last_err = String::new();
        for attempt in 0..2u8 {
            if attempt > 0 {
                let _ = fs::remove_file(&tmp);
                tokio::time::sleep(Duration::from_millis(600)).await;
            }
            let mut resp = match http
                .get(&asset.url)
                .header("Cache-Control", "no-cache")
                .send()
                .await
            {
                Ok(r) => r,
                Err(e) => {
                    last_err = format!("Download failed: {e}");
                    continue;
                }
            };
            if !resp.status().is_success() {
                let code = resp.status().as_u16();
                last_err = format!("Download HTTP {code}");
                if code >= 500 {
                    continue;
                }
                return Err(last_err);
            }
            let total = resp.content_length().unwrap_or(asset.size);
            let mut file = fs::File::create(&tmp).map_err(|e| e.to_string())?;
            let mut hasher = Sha256::new();
            let mut downloaded = 0u64;
            let mut last_pct = 0u8;
            on_progress(0, total, 0);

            let mut read_err = None;
            loop {
                match resp.chunk().await {
                    Ok(Some(chunk)) => {
                        file.write_all(&chunk).map_err(|e| e.to_string())?;
                        hasher.update(&chunk);
                        downloaded = downloaded.saturating_add(chunk.len() as u64);
                        let pct = downloaded
                            .saturating_mul(100)
                            .checked_div(total)
                            .unwrap_or(0)
                            .min(99) as u8;
                        if pct >= last_pct.saturating_add(2) || downloaded == total {
                            last_pct = pct;
                            on_progress(downloaded, total, pct);
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        read_err = Some(format!("Download read failed: {e}"));
                        break;
                    }
                }
            }
            if let Some(err) = read_err {
                drop(file);
                last_err = err;
                continue;
            }
            file.sync_all().map_err(|e| e.to_string())?;
            drop(file);

            let actual_sha = format!("{:x}", hasher.finalize());
            if !asset.sha256.is_empty() && !actual_sha.eq_ignore_ascii_case(&asset.sha256) {
                return Err(format!(
                    "Checksum mismatch: got {actual_sha}, expected {}",
                    asset.sha256
                ));
            }
            if !valid_binary_header(&tmp, &asset.name) {
                return Err("Downloaded update package has an invalid header".into());
            }
            if dest.exists() {
                let _ = fs::remove_file(&dest);
            }
            fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
            on_progress(downloaded, total.max(downloaded), 100);
            return Ok(dest);
        }
        Err(last_err)
    });

    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Open an external HTTPS URL in the user's default browser.
pub fn open_external_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Refused to open non-HTTPS URL".into());
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Launch the platform-appropriate updater helper for a verified `installer_path`.
pub fn launch_installer(installer_path: &Path, data_dir: &Path) -> Result<InstallAction, String> {
    if !installer_path.is_file() {
        return Err("Downloaded update package was not found".into());
    }

    #[cfg(target_os = "windows")]
    {
        launch_windows_installer(installer_path, data_dir)
    }

    #[cfg(target_os = "macos")]
    {
        let _ = data_dir;
        launch_macos_updater(installer_path)
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = data_dir;
        Ok(InstallAction::ManualReveal(installer_path.to_path_buf()))
    }
}

#[cfg(any(target_os = "windows", test))]
fn ps_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

#[cfg(any(target_os = "windows", test))]
fn build_windows_update_script(
    pid: u32,
    setup_str: &str,
    fallback_exe: &str,
    log_str: &str,
) -> String {
    format!(
        "\u{FEFF}$oldPid = {pid}\r\n\
$setup = {setup}\r\n\
$fallbackExe = {fallback}\r\n\
$logFile = {log_file}\r\n\
function Write-Log([string]$msg) {{\r\n\
    try {{\r\n\
        $dir = Split-Path -Parent $logFile\r\n\
        if ($dir -and -not (Test-Path -LiteralPath $dir)) {{ New-Item -ItemType Directory -Path $dir -Force | Out-Null }}\r\n\
        Add-Content -LiteralPath $logFile -Value (\"[$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')] $msg\") -Encoding UTF8\r\n\
    }} catch {{}}\r\n\
}}\r\n\
function Resolve-TargetExe {{\r\n\
    $regDir = (Get-ItemProperty -Path 'HKCU:\\Software\\Spire Visor' -Name 'InstallDir' -ErrorAction SilentlyContinue).InstallDir\r\n\
    if ($regDir) {{\r\n\
        $candidate = Join-Path $regDir 'SpireVisor.exe'\r\n\
        if (Test-Path -LiteralPath $candidate) {{ return $candidate }}\r\n\
    }}\r\n\
    if ($env:LOCALAPPDATA) {{\r\n\
        $candidate = Join-Path $env:LOCALAPPDATA 'Programs\\Spire Visor\\SpireVisor.exe'\r\n\
        if (Test-Path -LiteralPath $candidate) {{ return $candidate }}\r\n\
    }}\r\n\
    if ($fallbackExe -and (Test-Path -LiteralPath $fallbackExe)) {{ return $fallbackExe }}\r\n\
    return $null\r\n\
}}\r\n\
function Wait-ForTargetUnlock([string]$exePath) {{\r\n\
    for ($i = 0; $i -lt 30; $i++) {{\r\n\
        $running = Get-Process -Name 'SpireVisor' -ErrorAction SilentlyContinue\r\n\
        if (-not $running) {{\r\n\
            if (-not $exePath -or -not (Test-Path -LiteralPath $exePath)) {{ return }}\r\n\
            try {{\r\n\
                $fs = [System.IO.File]::Open($exePath, [System.IO.FileMode]::Open, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None)\r\n\
                $fs.Close()\r\n\
                return\r\n\
            }} catch {{}}\r\n\
        }}\r\n\
        Start-Sleep -Milliseconds 300\r\n\
    }}\r\n\
}}\r\n\
try {{\r\n\
    Set-Location -LiteralPath $env:TEMP -ErrorAction SilentlyContinue\r\n\
    Write-Log \"Updater started (oldPid=$oldPid, setup=$setup, fallback=$fallbackExe)\"\r\n\
    try {{\r\n\
        Wait-Process -Id $oldPid -Timeout 12 -ErrorAction SilentlyContinue\r\n\
    }} catch {{}}\r\n\
    if (Get-Process -Id $oldPid -ErrorAction SilentlyContinue) {{\r\n\
        Write-Log \"Old SpireVisor process $oldPid still alive after 12s; stopping force-only\"\r\n\
        Stop-Process -Id $oldPid -Force -ErrorAction SilentlyContinue\r\n\
    }}\r\n\
    Get-Process -Name 'SpireVisor' -ErrorAction SilentlyContinue | ForEach-Object {{\r\n\
        Write-Log \"Stopping remaining SpireVisor PID=$($_.Id)\"\r\n\
        Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue\r\n\
    }}\r\n\
    $existingExe = Resolve-TargetExe\r\n\
    Wait-ForTargetUnlock $existingExe\r\n\
    Unblock-File -LiteralPath $setup -ErrorAction SilentlyContinue\r\n\
    $exitCode = -1\r\n\
    for ($attempt = 1; $attempt -le 2; $attempt++) {{\r\n\
        Write-Log \"Launching silent installer (attempt $attempt): $setup /S\"\r\n\
        $proc = Start-Process -FilePath $setup -ArgumentList '/S' -WorkingDirectory $env:TEMP -Wait -PassThru -ErrorAction Stop\r\n\
        $exitCode = if ($proc) {{ $proc.ExitCode }} else {{ -1 }}\r\n\
        Write-Log \"Silent installer attempt $attempt exited with code $exitCode\"\r\n\
        if ($exitCode -eq 0) {{ break }}\r\n\
        Start-Sleep -Seconds 2\r\n\
        Get-Process -Name 'SpireVisor' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue\r\n\
        Wait-ForTargetUnlock $existingExe\r\n\
    }}\r\n\
    if ($exitCode -eq 0) {{\r\n\
        $targetExe = Resolve-TargetExe\r\n\
        if ($targetExe) {{\r\n\
            Write-Log \"Relaunching updated app: $targetExe\"\r\n\
            Start-Process -FilePath $targetExe -WorkingDirectory (Split-Path -Parent $targetExe)\r\n\
        }} else {{\r\n\
            Write-Log \"Installed successfully, but SpireVisor.exe path could not be resolved\"\r\n\
        }}\r\n\
    }} else {{\r\n\
        Write-Log \"Silent install failed (code $exitCode); launching interactive installer fallback\"\r\n\
        Start-Process -FilePath $setup -WorkingDirectory $env:TEMP\r\n\
    }}\r\n\
}} catch {{\r\n\
    Write-Log \"Updater exception: $($_.Exception.Message)\"\r\n\
    try {{\r\n\
        if (Test-Path -LiteralPath $setup) {{\r\n\
            Start-Process -FilePath $setup -WorkingDirectory $env:TEMP\r\n\
        }}\r\n\
    }} catch {{}}\r\n\
}} finally {{\r\n\
    Remove-Item -LiteralPath $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue\r\n\
}}\r\n",
        pid = pid,
        setup = ps_single_quote(setup_str),
        fallback = ps_single_quote(fallback_exe),
        log_file = ps_single_quote(log_str),
    )
}

#[cfg(target_os = "windows")]
fn launch_windows_installer(
    installer_path: &Path,
    data_dir: &Path,
) -> Result<InstallAction, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

    let setup_str = installer_path
        .to_str()
        .ok_or("Installer path contains invalid UTF-8")?;
    let fallback_exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(str::to_owned))
        .unwrap_or_default();
    let log_path = data_dir.join("logs").join("updater.log");
    let log_str = log_path.to_string_lossy();
    let pid = std::process::id();

    let script = build_windows_update_script(pid, setup_str, &fallback_exe, &log_str);
    let temp_dir = std::env::temp_dir();
    let script_path = temp_dir.join(format!("spire-visor-update-{pid}.ps1"));
    fs::write(&script_path, script.as_bytes()).map_err(|e| e.to_string())?;

    Command::new("powershell.exe")
        .current_dir(&temp_dir)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script_path)
        .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            let _ = fs::remove_file(&script_path);
            format!("Failed to launch updater helper: {e}")
        })?;

    Ok(InstallAction::ExitForRestart)
}

#[cfg(target_os = "macos")]
fn find_current_app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    for ancestor in exe.ancestors() {
        if ancestor
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn sh_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(target_os = "macos")]
fn launch_macos_updater(zip_path: &Path) -> Result<InstallAction, String> {
    let Some(target_app) = find_current_app_bundle() else {
        let _ = Command::new("open").args(["-R"]).arg(zip_path).spawn();
        return Ok(InstallAction::ManualReveal(zip_path.to_path_buf()));
    };
    let Some(parent_dir) = target_app.parent() else {
        let _ = Command::new("open").args(["-R"]).arg(zip_path).spawn();
        return Ok(InstallAction::ManualReveal(zip_path.to_path_buf()));
    };

    // Probe write permission in the bundle's parent directory before starting swap.
    let probe = parent_dir.join(format!(".spire-visor-update-probe-{}", std::process::id()));
    if fs::write(&probe, b"").is_err() {
        let _ = Command::new("open").args(["-R"]).arg(zip_path).spawn();
        return Ok(InstallAction::ManualReveal(zip_path.to_path_buf()));
    }
    let _ = fs::remove_file(&probe);

    let stage_dir = zip_path
        .parent()
        .unwrap_or_else(|| Path::new("/tmp"))
        .join(format!("stage-{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage_dir);
    fs::create_dir_all(&stage_dir).map_err(|e| e.to_string())?;

    let status = Command::new("ditto")
        .args(["-x", "-k"])
        .arg(zip_path)
        .arg(&stage_dir)
        .status()
        .map_err(|e| format!("Failed to extract macOS update: {e}"))?;
    if !status.success() {
        let _ = fs::remove_dir_all(&stage_dir);
        return Err("Failed to extract macOS update archive".into());
    }

    let staged_app = stage_dir.join("Spire Visor.app");
    if !staged_app.join("Contents/MacOS/Spire Visor").is_file() {
        let _ = fs::remove_dir_all(&stage_dir);
        return Err("Extracted archive does not contain Spire Visor.app".into());
    }

    let pid = std::process::id();
    let backup_app = parent_dir.join(format!(".Spire Visor.app.prev.{pid}"));
    let script = format!(
        "#!/bin/sh\n\
OLD_PID={pid}\n\
TARGET={target}\n\
STAGED={staged}\n\
BACKUP={backup}\n\
STAGE_DIR={stage_dir}\n\
TRIES=0\n\
while kill -0 \"$OLD_PID\" 2>/dev/null; do\n\
  TRIES=$((TRIES + 1))\n\
  if [ \"$TRIES\" -ge 60 ]; then break; fi\n\
  sleep 0.25\n\
done\n\
rm -rf \"$BACKUP\"\n\
if mv \"$TARGET\" \"$BACKUP\"; then\n\
  if mv \"$STAGED\" \"$TARGET\"; then\n\
    rm -rf \"$BACKUP\"\n\
    xattr -dr com.apple.quarantine \"$TARGET\" 2>/dev/null || true\n\
    open -n \"$TARGET\"\n\
  else\n\
    mv \"$BACKUP\" \"$TARGET\" 2>/dev/null || true\n\
  fi\n\
fi\n\
rm -rf \"$STAGE_DIR\"\n\
rm -f \"$0\"\n",
        pid = pid,
        target = sh_single_quote(&target_app.to_string_lossy()),
        staged = sh_single_quote(&staged_app.to_string_lossy()),
        backup = sh_single_quote(&backup_app.to_string_lossy()),
        stage_dir = sh_single_quote(&stage_dir.to_string_lossy()),
    );

    let script_path = std::env::temp_dir().join(format!("spire-visor-update-{pid}.sh"));
    fs::write(&script_path, script.as_bytes()).map_err(|e| e.to_string())?;

    Command::new("/bin/sh")
        .arg(&script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            let _ = fs::remove_file(&script_path);
            format!("Failed to launch macOS updater: {e}")
        })?;

    Ok(InstallAction::ExitForRestart)
}

enum UpdaterEvent {
    Checked {
        silent: bool,
        result: Result<CheckOutcome, String>,
    },
    DownloadProgress {
        downloaded: u64,
        total: u64,
        percent: u8,
    },
    Downloaded {
        info: UpdateInfo,
        auto_install: bool,
        result: Result<PathBuf, String>,
    },
}

/// Non-blocking UI-facing controller for checking, downloading, and installing app updates.
pub struct AppUpdater {
    pub state: UpdateState,
    ctx: egui::Context,
    data_dir: PathBuf,
    offline: bool,
    tx: Sender<UpdaterEvent>,
    rx: Receiver<UpdaterEvent>,
    dismissed_tag: Option<String>,
    dismissed_error: bool,
    installing_since: Option<Instant>,
}

impl AppUpdater {
    pub fn new(ctx: egui::Context, data_dir: PathBuf, offline: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            state: UpdateState::Idle,
            ctx,
            data_dir,
            offline,
            tx,
            rx,
            dismissed_tag: None,
            dismissed_error: false,
            installing_since: None,
        }
    }

    pub fn busy(&self) -> bool {
        matches!(
            self.state,
            UpdateState::Checking { .. }
                | UpdateState::Downloading { .. }
                | UpdateState::Installing { .. }
        )
    }

    pub fn is_installing(&self) -> bool {
        matches!(self.state, UpdateState::Installing { .. })
    }

    /// Returns `true` when the app has been waiting to exit for an in-flight install longer than
    /// `grace` (guards against a dropped `ViewportCommand::Close` on Windows).
    pub fn installing_timed_out(&self, grace: Duration) -> bool {
        self.is_installing()
            && self
                .installing_since
                .is_some_and(|started| started.elapsed() >= grace)
    }

    pub fn dismiss_banner(&mut self) {
        match &self.state {
            UpdateState::Available(info) | UpdateState::ReadyToInstall { info, .. } => {
                self.dismissed_tag = Some(info.tag.clone());
            }
            UpdateState::Error(_) => {
                self.dismissed_error = true;
            }
            _ => {}
        }
    }

    pub fn banner_visible(&self) -> bool {
        match &self.state {
            UpdateState::Available(info) | UpdateState::ReadyToInstall { info, .. } => {
                self.dismissed_tag.as_deref() != Some(info.tag.as_str())
            }
            UpdateState::Downloading { .. } | UpdateState::Installing { .. } => true,
            UpdateState::Error(_) => !self.dismissed_error,
            _ => false,
        }
    }

    pub fn check(&mut self, silent: bool) {
        if self.busy() {
            return;
        }
        if self.offline {
            if !silent {
                self.dismissed_error = false;
                self.state =
                    UpdateState::Error("Offline mode: update check is disabled.".to_owned());
            }
            return;
        }
        if !silent {
            self.dismissed_tag = None;
            self.dismissed_error = false;
        }
        self.state = UpdateState::Checking { silent };
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let result = std::panic::catch_unwind(check_for_update)
                .unwrap_or_else(|_| Err("Update check worker panicked".into()));
            let _ = tx.send(UpdaterEvent::Checked { silent, result });
            ctx.request_repaint_of(ViewportId::ROOT);
        });
    }

    /// Download the available update and automatically launch the installer once verified.
    /// Returns `true` if an already-verified installer was launched immediately and the app should exit.
    pub fn download_and_install(&mut self) -> bool {
        if self.offline {
            self.dismissed_error = false;
            self.state =
                UpdateState::Error("Offline mode: update download is disabled.".to_owned());
            return false;
        }
        let info = match &self.state {
            UpdateState::Available(info) => info.clone(),
            UpdateState::ReadyToInstall { .. } => {
                return self.install_ready();
            }
            _ => return false,
        };
        self.dismissed_tag = None;
        self.dismissed_error = false;
        if info.asset.is_none() {
            if let Err(err) = open_external_url(&info.release_url) {
                self.state = UpdateState::Error(err);
            }
            return false;
        }
        let total = info.asset.as_ref().map_or(0, |a| a.size);
        self.state = UpdateState::Downloading {
            info: info.clone(),
            downloaded: 0,
            total,
            percent: 0,
        };
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let dir = self.data_dir.clone();
        thread::spawn(move || {
            let tx_prog = tx.clone();
            let ctx_prog = ctx.clone();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                download_update(&dir, &info, |downloaded, total, percent| {
                    let _ = tx_prog.send(UpdaterEvent::DownloadProgress {
                        downloaded,
                        total,
                        percent,
                    });
                    ctx_prog.request_repaint_of(ViewportId::ROOT);
                })
            }))
            .unwrap_or_else(|_| Err("Update download worker panicked".into()));
            let _ = tx.send(UpdaterEvent::Downloaded {
                info,
                auto_install: true,
                result,
            });
            ctx.request_repaint_of(ViewportId::ROOT);
        });
        false
    }

    /// Launch the already-downloaded verified installer. Returns `true` if the app should exit now.
    pub fn install_ready(&mut self) -> bool {
        let (info, path) = match &self.state {
            UpdateState::ReadyToInstall {
                info,
                installer_path,
            } => (info.clone(), installer_path.clone()),
            _ => return false,
        };
        match launch_installer(&path, &self.data_dir) {
            Ok(InstallAction::ExitForRestart) => {
                self.installing_since = Some(Instant::now());
                self.state = UpdateState::Installing {
                    version: info.version,
                };
                true
            }
            Ok(InstallAction::ManualReveal(p)) => {
                self.installing_since = None;
                self.state = UpdateState::ManualReady {
                    version: info.version,
                    path: p,
                };
                false
            }
            Err(err) => {
                self.installing_since = None;
                self.dismissed_error = false;
                self.state = UpdateState::Error(err);
                false
            }
        }
    }

    /// Drain background events. Returns `true` when the app should close immediately to finish updating.
    pub fn poll(&mut self) -> bool {
        let mut should_exit = false;
        while let Ok(event) = self.rx.try_recv() {
            match event {
                UpdaterEvent::Checked { silent, result } => match result {
                    Ok(CheckOutcome::UpdateAvailable(info)) => {
                        self.dismissed_error = false;
                        self.state = UpdateState::Available(info);
                    }
                    Ok(CheckOutcome::UpToDate { latest, .. }) => {
                        self.state = if silent {
                            UpdateState::Idle
                        } else {
                            UpdateState::UpToDate { latest }
                        };
                    }
                    Err(err) => {
                        self.dismissed_error = false;
                        self.state = if silent {
                            UpdateState::Idle
                        } else {
                            UpdateState::Error(err)
                        };
                    }
                },
                UpdaterEvent::DownloadProgress {
                    downloaded,
                    total,
                    percent,
                } => {
                    if let UpdateState::Downloading {
                        downloaded: d,
                        total: t,
                        percent: p,
                        ..
                    } = &mut self.state
                    {
                        *d = downloaded;
                        *t = total;
                        *p = percent;
                    }
                }
                UpdaterEvent::Downloaded {
                    info,
                    auto_install,
                    result,
                } => match result {
                    Ok(path) => {
                        self.state = UpdateState::ReadyToInstall {
                            info,
                            installer_path: path,
                        };
                        if auto_install && self.install_ready() {
                            should_exit = true;
                        }
                    }
                    Err(err) => {
                        self.dismissed_error = false;
                        self.state = UpdateState::Error(err);
                    }
                },
            }
        }
        should_exit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    #[test]
    fn semver_parsing_and_comparison() {
        assert_eq!(parse_semver("2.0.0"), Some((2, 0, 0)));
        assert_eq!(parse_semver("v2.0.10"), Some((2, 0, 10)));
        assert_eq!(parse_semver("V3.1.4-beta.1+abc"), Some((3, 1, 4)));
        assert_eq!(parse_semver("2.0"), None);
        assert_eq!(parse_semver("not-a-version"), None);

        assert!(is_newer("2.0.1", "2.0.0"));
        assert!(is_newer("v2.0.10", "v2.0.2"));
        assert!(is_newer("2.1.0", "2.0.99"));
        assert!(is_newer("3.0.0", "2.9.9"));
        assert!(!is_newer("2.0.0", "2.0.0"));
        assert!(!is_newer("v2.0.0", "2.0.0"));
        assert!(!is_newer("1.9.9", "2.0.0"));
        assert!(!is_newer("invalid", "2.0.0"));
    }

    #[test]
    fn manifest_parsing_selects_platform_asset() {
        let json = r#"{
            "schema": 1,
            "version": "2.0.3",
            "tag": "v2.0.3",
            "sha": "abcdef1234567890",
            "published_at": "2026-12-07T14:00:00Z",
            "release_url": "https://github.com/spire-visor/spire-visor/releases/tag/v3.0.3",
            "notes": "- Fix bug\n- Add feature",
            "assets": {
                "windows-x64": {
                    "name": "SpireVisor-Windows-x64-Setup.exe",
                    "url": "https://github.com/spire-visor/spire-visor/releases/download/v3.0.3/SpireVisor-Windows-x64-Setup.exe",
                    "sha256": "deadbeef",
                    "size": 12345
                },
                "macos-arm64": {
                    "name": "SpireVisor-macOS-arm64.zip",
                    "url": "https://github.com/spire-visor/spire-visor/releases/download/v3.0.3/SpireVisor-macOS-arm64.zip",
                    "sha256": "cafebabe",
                    "size": 67890
                }
            }
        }"#;
        let manifest: ReleaseManifest = serde_json::from_str(json).unwrap();
        let win = parse_manifest_for_platform(
            manifest.clone(),
            Some(("windows-x64", "SpireVisor-Windows-x64-Setup.exe")),
        )
        .unwrap();
        assert_eq!(win.version, "2.0.3");
        assert_eq!(win.tag, "v2.0.3");
        assert_eq!(win.asset.as_ref().unwrap().sha256, "deadbeef");

        let mac = parse_manifest_for_platform(
            manifest,
            Some(("macos-arm64", "SpireVisor-macOS-arm64.zip")),
        )
        .unwrap();
        assert_eq!(mac.asset.as_ref().unwrap().sha256, "cafebabe");
    }

    #[test]
    fn github_api_fallback_strips_sha256_prefix() {
        let json = r#"{
            "tag_name": "v2.0.5",
            "target_commitish": "main",
            "published_at": "2026-12-07T15:00:00Z",
            "html_url": "https://github.com/spire-visor/spire-visor/releases/tag/v2.0.5",
            "body": "Release notes",
            "draft": false,
            "prerelease": false,
            "assets": [
                {
                    "name": "SpireVisor-Windows-x64-Setup.exe",
                    "browser_download_url": "https://github.com/spire-visor/spire-visor/releases/download/v2.0.5/SpireVisor-Windows-x64-Setup.exe",
                    "size": 4096,
                    "digest": "sha256:0123456789abcdef"
                }
            ]
        }"#;
        let rel: GitHubRelease = serde_json::from_str(json).unwrap();
        let info = parse_github_release_for_platform(
            rel,
            Some(("windows-x64", "SpireVisor-Windows-x64-Setup.exe")),
        )
        .unwrap();
        assert_eq!(info.version, "2.0.5");
        assert_eq!(info.asset.as_ref().unwrap().sha256, "0123456789abcdef");
    }

    #[test]
    fn download_url_policy_enforces_official_repo_by_default() {
        assert!(validate_download_url(
            "https://github.com/spire-visor/spire-visor/releases/download/v3.0.1/SpireVisor-Windows-x64-Setup.exe",
            false
        )
        .is_ok());
        assert!(validate_download_url("https://evil.example.com/Setup.exe", false).is_err());
        assert!(validate_download_url(
            "http://github.com/spire-visor/spire-visor/Setup.exe",
            false
        )
        .is_err());
        assert!(validate_download_url("http://127.0.0.1:8080/Setup.exe", true).is_ok());
    }

    #[test]
    fn check_and_download_verifies_sha256_and_rejects_tampered_payload() {
        let payload = b"MZfake-spire-visor-installer-bytes".to_vec();
        let good_sha = format!("{:x}", Sha256::digest(&payload));

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let payload_srv = payload.clone();
        let good_sha_srv = good_sha.clone();

        let server = thread::spawn(move || {
            for _ in 0..3 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut req_line = String::new();
                let _ = reader.read_line(&mut req_line);
                let path = req_line.split_whitespace().nth(1).unwrap_or("/");
                let (status, content_type, body): (&str, &str, Vec<u8>) = match path {
                    "/latest.json" => {
                        let body = format!(
                            r#"{{"schema":1,"version":"2.0.9","tag":"v2.0.9","notes":"Test release","assets":{{"windows-x64":{{"name":"SpireVisor-Windows-x64-Setup.exe","url":"http://{addr}/setup.exe","sha256":"{good_sha_srv}","size":{}}}}}}}"#,
                            payload_srv.len()
                        );
                        ("200 OK", "application/json", body.into_bytes())
                    }
                    "/setup.exe" => ("200 OK", "application/octet-stream", payload_srv.clone()),
                    "/bad.exe" => (
                        "200 OK",
                        "application/octet-stream",
                        b"MZcorrupted".to_vec(),
                    ),
                    _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
                };
                let header = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&body);
            }
        });

        let outcome = check_for_update_with_urls(
            &format!("http://{addr}/latest.json"),
            &format!("http://{addr}/api"),
            "2.0.0",
            Some(("windows-x64", "SpireVisor-Windows-x64-Setup.exe")),
        )
        .unwrap();

        let info = match outcome {
            CheckOutcome::UpdateAvailable(info) => info,
            other => panic!("expected update available, got {other:?}"),
        };
        assert_eq!(info.version, "2.0.9");

        let dir = tempfile::tempdir().unwrap();
        let mut bad_info = info.clone();
        bad_info.asset.as_mut().unwrap().url = format!("http://{addr}/bad.exe");

        let mut saw_100 = false;
        let downloaded = download_update_inner(dir.path(), &info, true, |_, _, pct| {
            if pct == 100 {
                saw_100 = true;
            }
        })
        .unwrap();
        assert!(saw_100);
        assert_eq!(fs::read(&downloaded).unwrap(), payload);

        // Tampered payload must fail SHA-256 verification and leave no .part file behind.
        bad_info.version = "2.0.10".into();
        let err = download_update_inner(dir.path(), &bad_info, true, |_, _, _| {}).unwrap_err();
        assert!(err.contains("Checksum mismatch"), "unexpected error: {err}");

        let _ = server.join();
    }

    #[test]
    fn check_falls_back_to_github_api_when_manifest_missing() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            for _ in 0..2 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut req_line = String::new();
                let _ = reader.read_line(&mut req_line);
                let path = req_line.split_whitespace().nth(1).unwrap_or("/");
                let (status, content_type, body) = match path {
                    "/api" => (
                        "200 OK",
                        "application/json",
                        r#"{"tag_name":"v2.1.0","body":"Fallback notes","draft":false,"prerelease":false,"assets":[{"name":"SpireVisor-Windows-x64-Setup.exe","browser_download_url":"https://github.com/spire-visor/spire-visor/releases/download/v2.1.0/SpireVisor-Windows-x64-Setup.exe","size":100,"digest":"sha256:abcd"}]}"#,
                    ),
                    _ => ("404 Not Found", "text/plain", "missing"),
                };
                let header = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body.as_bytes());
            }
        });

        let outcome = check_for_update_with_urls(
            &format!("http://{addr}/latest.json"),
            &format!("http://{addr}/api"),
            "2.0.0",
            Some(("windows-x64", "SpireVisor-Windows-x64-Setup.exe")),
        )
        .unwrap();

        match outcome {
            CheckOutcome::UpdateAvailable(info) => {
                assert_eq!(info.version, "2.1.0");
                assert_eq!(info.notes, "Fallback notes");
                assert_eq!(info.asset.as_ref().unwrap().sha256, "abcd");
            }
            other => panic!("expected fallback update available, got {other:?}"),
        }
        let _ = server.join();
    }

    #[test]
    fn windows_update_script_avoids_tree_kill_and_has_retry_and_logging() {
        let script = build_windows_update_script(
            4242,
            r"C:\Users\me\AppData\Roaming\spire-visor\updates\3.3.6-Setup.exe",
            r"C:\Users\me\AppData\Local\Programs\Spire Visor\SpireVisor.exe",
            r"C:\Users\me\AppData\Roaming\spire-visor\logs\updater.log",
        );
        assert!(script.contains("Set-Location -LiteralPath $env:TEMP"));
        assert!(script.contains("Unblock-File -LiteralPath $setup"));
        assert!(script.contains("Wait-ForTargetUnlock"));
        assert!(script.contains("for ($attempt = 1; $attempt -le 2; $attempt++)"));
        assert!(script.contains("launching interactive installer fallback"));
        assert!(!script.contains("taskkill"));
        assert!(!script.contains("/T"));
    }

    #[test]
    fn error_banner_stays_visible_until_dismissed() {
        let dir = tempfile::tempdir().unwrap();
        let mut updater =
            AppUpdater::new(egui::Context::default(), dir.path().to_path_buf(), false);
        updater.state = UpdateState::Error("Download HTTP 502".into());
        assert!(updater.banner_visible());
        updater.dismiss_banner();
        assert!(!updater.banner_visible());
    }
}
