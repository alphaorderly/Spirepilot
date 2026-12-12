use crate::rl::{RlEngineKind, RlSearchMode, SpireNetDevice};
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
    let temp = directory.join(format!(".spire-visor-{}.tmp", unique()));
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
        let mut last_err = None;
        for attempt in 0..5u64 {
            match fs::rename(&temp, path) {
                Ok(()) => return Ok(()),
                Err(err)
                    if cfg!(windows)
                        && err.kind() == std::io::ErrorKind::PermissionDenied
                        && attempt < 4 =>
                {
                    last_err = Some(err);
                    std::thread::sleep(std::time::Duration::from_millis(12 * (attempt + 1)));
                }
                Err(err) => return Err(err),
            }
        }
        Err(last_err.unwrap_or_else(|| std::io::Error::other("rename failed")))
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
                if model.starts_with("o1")
                    || model.starts_with("o3")
                    || model.starts_with("o4") =>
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
    /// Default model a new profile of `provider` starts with.
    pub fn default_model(provider: &str) -> &'static str {
        match provider {
            "openai" => "gpt-5.4",
            "deepseek" => "deepseek-reasoner",
            "zai" => "glm-5.3",
            _ => "claude-sonnet-4-6",
        }
    }
    fn legacy(v: &Value) -> Self {
        let provider = v["provider"].as_str().unwrap_or("anthropic");
        let default_model = Self::default_model(provider);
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

/// Spire Codex skill / ascension bracket used for card tiers and choice statistics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodexBracket {
    /// All submitted runs for the current party size (`solo`, `2p`, ...).
    #[default]
    All,
    /// Ascension 10 runs (`solo:a10`, `2p:a10`, ...).
    A10,
    /// A10 runs from players with >= 30% lifetime win rate (`solo:wr30`).
    Wr30,
    /// A10 runs from players with >= 50% lifetime win rate (`solo:wr50`).
    Wr50,
    /// A10 runs from players with >= 75% lifetime win rate (`solo:wr75`).
    Wr75,
}
impl CodexBracket {
    pub const ALL: [Self; 5] = [Self::All, Self::A10, Self::Wr30, Self::Wr50, Self::Wr75];

    /// Compose the Spire Codex `bracket` query key for `players` (1 = solo, 2–4 = co-op).
    /// Win-rate tiers are defined over solo A10 claimed runs, so co-op uses `{n}p:a10`.
    pub fn compose(self, players: i64) -> String {
        let base = if players <= 1 {
            "solo".to_owned()
        } else {
            format!("{}p", players.min(4))
        };
        match (self, players <= 1) {
            (Self::All, _) => base,
            (Self::A10, _) => format!("{base}:a10"),
            (Self::Wr30, true) => format!("{base}:wr30"),
            (Self::Wr50, true) => format!("{base}:wr50"),
            (Self::Wr75, true) => format!("{base}:wr75"),
            (_, false) => format!("{base}:a10"),
        }
    }

    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::All, false) => "전체 승천",
            (Self::All, true) => "All runs",
            (Self::A10, false) => "승천 10 (A10)",
            (Self::A10, true) => "Ascension 10",
            (Self::Wr30, false) => "A10 승률 30%+",
            (Self::Wr30, true) => "A10 WR 30%+",
            (Self::Wr50, false) => "A10 승률 50%+",
            (Self::Wr50, true) => "A10 WR 50%+",
            (Self::Wr75, false) => "A10 승률 75%+",
            (Self::Wr75, true) => "A10 WR 75%+",
        }
    }

    pub fn description(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::All, false) => "모든 승천의 공개 런을 합산합니다. 표본이 가장 많습니다.",
            (Self::All, true) => "Combines all ascensions for the largest sample size.",
            (Self::A10, false) => "승천 10 런만 집계해 저승천 초보자 표본 왜곡을 줄입니다.",
            (Self::A10, true) => "Filters to Ascension 10 runs to reduce low-ascension noise.",
            (Self::Wr30, false) => "승천 10에서 통산 승률 30% 이상 플레이어의 런만 집계합니다.",
            (Self::Wr30, true) => "A10 runs from players with >= 30% lifetime win rate.",
            (Self::Wr50, false) => "승천 10에서 통산 승률 50% 이상 숙련자의 런만 집계합니다.",
            (Self::Wr50, true) => {
                "A10 runs from experienced players with >= 50% lifetime win rate."
            }
            (Self::Wr75, false) => {
                "승천 10에서 통산 승률 75% 이상 최상위권의 런만 집계합니다. (표본 적음)"
            }
            (Self::Wr75, true) => {
                "A10 runs from top players with >= 75% lifetime win rate (smaller sample)."
            }
        }
    }
}

