use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
fn unique() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros();
    format!(
        "{now:x}-{:x}-{:x}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

pub fn atomic_write(path: &Path, data: &[u8]) -> Result<(), String> {
    let directory = path.parent().ok_or("Invalid storage directory")?;
    fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let temp = directory.join(format!(".spirepilot-{}.tmp", unique()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| -> std::io::Result<()> {
        let mut stream = options.open(&temp)?;
        stream.write_all(data)?;
        stream.sync_all()?;
        drop(stream);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|e| e.to_string())
}

pub fn json_file(path: &Path) -> Result<Option<Value>, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| format!("{}: {e}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub model: String,
    pub key_ref: String,
    pub effort: String,
    pub thinking: String,
    pub max_tokens: u32,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            id: "default".into(),
            name: "기본 프로필".into(),
            provider: "anthropic".into(),
            model: "claude-haiku-5-5".into(),
            key_ref: String::new(),
            effort: "low".into(),
            thinking: "disabled".into(),
            max_tokens: 2048,
        }
    }
}
impl Profile {
    pub fn efforts(&self) -> &'static [&'static str] {
        let model = self.model.to_ascii_lowercase();
        match self.provider.as_str() {
            "anthropic"
                if ["claude-3", "claude-haiku-4", "claude-sonnet-4-0"]
                    .iter()
                    .any(|x| model.starts_with(x)) =>
            {
                &[]
            }
            "anthropic" => &["low", "medium", "high", "max"],
            "openai" if model.starts_with("gpt-4") || model.starts_with("chatgpt-4") => &[],
            "openai"
                if model.starts_with("o1") || model.starts_with("o3") || model.starts_with("o4") =>
            {
                &["low", "medium", "high"]
            }
            "openai" if model.starts_with("gpt-5-pro") => &["high"],
            "openai" if model == "gpt-5" || model.starts_with("gpt-5-") => {
                &["minimal", "low", "medium", "high"]
            }
            "openai" => &["none", "minimal", "low", "medium", "high", "xhigh"],
            "deepseek" => &["none", "low", "high", "max"],
            "zai" if model.starts_with("glm-5.3") || model.starts_with("glm-5.4") => {
                &["low", "high", "max"]
            }
            "zai" if model.starts_with("glm-5.2") => &["none", "high", "max"],
            "zai"
                if ["glm-4.6", "glm-4.7", "glm-5"]
                    .iter()
                    .any(|x| model.starts_with(x)) =>
            {
                &["none", "enabled"]
            }
            _ => &[],
        }
    }
    pub fn new() -> Self {
        Self {
            id: unique(),
            name: "New profile".into(),
            ..Self::default()
        }
    }
    pub fn key_name(&self) -> &str {
        if self.key_ref.is_empty() {
            &self.provider
        } else {
            &self.key_ref
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if !safe_id(&self.id) || self.name.trim().is_empty() || self.name.len() > 320 {
            return Err("Invalid profile name or ID".into());
        }
        if !matches!(
            self.provider.as_str(),
            "openai" | "anthropic" | "deepseek" | "zai"
        ) {
            return Err("Unknown AI provider".into());
        }
        let key = self.key_name();
        if !safe_id(key)
            || !(key == self.provider || key.starts_with(&format!("{}-", self.provider)))
        {
            return Err("Invalid credential reference".into());
        }
        if self.model.is_empty()
            || self.model.len() > 100
            || !self
                .model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
        {
            return Err("Invalid model ID".into());
        }
        if !(64..=16384).contains(&self.max_tokens) {
            return Err("Max tokens must be between 64 and 16384".into());
        }
        if !self.effort.is_empty() && !self.efforts().contains(&self.effort.as_str()) {
            return Err("Unsupported reasoning effort for the selected model".into());
        }
        if !matches!(
            self.thinking.as_str(),
            "" | "disabled" | "adaptive" | "between_tools"
        ) {
            return Err("Invalid thinking mode".into());
        }
        Ok(())
    }
    fn legacy(v: &Value) -> Self {
        let provider = v["provider"].as_str().unwrap_or("anthropic");
        let default_model = match provider {
            "openai" => "gpt-6-luna",
            "deepseek" => "deepseek-flash",
            "zai" => "glm-5.3-flash",
            _ => "claude-haiku-5-5",
        };
        Self {
            id: v["id"].as_str().unwrap_or("default").into(),
            name: v["name"].as_str().unwrap_or("기본 프로필").into(),
            key_ref: v["keyRef"].as_str().unwrap_or(provider).into(),
            provider: provider.into(),
            model: v["model"].as_str().unwrap_or(default_model).into(),
            effort: v["effort"].as_str().unwrap_or("").into(),
            thinking: v["thinking"].as_str().unwrap_or("").into(),
            max_tokens: v["maxTokens"].as_u64().unwrap_or(2048).clamp(64, 16384) as u32,
        }
    }
}
fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: String,
    pub show_guide: bool,
    pub show_overlay: bool,
    pub position: String,
    pub font_size: f32,
    pub ai_enabled: bool,
    pub combat_auto_mode: String,
    pub combat_auto_continue: bool,
    pub profiles: Vec<Profile>,
    pub live_profile: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "ko".into(),
            show_guide: true,
            show_overlay: true,
            position: "bottom-left".into(),
            font_size: 14.,
            ai_enabled: false,
            combat_auto_mode: "manual".into(),
            combat_auto_continue: false,
            profiles: vec![Profile::default()],
            live_profile: "default".into(),
        }
    }
}
impl Settings {
    pub fn normalized_position(&self) -> &'static str {
        match self.position.as_str() {
            "bottom-left" | "left" | "bottom" => "bottom-left",
            "bottom-right" | "right" => "bottom-right",
            "top-left" => "top-left",
            "top-right" => "top-right",
            _ => "bottom-left",
        }
    }
    pub fn profile(&self, id: &str) -> Result<&Profile, String> {
        self.profiles
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| "Profile not found".into())
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.profiles.is_empty() || self.profiles.len() > 64 {
            return Err("Expected 1–64 profiles".into());
        }
        let mut ids = HashSet::new();
        for p in &self.profiles {
            p.validate()?;
            if !ids.insert(p.id.as_str()) {
                return Err("Duplicate profile ID".into());
            }
        }
        self.profile(&self.live_profile)?;
        if !matches!(self.language.as_str(), "en" | "ko")
            || !matches!(self.combat_auto_mode.as_str(), "manual" | "danger" | "always")
            || !matches!(
                self.position.as_str(),
                "bottom-left" | "bottom-right" | "top-left" | "top-right" | "left" | "right" | "bottom"
            )
            || !(10.0..=36.0).contains(&self.font_size)
        {
            return Err("Invalid display settings".into());
        }
        Ok(())
    }
    pub fn from_legacy(saved: &Value, config: &Value) -> Result<Self, String> {
        let mut profiles: Vec<_> = saved["profiles"]
            .as_array()
            .map(|ps| ps.iter().map(Profile::legacy).collect())
            .unwrap_or_else(|| {
                let mut first = if saved.get("provider").is_none() && saved.get("model").is_none() {
                    Profile::default()
                } else {
                    Profile::legacy(saved)
                };
                first.max_tokens = first.max_tokens.max(2048);
                vec![first]
            });
        if profiles.is_empty() {
            profiles.push(Profile::default());
        }
        let fallback = profiles[0].id.clone();
        let config_value = |key: &str| {
            config
                .get(format!("sts2.{key}"))
                .or_else(|| config.get("sts2")?.get(key))
        };
        let s = Self {
            language: config_value("coachLanguage")
                .and_then(Value::as_str)
                .filter(|s| *s == "en")
                .unwrap_or("ko")
                .to_owned(),
            show_overlay: config_value("enableOverlay")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            show_guide: saved["showGuide"]
                .as_bool()
                .or_else(|| saved["enabled"].as_bool())
                .unwrap_or(true),
            position: saved["position"].as_str().unwrap_or("left").into(),
            font_size: saved["fontSize"].as_f64().unwrap_or(14.) as f32,
            ai_enabled: saved["aiEnabled"]
                .as_bool()
                .or_else(|| saved["enabled"].as_bool())
                .unwrap_or(false),
            combat_auto_mode: "manual".into(),
            combat_auto_continue: false,
            live_profile: saved["liveId"].as_str().unwrap_or(&fallback).into(),
            profiles,
        };
        s.validate()?;
        Ok(s)
    }
}

