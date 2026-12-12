//! SpireNet `.pt` checkpoint discovery, shared SpireAdvisor model reuse, and SHA-256 verified downloads.
//!
//! Search order (read-only sharing avoids duplicate ~500 MB downloads when SpireAdvisor is installed):
//! 1. `<data_dir>/models/spirenet/` (Spire Visor-managed checkpoints)
//! 2. Shared SpireAdvisor models directory (`%LOCALAPPDATA%/SpireAdvisor/models` on Windows,
//!    `~/Library/Application Support/SpireAdvisor/models` on macOS, `~/.local/share/SpireAdvisor/models` on Linux)

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const DEFAULT_RELEASE_TAG: &str = "v2.2";
pub const DEFAULT_RELEASE_BASE: &str = "https://github.com/YuuLuo/spirenet/releases/download";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpireNetCatalogEntry {
    pub character: &'static str,
    pub label_ko: &'static str,
    pub label_en: &'static str,
    pub file: &'static str,
    pub arch_label: &'static str,
    pub tag: &'static str,
    pub sha256: &'static str,
    pub approx_mb: u32,
}

/// Official `YuuLuo/spirenet` v2.2 Standard A10 1207 control-module EMA weights (STS2 v0.114.0, MIT).
pub const V22_CATALOG: [SpireNetCatalogEntry; 6] = [
    SpireNetCatalogEntry {
        character: "IRONCLAD",
        label_ko: "아이언클래드",
        label_en: "Ironclad",
        file: "IRONCLAD-s49r4-h18-v97070-ema.pt",
        arch_label: "ironclad_control_v2 (20.4M)",
        tag: DEFAULT_RELEASE_TAG,
        sha256: "c79ee4cafc1fa5939378eabb4855670184c4fb885fea640bbd6e367475a60222",
        approx_mb: 82,
    },
    SpireNetCatalogEntry {
        character: "SILENT",
        label_ko: "사일런트",
        label_en: "Silent",
        file: "SILENT-s59r4-h18-v244774-ema.pt",
        arch_label: "silent_control_v2 (20.4M)",
        tag: DEFAULT_RELEASE_TAG,
        sha256: "a9637cc156e593df3516bb838cb0419f587d638efc31b201f68efeeb9175c96c",
        approx_mb: 82,
    },
    SpireNetCatalogEntry {
        character: "DEFECT",
        label_ko: "디펙트",
        label_en: "Defect",
        file: "DEFECT-s48d12-h15-v104813-ema.pt",
        arch_label: "12L + defect_detail_v1 (27.9M)",
        tag: DEFAULT_RELEASE_TAG,
        sha256: "7ccd0b179b1835032d69410c169a5781e6501cc06481e1cb747172b28cf1225f",
        approx_mb: 106,
    },
    SpireNetCatalogEntry {
        character: "REGENT",
        label_ko: "리전트",
        label_en: "Regent",
        file: "REGENT-s58r4-h15-v64618-ema.pt",
        arch_label: "regent_control_v2 (20.4M)",
        tag: DEFAULT_RELEASE_TAG,
        sha256: "d8a02d6ed8370731739ac248924414367459fa8af1c27417aafcd4839eafd2b7",
        approx_mb: 82,
    },
    SpireNetCatalogEntry {
        character: "NECROBINDER",
        label_ko: "네크로바인더",
        label_en: "Necrobinder",
        file: "NECROBINDER-s50r4-h12-v107696-ema.pt",
        arch_label: "necro_control_v2 (20.4M)",
        tag: DEFAULT_RELEASE_TAG,
        sha256: "db5b4ef330d0ef63f8ec53ec2eb7ad482ee8f5698b85a9b84c4bf5827fd02b6b",
        approx_mb: 82,
    },
    SpireNetCatalogEntry {
        character: "FOOL",
        label_ko: "광대 (The Fool)",
        label_en: "The Fool",
        file: "FOOL-s44fr4-h15-v255133-ema.pt",
        arch_label: "fool_control_v1 (20.4M)",
        tag: DEFAULT_RELEASE_TAG,
        sha256: "579f2cad5bc2076ba39a35d7050fe924ad33d67e2e74370f56037322ac9d52c0",
        approx_mb: 82,
    },
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelSource {
    Owned,
    SharedSpireAdvisor,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredModel {
    pub path: PathBuf,
    pub file: String,
    pub character: Option<String>,
    pub is_dread: bool,
    pub source: ModelSource,
    pub bytes: u64,
}

pub fn models_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("models").join("spirenet")
}

/// Locate an existing SpireAdvisor models folder if present on this machine (for read-only reuse).
pub fn discover_spireadvisor_models_dir() -> Option<PathBuf> {
    if let Some(custom) = std::env::var_os("SPIRE_VISOR_SPIREADVISOR_MODELS_DIR")
        .or_else(|| std::env::var_os("SPIREPILOT_SPIREADVISOR_MODELS_DIR"))
    {
        let p = PathBuf::from(custom);
        if p.is_dir() {
            return Some(p);
        }
    }
    let mut candidates = Vec::new();
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            candidates.push(PathBuf::from(local).join("SpireAdvisor").join("models"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        let home = crate::platform::game::home_dir();
        candidates.push(
            home.join("Library")
                .join("Application Support")
                .join("SpireAdvisor")
                .join("models"),
        );
        candidates.push(
            home.join(".local")
                .join("share")
                .join("SpireAdvisor")
                .join("models"),
        );
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let home = crate::platform::game::home_dir();
        candidates.push(
            home.join(".local")
                .join("share")
                .join("SpireAdvisor")
                .join("models"),
        );
    }
    candidates.into_iter().find(|p| p.is_dir())
}

pub fn normalize_character_id(raw: &str) -> Option<&'static str> {
    let up = raw.trim().to_ascii_uppercase();
    let stem = up.strip_suffix(".PT").unwrap_or(&up);
    let tail = stem.rsplit('.').next().unwrap_or(stem);
    if tail.contains("IRONCLAD") {
        Some("IRONCLAD")
    } else if tail.contains("SILENT") {
        Some("SILENT")
    } else if tail.contains("DEFECT") {
        Some("DEFECT")
    } else if tail.contains("REGENT") {
        Some("REGENT")
    } else if tail.contains("NECRO") {
        Some("NECROBINDER")
    } else if tail.contains("FOOL") {
        Some("FOOL")
    } else {
        None
    }
}

pub fn catalog_for_character(character: &str) -> Option<&'static SpireNetCatalogEntry> {
    let norm = normalize_character_id(character)?;
    V22_CATALOG.iter().find(|e| e.character == norm)
}

