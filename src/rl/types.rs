use serde::{Deserialize, Serialize};

/// Which local RL backend drives recommendations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RlEngineKind {
    /// Embedded pure-Rust `tfriedel/spire-mentor` engine (zero Python, turn plan + MCTS).
    #[default]
    SpireMentor,
    /// Local managed `YuuLuo/spirenet` (v2.2 / Calc6r6) sidecar server (per-character 20M-28M models).
    SpireNet,
}

impl RlEngineKind {
    pub const ALL: [Self; 2] = [Self::SpireMentor, Self::SpireNet];

    pub fn as_wire(self) -> &'static str {
        match self {
            Self::SpireMentor => "spire_mentor",
            Self::SpireNet => "spirenet",
        }
    }

    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::SpireMentor, false) => "Spire Mentor (경량 Rust)",
            (Self::SpireMentor, true) => "Spire Mentor (Pure Rust)",
            (Self::SpireNet, false) => "SpireNet (고승률 v2.2)",
            (Self::SpireNet, true) => "SpireNet (High-WR v2.2)",
        }
    }
}

/// Compute device preference for the local SpireNet inference server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpireNetDevice {
    #[default]
    Auto,
    Cpu,
    Gpu,
}

impl SpireNetDevice {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Cpu, Self::Gpu];

    pub fn as_cli_arg(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Cpu => "cpu",
            Self::Gpu => {
                if cfg!(target_os = "macos") {
                    "mps"
                } else {
                    "cuda"
                }
            }
        }
    }

    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Auto, false) => "자동 (GPU 우선)",
            (Self::Auto, true) => "Auto (GPU preferred)",
            (Self::Cpu, false) => "CPU 전용",
            (Self::Cpu, true) => "CPU only",
            (Self::Gpu, false) => "GPU 가속",
            (Self::Gpu, true) => "GPU accelerated",
        }
    }
}

/// Live status of the managed local SpireNet inference server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SpireNetStatus {
    #[default]
    Stopped,
    Bootstrapping {
        stage: String,
    },
    NoModels {
        models_dir: String,
        shared_dir: Option<String>,
    },
    Downloading {
        character: String,
        progress_pct: u8,
    },
    Ready {
        port: u16,
        model_file: String,
        character: String,
        device: String,
        reset_flags: i32,
        available_count: usize,
        shared_count: usize,
    },
    Failed {
        message: String,
        log_path: Option<String>,
    },
}

impl SpireNetStatus {
    pub fn reset_flags(&self) -> Option<i32> {
        match self {
            Self::Ready { reset_flags, .. } if *reset_flags > 0 => Some(*reset_flags),
            _ => None,
        }
    }
}

/// Search depth for local `spire-mentor` RL combat evaluation.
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
    /// Logit gap vs top-1 action (0.0 for best, negative for runner-ups; SpireNet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_logit: Option<f64>,
    /// True when CycleBan / UXGuard masked this action during inference.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub banned: bool,
    pub is_best: bool,
}

/// Structured output from the active local RL engine (`SpireMentor` or `SpireNet`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RlRecommendation {
    /// Which local engine produced this recommendation.
    #[serde(default)]
    pub engine_kind: RlEngineKind,
    /// Which local backend answered (`instinct`, `mcts`, or `spirenet`).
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
    /// Change in estimated win probability vs the previous decision in percentage points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub win_rate_delta: Option<f64>,
    /// State valuation V from the critic/value head (SpireNet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_value: Option<f64>,
    /// Predicted post-combat HP (SpireNet combat screens).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_hp: Option<f64>,
    /// Predicted floors reached from current state (SpireNet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floors_pred: Option<f64>,
    /// Policy entropy in nats (`-sum p ln p`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entropy: Option<f64>,
    /// Normalized policy entropy in `0.0..=1.0`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entropy_norm: Option<f64>,
    /// True when the top choices are close enough that manual AI explanation is especially helpful.
    #[serde(default)]
    pub is_close_call: bool,
    /// Human-readable active model label (e.g. `DEFECT 12L (27.9M)` or `Instinct allchar`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model_label: String,
    /// Combat turn plan (PV / greedy rollout mapped to current hand keys; SpireMentor).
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
        Self::unsupported_for(RlEngineKind::SpireMentor, reason)
    }

    pub fn unsupported_for(engine_kind: RlEngineKind, reason: impl Into<String>) -> Self {
        let reason = reason.into();
        Self {
            engine_kind,
            brain: "none".into(),
            coverage: RlCoverage::Unsupported {
                reason: reason.clone(),
            },
            choice: None,
            choices: Vec::new(),
            target: None,
            win_rate: None,
            win_rate_delta: None,
            state_value: None,
            expected_hp: None,
            floors_pred: None,
            entropy: None,
            entropy_norm: None,
            is_close_call: false,
            model_label: String::new(),
            pv: Vec::new(),
            is_lethal: false,
            candidates: Vec::new(),
            route_nodes: Vec::new(),
            latency_ms: 0,
            note: reason,
            fingerprint: "unsupported".into(),
        }
    }

    /// Fill `entropy`, `entropy_norm`, and `is_close_call` from `candidates` when not already set.
    pub fn populate_derived_metrics(&mut self) {
        if self.candidates.len() <= 1 {
            self.is_close_call = false;
            return;
        }
        if self.entropy.is_none() || self.entropy_norm.is_none() {
            let sum: f64 = self
                .candidates
                .iter()
                .map(|c| c.prob.max(0.0))
                .sum();
            if sum > 1e-9 {
                let mut h = 0.0;
                for c in &self.candidates {
                    let p = (c.prob.max(0.0)) / sum;
                    if p > 1e-12 {
                        h -= p * p.ln();
                    }
                }
                let max_h = (self.candidates.len() as f64).ln();
                let h_norm = if max_h > 1e-9 {
                    (h / max_h).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                if self.entropy.is_none() {
                    self.entropy = Some(h);
                }
                if self.entropy_norm.is_none() {
                    self.entropy_norm = Some(h_norm);
                }
            }
        }
        let top1 = self.candidates[0].prob;
        let top2 = self.candidates[1].prob;
        let prob_close = top1 > 0.0 && (top1 - top2) <= 0.14;
        let logit_close = self.candidates[1]
            .delta_logit
            .is_some_and(|dl| dl.abs() <= 0.40);
        let high_entropy = self.entropy_norm.is_some_and(|e| e >= 0.65);
        self.is_close_call = prob_close || logit_close || high_entropy;
    }
}

/// Live status of the local `spire-mentor` RL model weights & auto-updater.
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