pub fn read_key(dir: &Path, p: &Profile) -> Result<String, String> {
    optional_key(dir, p)?.ok_or_else(|| "API key unavailable".into())
}
pub fn optional_key(dir: &Path, p: &Profile) -> Result<Option<String>, String> {
    p.validate()?;
    optional_named_key(dir, p.key_name())
}
pub fn write_key(dir: &Path, p: &Profile, key: &str) -> Result<(), String> {
    p.validate()?;
    write_named_key(dir, p.key_name(), key)
}
pub fn optional_codex_key(dir: &Path) -> Result<Option<String>, String> {
    optional_named_key(dir, "spire-codex")
}
pub fn write_codex_key(dir: &Path, key: &str) -> Result<(), String> {
    write_named_key(dir, "spire-codex", key)
}
fn optional_named_key(dir: &Path, name: &str) -> Result<Option<String>, String> {
    if !safe_id(name) {
        return Err("Invalid credential reference".into());
    }
    for sub in ["spirepilot-keys", "spiresmith-keys"] {
        match fs::read_to_string(dir.join(sub).join(format!("{name}.txt"))) {
            Ok(s) => {
                if let Some(key) = s
                    .lines()
                    .next()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                {
                    return Ok(Some(key));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(None)
}
pub(super) fn valid_key_format(key: &str) -> bool {
    (8..=1024).contains(&key.len()) && key.bytes().all(|c| (33..=126).contains(&c))
}
fn write_named_key(dir: &Path, name: &str, key: &str) -> Result<(), String> {
    if !safe_id(name) {
        return Err("Invalid credential reference".into());
    }
    let folder = dir.join("spirepilot-keys");
    let path = folder.join(format!("{name}.txt"));
    let key = key.trim();
    if key.is_empty() {
        for sub in ["spirepilot-keys", "spiresmith-keys"] {
            let p = dir.join(sub).join(format!("{name}.txt"));
            match fs::remove_file(p) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        return Ok(());
    }
    if !valid_key_format(key) {
        return Err("Invalid API key".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&folder)
            .map_err(|e| e.to_string())?;
    }
    atomic_write(&path, key.as_bytes())
}

#[cfg(test)]
mod position_tests {
    use super::*;

    #[test]
    fn legacy_position_settings_map_cleanly_to_corners() {
        let mut s = Settings::default();
        for (raw, expected) in [
            ("left", "bottom-left"),
            ("bottom", "bottom-left"),
            ("right", "bottom-right"),
            ("top-left", "top-left"),
            ("top-right", "top-right"),
        ] {
            s.position = raw.into();
            assert!(s.validate().is_ok());
            assert_eq!(s.normalized_position(), expected);
        }
    }
}