fn scan_dir(dir: &Path, source: ModelSource, out: &mut Vec<DiscoveredModel>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()).map(str::to_owned) else {
            continue;
        };
        if !name.to_ascii_lowercase().ends_with(".pt") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() < 1024 * 1024 {
            continue;
        }
        let upper = name.to_ascii_uppercase();
        let is_dread = upper.contains("DREAD") || upper.contains("ORB_CONTROL");
        let character = normalize_character_id(&name).map(str::to_owned);
        out.push(DiscoveredModel {
            path,
            file: name,
            character,
            is_dread,
            source: source.clone(),
            bytes: meta.len(),
        });
    }
}

/// Discover all usable `.pt` checkpoints across Spire Visor's own directory and (optionally) SpireAdvisor's.
pub fn discover_models(data_dir: &Path, share_spireadvisor: bool) -> Vec<DiscoveredModel> {
    let mut out = Vec::new();
    scan_dir(&models_dir(data_dir), ModelSource::Owned, &mut out);
    if share_spireadvisor {
        if let Some(shared) = discover_spireadvisor_models_dir() {
            let owned_names: std::collections::HashSet<String> =
                out.iter().map(|m| m.file.to_ascii_lowercase()).collect();
            let mut shared_list = Vec::new();
            scan_dir(&shared, ModelSource::SharedSpireAdvisor, &mut shared_list);
            for m in shared_list {
                if !owned_names.contains(&m.file.to_ascii_lowercase()) {
                    out.push(m);
                }
            }
        }
    }
    out.sort_by(|a, b| a.file.cmp(&b.file));
    out
}

/// Find the exact v2.2 catalog checkpoint for `entry` in a discovered list.
pub fn find_catalog_model<'a>(
    discovered: &'a [DiscoveredModel],
    entry: &SpireNetCatalogEntry,
) -> Option<&'a DiscoveredModel> {
    discovered
        .iter()
        .find(|m| !m.is_dread && m.file.eq_ignore_ascii_case(entry.file))
}

/// Find any non-dread checkpoint (including older versions) for `character`.
pub fn find_character_model<'a>(
    discovered: &'a [DiscoveredModel],
    character: &str,
) -> Option<&'a DiscoveredModel> {
    let norm = normalize_character_id(character)?;
    discovered
        .iter()
        .find(|m| !m.is_dread && m.character.as_deref() == Some(norm))
}

