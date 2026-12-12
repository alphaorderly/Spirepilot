//! Local RL weight management and background auto-update for `tfriedel/spire-mentor` `.e2ew` nets.
//!
//! Fetches the official `weights/weights.json` manifest from `tfriedel/spire-mentor`, verifies
//! SHA-256 digests and `sts2_e2e::net::E2eNet` binary compatibility before atomically swapping
//! weights into `<data_dir>/models/`, and keeps `.prev` backups for safe rollback.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use sts2_e2e::net::E2eNet;

/// Upstream manifest URL (`tfriedel/spire-mentor`). Overridable via `SPIRE_VISOR_WEIGHTS_MANIFEST_URL`.
pub const DEFAULT_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/tfriedel/spire-mentor/main/weights/weights.json";

/// Release download base URL (`<base>/<tag>/<name>`). Overridable via `SPIRE_VISOR_WEIGHTS_BASE_URL`.
pub const DEFAULT_RELEASE_BASE: &str = "https://github.com/tfriedel/spire-mentor/releases/download";

/// Built-in default manifest so first-run bootstrap works even if GitHub raw is unreachable
/// (release assets or mirror can still be fetched).
const EMBEDDED_MANIFEST: &str = r#"{
  "repo": "tfriedel/spire-mentor",
  "license": "MIT",
  "nets": [
    {
      "id": "allchar",
      "title": "Instinct, five characters (Ironclad, Silent, Defect, Regent, Necrobinder), 11.0B decisions",
      "game_version": "v0.111.0",
      "files": [
        {
          "name": "allchar_e2e_d11000_ema0999.e2ew",
          "role": "run",
          "dest": "sts2-pycli/data/e2e",
          "sha256": "7a120410a90221e0889a787ece486af4aff3b87907b2fb5b7eade9ad14779a29",
          "bytes": 21205041,
          "tag": "weights-2026-12-02"
        }
      ]
    },
    {
      "id": "fool-v0114",
      "title": "Instinct, The Fool on v0.114.0 (the rework), 1.65B decisions",
      "game_version": "v0.114.0",
      "files": [
        {
          "name": "fool_e2e_v0114_d1650_ema0996.e2ew",
          "role": "run",
          "dest": "sts2-pycli/data/e2e",
          "sha256": "c8f3f816a0c31ad4536675a9621f5d8de79b28f1858f030865dabee58e70c0ec",
          "bytes": 21205048,
          "tag": "weights-2026-12-02"
        }
      ]
    }
  ]
}"#;