/// How Spire Codex statistical tiers and an active custom tier pack are combined.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TierDisplayMode {
    /// Show Spire Codex stats first, with the active custom pack beside it.
    #[default]
    Both,
    /// Prioritize the active custom pack on badges while keeping Spire Codex stats in details.
    CustomFirst,
    /// Show Spire Codex statistical tiers only.
    CodexOnly,
}
impl TierDisplayMode {
    pub const ALL: [Self; 3] = [Self::Both, Self::CustomFirst, Self::CodexOnly];

    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Both, false) => "통계 + 커스텀 함께",
            (Self::Both, true) => "Stats + Custom",
            (Self::CustomFirst, false) => "커스텀 우선",
            (Self::CustomFirst, true) => "Custom first",
            (Self::CodexOnly, false) => "통계만",
            (Self::CodexOnly, true) => "Stats only",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: String,
    pub show_guide: bool,
    pub show_overlay: bool,
    pub position: String,
    pub font_size: f32,
    /// Enable local RL recommendations across all screens.
    pub rl_enabled: bool,
    /// Active RL engine backend (`spire_mentor` pure Rust or `spirenet` local sidecar).
    pub rl_engine: RlEngineKind,
    /// Enable local RL recommendations during combat (independent of non-combat screens).
    pub combat_rl_enabled: bool,
    /// Search depth for local `spire-mentor` RL combat evaluation.
    pub rl_search_mode: RlSearchMode,
    /// Compute device preference for the local SpireNet sidecar (`auto`, `cpu`, `gpu`).
    pub spirenet_device: SpireNetDevice,
    /// Automatically reuse existing SpireAdvisor `.pt` checkpoints read-only if present.
    pub share_spireadvisor_models: bool,
    /// Show the live win-rate badge in the game's top bar (can stay on even when AI recommendations are off).
    pub show_topbar_winrate: bool,
    /// Show expanded detailed RL metrics drawer by default.
    pub show_detailed_metrics: bool,
    /// Automatically check and download updated `.e2ew` RL weights in the background.
    pub rl_auto_update_weights: bool,
    /// Automatically check for new Spire Visor releases on startup.
    pub app_auto_update: bool,
    /// Enable manual AI natural-language explanations (never called automatically).
    pub ai_enabled: bool,
    /// Automatically run AI recommendations on co-op multiplayer non-combat screens (excludes combat).
    pub coop_auto_ai: bool,
    pub profiles: Vec<Profile>,
    /// Single AI profile used when the user manually requests an explanation (or fallback).
    pub ai_profile: String,
    /// Spire Codex skill / ascension bracket for auxiliary choice statistics and tiers.
    pub codex_bracket: CodexBracket,
    /// Active custom tier pack ID stored under `tier-packs/<id>.json` (empty = none).
    pub active_tier_pack: String,
    /// How Spire Codex statistical tiers and an active custom pack are combined.
    pub tier_display: TierDisplayMode,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "ko".into(),
            show_guide: true,
            show_overlay: true,
            position: "bottom-left".into(),
            font_size: 14.,
            rl_enabled: true,
            rl_engine: RlEngineKind::SpireMentor,
            combat_rl_enabled: true,
            rl_search_mode: RlSearchMode::Balanced,
            spirenet_device: SpireNetDevice::Auto,
            share_spireadvisor_models: true,
            show_topbar_winrate: true,
            show_detailed_metrics: false,
            rl_auto_update_weights: true,
            app_auto_update: true,
            ai_enabled: false,
            coop_auto_ai: false,
            profiles: vec![Profile::default()],
            ai_profile: "default".into(),
            codex_bracket: CodexBracket::All,
            active_tier_pack: String::new(),
            tier_display: TierDisplayMode::Both,
        }
    }
}
impl Settings {
    /// Whether RL recommendations should run for the given screen kind.
    pub fn rl_active_for(&self, is_combat: bool) -> bool {
        self.rl_enabled && (!is_combat || self.combat_rl_enabled)
    }

    /// Whether co-op non-combat screens should automatically invoke the AI fallback advisor.
    pub fn coop_auto_ai_active(&self, is_multiplayer: bool, in_combat: bool) -> bool {
        self.rl_enabled && self.ai_enabled && self.coop_auto_ai && is_multiplayer && !in_combat
    }