/// Return all official v2.2 catalog entries whose exact `.pt` file is not yet installed.
pub fn missing_v22_characters(
    data_dir: &Path,
    share_spireadvisor: bool,
) -> Vec<&'static SpireNetCatalogEntry> {
    let discovered = discover_models(data_dir, share_spireadvisor);
    V22_CATALOG
        .iter()
        .filter(|entry| find_catalog_model(&discovered, entry).is_none())
        .collect()
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Download one character's official SpireNet `.pt` checkpoint with SHA-256 verification and atomic swap.
pub fn download_character_model(
    data_dir: &Path,
    character: &str,
    mut on_progress: impl FnMut(&str, u8),
) -> Result<PathBuf, String> {
    let entry = catalog_for_character(character)
        .ok_or_else(|| format!("Unknown SpireNet character: {character}"))?;
    let dir = models_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(entry.file);
    if dest.is_file() {
        if sha256_file(&dest).ok().as_deref() == Some(entry.sha256) {
            on_progress(entry.character, 100);
            return Ok(dest);
        }
        // Quarantine corrupt/truncated file before re-downloading.
        let _ = fs::remove_file(&dest);
    }

    let base = std::env::var("SPIRE_VISOR_SPIRENET_RELEASE_BASE")
        .or_else(|_| std::env::var("SPIREPILOT_SPIRENET_RELEASE_BASE"))
        .unwrap_or_else(|_| DEFAULT_RELEASE_BASE.to_owned());
    let url = format!(
        "{}/{}/{}",
        base.trim_end_matches('/'),
        entry.tag,
        entry.file
    );
    on_progress(entry.character, 0);

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("tokio runtime: {e}"))?;

    let tmp = dir.join(format!(".{}.part", entry.file));
    let got_sha = rt.block_on(async {
        let client = reqwest::Client::builder()
            .user_agent("SpireVisor/3.0")
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(600))
            .build()
            .map_err(|e| e.to_string())?;

        let mut resp = client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("Download failed ({url}): {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("HTTP {} downloading {}", resp.status(), entry.file));
        }
        let total = resp
            .content_length()
            .unwrap_or(entry.approx_mb as u64 * 1024 * 1024);

        let mut out = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        let mut hasher = Sha256::new();
        let mut downloaded = 0u64;
        let mut last_pct = 0u8;

        while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
            out.write_all(&chunk).map_err(|e| e.to_string())?;
            hasher.update(&chunk);
            downloaded += chunk.len() as u64;
            let pct = ((downloaded.saturating_mul(100)) / total.max(1)).min(99) as u8;
            if pct != last_pct {
                last_pct = pct;
                on_progress(entry.character, pct);
            }
        }
        out.sync_all().map_err(|e| e.to_string())?;
        let sha: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok::<String, String>(sha)
    });

    let got_sha = match got_sha {
        Ok(s) => s,
        Err(err) => {
            let _ = fs::remove_file(&tmp);
            return Err(err);
        }
    };
    if got_sha != entry.sha256 {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "SHA-256 mismatch for {}: expected {}, got {}",
            entry.file, entry.sha256, got_sha
        ));
    }

    fs::rename(&tmp, &dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed to finalize {}: {e}", dest.display())
    })?;
    on_progress(entry.character, 100);
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_character_ids_and_catalog() {
        assert_eq!(normalize_character_id("CHARACTER.DEFECT"), Some("DEFECT"));
        assert_eq!(normalize_character_id("The Fool"), Some("FOOL"));
        assert_eq!(
            normalize_character_id("NECROBINDER-s50.pt"),
            Some("NECROBINDER")
        );
        assert_eq!(V22_CATALOG.len(), 6);
        assert!(catalog_for_character("silent").is_some());
    }

    #[test]
    fn discovers_owned_models_and_skips_tiny_files() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = models_dir(tmp.path());
        fs::create_dir_all(&dir).unwrap();
        // Tiny file ignored
        fs::write(dir.join("IRONCLAD-corrupt.pt"), b"too small").unwrap();
        // Valid-sized file discovered
        let big = vec![0u8; 2 * 1024 * 1024];
        fs::write(dir.join("DEFECT-s48d12-h15-v104813-ema.pt"), &big).unwrap();
        let found = discover_models(tmp.path(), false);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].character.as_deref(), Some("DEFECT"));
        assert!(!found[0].is_dread);
        assert_eq!(found[0].source, ModelSource::Owned);
    }

    #[test]
    fn missing_v22_characters_requires_exact_v22_filename() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = models_dir(tmp.path());
        fs::create_dir_all(&dir).unwrap();
        let big = vec![0u8; 2 * 1024 * 1024];
        // Older non-v2.2 Ironclad model should NOT satisfy v2.2 catalog check
        fs::write(dir.join("IRONCLAD-s45-v1000-ema.pt"), &big).unwrap();
        // Exact v2.2 Defect model SHOULD satisfy v2.2 catalog check
        fs::write(dir.join("DEFECT-s48d12-h15-v104813-ema.pt"), &big).unwrap();

        let missing = missing_v22_characters(tmp.path(), false);
        let missing_chars: Vec<&str> = missing.iter().map(|e| e.character).collect();
        assert_eq!(missing_chars.len(), 5);
        assert!(missing_chars.contains(&"IRONCLAD"));
        assert!(!missing_chars.contains(&"DEFECT"));

        let discovered = discover_models(tmp.path(), false);
        let ironclad_entry = catalog_for_character("IRONCLAD").unwrap();
        assert!(find_catalog_model(&discovered, ironclad_entry).is_none());
        assert!(find_character_model(&discovered, "IRONCLAD").is_some());
    }
}