/// Active net IDs Spire Visor downloads and serves by default.
pub const REQUIRED_NETS: [&str; 2] = ["allchar", "fool-v0114"];
/// Optional fallback net for older v0.113.0 The Fool games.
pub const OPTIONAL_FOOL_V0113: &str = "fool";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeightManifest {
    pub repo: String,
    #[serde(default)]
    pub license: String,
    pub nets: Vec<NetEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetEntry {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub game_version: String,
    pub files: Vec<WeightFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeightFile {
    pub name: String,
    pub role: String,
    #[serde(default)]
    pub dest: String,
    pub sha256: String,
    #[serde(default)]
    pub bytes: u64,
    pub tag: String,
}

/// Resolved local paths for the Instinct nets currently available on disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeightPaths {
    pub main: Option<PathBuf>,
    pub fool_v0113: Option<PathBuf>,
    pub fool_v0114: Option<PathBuf>,
    pub manifest_tag: String,
}

impl WeightPaths {
    pub fn installed_ids(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.main.is_some() {
            out.push("allchar".into());
        }
        if self.fool_v0114.is_some() {
            out.push("fool-v0114".into());
        }
        if self.fool_v0113.is_some() {
            out.push("fool".into());
        }
        out
    }

    pub fn any_available(&self) -> bool {
        self.main.is_some() || self.fool_v0114.is_some() || self.fool_v0113.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateOutcome {
    pub paths: WeightPaths,
    pub updated: Vec<String>,
    pub skipped_incompatible: Vec<String>,
}

pub fn models_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("models")
}

pub fn default_manifest() -> WeightManifest {
    serde_json::from_str(EMBEDDED_MANIFEST).expect("embedded weights manifest is valid JSON")
}

fn manifest_cache_path(dir: &Path) -> PathBuf {
    dir.join("weights-manifest.json")
}

fn run_file(net: &NetEntry) -> Option<&WeightFile> {
    net.files
        .iter()
        .find(|f| f.role == "run" && f.name.ends_with(".e2ew"))
}

fn canonical_filename(net_id: &str) -> Option<&'static str> {
    match net_id {
        "allchar" => Some("allchar.e2ew"),
        "fool-v0114" => Some("fool-v0114.e2ew"),
        "fool" => Some("fool-v0113.e2ew"),
        _ => None,
    }
}

fn expected_game_version(net_id: &str) -> Option<&'static str> {
    match net_id {
        "allchar" => Some(sts2_e2e::env::GAME_VERSION),
        "fool-v0114" => Some(sts2_advisor::instinct_advisor::FOOL_V0114_GAME_VERSION),
        "fool" => Some(sts2_advisor::instinct_advisor::FOOL_GAME_VERSION),
        _ => None,
    }
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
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

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// Validate that raw bytes are a loadable `E2eNet` compatible with this build's engine tables.
pub fn validate_e2ew_bytes(bytes: &[u8], expected_build: Option<&str>) -> Result<(), String> {
    let net = E2eNet::from_bytes(bytes)?;
    if let (Some(want), Some(got)) = (expected_build, net.header().game_version.as_deref()) {
        if got != want {
            return Err(format!(
                "incompatible game build in weights header: got {got}, expected {want}"
            ));
        }
    }
    Ok(())
}

/// Discover already-installed weights in `<data_dir>/models/`, bundled app resources,
/// or local dev checkout (`ext/spire-mentor/sts2-pycli/data/e2e/`).
pub fn resolve_local_weights(data_dir: &Path) -> WeightPaths {
    let dir = models_dir(data_dir);
    let cached_manifest: WeightManifest = fs::read_to_string(manifest_cache_path(&dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(default_manifest);

    let mut search_dirs = vec![dir.clone()];
    // macOS .app/Contents/Resources/models or sibling models/ next to executable
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            search_dirs.push(parent.join("models"));
            search_dirs.push(parent.join("../Resources/models"));
        }
    }
    // Developer checkout convenience path (gitignored `ext/spire-mentor`)
    search_dirs.push(PathBuf::from("ext/spire-mentor/sts2-pycli/data/e2e"));

    let find_net = |net_id: &str| -> Option<PathBuf> {
        let canon = canonical_filename(net_id);
        let manifest_name = cached_manifest
            .nets
            .iter()
            .find(|n| n.id == net_id)
            .and_then(run_file)
            .map(|f| f.name.as_str());
        for root in &search_dirs {
            if let Some(c) = canon {
                let p = root.join(c);
                if p.is_file() {
                    return Some(p);
                }
            }
            if let Some(m) = manifest_name {
                let p = root.join(m);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        None
    };

    let manifest_tag = cached_manifest
        .nets
        .iter()
        .find(|n| n.id == "allchar")
        .and_then(run_file)
        .map(|f| f.tag.clone())
        .unwrap_or_default();

    WeightPaths {
        main: find_net("allchar"),
        fool_v0114: find_net("fool-v0114"),
        fool_v0113: find_net(OPTIONAL_FOOL_V0113),
        manifest_tag,
    }
}

/// Atomically install validated `.e2ew` bytes into `<models_dir>/<canonical>`, keeping a `.prev`
/// backup of any previous file so rollback is possible.
pub fn atomic_install_weight(
    models_dir: &Path,
    net_id: &str,
    bytes: &[u8],
    expected_sha256: &str,
) -> Result<PathBuf, String> {
    let fname =
        canonical_filename(net_id).ok_or_else(|| format!("Unknown RL weight net id: {net_id}"))?;
    let actual = sha256_bytes(bytes);
    if !expected_sha256.is_empty() && !actual.eq_ignore_ascii_case(expected_sha256) {
        return Err(format!(
            "SHA-256 mismatch for {net_id}: got {actual}, expected {expected_sha256}"
        ));
    }
    validate_e2ew_bytes(bytes, expected_game_version(net_id))?;

    fs::create_dir_all(models_dir).map_err(|e| e.to_string())?;
    let dest = models_dir.join(fname);
    let tmp = models_dir.join(format!(".{fname}.{}.part", std::process::id()));
    let backup = models_dir.join(format!("{fname}.prev"));

    let write_res = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }

    if dest.is_file() {
        let _ = fs::copy(&dest, &backup);
    }
    if let Err(e) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(dest)
}

/// Restore `<canonical>.prev` over `<canonical>` if the active weight ever fails to load.
#[cfg(test)]
pub fn rollback_weight(models_dir: &Path, net_id: &str) -> Result<PathBuf, String> {
    let fname =
        canonical_filename(net_id).ok_or_else(|| format!("Unknown RL weight net id: {net_id}"))?;
    let dest = models_dir.join(fname);
    let backup = models_dir.join(format!("{fname}.prev"));
    if !backup.is_file() {
        return Err(format!("No backup weight available for {net_id}"));
    }
    let bytes = fs::read(&backup).map_err(|e| e.to_string())?;
    validate_e2ew_bytes(&bytes, expected_game_version(net_id))?;
    fs::copy(&backup, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

/// Fetch upstream `weights.json` manifest (falling back to embedded manifest on network failure),
/// check each required net against local SHA-256, and download + verify + atomically install any
/// missing or newer compatible weights.
pub fn sync_weights(
    data_dir: &Path,
    manifest_url: Option<&str>,
    release_base: Option<&str>,
    mut on_progress: impl FnMut(&str, u8),
) -> Result<UpdateOutcome, String> {
    let dir = models_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let env_manifest = std::env::var("SPIRE_VISOR_WEIGHTS_MANIFEST_URL")
        .or_else(|_| std::env::var("SPIREPILOT_WEIGHTS_MANIFEST_URL"))
        .ok();
    let env_base = std::env::var("SPIRE_VISOR_WEIGHTS_BASE_URL")
        .or_else(|_| std::env::var("SPIREPILOT_WEIGHTS_BASE_URL"))
        .ok();
    let manifest_url = manifest_url
        .or(env_manifest.as_deref())
        .unwrap_or(DEFAULT_MANIFEST_URL);

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(180))
        .user_agent("SpireVisor/3.0")
        .build()
        .map_err(|e| e.to_string())?;

    let manifest: WeightManifest = rt.block_on(async {
        match http
            .get(manifest_url)
            .timeout(Duration::from_secs(15))
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => resp
                .json::<WeightManifest>()
                .await
                .unwrap_or_else(|_| default_manifest()),
            _ => default_manifest(),
        }
    });

    let base_url = release_base
        .or(env_base.as_deref())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if manifest.repo.is_empty() {
                DEFAULT_RELEASE_BASE.to_owned()
            } else {
                format!("https://github.com/{}/releases/download", manifest.repo)
            }
        });

    let mut updated = Vec::new();
    let mut skipped_incompatible = Vec::new();

    for &net_id in &REQUIRED_NETS {
        let Some(net) = manifest.nets.iter().find(|n| n.id == net_id) else {
            continue;
        };
        let Some(file) = run_file(net) else {
            continue;
        };
        let Some(canon) = canonical_filename(net_id) else {
            continue;
        };
        let dest = dir.join(canon);
        if dest.is_file() {
            if let Ok(local_sha) = sha256_file(&dest) {
                if local_sha.eq_ignore_ascii_case(&file.sha256) {
                    continue;
                }
            }
        }
        // If we already have a matching copy in dev checkout / bundled resources, copy it locally!
        let local = resolve_local_weights(data_dir);
        let existing_match = match net_id {
            "allchar" => local.main.as_deref(),
            "fool-v0114" => local.fool_v0114.as_deref(),
            _ => None,
        }
        .filter(|p| {
            *p != dest
                && sha256_file(p)
                    .map(|s| s.eq_ignore_ascii_case(&file.sha256))
                    .unwrap_or(false)
        });
        if let Some(src) = existing_match {
            if let Ok(bytes) = fs::read(src) {
                match atomic_install_weight(&dir, net_id, &bytes, &file.sha256) {
                    Ok(_) => {
                        updated.push(net_id.to_owned());
                        continue;
                    }
                    Err(e) if e.contains("incompatible") => {
                        skipped_incompatible.push(format!("{net_id}: {e}"));
                        continue;
                    }
                    Err(_) => {}
                }
            }
        }

        let url = format!(
            "{}/{}/{}",
            base_url.trim_end_matches('/'),
            file.tag,
            file.name
        );
        on_progress(net_id, 0);
        let downloaded = rt.block_on(async {
            let mut resp = http
                .get(&url)
                .send()
                .await
                .map_err(|e| format!("download {net_id}: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!(
                    "download {net_id}: HTTP {}",
                    resp.status().as_u16()
                ));
            }
            let total = resp.content_length().unwrap_or(file.bytes).max(1);
            let mut buf =
                Vec::with_capacity(usize::try_from(total).unwrap_or(0).min(64 * 1024 * 1024));
            let mut last_pct = 0u8;
            while let Some(chunk) = resp
                .chunk()
                .await
                .map_err(|e| format!("read {net_id}: {e}"))?
            {
                buf.extend_from_slice(&chunk);
                let pct = ((buf.len() as u64 * 100) / total).min(99) as u8;
                if pct >= last_pct.saturating_add(5) {
                    last_pct = pct;
                    on_progress(net_id, pct);
                }
            }
            on_progress(net_id, 100);
            Ok::<Vec<u8>, String>(buf)
        })?;

        match atomic_install_weight(&dir, net_id, &downloaded, &file.sha256) {
            Ok(_) => updated.push(net_id.to_owned()),
            Err(e) if e.contains("incompatible") => {
                skipped_incompatible.push(format!("{net_id}: {e}"));
            }
            Err(e) => return Err(e),
        }
    }

    if let Ok(bytes) = serde_json::to_vec_pretty(&manifest) {
        let _ = crate::coach::atomic_write(&manifest_cache_path(&dir), &bytes);
    }

    Ok(UpdateOutcome {
        paths: resolve_local_weights(data_dir),
        updated,
        skipped_incompatible,
    })
}