    /// Deserialize saved settings JSON, migrating legacy `analysis_profile` / `live_profile`
    /// into the single `ai_profile` field seamlessly.
    pub fn from_saved_value(v: Value) -> Result<Self, String> {
        let legacy_analysis = v
            .get("analysis_profile")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let legacy_live = v
            .get("live_profile")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let has_ai_profile = v
            .get("ai_profile")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        let mut settings: Self = serde_json::from_value(v).map_err(|e| e.to_string())?;
        if !has_ai_profile {
            if let Some(id) = legacy_analysis.or(legacy_live) {
                if settings.profile(&id).is_ok() {
                    settings.ai_profile = id;
                }
            }
        }
        if settings.profile(&settings.ai_profile).is_err() {
            if let Some(first) = settings.profiles.first() {
                settings.ai_profile = first.id.clone();
            }
        }
        settings.validate()?;
        Ok(settings)
    }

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
    /// Active profile for manual AI explanations.
    pub fn active_ai_profile(&self) -> Result<&Profile, String> {
        self.profile(&self.ai_profile)
    }
    /// Profiles that read the stored key `name` (a provider's shared key or a dedicated one).
    pub fn key_users(&self, name: &str) -> Vec<&Profile> {
        self.profiles
            .iter()
            .filter(|p| p.key_name() == name)
            .collect()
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
        self.profile(&self.ai_profile)?;
        if !matches!(self.language.as_str(), "en" | "ko")
            || !matches!(
                self.position.as_str(),
                "bottom-left"
                    | "bottom-right"
                    | "top-left"
                    | "top-right"
                    | "left"
                    | "right"
                    | "bottom"
            )
            || !(10.0..=36.0).contains(&self.font_size)
        {
            return Err("Invalid display settings".into());
        }
        if !self.active_tier_pack.is_empty() && !safe_id(&self.active_tier_pack) {
            return Err("Invalid custom tier pack ID".into());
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
            ai_profile: saved["liveId"].as_str().unwrap_or(&fallback).into(),
            profiles,
            ..Self::default()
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
/// Providers a shared key can be stored for, as (id, display name).
pub const PROVIDERS: [(&str, &str); 4] = [
    ("openai", "OpenAI"),
    ("anthropic", "Anthropic"),
    ("deepseek", "DeepSeek"),
    ("zai", "Z.ai"),
];
fn shared_key_name(provider: &str) -> Result<&str, String> {
    PROVIDERS
        .iter()
        .find(|(id, _)| *id == provider)
        .map(|(id, _)| *id)
        .ok_or_else(|| "Unknown AI provider".into())
}
pub fn optional_provider_key(dir: &Path, provider: &str) -> Result<Option<String>, String> {
    optional_named_key(dir, shared_key_name(provider)?)
}
/// Store (or, with an empty key, delete) the key every profile of `provider` shares by default.
pub fn write_provider_key(dir: &Path, provider: &str, key: &str) -> Result<(), String> {
    write_named_key(dir, shared_key_name(provider)?, key)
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
    for sub in ["spire-visor-keys", "spirepilot-keys", "spiresmith-keys"] {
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
    let folder = dir.join("spire-visor-keys");
    let path = folder.join(format!("{name}.txt"));
    let key = key.trim();
    if key.is_empty() {
        for sub in ["spire-visor-keys", "spirepilot-keys", "spiresmith-keys"] {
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

    #[test]
    fn saved_settings_migrate_legacy_analysis_or_live_profile_to_single_ai_profile() {
        let mut s_base = Settings::default();
        let mut deep = Profile::new();
        deep.id = "deep".into();
        deep.model = "claude-opus-4-6".into();
        s_base.profiles.push(deep);
        let mut old = serde_json::to_value(&s_base).unwrap();
        let obj = old.as_object_mut().unwrap();
        obj.remove("ai_profile");
        obj.insert("live_profile".into(), "default".into());
        obj.insert("analysis_profile".into(), "deep".into());
        obj.insert("combat_auto_mode".into(), "always".into());
        let migrated = Settings::from_saved_value(old).unwrap();
        assert_eq!(migrated.ai_profile, "deep");
        assert!(migrated.rl_enabled);
        assert!(migrated.rl_auto_update_weights);
        assert!(migrated.app_auto_update);
    }

    #[test]
    fn one_shared_provider_key_serves_every_profile_without_a_dedicated_key() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Settings::default();
        let mut second = Profile::new();
        second.model = "claude-opus-5-5".into();
        let mut dedicated = Profile::new();
        dedicated.key_ref = format!("anthropic-{}", dedicated.id);
        s.profiles.extend([second.clone(), dedicated.clone()]);
        write_provider_key(dir.path(), "anthropic", "shared-secret").unwrap();
        assert_eq!(
            read_key(dir.path(), &s.profiles[0]).unwrap(),
            "shared-secret"
        );
        assert_eq!(read_key(dir.path(), &second).unwrap(), "shared-secret");
        assert!(optional_key(dir.path(), &dedicated).unwrap().is_none());
        assert_eq!(s.key_users("anthropic").len(), 2);
        assert!(write_provider_key(dir.path(), "nope", "x-secret-key").is_err());
    }
}
