use serde_json::{json, Value};
use std::env;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

const GAME_ID: &str = "2868840";
const MOD_ID: &str = "SpireVisorBridge";
const LEGACY_MODS: [(&str, &str, &str, &str, &str); 2] = [
    (
        "SpirepilotBridge",
        ".spirepilot-install.json",
        ".spirepilot-bridge-previous",
        ".spirepilot-install.lock",
        "SpirepilotBridge",
    ),
    (
        "SpiresmithBridge",
        ".spiresmith-install.json",
        ".spiresmith-bridge-previous",
        ".spiresmith-install.lock",
        "SpiresmithBridge",
    ),
];
const LIBRARY: &[u8] = include_bytes!("../../mods/SpireVisorBridge/dist/SpireVisorBridge.dll");
const MANIFEST: &[u8] = include_bytes!("../../mods/SpireVisorBridge/dist/SpireVisorBridge.json");
const RECEIPT: &str = ".spire-visor-install.json";

pub fn home_dir() -> PathBuf {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
}

fn config_root() -> PathBuf {
    let home = home_dir();
    if cfg!(windows) {
        env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData/Roaming"))
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
    }
}

pub fn default_data_dir() -> PathBuf {
    config_root().join("spire-visor")
}

pub fn legacy_data_dirs() -> [PathBuf; 2] {
    [
        config_root().join("spirepilot"),
        config_root().join("spiresmith"),
    ]
}

pub fn data_dir() -> PathBuf {
    if let Some(path) = env::var_os("SPIRE_VISOR_DATA_DIR")
        .or_else(|| env::var_os("SPIREPILOT_DATA_DIR"))
        .or_else(|| env::var_os("SPIRESMITH_DATA_DIR"))
    {
        return path.into();
    }
    default_data_dir()
}

fn manifest_game(manifest: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(manifest).ok()?;
    let name = vdf_values(&text, "installdir").next()?;
    if Path::new(&name).file_name()?.to_str()? != name {
        return None;
    }
    let path = manifest.parent()?.join("common").join(name);
    path.is_dir().then_some(path)
}

fn vdf_values<'a>(text: &'a str, key: &'a str) -> impl Iterator<Item = String> + 'a {
    text.lines().filter_map(move |line| {
        let mut fields = line.split('"');
        fields.next()?;
        if fields.next()? != key {
            return None;
        }
        fields.next()?;
        Some(fields.next()?.replace("\\\\", "\\"))
    })
}

pub fn game_dir() -> Option<PathBuf> {
    if let Some(root) = env::var_os("SPIRE_VISOR_GAME_DIR")
        .or_else(|| env::var_os("SPIREPILOT_GAME_DIR"))
        .or_else(|| env::var_os("SPIRESMITH_GAME_DIR"))
    {
        let path = PathBuf::from(root);
        return path.is_dir().then_some(path);
    }
    if let Some(manifest) = env::var_os("SPIRE_VISOR_STS2_MANIFEST")
        .or_else(|| env::var_os("SPIREPILOT_STS2_MANIFEST"))
        .or_else(|| env::var_os("SPIRESMITH_STS2_MANIFEST"))
    {
        return manifest_game(Path::new(&manifest));
    }
    let mut roots = Vec::new();
    #[cfg(windows)]
    {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Valve\\Steam") {
            if let Ok(path) = key.get_value::<String, _>("SteamPath") {
                roots.push(path.into());
            }
        }
        for key in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Some(dir) = env::var_os(key) {
                roots.push(PathBuf::from(dir).join("Steam"));
            }
        }
    }
    #[cfg(target_os = "macos")]
    roots.push(home_dir().join("Library/Application Support/Steam"));
    #[cfg(target_os = "linux")]
    roots.push(home_dir().join(".local/share/Steam"));
    let mut libraries = roots.clone();
    for root in &roots {
        if let Ok(text) = fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
            libraries.extend(vdf_values(&text, "path").map(PathBuf::from));
        }
    }
    libraries
        .into_iter()
        .find_map(|lib| manifest_game(&lib.join(format!("steamapps/appmanifest_{GAME_ID}.acf"))))
}

pub fn game_resources(root: &Path) -> PathBuf {
    let bundle = root.join("SlayTheSpire2.app/Contents/Resources");
    if bundle.is_dir() {
        bundle
    } else {
        root.to_owned()
    }
}

