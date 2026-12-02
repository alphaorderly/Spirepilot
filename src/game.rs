use serde_json::{json, Value};
use std::env;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

const GAME_ID: &str = "2868840";
const MOD_ID: &str = "SpiresmithBridge";
const LIBRARY: &[u8] = include_bytes!("../mods/SpiresmithBridge/dist/SpiresmithBridge.dll");
const MANIFEST: &[u8] = include_bytes!("../mods/SpiresmithBridge/dist/SpiresmithBridge.json");
const RECEIPT: &str = ".spiresmith-install.json";

pub fn home_dir() -> PathBuf {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
}

pub fn data_dir() -> PathBuf {
    if let Some(path) = env::var_os("SPIRESMITH_DATA_DIR") {
        return path.into();
    }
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
    .join("spiresmith")
}

/// Match saves by run ID. Several profiles and both solo/co-op saves can coexist.
fn save_dirs() -> Vec<PathBuf> {
    let root = if cfg!(windows) {
        env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join("AppData/Roaming"))
    } else {
        home_dir().join("Library/Application Support")
    }
    .join("SlayTheSpire2");
    let mut users = vec![root.join("default")];
    if let Ok(entries) = fs::read_dir(root.join("steam")) {
        users.extend(
            entries
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.path()),
        );
    }
    let mut dirs = Vec::new();
    for user in users {
        for folder in [user.clone(), user.join("modded")] {
            if let Ok(entries) = fs::read_dir(folder) {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let profile = name
                        .to_str()
                        .and_then(|s| s.strip_prefix("profile"))
                        .and_then(|n| n.parse::<u32>().ok());
                    if profile.is_some() && entry.file_type().is_ok_and(|t| t.is_dir()) {
                        dirs.push(entry.path().join("saves"));
                    }
                }
            }
        }
    }
    dirs
}

fn matches_run(path: &Path, start: i64) -> bool {
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    if file.metadata().map_or(true, |m| m.len() > 32 << 20) {
        return false;
    }
    let save: Option<Value> = serde_json::from_reader(std::io::BufReader::new(file)).ok();
    save.is_some_and(|s| s["start_time"].as_i64() == Some(start))
}

pub fn current_run(start: i64) -> Option<PathBuf> {
    save_dirs()
        .into_iter()
        .flat_map(|d| [d.join("current_run.save"), d.join("current_run_mp.save")])
        .find(|p| matches_run(p, start))
}

pub fn finished_run(start: i64) -> Option<PathBuf> {
    save_dirs()
        .into_iter()
        .map(|d| d.join("history").join(format!("{start}.run")))
        .find(|p| matches_run(p, start))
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
    if let Some(root) = env::var_os("SPIRESMITH_GAME_DIR") {
        let path = PathBuf::from(root);
        return path.is_dir().then_some(path);
    }
    if let Some(manifest) = env::var_os("SPIRESMITH_STS2_MANIFEST") {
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
        ("SpiresmithBridge.dll", LIBRARY),
        ("SpiresmithBridge.json", MANIFEST),
    ]
}

fn matches_release(dir: &Path) -> bool {
    shipped()
        .iter()
        .all(|(name, bytes)| fs::read(dir.join(name)).is_ok_and(|d| &d[..] == *bytes))
}

fn owned_install(dir: &Path) -> bool {
    let Ok(data) = fs::read(dir.join(RECEIPT)) else {
        return false;
    };
    let Ok(receipt) = serde_json::from_slice::<Value>(&data) else {
        return false;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let known = shipped();
    if !entries.into_iter().all(|e| {
        e.is_ok_and(|e| {
            e.file_type().is_ok_and(|t| t.is_file())
                && (e.file_name() == RECEIPT
                    || known.iter().any(|(name, _)| e.file_name() == *name))
        })
    }) {
        return false;
    }
    known.iter().all(|(name, _)| {
        fs::read(dir.join(name))
            .is_ok_and(|b| receipt["files"][*name].as_str() == Some(digest(&b).as_str()))
    })
}

pub fn install_bridge() -> Result<String, String> {
    let root = game_dir().ok_or("Slay the Spire 2 installation not found")?;
    install_at(&mod_dir(&root)).map_err(|e| e.to_string())
}

fn install_at(base: &Path) -> io::Result<String> {
    let mods = base.join("mods");
    fs::create_dir_all(&mods)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(base.join(".spiresmith-install.lock"))?;
    lock.try_lock()
        .map_err(|e| io::Error::other(e.to_string()))?;
    let dest = mods.join(MOD_ID);
    let backup = base.join(".spiresmith-bridge-previous");
    if backup.exists() {
        if !owned_install(&backup) {
            return Err(io::Error::other(format!(
                "Unrecognized backup at {}",
                backup.display()
            )));
        }
        if !dest.exists() {
            fs::rename(&backup, &dest)?;
        } else if matches_release(&dest) {
            fs::remove_dir_all(&backup)?;
        } else {
            return Err(io::Error::other(format!(
                "Conflicting installations at {}",
                dest.display()
            )));
        }
    }
    if matches_release(&dest) {
        return Ok(dest.display().to_string());
    }
    if dest.exists() && !owned_install(&dest) {
        return Err(io::Error::other(format!(
            "Existing or modified mod at {}. Move it aside to install.",
            dest.display()
        )));
    }
    let stage = tempfile::Builder::new()
        .prefix(".spiresmith-bridge-")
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
    if backup.exists() {
        fs::remove_dir_all(&backup)?;
    }
    Ok(dest.display().to_string())
}

pub fn diagnose() -> Result<String, String> {
    let root = game_dir().ok_or(
        "Game installation not found. Set SPIRESMITH_GAME_DIR to the installed game directory.",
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
    let mut art = crate::art::GameArt::new();
    let card = art.image("art:ironclad:BASH").is_some();
    let mut names = json!({"options":[{"id":"BASH","kind":"card"}]});
    crate::art::ItemTitles::default().fill_missing(&mut names);
    let assets = json!({"cardPortrait":card,"relicIcon":art.image("item:RELIC:BURNING_BLOOD").is_some(),
        "cardFrame":art.image("layer:frame_attack_ironclad").is_some(),"cardBanner":art.image("layer:banner_common").is_some(),
        "attackIntent":art.image("intent:1").is_some(),"koreanCardTitle":names["options"][0]["name"]});
    let report = json!({"game":root,"release":release,"assemblies":refs,"resourcePack":pack_path(&root),
        "sampleCardArt":card,"resources":assets,"modPath":dest,"installedBridgeMatches":matches_release(&dest),
        "bundledBridgeSha256":digest(LIBRARY),"data":data_dir(),"protocol":1});
    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
}
