use serde::{Deserialize, Serialize};

/// Search depth for local RL combat evaluation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RlSearchMode {
    /// Pure Instinct neural policy (0-search, ~7-15ms).
    Fast,
    /// Instinct policy + lightweight MCTS combat verification when helpful.
    #[default]
    Balanced,
    /// Instinct policy + deeper MCTS combat search (honest beliefdraw PIMC).
    Deep,
}

impl RlSearchMode {
    pub fn mcts_sims(self) -> u32 {
        match self {
            Self::Fast => 0,
            Self::Balanced => 400,
            Self::Deep => 1600,
        }
    }
}

/// How accurately the RL model covers the current game frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RlCoverage {
    /// Full single-player coverage with matching build & content.
    Exact,
    /// RL produced an answer under known approximations (e.g. co-op 1P approximation).
    Approximate { reasons: Vec<String> },
    /// RL cannot reliably decide here — manual AI button may fall back to direct LLM advice.
    Unsupported { reason: String },
}

impl RlCoverage {
    pub fn is_supported(&self) -> bool {
        !matches!(self, Self::Unsupported { .. })
    }

    pub fn unsupported_reason(&self) -> Option<&str> {
        match self {
            Self::Unsupported { reason } => Some(reason.as_str()),
            _ => None,
        }
    }
}

/// One step in the RL model's planned combat sequence (mapped to Spirepilot keys).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RlStep {
    /// Spirepilot option key (`hand:...`, `potion:...`, `END_TURN`).
    pub key: String,
    /// Target enemy/ally Spirepilot ID, empty if untargeted.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
    /// Display label (card/potion/End Turn name).
    pub label: String,
}

/// One ranked candidate option evaluated by the RL model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RlCandidate {
    /// Spirepilot option key (`reward:...`, `shop:...`, `col,row`, `hand:...`, `END_TURN`, etc.).
    pub key: String,
    /// Display label.
    pub label: String,
    /// Optional target enemy/ally Spirepilot ID for combat actions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Policy probability (0.0..=1.0) or MCTS visit share.
    pub prob: f64,
    /// Optional estimated win rate (0.0..=100.0) when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub win_rate: Option<f64>,
    /// Win-rate delta vs baseline/best option in percentage points, or probability gap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_wr: Option<f64>,
    pub is_best: bool,
}

/// Structured output from the local `spire-mentor` RL engine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RlRecommendation {
    /// Which local backend answered (`instinct` or `mcts`).
    pub brain: String,
    /// Coverage classification for this frame.
    pub coverage: RlCoverage,
    /// Selected Spirepilot option key (if supported and actionable).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<String>,
    /// Ordered list of all selected Spirepilot option keys on non-combat multi-select screens
    /// (`maxSelect > 1`). Always empty on combat / in-combat / single-select screens.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// Selected combat target ID (if the chosen action targets a creature).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Estimated run/combat win probability in percent (0.0..=100.0), when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub win_rate: Option<f64>,
    /// Combat turn plan (PV / greedy rollout mapped to current hand keys).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pv: Vec<RlStep>,
    /// True when the RL turn plan ends the combat this turn (lethal).
    #[serde(default)]
    pub is_lethal: bool,
    /// Ranked candidate options (best first).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<RlCandidate>,
    /// Full act map route coordinates `(col, row)` when on the map screen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub route_nodes: Vec<(i32, i32)>,
    /// Inference latency in milliseconds.
    pub latency_ms: u32,
    /// Short engine status note.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Stable fingerprint of the RL decision so manual AI explanations stay bound to it.
    pub fingerprint: String,
}

impl RlRecommendation {
    pub fn unsupported(reason: impl Into<String>) -> Self {
        let reason = reason.into();
        Self {
            brain: "none".into(),
            coverage: RlCoverage::Unsupported {
                reason: reason.clone(),
            },
            choice: None,
            choices: Vec::new(),
            target: None,
            win_rate: None,
            pv: Vec::new(),
            is_lethal: false,
            candidates: Vec::new(),
            route_nodes: Vec::new(),
            latency_ms: 0,
            note: reason,
            fingerprint: "unsupported".into(),
        }
    }
}

/// Live status of the local RL model weights & auto-updater.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum WeightStatus {
    #[default]
    Idle,
    Checking,
    Downloading {
        net_id: String,
        progress_pct: u8,
    },
    Ready {
        installed_nets: Vec<String>,
        manifest_tag: String,
    },
    Failed(String),
}