pub fn pack_path(root: &Path) -> Option<PathBuf> {
    let dir = game_resources(root);
    for name in ["SlayTheSpire2.pck", "Slay the Spire 2.pck"] {
        let path = dir.join(name);
        if path.is_file() {
            return Some(path);
        }
    }
    let mut files = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pck"))
        });
    let first = files.next()?;
    files.next().is_none().then_some(first)
}

fn mod_dir(root: &Path) -> PathBuf {
    let mac = root.join("SlayTheSpire2.app/Contents/MacOS");
    if mac.is_dir() {
        mac
    } else {
        root.to_owned()
    }
}

fn digest(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(data))
}

fn shipped() -> [(&'static str, &'static [u8]); 2] {
    [
        ("SpireVisorBridge.dll", LIBRARY),
        ("SpireVisorBridge.json", MANIFEST),
    ]
}

fn matches_release(dir: &Path) -> bool {
    shipped()
        .iter()
        .all(|(name, bytes)| fs::read(dir.join(name)).is_ok_and(|d| &d[..] == *bytes))
}

fn owned_install_with(dir: &Path, receipt_name: &str, expected_files: &[&str]) -> bool {
    let Ok(data) = fs::read(dir.join(receipt_name)) else {
        return false;
    };
    let Ok(receipt) = serde_json::from_slice::<Value>(&data) else {
        return false;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    if !entries.into_iter().all(|e| {
        e.is_ok_and(|e| {
            e.file_type().is_ok_and(|t| t.is_file())
                && (e.file_name() == receipt_name
                    || expected_files.iter().any(|name| e.file_name() == *name))
        })
    }) {
        return false;
    }
    expected_files.iter().all(|name| {
        fs::read(dir.join(name))
            .is_ok_and(|b| receipt["files"][*name].as_str() == Some(digest(&b).as_str()))
    })
}

fn is_bridge_backup_dir(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.into_iter().all(|e| {
        e.is_ok_and(|e| {
            e.file_type().is_ok_and(|t| t.is_file())
                && (e.file_name() == RECEIPT
                    || e.file_name() == "SpireVisorBridge.dll"
                    || e.file_name() == "SpireVisorBridge.json")
        })
    })
}

fn remove_backup_dir(backup: &Path) -> io::Result<()> {
    // Delete the DLL first so a Windows file lock from a running game fails
    // before removing the receipt/manifest, avoiding half-deleted backups.
    let dll = backup.join("SpireVisorBridge.dll");
    if dll.exists() {
        fs::remove_file(&dll)?;
    }
    fs::remove_dir_all(backup)
}

fn owned_install(dir: &Path) -> bool {
    owned_install_with(
        dir,
        RECEIPT,
        &["SpireVisorBridge.dll", "SpireVisorBridge.json"],
    )
}

fn cleanup_legacy_bridge(base: &Path) {
    for (mod_id, receipt, backup_name, lock_name, file_stem) in LEGACY_MODS {
        let dll_name = format!("{file_stem}.dll");
        let json_name = format!("{file_stem}.json");
        let expected = [dll_name.as_str(), json_name.as_str()];
        let legacy_mod = base.join("mods").join(mod_id);
        if owned_install_with(&legacy_mod, receipt, &expected) {
            let _ = fs::remove_dir_all(&legacy_mod);
        }
        let legacy_backup = base.join(backup_name);
        if owned_install_with(&legacy_backup, receipt, &expected) {
            let _ = fs::remove_dir_all(&legacy_backup);
        }
        let _ = fs::remove_file(base.join(lock_name));
    }
}

pub fn install_bridge() -> Result<String, String> {
    let root = game_dir().ok_or("Slay the Spire 2 installation not found")?;
    install_at(&mod_dir(&root)).map_err(|e| e.to_string())
}

/// Returns `true` when SpireVisorBridge is already installed in the Steam game folder
/// but differs from the bridge bundled in this app version (e.g. after an app update).
pub fn bridge_update_needed() -> bool {
    let Some(root) = game_dir() else {
        return false;
    };
    let dest = mod_dir(&root).join("mods").join(MOD_ID);
    dest.exists() && !matches_release(&dest)
}

fn install_at(base: &Path) -> io::Result<String> {
    let mods = base.join("mods");
    fs::create_dir_all(&mods)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(base.join(".spire-visor-install.lock"))?;
    lock.try_lock()
        .map_err(|e| io::Error::other(e.to_string()))?;
    let dest = mods.join(MOD_ID);
    let backup = base.join(".spire-visor-bridge-previous");
    if backup.exists() {
        if !is_bridge_backup_dir(&backup) {
            return Err(io::Error::other(format!(
                "Unrecognized backup at {}",
                backup.display()
            )));
        }
        if !dest.exists() {
            if owned_install(&backup) {
                fs::rename(&backup, &dest)?;
            } else {
                remove_backup_dir(&backup)?;
            }
        } else if matches_release(&dest) {
            let _ = remove_backup_dir(&backup);
        } else if owned_install(&dest) {
            remove_backup_dir(&backup).map_err(|e| {
                io::Error::other(format!(
                    "Could not remove previous bridge backup at {} (close Slay the Spire 2 and try again): {e}",
                    backup.display()
                ))
            })?;
        } else {
            return Err(io::Error::other(format!(
                "Conflicting installations at {}",
                dest.display()
            )));
        }
    }
    if matches_release(&dest) {
        cleanup_legacy_bridge(base);
        return Ok(dest.display().to_string());
    }
    if dest.exists() && !owned_install(&dest) {
        return Err(io::Error::other(format!(
            "Existing or modified mod at {}. Move it aside to install.",
            dest.display()
        )));
    }
    let stage = tempfile::Builder::new()
        .prefix(".spire-visor-bridge-")
        .tempdir_in(base)?;
    let mut files = serde_json::Map::new();
    for (name, bytes) in shipped() {
        fs::write(stage.path().join(name), bytes)?;
        files.insert(name.into(), digest(bytes).into());
    }
    fs::write(
        stage.path().join(RECEIPT),
        json!({"files":files}).to_string(),
    )?;
    if dest.exists() {
        fs::rename(&dest, &backup)?;
    }
    if let Err(error) = fs::rename(stage.path(), &dest) {
        if backup.exists() {
            fs::rename(&backup, &dest)?;
        }
        return Err(error);
    }
    let _ = stage.keep();
    if backup.exists() {
        let _ = remove_backup_dir(&backup);
    }
    cleanup_legacy_bridge(base);
    Ok(dest.display().to_string())
}

pub fn diagnose() -> Result<String, String> {
    let root = game_dir().ok_or(
        "Game installation not found. Set SPIRE_VISOR_GAME_DIR to the installed game directory.",
    )?;
    let res = game_resources(&root);
    let release = [
        root.join("release_info.json"),
        res.join("release_info.json"),
    ]
    .iter()
    .find_map(|p| serde_json::from_slice::<Value>(&fs::read(p).ok()?).ok());
    let dest = mod_dir(&root).join("mods").join(MOD_ID);
    let refs = fs::read_dir(&res)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.join("sts2.dll").is_file() && p.join("GodotSharp.dll").is_file());
    let mut art = super::art::GameArt::new();
    let card = art.image("art:ironclad:BASH").is_some();
    let mut names = json!({"options":[{"id":"BASH","kind":"card"}]});
    super::art::ItemTitles::default().fill_missing(&mut names);
    let assets = json!({"cardPortrait":card,"relicIcon":art.image("item:RELIC:BURNING_BLOOD").is_some(),
        "cardFrame":art.image("layer:frame_attack_ironclad").is_some(),"cardBanner":art.image("layer:banner_common").is_some(),
        "attackIntent":art.image("intent:1").is_some(),"koreanCardTitle":names["options"][0]["name"]});
    let report = json!({"game":root,"release":release,"assemblies":refs,"resourcePack":pack_path(&root),
        "sampleCardArt":card,"resources":assets,"modPath":dest,"installedBridgeMatches":matches_release(&dest),
        "bundledBridgeSha256":digest(LIBRARY),"data":data_dir(),"protocol":1});
    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_cleans_up_owned_legacy_bridges() {
        let base = tempfile::tempdir().unwrap();
        for (mod_id, receipt, _, _, stem) in LEGACY_MODS {
            let legacy = base.path().join("mods").join(mod_id);
            fs::create_dir_all(&legacy).unwrap();
            let dll = b"old-dll";
            let manifest = format!("{{\"id\":\"{mod_id}\"}}");
            let dll_name = format!("{stem}.dll");
            let json_name = format!("{stem}.json");
            fs::write(legacy.join(&dll_name), dll).unwrap();
            fs::write(legacy.join(&json_name), manifest.as_bytes()).unwrap();
            fs::write(
                legacy.join(receipt),
                json!({
                    "files": {
                        dll_name: digest(dll),
                        json_name: digest(manifest.as_bytes()),
                    }
                })
                .to_string(),
            )
            .unwrap();
        }

        install_at(base.path()).unwrap();

        assert!(base
            .path()
            .join("mods")
            .join(MOD_ID)
            .join("SpireVisorBridge.dll")
            .is_file());
        for (mod_id, _, _, _, _) in LEGACY_MODS {
            assert!(!base.path().join("mods").join(mod_id).exists());
        }
    }

    #[test]
    fn install_preserves_unowned_legacy_bridge() {
        let base = tempfile::tempdir().unwrap();
        let legacy = base.path().join("mods").join("SpirepilotBridge");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("custom.txt"), b"user-file").unwrap();

        install_at(base.path()).unwrap();

        assert!(base
            .path()
            .join("mods")
            .join(MOD_ID)
            .join("SpireVisorBridge.dll")
            .is_file());
        assert!(legacy.join("custom.txt").is_file());
    }

    fn write_owned_bridge(dir: &Path, dll: &[u8], manifest: &[u8]) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("SpireVisorBridge.dll"), dll).unwrap();
        fs::write(dir.join("SpireVisorBridge.json"), manifest).unwrap();
        fs::write(
            dir.join(RECEIPT),
            json!({
                "files": {
                    "SpireVisorBridge.dll": digest(dll),
                    "SpireVisorBridge.json": digest(manifest),
                }
            })
            .to_string(),
        )
        .unwrap();
    }

    #[test]
    fn install_cleans_up_partial_bridge_backup() {
        let base = tempfile::tempdir().unwrap();
        let dest = base.path().join("mods").join(MOD_ID);
        write_owned_bridge(&dest, b"older-dll", b"{\"id\":\"SpireVisorBridge\"}");

        // Simulate Windows partial remove_dir_all leaving only the locked DLL in backup.
        let backup = base.path().join(".spire-visor-bridge-previous");
        fs::create_dir_all(&backup).unwrap();
        fs::write(backup.join("SpireVisorBridge.dll"), b"oldest-dll").unwrap();

        install_at(base.path()).unwrap();

        assert!(matches_release(&dest));
        assert!(!backup.exists());

        // Also succeed when dest already matches release and a partial backup lingers.
        fs::create_dir_all(&backup).unwrap();
        fs::write(backup.join("SpireVisorBridge.dll"), b"oldest-dll").unwrap();

        install_at(base.path()).unwrap();

        assert!(matches_release(&dest));
        assert!(!backup.exists());
    }

    #[test]
    fn install_cleans_up_stale_owned_backup_when_upgrading_owned_dest() {
        let base = tempfile::tempdir().unwrap();
        let dest = base.path().join("mods").join(MOD_ID);
        let backup = base.path().join(".spire-visor-bridge-previous");
        write_owned_bridge(&dest, b"v2-dll", b"{\"id\":\"SpireVisorBridge\"}");
        write_owned_bridge(&backup, b"v1-dll", b"{\"id\":\"SpireVisorBridge\"}");

        install_at(base.path()).unwrap();

        assert!(matches_release(&dest));
        assert!(!backup.exists());
    }

    #[test]
    fn install_rejects_unrecognized_backup_with_foreign_file() {
        let base = tempfile::tempdir().unwrap();
        let backup = base.path().join(".spire-visor-bridge-previous");
        fs::create_dir_all(&backup).unwrap();
        fs::write(backup.join("notes.txt"), b"keep-me").unwrap();

        let err = install_at(base.path()).unwrap_err().to_string();
        assert!(err.contains("Unrecognized backup"));
        assert!(backup.join("notes.txt").is_file());
    }
}
