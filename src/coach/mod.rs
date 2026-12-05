mod card_tier;
mod combat;
mod decision;
mod map;
mod remote;
mod reward;
mod settings;
mod strategy;
mod tier_pack;
mod triggers;

pub(crate) fn analyze_combat(frame: &Value, en: bool) -> combat::TacticalAnalysis {
    combat::analyze(&decision::semantic(frame), en)
}
pub(crate) use decision::{plain, screen_name};
pub(crate) use map::entry_label_in_context as map_entry_label_in_context;
use decision::{items, s, tr};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub use settings::{AutoMode, CodexBracket, Profile, Settings, TierDisplayMode, PROVIDERS};
pub use strategy::CombatStrategy;
pub use tier_pack::{sample_template as sample_tier_pack_template, ImportReport, TierPackSummary};
pub(crate) use settings::atomic_write;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const PREFS: &str = "native-settings-v1.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteStats {
    #[serde(default)]
    pub fights: u32,
    #[serde(default)]
    pub elites: u32,
    #[serde(default)]
    pub rests: u32,
    #[serde(default)]
    pub shops: u32,
    #[serde(default)]
    pub unknowns: u32,
    #[serde(default)]
    pub quests: u32,
    #[serde(default)]
    pub max_no_rest_combats: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_no_rest_est_damage: Option<f64>,
    #[serde(default)]
    pub uses_boots: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub name: String,
    pub option_key: String,
    pub nodes: Vec<(i32, i32)>,
    #[serde(default)]
    pub stats: RouteStats,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OptionInsight {
    pub key: String,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub rank: Option<usize>,
    #[serde(default)]
    pub win_rate: Option<f64>,
    #[serde(default)]
    pub pick_or_buy_rate: Option<f64>,
    #[serde(default)]
    pub free_relic_offer: bool,
    #[serde(default)]
    pub codex_score: Option<f64>,
    #[serde(default)]
    pub coach_score: Option<f64>,
    #[serde(default)]
    pub draft_score: Option<f64>,
    #[serde(default)]
    pub lift: Option<f64>,
    #[serde(default)]
    pub sample: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_act: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lift_sample: Option<i64>,
    /// Map nodes: share of fights of this room type that ended the run, in percent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fatal_rate: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avg_damage: Option<f64>,
    /// A short statistical pointer shown on the badge, such as removal candidates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default)]
    pub tier: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub card_tiers: Vec<card_tier::CardTier>,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub drivers: Vec<String>,
    #[serde(default)]
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub better_when: Option<String>,
    #[serde(default)]
    pub target_id: Option<String>,
}
impl OptionInsight {
    pub fn tier_label(&self, en: bool) -> Option<String> {
        if self.card_tiers.is_empty() {
            return self
                .tier
                .as_ref()
                .map(|grade| format!("{} {grade}", tr(en, "티어", "Tier")));
        }
        let has_custom = self.card_tiers.iter().any(|c| c.is_custom());
        if !has_custom {
            return Some(
                self.card_tiers
                    .iter()
                    .map(|c| c.label(en))
                    .collect::<Vec<_>>()
                    .join(" / "),
            );
        }
        Some(
            self.card_tiers
                .iter()
                .map(|c| c.compact_source_label(en))
                .collect::<Vec<_>>()
                .join(" · "),
        )
    }

    /// Short grade-only label for in-game badges (e.g. `D` instead of `티어 D`).
    /// Keeps the first graded entry per card ID so in-game pill coloring stays unambiguous.
    pub fn badge_tier(&self) -> Option<String> {
        if self.card_tiers.is_empty() {
            return self.tier.clone();
        }
        let mut seen = std::collections::HashSet::new();
        let labels: Vec<String> = self
            .card_tiers
            .iter()
            .filter_map(|c| {
                let grade = c.grade.as_deref()?;
                if !c.id.is_empty() && !seen.insert(c.id.as_str()) {
                    return None;
                }
                Some(match &c.name {
                    Some(name) => format!("{name} {grade}"),
                    None => grade.to_owned(),
                })
            })
            .collect();
        (!labels.is_empty()).then(|| labels.join(" / "))
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CodexMeta {
    pub source: String,
    #[serde(default)]
    pub requested_scope: String,
    #[serde(default)]
    pub applied_scope: String,
    #[serde(default)]
    pub widened: bool,
    #[serde(default)]
    pub sample_note: String,
    #[serde(default)]
    pub data_through: Option<String>,
    #[serde(default)]
    pub archetype: Option<String>,
    #[serde(default)]
    pub status_note: Option<String>,
    #[serde(default)]
    pub deck_suggestions: Vec<String>,
    #[serde(default)]
    pub encounter_risks: Vec<String>,
    /// Statistical notes for the screen as a whole, such as potion discard candidates.
    #[serde(default)]
    pub notes: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Purchase {
    pub alternative: bool,
    pub keys: Vec<String>,
    pub cost: i64,
    pub remaining: i64,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Advice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combat_plan: Option<combat::CombatPlan>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub purchases: Vec<Purchase>,
    pub title: String,
    pub detail: String,
    pub source: String,
    pub options: Vec<(String, String)>,
    pub choice: Option<String>,
    #[serde(default)]
    pub routes: Vec<Route>,
    #[serde(default)]
    pub insights: Vec<OptionInsight>,
    #[serde(default)]
    pub meta: Option<CodexMeta>,
}
impl Advice {
    pub fn recommended_route(&self) -> Option<&Route> {
        let choice = self.choice.as_deref()?;
        self.routes.iter().find(|route| route.option_key == choice)
    }

    /// Where the recommended play is aimed. It always comes from the entry for the chosen card itself, so a
    /// card that picks no creature (Defend, AoE, self buffs) has no target. The briefing's strategic focus
    /// enemy is a separate value: see [`Advice::combat_focus`].
    pub fn combat_target(&self) -> Option<&str> {
        let choice = self.choice.as_deref()?;
        let non_empty = |t: &'_ str| !t.is_empty();
        if let Some(plan) = &self.combat_plan {
            if let Some(b) = &plan.briefing {
                let opening = (!b.opening_stale)
                    .then(|| b.opening_steps.get(b.opening_next))
                    .flatten()
                    .filter(|step| step.key == choice);
                return match opening {
                    Some(step) => Some(step.target.as_str()).filter(|t| non_empty(t)),
                    None => b
                        .card_guides
                        .iter()
                        .find(|g| g.key == choice)
                        .map(|g| g.target.as_str())
                        .filter(|t| non_empty(t)),
                };
            }
            return plan
                .steps
                .get(plan.next)
                .filter(|step| step.key == choice)
                .map(|step| step.target.as_str())
                .filter(|t| non_empty(t));
        }
        self.insights.iter().find(|i| i.key == choice)?.target_id.as_deref()
    }

    /// The enemy the briefing wants focused this turn, independent of which card is recommended.
    pub fn combat_focus(&self) -> Option<&str> {
        self.combat_plan
            .as_ref()?
            .briefing
            .as_ref()
            .map(|b| b.priority_target.as_str())
            .filter(|t| !t.is_empty())
    }
    pub fn option_reason(&self, key: &str, name: &str) -> &str {
        let insight = self.insights.iter().find(|i| i.key == key);
        if !self.insights.is_empty() && insight.is_none() {
            return "";
        }
        let mut matches = self.options.iter().filter(|(label, _)| label == name);
        match (matches.next(), matches.next()) {
            (Some((_, reason)), None) => reason,
            _ => insight.map(|i| i.summary.as_str()).unwrap_or(""),
        }
    }
}
#[derive(Debug, PartialEq)]
pub enum LiveState {
    Idle,
    NeedsSetup,
    CombatReady,
    Waiting,
    Failed(String),
}

#[derive(Debug, PartialEq)]
pub enum CodexConnection {
    Idle,
    Checking,
    Finished(Result<String, String>),
}

#[derive(Debug, PartialEq)]
pub enum TierImportState {
    Idle,
    Fetching,
    Finished(Result<String, String>),
}

#[derive(Debug, PartialEq)]
pub enum ProfileConnection {
    Idle,
    Testing,
    FetchingModels,
    Finished(Result<String, String>),
}

struct LiveJob {
    rev: u64,
    input: Value,
    /// None fetches public statistics only, for a scene without a usable AI profile.
    profile: Option<(Profile, String)>,
    codex_key: Option<String>,
    codex_bracket: CodexBracket,
    tier_display: TierDisplayMode,
    custom_pack: Option<tier_pack::TierPack>,
    combat_focus: String,
    strategy: Option<CombatStrategy>,
    en: bool,
}
struct StrategyJob {
    rev: u64,
    key: strategy::StrategyKey,
    input: Value,
    profile: Profile,
    secret: String,
    en: bool,
}
enum Event {
    Live(u64, Result<Advice, String>),
    Strategy(u64, strategy::StrategyKey, Result<CombatStrategy, String>),
    /// Public statistics ahead of the model. `true` when no model reply follows.
    Stats(u64, Option<Advice>, bool),
    Models(u64, Result<Vec<String>, String>),
    Test(u64, Result<(), String>),
    CodexTest(u64, Result<String, String>),
    TierImport(u64, Result<(tier_pack::TierPack, ImportReport), String>),
}
/// Latest-wins hand-off to one worker thread: a newer job replaces one the worker has not started.
struct JobQueue<T> {
    latest: Arc<Mutex<Option<T>>>,
    wake: mpsc::SyncSender<()>,
}
impl<T> JobQueue<T> {
    fn new() -> (Self, Arc<Mutex<Option<T>>>, mpsc::Receiver<()>) {
        let (wake, rx) = mpsc::sync_channel::<()>(1);
        let latest = Arc::new(Mutex::new(None));
        (Self { wake, latest: latest.clone() }, latest, rx)
    }
    fn submit(&self, job: T) -> bool {
        let Ok(mut slot) = self.latest.lock() else {
            return false;
        };
        *slot = Some(job);
        !matches!(
            self.wake.try_send(()),
            Err(mpsc::TrySendError::Disconnected(_))
        )
    }
}
fn worker(
    rev: Arc<AtomicU64>,
    tx: Sender<Event>,
    connect: impl FnOnce() -> (remote::Codex, Result<remote::Client, String>) + Send + 'static,
) -> JobQueue<LiveJob> {
    let (queue, pending, rx) = JobQueue::<LiveJob>::new();
    thread::spawn(move || {
        let (mut codex, client) = connect();
        while rx.recv().is_ok() {
            let Some(job) = pending.lock().ok().and_then(|mut slot| slot.take()) else {
                continue;
            };
            let current = || rev.load(Ordering::Acquire) == job.rev;
            if !current() {
                continue;
            }
            let Ok(http) = &client else {
                let _ = tx.send(Event::Live(
                    job.rev,
                    Err("Network client unavailable".into()),
                ));
                continue;
            };
            let deadline = Instant::now() + Duration::from_secs(7);
            codex.set_api_key(job.codex_key.clone());
            let combat = job.input["screen"] == "combat";
            let model = job.profile.is_some();
            // Combat plans use the live hand only; combat statistics come from a separate stats-only job.
            let data = if combat && model {
                Value::Null
            } else {
                codex.data_with_tiers(
                    http,
                    &job.input,
                    model,
                    job.en,
                    remote::TierQuery {
                        bracket: job.codex_bracket,
                        display: job.tier_display,
                        custom_pack: job.custom_pack.as_ref(),
                    },
                    || current() && Instant::now() < deadline,
                )
            };
            if !current() {
                continue;
            }
            // Statistics arrive in well under the model's latency, so show them first.
            if !combat || !model {
                let early = remote::preview(&job.input, &data, job.en);
                let _ = tx.send(Event::Stats(job.rev, early, job.profile.is_none()));
            }
            let Some((profile, secret)) = &job.profile else {
                continue;
            };
            let answer = remote::advise_with_focus(
                http,
                profile,
                secret,
                &job.input,
                &data,
                &job.combat_focus,
                job.strategy.as_ref(),
                job.en,
                &current,
            );
            let _ = tx.send(Event::Live(job.rev, answer));
        }
    });
    queue
}

/// Second worker for whole-combat strategy, so a slow analysis model never delays turn briefings.
/// `rev` changes only when the combat or its phase does, not on every board change.
fn strategy_worker(
    rev: Arc<AtomicU64>,
    tx: Sender<Event>,
    connect: impl FnOnce() -> Result<remote::Client, String> + Send + 'static,
) -> JobQueue<StrategyJob> {
    let (queue, pending, rx) = JobQueue::<StrategyJob>::new();
    thread::spawn(move || {
        let client = connect();
        while rx.recv().is_ok() {
            let Some(job) = pending.lock().ok().and_then(|mut slot| slot.take()) else {
                continue;
            };
            let current = || rev.load(Ordering::Acquire) == job.rev;
            if !current() {
                continue;
            }
            let answer = match &client {
                Ok(http) => strategy::request(http, &job.profile, &job.secret, &job.input, job.en, &current),
                Err(e) => Err(e.clone()),
            };
            let _ = tx.send(Event::Strategy(job.rev, job.key, answer));
        }
    });
    queue
}

#[derive(Clone, PartialEq, Eq)]
struct AdviceCacheKey {
    input: String,
    profile_id: String,
    provider: String,
    model: String,
    effort: String,
    thinking: String,
    max_tokens: u32,
    codex_bracket: CodexBracket,
    tier_display: TierDisplayMode,
    active_tier_pack: String,
    en: bool,
}

const ADVICE_CACHE_LIMIT: usize = 16;

#[derive(Clone)]
struct ShopItemSpec {
    id: String,
    kind: String,
    cost: i64,
}

struct ShopTracking {
    gold: i64,
    remaining: Vec<ShopItemSpec>,
    advice: Advice,
}

impl ShopTracking {
    fn start(frame: &Value, advice: &Advice) -> Option<Self> {
        if s(frame, "screen") != "shop" {
            return None;
        }
        let gold = decision::number(&frame["run"], "gold")?;
        let bundle = advice.purchases.iter().find(|p| !p.alternative)?;
        if bundle.keys.len() < 2 {
            return None;
        }
        let options = items(frame, "options");
        let mut remaining = Vec::with_capacity(bundle.keys.len());
        for k in &bundle.keys {
            let opt = options.iter().find(|o| decision::key(o) == k)?;
            remaining.push(ShopItemSpec {
                id: decision::model(opt).to_owned(),
                kind: s(opt, "kind").to_owned(),
                cost: decision::number(opt, "cost")?,
            });
        }
        Some(Self {
            gold,
            remaining,
            advice: advice.clone(),
        })
    }

    fn observe(&mut self, frame: &Value) -> Option<Option<Advice>> {
        // Keep bundle tracking alive while briefly peeking at deck/map/pause.
        if s(frame, "screen") != "shop" {
            if s(frame, "screen") == "idle"
                || (s(frame, "screen") == "map" && items(frame, "options").is_empty())
            {
                return Some(None);
            }
            return None;
        }
        let new_gold = decision::number(&frame["run"], "gold")?;
        let spent = self.gold - new_gold;
        if spent <= 0 {
            return (spent == 0).then_some(None);
        }
        let options = items(frame, "options");
        // Try dropping one purchased bundle item whose price matches the gold delta.
        let mut chosen_drop = None;
        for (idx, item) in self.remaining.iter().enumerate() {
            if item.cost != spent {
                continue;
            }
            let mut used = vec![false; options.len()];
            let mut matched_keys = Vec::with_capacity(self.remaining.len().saturating_sub(1));
            let mut total_cost = 0i64;
            let mut all_present = true;
            for (j, other) in self.remaining.iter().enumerate() {
                if j == idx {
                    continue;
                }
                let found = options.iter().enumerate().find(|(oi, o)| {
                    !used[*oi]
                        && decision::model(o) == other.id
                        && s(o, "kind") == other.kind
                        && decision::number(o, "cost") == Some(other.cost)
                        && decision::legal(o, &frame["run"], "shop")
                });
                if let Some((oi, o)) = found {
                    used[oi] = true;
                    total_cost += other.cost;
                    matched_keys.push(decision::key(o).to_owned());
                } else {
                    all_present = false;
                    break;
                }
            }
            if all_present && total_cost <= new_gold {
                chosen_drop = Some((idx, matched_keys, total_cost));
                break;
            }
        }
        let (drop_idx, matched_keys, total_cost) = chosen_drop?;
        self.remaining.remove(drop_idx);
        self.gold = new_gold;
        if matched_keys.is_empty() {
            return None;
        }
        // Remap insight keys to the shifted option keys in the updated shop snapshot.
        let mut next_advice = self.advice.clone();
        next_advice.choice = matched_keys.first().cloned();
        next_advice.purchases = vec![Purchase {
            alternative: false,
            keys: matched_keys,
            cost: total_cost,
            remaining: new_gold - total_cost,
        }];
        let mut used_insights = vec![false; next_advice.insights.len()];
        let mut remapped = Vec::new();
        for o in options {
            let id = decision::model(o);
            let name = decision::name(o);
            if let Some((ii, ins)) = next_advice
                .insights
                .iter()
                .enumerate()
                .find(|(ii, i)| !used_insights[*ii] && (i.id == id || (!name.is_empty() && i.name == name)))
            {
                used_insights[ii] = true;
                let mut cloned = ins.clone();
                cloned.key = decision::key(o).to_owned();
                remapped.push(cloned);
            }
        }
        next_advice.insights = remapped;
        self.advice = next_advice.clone();
        Some(Some(next_advice))
    }
}

struct BriefingAnchor {
    session: String,
    combat_id: u64,
    turn: i64,
    base_advice: Advice,
    request_frame: Value,
    expected_impacts: Vec<combat::PlayImpact>,
    initial_keys: std::collections::HashSet<String>,
    local_interruptions: u64,
    /// Enemy intent damage when the briefing was made, to spot boards that became more dangerous.
    baseline_incoming: i64,
    had_priority_target: bool,
}

impl BriefingAnchor {
    fn start(
        frame: &Value,
        advice: &Advice,
    ) -> Option<Self> {
        let plan = advice.combat_plan.as_ref()?;
        let briefing = plan.briefing.as_ref()?;
        let session = s(frame, "session");
        let combat_id = frame["combatTurn"]["combatId"].as_u64()?;
        let turn = decision::number(&frame["run"], "turn")?;
        if session.is_empty() || frame["combatTurn"]["playerTurn"] != true {
            return None;
        }
        let initial_keys = combat::card_keys(frame);
        let expected_impacts = combat::project_steps(frame, &plan.steps).0;
        let local_interruptions = frame["combatTurn"]["interruptions"].as_u64().unwrap_or(0);
        let had_priority_target = !briefing.priority_target.is_empty();
        Some(Self {
            baseline_incoming: combat::analyze(frame, false).incoming_damage,
            had_priority_target,
            session: session.to_owned(),
            combat_id,
            turn,
            base_advice: advice.clone(),
            request_frame: frame.clone(),
            expected_impacts,
            initial_keys,
            local_interruptions,
        })
    }

    fn matches(&self, frame: &Value) -> bool {
        s(frame, "screen") == "combat"
            && s(frame, "session") == self.session
            && frame["combatTurn"]["combatId"].as_u64() == Some(self.combat_id)
            && decision::number(&frame["run"], "turn") == Some(self.turn)
            && frame["combatTurn"]["playerTurn"] == true
    }

    fn reconciled(&self, frame: &Value, en: bool, strategy: &strategy::StrategyTracker) -> Advice {
        let mut advice = self.base_advice.clone();
        let Some(plan) = advice.combat_plan.as_mut() else {
            return advice;
        };
        let Some(briefing) = plan.briefing.as_ref() else {
            return advice;
        };
        let prior_plays = items(&self.request_frame["combatTurn"], "plays").len();
        let (mut updated, choice, target) = briefing.reconcile_with_origin(
            frame,
            Some(&self.request_frame),
            &self.initial_keys,
            prior_plays,
            en,
        );
        let next = updated.opening_next;
        let remaining = &updated.opening_steps[next..];
        let (impacts, outcome) = combat::project_steps(frame, remaining);
        let expected = self.expected_impacts.get(next..).unwrap_or_default();
        let mut changed = updated.opening_stale || impacts != expected;
        if remaining.is_empty() {
            // Guide-only briefings also depend on the effect and target of the selected play.
            if let Some(key) = &choice {
                let step = combat::CombatStep {
                    key: key.clone(),
                    target: target.unwrap_or_default(),
                    label: String::new(),
                    why: String::new(),
                };
                let steps = std::slice::from_ref(&step);
                changed |= combat::project_steps(&self.request_frame, steps).0
                    != combat::project_steps(frame, steps).0;
            }
            if briefing.opening_steps.is_empty() {
                if let Some(original_pick) = briefing.card_guides.iter().find(|g| g.playable && g.role != "hold") {
                    changed |= updated.card_guides.iter().any(|g| g.key == original_pick.key && !g.playable);
                }
            }
        }
        // Unsupported plays have no numerical projection. Before we play our own planned steps,
        // any enemy condition change invalidates their rationale; after we followed earlier steps,
        // only unexpected intent changes or new enemies should invalidate (not our own applied debuffs/kills).
        if !changed && impacts.is_empty() && (!remaining.is_empty() || choice.is_some()) {
            let current_plays = items(&frame["combatTurn"], "plays").len();
            changed = if next == 0 && current_plays == prior_plays {
                combat::enemy_conditions_changed(&self.request_frame, frame)
            } else {
                combat::enemy_intents_changed(&self.request_frame, frame)
            };
        }
        let live_outcome = if changed || remaining.is_empty() {
            None
        } else {
            outcome
        };
        if changed {
            // Keep reconciled remaining card_guides/summary visible (with a reassessment hint) instead of
            // blanking out the HUD when manual mode or turn budget prevents an immediate automatic re-brief.
            updated.needs_reassessment = true;
            updated.opening_stale = true;
            updated.stale_hint = Some(
                tr(
                    en,
                    "남은 행동 재판단 필요",
                    "Remaining plays need reassessment",
                )
                .into(),
            );
            updated.opening_steps.clear();
            updated.opening_next = 0;
        }
        plan.outcome = live_outcome;
        plan.steps = updated.opening_steps.clone();
        plan.next = updated.opening_next;
        plan.briefing = Some(updated);
        advice.choice = if changed { None } else { choice };
        strategy.apply(&mut advice, frame, en);
        advice
    }
}

struct MapTracking {
    session: String,
    act: i64,
    planned_nodes: Vec<(i32, i32)>,
    detail: String,
    source: String,
    meta: Option<CodexMeta>,
}

impl MapTracking {
    fn from_advice(frame: &Value, advice: &Advice) -> Option<Self> {
        if s(frame, "screen") != "map" {
            return None;
        }
        let route = advice.recommended_route()?;
        if route.nodes.is_empty() {
            return None;
        }
        let session = s(frame, "session");
        let act = decision::number(&frame["run"], "act").unwrap_or(1);
        Some(Self {
            session: session.to_owned(),
            act,
            planned_nodes: route.nodes.clone(),
            detail: advice.detail.clone(),
            source: advice.source.clone(),
            meta: advice.meta.clone(),
        })
    }

    fn matches(&self, frame: &Value) -> bool {
        let session = s(frame, "session");
        let act = decision::number(&frame["run"], "act").unwrap_or(1);
        self.session == session && self.act == act
    }

    fn preview_advice(&self, frame: &Value, en: bool, keep_choice: bool) -> Option<Advice> {
        let graph = map::rooms(&frame["map"]);
        if graph.is_empty() {
            return None;
        }
        let cur = decision::number(&frame["map"]["current"], "col")
            .zip(decision::number(&frame["map"]["current"], "row"))
            .and_then(|(c, r)| Some((c.try_into().ok()?, r.try_into().ok()?)));
        let options = items(frame, "options");
        let damage = map::RoomDamage::from_stats_and_map(&Value::Null, &frame["map"]);
        let no_rest_heal = map::rest_heal_blocked(&frame["run"]);
        let primary = map::slice_tracked_route(
            &graph,
            &self.planned_nodes,
            cur,
            options,
            damage,
            no_rest_heal,
            en,
        )?;
        let mut routes = vec![primary.clone()];
        // Include local routes for any other offered starts so alternative comparison works immediately.
        for r in map::local_routes(&graph, options, &Value::Null, &frame["map"], &frame["run"], en) {
            if r.option_key != primary.option_key {
                routes.push(r);
            }
        }
        routes.sort_by_key(|r| r.nodes.first().copied());
        Some(Advice {
            title: decision::screen_name("map", en).to_owned(),
            detail: self.detail.clone(),
            source: self.source.clone(),
            choice: keep_choice.then(|| primary.option_key.clone()),
            routes,
            meta: self.meta.clone(),
            ..Default::default()
        })
    }
}

fn local_map_preview(frame: &Value, en: bool) -> Option<Advice> {
    if s(frame, "screen") != "map" {
        return None;
    }
    let graph = map::rooms(&frame["map"]);
    let routes = map::local_routes(
        &graph,
        items(frame, "options"),
        &Value::Null,
        &frame["map"],
        &frame["run"],
        en,
    );
    (!routes.is_empty()).then(|| Advice {
        title: decision::screen_name("map", en).to_owned(),
        source: tr(en, "로컬 경로 분석", "Local route analysis").into(),
        routes,
        ..Default::default()
    })
}

pub struct Coach {
    pub settings: Settings,
    pub advice: Option<Advice>,
    pub live_state: LiveState,
    pub combat_focus: String,
    tracking: Option<combat::Tracking>,
    briefing_anchor: Option<BriefingAnchor>,
    pending_combat_frame: Option<Value>,
    /// Suppress automatic L1 calls for the rest of this player turn after an explicit Cancel or API failure.
    combat_auto_suppressed_turn: Option<(String, u64, i64)>,
    /// Automatic briefings spent in the current player turn.
    turn_budget: triggers::TurnBudget,
    strategy: strategy::StrategyTracker,
    strategy_rev: Arc<AtomicU64>,
    strategy_queue: JobQueue<StrategyJob>,
    shop_tracking: Option<ShopTracking>,
    map_tracking: Option<MapTracking>,
    advice_cache: VecDeque<(AdviceCacheKey, Advice)>,
    pub status: String,
    pub codex_connection: CodexConnection,
    pub tier_import: TierImportState,
    pub profile_connection: ProfileConnection,
    pub models: Vec<String>,
    tier_packs: Vec<TierPackSummary>,
    active_pack_cache: Option<tier_pack::TierPack>,
    dir: PathBuf,
    current: Option<Value>,
    rev: Arc<AtomicU64>,
    queue: JobQueue<LiveJob>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    due: Option<Instant>,
    /// The job at `due` fetches public statistics only, never the model.
    stats_only: bool,
    live_pending: bool,
    offline: bool,
    extra_jobs: usize,
    models_version: u64,
    test_version: u64,
    codex_test_version: u64,
    tier_import_version: u64,
    protected_storage: bool,
}
impl Drop for Coach {
    fn drop(&mut self) {
        self.rev.fetch_add(1, Ordering::Release);
        self.strategy_rev.fetch_add(1, Ordering::Release);
    }
}
impl Coach {
    pub fn open(dir: PathBuf) -> Self {
        let rev = Arc::new(AtomicU64::new(0));
        let (tx, rx) = mpsc::channel();
        let queue = worker(rev.clone(), tx.clone(), || {
            (remote::Codex::default(), remote::client())
        });
        let strategy_rev = Arc::new(AtomicU64::new(0));
        let strategy_queue = strategy_worker(strategy_rev.clone(), tx.clone(), remote::client);
        let mut obj = Self {
            settings: Settings::default(),
            advice: None,
            live_state: LiveState::Idle,
            combat_focus: "balanced".into(),
            tracking: None,
            briefing_anchor: None,
            pending_combat_frame: None,
            combat_auto_suppressed_turn: None,
            turn_budget: triggers::TurnBudget::default(),
            strategy: strategy::StrategyTracker::default(),
            strategy_rev,
            strategy_queue,
            shop_tracking: None,
            map_tracking: None,
            advice_cache: VecDeque::new(),
            status: String::new(),
            codex_connection: CodexConnection::Idle,
            tier_import: TierImportState::Idle,
            profile_connection: ProfileConnection::Idle,
            models: vec![],
            tier_packs: vec![],
            active_pack_cache: None,
            dir,
            current: None,
            rev,
            queue,
            tx,
            rx,
            due: None,
            stats_only: false,
            live_pending: false,
            offline: false,
            extra_jobs: 0,
            models_version: 0,
            test_version: 0,
            codex_test_version: 0,
            tier_import_version: 0,
            protected_storage: false,
        };
        if let Err(err) = obj.load() {
            obj.status = err;
            obj.protected_storage = true;
        }
        obj.reload_tier_packs();
        obj
    }
    fn load(&mut self) -> Result<(), String> {
        let prefs = settings::json_file(&self.dir.join(PREFS))?;
        if let Some(v) = prefs {
            let settings: Settings = serde_json::from_value(v).map_err(|e| e.to_string())?;
            settings.validate()?;
            self.settings = settings;
        } else if ["spiresmith-guide.json", "config.json"]
            .iter()
            .any(|file| self.dir.join(file).is_file())
        {
            let existing = self.dir.clone();
            self.import_legacy(&existing)?;
        } else if self.dir == crate::game::default_data_dir() {
            let legacy = crate::game::legacy_data_dir();
            if [PREFS, "spiresmith-guide.json", "config.json"]
                .iter()
                .any(|file| legacy.join(file).is_file())
            {
                self.import_legacy(&legacy)?;
            }
        }
        Ok(())
    }
    pub fn import_legacy(&mut self, path: &Path) -> Result<(), String> {
        if self.protected_storage {
            return Err("Existing settings could not be read".into());
        }
        let proposed = if path != self.dir {
            if let Some(v) = settings::json_file(&path.join(PREFS))? {
                let s: Settings = serde_json::from_value(v).map_err(|e| e.to_string())?;
                s.validate()?;
                Some(s)
            } else {
                None
            }
        } else {
            None
        };
        let proposed = match proposed {
            Some(s) => s,
            None => {
                let saved = settings::json_file(&path.join("spiresmith-guide.json"))?;
                let config = settings::json_file(&path.join("config.json"))?;
                if saved.is_none() {
                    let has_settings = config.as_ref().and_then(Value::as_object).is_some_and(|cfg| {
                        path == self.dir
                            || cfg.keys().any(|key| key == "sts2" || key.starts_with("sts2."))
                    });
                    if !has_settings {
                        return Err("Previous Spiresmith / Spirepilot settings were not found".into());
                    }
                }
                Settings::from_legacy(
                    &saved.unwrap_or(Value::Null),
                    &config.unwrap_or(Value::Null),
                )?
            }
        };
        if path != self.dir {
            for p in &proposed.profiles {
                if settings::optional_key(&self.dir, p)?.is_none() {
                    if let Some(secret) = settings::optional_key(path, p)? {
                        settings::write_key(&self.dir, p, &secret)?;
                    }
                }
            }
            if settings::optional_codex_key(&self.dir)?.is_none() {
                if let Some(secret) = settings::optional_codex_key(path)? {
                    settings::write_codex_key(&self.dir, &secret)?;
                }
            }
        }
        // Publishing prefs last also acts as a migration marker. Re-running a partial import is safe.
        settings::atomic_write(
            &self.dir.join(PREFS),
            &serde_json::to_vec_pretty(&proposed).map_err(|e| e.to_string())?,
        )?;
        self.settings = proposed;
        self.refresh();
        Ok(())
    }
    pub fn apply_settings(
        &mut self,
        proposed: Settings,
        edited_id: &str,
        key: Option<&str>,
    ) -> Result<(), String> {
        if self.protected_storage {
            return Err("Existing settings could not be read".into());
        }
        proposed.validate()?;
        let bytes = serde_json::to_vec_pretty(&proposed).map_err(|e| e.to_string())?;
        let live = proposed.profile(&proposed.live_profile)?;
        let change = if let Some(key) = key {
            let p = proposed.profile(edited_id)?;
            Some((p, key.trim(), settings::optional_key(&self.dir, p)?))
        } else {
            None
        };
        let has_live_key = match &change {
            Some((p, k, _)) if p.key_name() == live.key_name() => !k.is_empty(),
            _ if proposed.ai_enabled => self.profile_has_key(live),
            _ => true,
        };
        if proposed.ai_enabled && !has_live_key {
            return Err("An API key is required for live AI".into());
        }
        if let Some((p, secret, _)) = &change {
            settings::write_key(&self.dir, p, secret)?;
        }
        if let Err(err) = settings::atomic_write(&self.dir.join(PREFS), &bytes) {
            if let Some((p, _, old)) = change {
                settings::write_key(&self.dir, p, old.as_deref().unwrap_or(""))?;
            }
            return Err(err);
        }
        let old_live = self.settings.profile(&self.settings.live_profile).ok().cloned();
        let new_live = proposed.profile(&proposed.live_profile).ok().cloned();
        let key_changed = change.is_some();
        let strategy_changed = self.settings.ai_enabled != proposed.ai_enabled
            || self.settings.language != proposed.language
            || self.settings.analysis_profile != proposed.analysis_profile
            || self.settings.auto_strategy != proposed.auto_strategy
            || self.settings.auto_combat_budget != proposed.auto_combat_budget
            || self.settings.analysis() != proposed.analysis()
            || proposed.combat_auto_mode == AutoMode::Off
            || key_changed;
        let tier_changed = self.settings.codex_bracket != proposed.codex_bracket
            || self.settings.active_tier_pack != proposed.active_tier_pack
            || self.settings.tier_display != proposed.tier_display;
        let model_changed = strategy_changed
            || tier_changed
            || self.settings.show_guide != proposed.show_guide
            || self.settings.live_profile != proposed.live_profile
            || self.settings.combat_auto_mode != proposed.combat_auto_mode
            || self.settings.combat_auto_continue != proposed.combat_auto_continue
            || self.settings.decisions_use_analysis != proposed.decisions_use_analysis
            || self.settings.auto_reanalyze_allies != proposed.auto_reanalyze_allies
            || self.settings.auto_turn_budget != proposed.auto_turn_budget
            || old_live != new_live;
        self.settings = proposed;
        if tier_changed {
            self.reload_tier_packs();
        }
        if model_changed {
            if key_changed || tier_changed {
                self.advice_cache.clear();
            }
            self.refresh_inner(strategy_changed);
        }
        Ok(())
    }
    /// Persist a new combat automation mode (the HUD's quick toggle).
    pub fn set_combat_auto_mode(&mut self, mode: AutoMode) -> Result<(), String> {
        let mut proposed = self.settings.clone();
        proposed.combat_auto_mode = mode;
        let live = proposed.live_profile.clone();
        self.apply_settings(proposed, &live, None)
    }
    pub fn provider_has_key(&self, provider: &str) -> bool {
        settings::optional_provider_key(&self.dir, provider).is_ok_and(|k| k.is_some())
    }
    /// Store or, with an empty key, delete a provider's shared key.
    pub fn set_provider_key(&mut self, provider: &str, key: &str) -> Result<(), String> {
        settings::write_provider_key(&self.dir, provider, key)?;
        self.advice_cache.clear();
        self.refresh();
        Ok(())
    }
    pub fn profile_has_key(&self, p: &Profile) -> bool {
        settings::optional_key(&self.dir, p).is_ok_and(|k| k.is_some())
    }
    pub fn remove_profile_key(&mut self, p: &Profile) -> Result<(), String> {
        settings::write_key(&self.dir, p, "")?;
        self.advice_cache.clear();
        self.refresh();
        Ok(())
    }
    pub fn codex_has_key(&self) -> Result<bool, String> {
        settings::optional_codex_key(&self.dir).map(|key| key.is_some())
    }
    fn validate_codex_key(&self, key: &str) -> Result<(), String> {
        if key.strip_prefix("sk-codex-").is_some_and(|token| {
            !token.is_empty()
                && token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        }) && settings::valid_key_format(key)
        {
            Ok(())
        } else {
            Err(tr(
                self.settings.language == "en",
                "Spire Codex 프로필에서 발급받은 sk-codex- 키 전체를 입력하세요.",
                "Enter the full sk-codex- key issued on your Spire Codex profile.",
            )
            .into())
        }
    }
    pub fn save_codex_key_and_test(&mut self, key: &str) -> Result<(), String> {
        let key = key.trim();
        self.validate_codex_key(key)?;
        settings::write_codex_key(&self.dir, key)?;
        self.advice_cache.clear();
        self.refresh();
        self.test_codex_connection("");
        Ok(())
    }
    pub fn remove_codex_key(&mut self) -> Result<(), String> {
        settings::write_codex_key(&self.dir, "")?;
        self.clear_codex_test();
        self.advice_cache.clear();
        self.refresh();
        Ok(())
    }
    pub fn clear_codex_test(&mut self) {
        self.codex_test_version += 1;
        self.codex_connection = CodexConnection::Idle;
    }
    fn codex_request_key(&self, entered: &str) -> Result<Option<String>, String> {
        let key = match entered.trim() {
            "" => settings::optional_codex_key(&self.dir)?,
            draft => Some(draft.to_owned()),
        };
        if let Some(value) = &key {
            self.validate_codex_key(value)?;
        }
        Ok(key)
    }
    pub fn test_codex_connection(&mut self, entered: &str) {
        self.clear_codex_test();
        let en = self.settings.language == "en";
        if self.offline {
            self.codex_connection = CodexConnection::Finished(Err(tr(
                en,
                "오프라인 모드에서는 연결을 확인할 수 없습니다.",
                "Connection testing is unavailable in offline mode.",
            )
            .into()));
            return;
        }
        let key = match self.codex_request_key(entered) {
            Ok(key) => key,
            Err(err) => {
                self.codex_connection = CodexConnection::Finished(Err(err));
                return;
            }
        };
        let tx = self.tx.clone();
        let version = self.codex_test_version;
        self.codex_connection = CodexConnection::Checking;
        self.extra_jobs += 1;
        thread::spawn(move || {
            let r = remote::client().and_then(|h| remote::test_codex(&h, key.as_deref(), en));
            let _ = tx.send(Event::CodexTest(version, r));
        });
    }
    pub fn reload_tier_packs(&mut self) {
        self.tier_packs = tier_pack::list_packs(&self.dir);
        self.active_pack_cache = if self.settings.active_tier_pack.is_empty() {
            None
        } else {
            tier_pack::load_pack(&self.dir, &self.settings.active_tier_pack)
                .ok()
                .flatten()
        };
    }
    pub fn tier_packs(&self) -> &[TierPackSummary] {
        &self.tier_packs
    }
    pub fn clear_tier_import(&mut self) {
        self.tier_import_version += 1;
        self.tier_import = TierImportState::Idle;
    }
    fn persist_and_activate_pack(&mut self, pack: tier_pack::TierPack) -> Result<TierPackSummary, String> {
        tier_pack::save_pack(&self.dir, &pack)?;
        let summary = pack.summary();
        let mut proposed = self.settings.clone();
        proposed.active_tier_pack = pack.id.clone();
        if proposed.tier_display == TierDisplayMode::CodexOnly {
            proposed.tier_display = TierDisplayMode::Both;
        }
        let live = proposed.live_profile.clone();
        self.reload_tier_packs();
        self.apply_settings(proposed, &live, None)?;
        Ok(summary)
    }
    pub fn import_tier_pack_text(
        &mut self,
        raw: &str,
        name_hint: &str,
        author_hint: &str,
        version_hint: &str,
    ) -> Result<(TierPackSummary, ImportReport), String> {
        let (pack, report) =
            tier_pack::parse_pack_input(raw, name_hint, author_hint, version_hint)?;
        let summary = self.persist_and_activate_pack(pack)?;
        Ok((summary, report))
    }
    pub fn import_tier_pack_file(
        &mut self,
        path: &Path,
    ) -> Result<(TierPackSummary, ImportReport), String> {
        let raw = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Custom Tier Pack");
        self.import_tier_pack_text(&raw, stem, "", "")
    }
    pub fn import_codex_shared_tierlist(&mut self, input: &str) {
        self.clear_tier_import();
        let en = self.settings.language == "en";
        let Some(share_id) = tier_pack::extract_codex_share_id(input) else {
            self.tier_import = TierImportState::Finished(Err(tr(
                en,
                "Spire Codex 공유 링크 또는 공유 ID를 입력하세요.",
                "Enter a Spire Codex shared tier list URL or share ID.",
            )
            .into()));
            return;
        };
        if self.offline {
            self.tier_import = TierImportState::Finished(Err(tr(
                en,
                "오프라인 모드에서는 공유 티어리스트를 불러올 수 없습니다.",
                "Cannot fetch shared tier lists in offline mode.",
            )
            .into()));
            return;
        }
        let key = self.codex_request_key("").ok().flatten();
        let tx = self.tx.clone();
        let version = self.tier_import_version;
        self.tier_import = TierImportState::Fetching;
        self.extra_jobs += 1;
        thread::spawn(move || {
            let r = remote::client()
                .and_then(|h| remote::fetch_shared_tierlist(&h, key.as_deref(), &share_id, en))
                .and_then(|payload| tier_pack::parse_codex_shared_tierlist(&share_id, &payload));
            let _ = tx.send(Event::TierImport(version, r));
        });
    }
    pub fn delete_tier_pack(&mut self, id: &str) -> Result<(), String> {
        tier_pack::delete_pack(&self.dir, id)?;
        let was_active = self.settings.active_tier_pack == id;
        self.reload_tier_packs();
        if was_active {
            let mut proposed = self.settings.clone();
            proposed.active_tier_pack.clear();
            let live = proposed.live_profile.clone();
            self.apply_settings(proposed, &live, None)?;
        }
        Ok(())
    }
    pub fn set_offline(&mut self, offline: bool) {
        if self.offline != offline {
            self.offline = offline;
            self.refresh();
        }
    }
    pub fn clear(&mut self) {
        self.current = None;
        self.advice = None;
        self.live_state = LiveState::Idle;
        self.tracking = None;
        self.briefing_anchor = None;
        self.pending_combat_frame = None;
        self.combat_auto_suppressed_turn = None;
        self.shop_tracking = None;
        self.map_tracking = None;
        self.strategy.reset();
        self.rev.fetch_add(1, Ordering::Release);
        self.strategy_rev.fetch_add(1, Ordering::Release);
        self.due = None;
        self.live_pending = false;
    }
    fn cache_key(&self, current: &Value) -> Option<AdviceCacheKey> {
        if s(current, "screen") == "combat" {
            return None;
        }
        let profile = self.settings.profile(self.settings.decision_profile_id()).ok()?;
        Some(AdviceCacheKey {
            input: decision::remote_input(current).to_string(),
            profile_id: profile.id.clone(),
            provider: profile.provider.clone(),
            model: profile.model.clone(),
            effort: profile.effort.clone(),
            thinking: profile.thinking.clone(),
            max_tokens: profile.max_tokens,
            codex_bracket: self.settings.codex_bracket,
            tier_display: self.settings.tier_display,
            active_tier_pack: self.settings.active_tier_pack.clone(),
            en: self.settings.language == "en",
        })
    }
    fn cached_advice(&mut self, current: &Value) -> Option<Advice> {
        let key = self.cache_key(current)?;
        let pos = self.advice_cache.iter().position(|(k, _)| k == &key)?;
        let entry = self.advice_cache.remove(pos)?;
        let advice = entry.1.clone();
        self.advice_cache.push_back(entry);
        Some(advice)
    }
    fn store_cache(&mut self, current: &Value, advice: &Advice) {
        let Some(key) = self.cache_key(current) else {
            return;
        };
        if let Some(pos) = self.advice_cache.iter().position(|(k, _)| k == &key) {
            self.advice_cache.remove(pos);
        }
        if self.advice_cache.len() >= ADVICE_CACHE_LIMIT {
            self.advice_cache.pop_front();
        }
        self.advice_cache.push_back((key, advice.clone()));
    }
    fn combat_turn_id(frame: &Value) -> Option<(String, u64, i64)> {
        if s(frame, "screen") != "combat" {
            return None;
        }
        Some((
            s(frame, "session").to_owned(),
            frame["combatTurn"]["combatId"].as_u64()?,
            decision::number(&frame["run"], "turn")?,
        ))
    }

    fn refresh(&mut self) {
        self.refresh_inner(true);
    }

    fn refresh_inner(&mut self, reset_strategy: bool) {
        self.models.clear();
        self.combat_auto_suppressed_turn = None;
        if reset_strategy {
            self.strategy.reset();
            self.strategy_rev.fetch_add(1, Ordering::Release);
        }
        if let Some(current) = self.current.take() {
            let reobserve = reset_strategy && s(&current, "screen") == "combat";
            let strategy_due = if reobserve {
                self.strategy.observe(&current)
            } else {
                None
            };
            self.activate(current);
            if strategy_due.is_some() {
                self.request_strategy(true);
            }
        } else {
            self.rev.fetch_add(1, Ordering::Release);
        }
    }
    pub fn scene_revision(&self) -> u64 {
        self.rev.load(Ordering::Acquire)
    }
    fn is_combat_pause(frame: &Value) -> bool {
        let screen = s(frame, "screen");
        screen != "combat"
            && (screen == "idle"
                || frame["inCombat"] == true
                || (screen == "map" && items(frame, "options").is_empty()))
    }

    pub fn update(&mut self, frame: &Value) {
        if frame["connected"] == false {
            self.clear();
            return;
        }
        let current = decision::semantic(frame);
        if self.current.as_ref() == Some(&current) {
            return;
        }
        let en = self.settings.language == "en";
        let strategy_due = self.strategy.observe(&current);
        if let Some((_, new_combat)) = &strategy_due {
            self.strategy_rev.fetch_add(1, Ordering::Release);
            if *new_combat {
                // Co-op focus is the sensible default with teammates; it means nothing solo.
                let coop = triggers::has_teammates(&current);
                if coop && self.combat_focus == "balanced" {
                    self.combat_focus = "coop".into();
                } else if !coop && self.combat_focus == "coop" {
                    self.combat_focus = "balanced".into();
                }
            }
        }
        self.update_scene(current, en);
        if strategy_due.is_some() {
            self.request_strategy(true);
        }
    }
    fn update_scene(&mut self, current: Value, en: bool) {

        // 1. Returning from a brief pile/deck/map/pause peek to the exact same combat turn restores the briefing.
        if self
            .briefing_anchor
            .as_ref()
            .is_some_and(|anchor| anchor.matches(&current))
            && self
                .current
                .as_ref()
                .is_none_or(|prev| !combat::same_combat_turn(prev, &current))
        {
            self.current = Some(current);
            if self.live_state != LiveState::Waiting {
                self.due = None;
                self.live_state = LiveState::Idle;
            }
            self.refresh_turn_briefing(en);
            return;
        }

        // 2. Within the same player combat turn: keep in-flight AI requests and Layer 2 briefings alive
        //    across ally card plays, enemy HP changes, out-of-order self plays, and draws!
        if self
            .current
            .as_ref()
            .is_some_and(|prev| combat::same_combat_turn(prev, &current))
            && self.tracking.is_none()
        {
            if self.briefing_anchor.as_ref().is_some_and(|a| a.matches(&current)) {
                self.current = Some(current);
                self.refresh_turn_briefing(en);
                return;
            }
            if self.live_state == LiveState::Waiting {
                self.current = Some(current);
                return;
            }
            if matches!(self.live_state, LiveState::CombatReady | LiveState::Failed(_)) {
                self.current = Some(current);
                return;
            }
        }

        let preserve_briefing =
            self.briefing_anchor.is_some() && Self::is_combat_pause(&current);
        let saved_briefing = if preserve_briefing {
            self.briefing_anchor.take()
        } else {
            None
        };

        let prev_advice = self.advice.clone();
        let mut tracking = self.tracking.take();
        let progress = tracking.as_mut().map(|t| t.observe(&current));
        let mut shop_tracking = self.shop_tracking.take();
        let shop_progress = shop_tracking.as_mut().and_then(|t| t.observe(&current));
        let shop_active = shop_progress.is_some();
        let shop_advice = shop_progress.flatten();
        if let Some(advice) = shop_advice {
            self.store_cache(&current, &advice);
            self.activate(current);
            self.due = None;
            self.live_state = LiveState::Idle;
            self.advice = Some(advice);
            self.shop_tracking = shop_tracking;
            return;
        }
        self.activate(current);
        if let Some(anchor) = saved_briefing {
            self.briefing_anchor = Some(anchor);
        }
        if shop_active {
            self.shop_tracking = shop_tracking;
        }
        match progress {
            Some(combat::Progress::Show(advice)) => {
                self.due = None;
                self.live_state = LiveState::Idle;
                self.advice = Some(advice);
                self.tracking = tracking;
            }
            Some(combat::Progress::Resolving) => {
                self.due = None;
                self.live_state = LiveState::Idle;
                self.advice = prev_advice;
                self.tracking = tracking;
            }
            Some(combat::Progress::Paused) => {
                self.tracking = tracking;
            }
            Some(combat::Progress::DrawInterrupted) => {
                if self.settings.combat_auto_continue
                    && self.settings.combat_auto_mode != AutoMode::Off
                    && self.live_state == LiveState::CombatReady
                    && self.claim_turn_budget()
                {
                    self.due = Some(Instant::now() + Duration::from_millis(300));
                    self.stats_only = false;
                    self.live_state = LiveState::Waiting;
                }
            }
            _ => {}
        }
    }
    fn refresh_turn_briefing(&mut self, en: bool) {
        let (Some(frame), Some(anchor)) = (&self.current, &mut self.briefing_anchor) else {
            return;
        };
        let current_turn = &frame["combatTurn"];
        let now_int = current_turn["interruptions"].as_u64().unwrap_or(0);
        let local_draw = now_int > anchor.local_interruptions;
        if current_turn["ready"] == true {
            anchor.local_interruptions = now_int;
        }
        let advice = anchor.reconciled(frame, en, &self.strategy);
        let mut reason = advice
            .combat_plan
            .as_ref()
            .and_then(|p| p.briefing.as_ref())
            .and_then(|b| {
                triggers::classify(
                    &self.settings,
                    frame,
                    b,
                    anchor.had_priority_target,
                    anchor.baseline_incoming,
                    combat::analyze(frame, en).incoming_damage,
                    local_draw,
                )
            });
        let original = &anchor.request_frame["combatTurn"];
        if reason == Some(triggers::Reason::ChangedPlan)
            && !self.settings.auto_reanalyze_allies
            && current_turn["allyPlays"].as_u64().unwrap_or(0)
                > original["allyPlays"].as_u64().unwrap_or(0)
            && current_turn["plays"] == original["plays"]
        {
            reason = None;
        }
        self.advice = Some(advice);
        self.schedule_rebrief(reason);
    }

    /// Spend one automatic briefing from the current player turn's budget.
    fn claim_turn_budget(&mut self) -> bool {
        let Some(frame) = self.current.as_ref() else {
            return false;
        };
        self.turn_budget.claim(frame, self.settings.auto_turn_budget)
    }
    /// Queue an automatic re-brief once the board settles. Further board changes while one is
    /// queued push it back, so a burst of ally plays costs a single call.
    fn schedule_rebrief(&mut self, reason: Option<triggers::Reason>) {
        let Some(frame) = self.current.as_ref() else {
            return;
        };
        let delay = triggers::settle_delay(frame);
        let ready = frame["combatTurn"]["ready"] == true;
        if self.live_state == LiveState::Waiting {
            if !self.live_pending && self.due.is_some() && !self.stats_only {
                self.due = Some(Instant::now() + delay);
            }
            return;
        }
        let Some(reason) = reason else {
            return;
        };
        if !ready || !self.has_live_ai() || !self.claim_turn_budget() {
            return;
        }
        let delay = match reason {
            triggers::Reason::Draw => Duration::from_millis(300),
            _ => delay,
        };
        self.due = Some(Instant::now() + delay);
        self.stats_only = false;
        self.live_state = LiveState::Waiting;
    }
    /// Ask the analysis profile for the current combat's strategy if none is held or in flight.
    /// `automatic` requests also need an automatic combat mode; manual ones only need AI enabled.
    fn request_strategy(&mut self, automatic: bool) {
        let mode = self.settings.combat_auto_mode;
        if mode == AutoMode::Off
            || (automatic && !mode.automatic())
            || !self.settings.ai_enabled
            || !self.settings.auto_strategy
            || !self.strategy.needs_request()
        {
            return;
        }
        let (Some(frame), Some(key)) = (self.current.clone(), self.strategy.key().cloned()) else {
            return;
        };
        let Some(id) = self.settings.analysis().map(|p| p.id.clone()) else {
            return;
        };
        let Ok((profile, secret)) = self.credentials(&id) else {
            return;
        };
        if !self.strategy.claim(self.settings.auto_combat_budget) {
            return;
        }
        let submitted = self.strategy_queue.submit(StrategyJob {
            rev: self.strategy_rev.load(Ordering::Acquire),
            key,
            input: frame,
            profile,
            secret,
            en: self.settings.language == "en",
        });
        if !submitted {
            self.strategy.pending = false;
        }
    }
    /// Whether the analysis profile is still planning the current combat.
    pub fn strategy_pending(&self) -> bool {
        self.strategy.pending
    }
    fn has_live_ai(&self) -> bool {
        self.settings.ai_enabled
            && self
                .settings
                .profile(&self.settings.live_profile)
                .is_ok_and(|p| self.profile_has_key(p))
    }
    fn activate(&mut self, current: Value) {
        self.tracking = None;
        self.briefing_anchor = None;
        self.pending_combat_frame = None;
        self.shop_tracking = None;
        if self.map_tracking.as_ref().is_some_and(|mt| !mt.matches(&current)) {
            self.map_tracking = None;
        }
        self.rev.fetch_add(1, Ordering::Release);
        self.due = None;
        self.live_pending = false;
        self.advice = None;
        self.live_state = LiveState::Idle;
        let en = self.settings.language == "en";
        let screen = s(&current, "screen");
        let is_map = screen == "map";
        let is_decision = matches!(
            screen,
            "combat"
                | "reward"
                | "shop"
                | "map"
                | "event"
                | "ancient"
                | "rest"
                | "upgrade"
                | "selection"
        ) && !items(&current, "options").is_empty();
        let legal_options: Vec<_> = items(&current, "options")
            .iter()
            .filter(|o| decision::legal(o, &current["run"], screen))
            .collect();
        let can_choose = !legal_options.is_empty();
        let trivial_choice = match screen {
            "shop" => legal_options
                .iter()
                .all(|o| matches!(s(o, "kind"), "leave" | "pass")),
            "reward" => {
                legal_options.len() == 1
                    && (s(legal_options[0], "kind") == "skip"
                        || decision::model(legal_options[0]).eq_ignore_ascii_case("skip"))
            }
            "map" | "rest" | "event" | "ancient" | "upgrade" | "selection" => {
                legal_options.len() <= 1
            }
            _ => false,
        };
        let combat = screen == "combat";
        let turn = &current["combatTurn"];
        let in_combat_menu = !combat && current["inCombat"].as_bool().unwrap_or_else(|| {
            matches!(screen, "selection" | "reward" | "upgrade")
                && decision::number(&current["run"], "turn").is_some_and(|n| n > 0)
        });
        // Leaving combat completely cancels any in-flight strategy and clears cached combat strategy.
        if !combat && !Self::is_combat_pause(&current) && !in_combat_menu {
            if self.strategy.key().is_some() || self.strategy.pending || self.strategy.strategy.is_some() {
                self.strategy.reset();
                self.strategy_rev.fetch_add(1, Ordering::Release);
            }
            self.combat_auto_suppressed_turn = None;
        }
        let actionable = !combat
            || turn.is_null()
            || (turn["ready"] == true && turn["playerTurn"] == true);
        self.current = Some(current);
        if !self.settings.show_guide {
            return;
        }
        // Peeking at the map (IsTravelEnabled == false -> empty options): keep showing the tracked act route!
        if is_map && !is_decision {
            if let (Some(mt), Some(frame)) = (&self.map_tracking, &self.current) {
                self.advice = mt.preview_advice(frame, en, true);
            }
            return;
        }
        if !is_decision || self.offline || in_combat_menu {
            if is_map && self.offline {
                if let Some(frame) = &self.current {
                    self.advice = self
                        .map_tracking
                        .as_ref()
                        .and_then(|mt| mt.preview_advice(frame, en, true))
                        .or_else(|| local_map_preview(frame, en));
                }
            }
            return;
        }
        if !actionable || !can_choose || trivial_choice {
            if is_map && trivial_choice {
                if let Some(frame) = &self.current {
                    self.advice = self
                        .map_tracking
                        .as_ref()
                        .and_then(|mt| mt.preview_advice(frame, en, true))
                        .or_else(|| local_map_preview(frame, en));
                }
            }
            // Forced single-option screens carry statistics without needing an AI call.
            if trivial_choice && !combat {
                self.schedule_stats();
            }
            return;
        }
        if combat {
            let current_ref = self.current.as_ref().unwrap();
            let tactics = combat::analyze(current_ref, en);
            // Layer 1 local lethal is surfaced continuously via hud::combatTactics (0ms)
            // without hijacking the turn or blocking AI briefing / details.
            if !self.settings.ai_enabled {
                self.live_state = LiveState::NeedsSetup;
                self.schedule_stats();
            } else if self.settings.combat_auto_mode == AutoMode::Off {
                self.live_state = LiveState::Idle;
                self.schedule_stats();
            } else if self.has_live_ai() {
                let suppressed = self.combat_auto_suppressed_turn.is_some()
                    && self.combat_auto_suppressed_turn == Self::combat_turn_id(current_ref);
                let wants = !suppressed
                    && match self.settings.combat_auto_mode {
                        AutoMode::Always => true,
                        AutoMode::Danger => combat::is_dangerous_turn(current_ref, &tactics),
                        _ => false,
                    };
                if wants && self.claim_turn_budget() {
                    self.due = Some(Instant::now() + Duration::from_millis(350));
                    self.stats_only = false;
                    self.live_state = LiveState::Waiting;
                } else {
                    self.live_state = LiveState::CombatReady;
                    // Encounter statistics show before the player asks for a briefing.
                    self.schedule_stats();
                }
            } else {
                self.live_state = LiveState::NeedsSetup;
                self.schedule_stats();
            }
        } else if !self.settings.ai_enabled {
            self.live_state = LiveState::NeedsSetup;
            if is_map {
                if let Some(frame) = &self.current {
                    self.advice = self
                        .map_tracking
                        .as_ref()
                        .and_then(|mt| mt.preview_advice(frame, en, false))
                        .or_else(|| local_map_preview(frame, en));
                }
            }
            // Public statistics need no AI profile.
            self.schedule_stats();
        } else if let Some(cached) = self.current.clone().and_then(|c| self.cached_advice(&c)) {
            self.shop_tracking = self
                .current
                .as_ref()
                .and_then(|frame| ShopTracking::start(frame, &cached));
            if let Some(mt) = self
                .current
                .as_ref()
                .and_then(|frame| MapTracking::from_advice(frame, &cached))
            {
                self.map_tracking = Some(mt);
            }
            self.advice = Some(cached);
            self.live_state = LiveState::Idle;
        } else {
            if is_map {
                // Show 0ms carried-over tracked route or local DP routes immediately while waiting for AI.
                if let Some(frame) = &self.current {
                    self.advice = self
                        .map_tracking
                        .as_ref()
                        .and_then(|mt| mt.preview_advice(frame, en, false))
                        .or_else(|| local_map_preview(frame, en));
                }
            }
            self.due = Some(Instant::now() + Duration::from_millis(350));
            self.stats_only = false;
            self.live_state = LiveState::Waiting;
        }
    }
    fn schedule_stats(&mut self) {
        self.due = Some(Instant::now() + Duration::from_millis(350));
        self.stats_only = true;
    }
    pub fn request_combat(&mut self) {
        self.request_combat_with_focus(None, false);
    }
    pub fn request_combat_with_focus(&mut self, focus: Option<&str>, force: bool) {
        if let Some(f) = focus {
            self.combat_focus = combat::normalize_focus(f).to_owned();
        }
        let is_combat_turn = self.current.as_ref().is_some_and(|frame| {
            s(frame, "screen") == "combat" && frame["combatTurn"]["playerTurn"] != false
        });
        if !is_combat_turn
            || !self.has_live_ai()
            || self.settings.combat_auto_mode == AutoMode::Off
        {
            return;
        }
        self.combat_auto_suppressed_turn = None;
        self.request_strategy(false);
        let local_lethal = self
            .advice
            .as_ref()
            .and_then(|a| a.combat_plan.as_ref())
            .is_some_and(|p| p.is_local_lethal);
        let allowed = force
            || self.live_state == LiveState::CombatReady
            || matches!(self.live_state, LiveState::Failed(_))
            || local_lethal;
        if !allowed {
            return;
        }
        if force && (self.live_state == LiveState::Waiting || self.live_pending) {
            self.rev.fetch_add(1, Ordering::Release);
            self.live_pending = false;
        }
        self.tracking = None;
        self.due = Some(Instant::now());
        self.stats_only = false;
        self.live_state = LiveState::Waiting;
    }
    pub fn cancel_combat(&mut self) {
        if self.live_state != LiveState::Waiting && !self.live_pending {
            return;
        }
        self.rev.fetch_add(1, Ordering::Release);
        self.due = None;
        self.live_pending = false;
        self.pending_combat_frame = None;
        let en = self.settings.language == "en";
        if let (Some(anchor), Some(frame)) = (&self.briefing_anchor, &self.current) {
            if anchor.matches(frame) {
                self.advice = Some(anchor.reconciled(frame, en, &self.strategy));
                self.live_state = LiveState::Idle;
                return;
            }
        }
        if self
            .current
            .as_ref()
            .is_some_and(|f| s(f, "screen") == "combat" && f["combatTurn"]["playerTurn"] != false)
        {
            self.combat_auto_suppressed_turn =
                self.current.as_ref().and_then(Self::combat_turn_id);
            self.live_state = if self.has_live_ai() {
                LiveState::CombatReady
            } else {
                LiveState::NeedsSetup
            };
        } else {
            self.live_state = LiveState::Idle;
        }
    }
    pub fn retry_live(&mut self) {
        if matches!(self.live_state, LiveState::Failed(_)) {
            if let Some(current) = self.current.take() {
                self.combat_auto_suppressed_turn = None;
                self.activate(current);
                self.request_combat();
            }
        }
    }
    pub fn busy(&self) -> bool {
        self.due.is_some() || self.live_pending || self.strategy.pending || self.extra_jobs > 0
    }
    pub fn poll(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            self.handle(event);
        }
        let now = Instant::now();
        if self.due.is_some_and(|due| now >= due) {
            if !self.stats_only && self.current.as_ref().is_some_and(|frame|
                s(frame, "screen") == "combat" && frame["combatTurn"]["ready"] == false) {
                return;
            }
            self.due = None;
            let Some(input) = self.current.as_ref() else {
                return;
            };
            if self.offline {
                if self.settings.tier_display != TierDisplayMode::CodexOnly {
                    if let Some(pack) = &self.active_pack_cache {
                        let stats = remote::custom_only_stats(input, pack);
                        if !stats.is_null() {
                            if let Some(preview) =
                                remote::preview(input, &stats, self.settings.language == "en")
                            {
                                if self.advice.is_none() {
                                    self.advice = Some(preview);
                                }
                            }
                        }
                    }
                }
                return;
            }
            let combat = s(input, "screen") == "combat";
            // Combat turns need the fast realtime profile; other decisions may go to analysis,
            // falling back to realtime when the analysis profile cannot be used.
            let profile = if self.settings.ai_enabled && !self.stats_only {
                let routed = if combat {
                    &self.settings.live_profile
                } else {
                    self.settings.decision_profile_id()
                };
                self.credentials(routed)
                    .or_else(|_| self.credentials(&self.settings.live_profile))
                    .ok()
            } else {
                None
            };
            if profile.is_none() && !self.stats_only {
                self.live_state = LiveState::NeedsSetup;
                if s(input, "screen") == "combat" {
                    return;
                }
            }
            let model = profile.is_some();
            if model && s(input, "screen") == "combat" {
                self.pending_combat_frame = Some(input.clone());
            }
            self.live_pending = self.queue.submit(LiveJob {
                rev: self.rev.load(Ordering::Acquire),
                input: input.clone(),
                profile,
                codex_key: self.codex_request_key("").ok().flatten(),
                codex_bracket: self.settings.codex_bracket,
                tier_display: self.settings.tier_display,
                custom_pack: self.active_pack_cache.clone(),
                combat_focus: self.combat_focus.clone(),
                strategy: combat.then(|| self.strategy.strategy.clone()).flatten(),
                en: self.settings.language == "en",
            });
            if !self.live_pending && model {
                self.live_state = LiveState::Failed("AI worker unavailable".into());
            }
        }
    }
    fn handle(&mut self, event: Event) {
        let current_rev = self.rev.load(Ordering::Acquire);
        match event {
            Event::Live(r, result) if r == current_rev => {
                self.live_pending = false;
                let request_frame = self.pending_combat_frame.take();
                match result {
                    Ok(a) => {
                        self.live_state = LiveState::Idle;
                        let en = self.settings.language == "en";
                        if let Some(frame) = self.current.clone() {
                            if let Some(original) = &request_frame {
                                if original != &frame && !combat::same_combat_turn(original, &frame) { return; }
                            }
                            self.store_cache(&frame, &a);
                            if let Some(anchor) = BriefingAnchor::start(request_frame.as_ref().unwrap_or(&frame), &a) {
                                self.briefing_anchor = Some(anchor);
                                self.tracking = None;
                                self.refresh_turn_briefing(en);
                                return;
                            }
                            self.tracking = combat::Tracking::start(&frame, &a);
                            self.shop_tracking = ShopTracking::start(&frame, &a);
                            if let Some(mt) = MapTracking::from_advice(&frame, &a) {
                                self.map_tracking = Some(mt);
                            }
                        }
                        self.advice = Some(a);
                    }
                    Err(e) => {
                        // Keep the statistics preview (or existing briefing) on failure.
                        if let (Some(anchor), Some(frame)) = (&self.briefing_anchor, &self.current)
                        {
                            if anchor.matches(frame) {
                                self.advice = Some(
                                    anchor.reconciled(
                                        frame,
                                        self.settings.language == "en",
                                        &self.strategy,
                                    ),
                                );
                                self.live_state = LiveState::Failed(e);
                                return;
                            }
                        }
                        self.combat_auto_suppressed_turn =
                            self.current.as_ref().and_then(Self::combat_turn_id);
                        self.advice = self.advice.take().filter(|a| a.choice.is_none() && a.combat_plan.is_none());
                        self.live_state = LiveState::Failed(e);
                    }
                }
            }
            Event::Strategy(r, key, result) => {
                if r != self.strategy_rev.load(Ordering::Acquire) {
                    return;
                }
                if let Err(e) = &result {
                    self.status = e.clone();
                }
                if !self.strategy.accept(&key, result) {
                    return;
                }
                let en = self.settings.language == "en";
                if let (Some(anchor), Some(frame)) = (&self.briefing_anchor, &self.current) {
                    if anchor.matches(frame) {
                        self.advice = Some(anchor.reconciled(frame, en, &self.strategy));
                    }
                }
            }
            Event::Stats(r, preview, last) if r == current_rev => {
                // A model request queued meanwhile for this scene keeps the worker busy.
                if last && self.live_state != LiveState::Waiting {
                    self.live_pending = false;
                }
                if self.advice.is_none() {
                    self.advice = preview;
                } else if let Some(mut stats_preview) = preview {
                    // Enrich a 0ms local map preview with Codex stats/risks while keeping any tracked route.
                    if let Some(existing) = self.advice.as_mut() {
                        if existing.choice.is_none() && existing.meta.is_none() {
                            if stats_preview.routes.is_empty() {
                                stats_preview.routes = existing.routes.clone();
                            }
                            *existing = stats_preview;
                        } else if existing.meta.is_none() && stats_preview.meta.is_some() {
                            existing.meta = stats_preview.meta;
                        }
                    }
                }
            }
            Event::Models(version, result) => {
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                if self.models_version == version {
                    match result {
                        Ok(m) => {
                            self.models = m;
                            let msg = format!(
                                "{} {}",
                                self.models.len(),
                                tr(self.settings.language == "en", "개 모델", "models")
                            );
                            self.status = msg.clone();
                            self.profile_connection = ProfileConnection::Finished(Ok(msg));
                        }
                        Err(e) => {
                            self.status = e.clone();
                            self.profile_connection = ProfileConnection::Finished(Err(e));
                        }
                    }
                }
            }
            Event::Test(version, result) => {
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                if self.test_version == version {
                    match result {
                        Ok(()) => {
                            let msg: String = tr(
                                self.settings.language == "en",
                                "연결 성공",
                                "Connected",
                            )
                            .into();
                            self.status = msg.clone();
                            self.profile_connection = ProfileConnection::Finished(Ok(msg));
                        }
                        Err(e) => {
                            self.status = e.clone();
                            self.profile_connection = ProfileConnection::Finished(Err(e));
                        }
                    }
                }
            }
            Event::CodexTest(version, result) => {
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                if self.codex_test_version == version {
                    self.codex_connection = CodexConnection::Finished(result);
                }
            }
            Event::TierImport(version, result) => {
                self.extra_jobs = self.extra_jobs.saturating_sub(1);
                if self.tier_import_version == version {
                    let en = self.settings.language == "en";
                    self.tier_import = TierImportState::Finished(match result {
                        Ok((pack, report)) => match self.persist_and_activate_pack(pack) {
                            Ok(summary) => {
                                let mut msg = if en {
                                    format!("Loaded '{}' ({} cards matched)", summary.name, report.matched)
                                } else {
                                    format!("'{}' 불러옴 ({}장 매칭)", summary.name, report.matched)
                                };
                                if !report.unmatched.is_empty() {
                                    msg.push_str(&if en {
                                        format!(" · {} unmatched", report.unmatched.len())
                                    } else {
                                        format!(" · 미인식 {}건", report.unmatched.len())
                                    });
                                }
                                Ok(msg)
                            }
                            Err(e) => Err(e),
                        },
                        Err(e) => Err(e),
                    });
                }
            }
            _ => {}
        }
    }
    fn credentials(&self, id: &str) -> Result<(Profile, String), String> {
        if self.offline {
            return Err("Network is disabled in replay".into());
        }
        let p = self.settings.profile(id)?.clone();
        let key = settings::read_key(&self.dir, &p)?;
        if key.is_empty() {
            return Err("API key unavailable".into());
        }
        Ok((p, key))
    }
    pub fn clear_profile_test(&mut self) {
        self.test_version += 1;
        self.models_version += 1;
        self.profile_connection = ProfileConnection::Idle;
    }
    fn draft_credentials(&self, p: &Profile, entered: &str) -> Result<(Profile, String), String> {
        if self.offline {
            return Err("Network is disabled in replay".into());
        }
        p.validate()?;
        let key = if entered.trim().is_empty() {
            settings::read_key(&self.dir, p)?
        } else {
            entered.trim().to_owned()
        };
        if !settings::valid_key_format(&key) {
            return Err("Invalid API key".into());
        }
        Ok((p.clone(), key))
    }
    pub fn test_draft(&mut self, draft: &Profile, entered: &str) -> Result<(), String> {
        self.status.clear();
        let (p, key) = match self.draft_credentials(draft, entered) {
            Ok(creds) => creds,
            Err(err) => {
                self.profile_connection = ProfileConnection::Finished(Err(err.clone()));
                return Err(err);
            }
        };
        let tx = self.tx.clone();
        self.test_version += 1;
        let version = self.test_version;
        self.extra_jobs += 1;
        self.profile_connection = ProfileConnection::Testing;
        thread::spawn(move || {
            let r = remote::client().and_then(|h| remote::test(&h, &p, &key));
            let _ = tx.send(Event::Test(version, r));
        });
        Ok(())
    }
    pub fn list_draft(&mut self, draft: &Profile, entered: &str) -> Result<(), String> {
        self.status.clear();
        let (p, key) = match self.draft_credentials(draft, entered) {
            Ok(creds) => creds,
            Err(err) => {
                self.profile_connection = ProfileConnection::Finished(Err(err.clone()));
                return Err(err);
            }
        };
        let tx = self.tx.clone();
        self.models_version += 1;
        let version = self.models_version;
        self.extra_jobs += 1;
        self.models.clear();
        self.profile_connection = ProfileConnection::FetchingModels;
        thread::spawn(move || {
            let r = remote::client().and_then(|h| remote::models(&h, &p, &key));
            let _ = tx.send(Event::Models(version, r));
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn live_scene_with_ai_disabled_does_not_create_a_history_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.update(&reward_frame("v0.111.1"));
        coach.poll();
        assert_eq!(coach.live_state, LiveState::NeedsSetup);
        assert!(coach.advice.is_none());
        // Public statistics are still scheduled without an AI profile.
        assert!(coach.busy());
        drop(coach);
        assert!(!dir.path().join("native-history-v1.json").exists());
    }

    #[test]
    fn statistics_preview_shows_before_the_model_and_survives_its_failure() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        let input = json!({"screen":"ancient","options":[
            {"key":"boots","id":"boots","name":"Boots","kind":"event"},
            {"key":"oyster","id":"oyster","name":"Oyster","kind":"event"},
            {"key":"","name":"Unkeyed"}]});
        let stats = json!({"boots":{"rate":25.0,"winPct":18.2,"lift":-5.5,"count":4,"liftSample":7805},
            "_meta":{"appliedScope":"solo"}});
        let early = remote::preview(&input, &stats, false).unwrap();
        assert_eq!(early.choice, None);
        assert_eq!(early.insights.len(), 1);
        assert_eq!(early.insights[0].lift_sample, Some(7805));
        assert_eq!(early.meta.as_ref().unwrap().applied_scope, "solo");
        assert!(remote::preview(&input, &json!({}), false).is_none());

        let rev = coach.rev.load(Ordering::Acquire);
        coach.live_state = LiveState::Waiting;
        coach.live_pending = true;
        coach.handle(Event::Stats(rev + 1, Some(early.clone()), false));
        assert!(coach.advice.is_none(), "an obsolete scene's statistics are ignored");
        coach.handle(Event::Stats(rev, Some(early.clone()), false));
        assert_eq!(coach.advice.as_ref().unwrap().insights.len(), 1);
        assert!(coach.live_pending, "the model reply is still pending");
        assert_eq!(coach.live_state, LiveState::Waiting);

        coach.handle(Event::Live(rev, Err("timeout".into())));
        assert!(matches!(coach.live_state, LiveState::Failed(_)));
        assert_eq!(coach.advice.as_ref().unwrap().insights.len(), 1);

        let picked = Advice { choice: Some("oyster".into()), ..early.clone() };
        coach.advice = None;
        coach.handle(Event::Live(rev, Ok(picked)));
        coach.handle(Event::Stats(rev, Some(early), true));
        assert_eq!(coach.advice.as_ref().unwrap().choice.as_deref(), Some("oyster"));
        assert!(!coach.live_pending);
    }

    #[test]
    fn obsolete_review_data_does_not_block_existing_settings() {
        let dir = tempfile::tempdir().unwrap();
        let mut saved = serde_json::to_value(Settings::default()).unwrap();
        saved["language"] = json!("en");
        saved["review_profile"] = json!("retired");
        std::fs::write(dir.path().join(PREFS), saved.to_string()).unwrap();
        let archive = dir.path().join("native-history-v1.json");
        std::fs::write(&archive, b"old unreadable archive").unwrap();

        let mut coach = Coach::open(dir.path().to_owned());
        assert_eq!(coach.settings.language, "en");
        coach
            .apply_settings(coach.settings.clone(), "default", None)
            .unwrap();
        drop(coach);
        assert_eq!(std::fs::read(archive).unwrap(), b"old unreadable archive");
    }

    #[test]
    fn legacy_import_recovers_settings_independently_of_decision_records() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = tempfile::tempdir().unwrap();
        std::fs::write(
            legacy.path().join("config.json"),
            br#"{"sts2.coachLanguage":"en"}"#,
        )
        .unwrap();
        std::fs::write(legacy.path().join("spiresmith-rewards.json"), b"incomplete").unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.import_legacy(legacy.path()).unwrap();
        assert_eq!(coach.settings.language, "en");
        drop(coach);
        assert_eq!(Coach::open(dir.path().to_owned()).settings.language, "en");
        assert!(!dir.path().join("native-history-v1.json").exists());
    }

    #[test]
    fn legacy_import_migrates_native_spiresmith_settings_and_keys() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = tempfile::tempdir().unwrap();
        let mut old = Settings::default();
        old.language = "en".into();
        old.ai_enabled = true;
        std::fs::write(
            legacy.path().join(PREFS),
            serde_json::to_vec_pretty(&old).unwrap(),
        )
        .unwrap();
        let old_keys = legacy.path().join("spiresmith-keys");
        std::fs::create_dir_all(&old_keys).unwrap();
        let live_key_name = old.profile(&old.live_profile).unwrap().key_name().to_owned();
        std::fs::write(old_keys.join(format!("{live_key_name}.txt")), b"sk-old-profile-key").unwrap();
        std::fs::write(old_keys.join("spire-codex.txt"), b"sk-codex-old-key").unwrap();

        let mut coach = Coach::open(dir.path().to_owned());
        coach.import_legacy(legacy.path()).unwrap();

        assert_eq!(coach.settings.language, "en");
        assert!(coach.settings.ai_enabled);
        assert_eq!(
            settings::optional_key(dir.path(), coach.settings.profile(&coach.settings.live_profile).unwrap())
                .unwrap()
                .as_deref(),
            Some("sk-old-profile-key")
        );
        assert_eq!(
            settings::optional_codex_key(dir.path()).unwrap().as_deref(),
            Some("sk-codex-old-key")
        );
        assert!(dir.path().join("spirepilot-keys/spire-codex.txt").is_file());
    }

    fn spawn_mock(
        handler: impl Fn(&str, &str, &str, &str) -> (u16, &'static str, String) + Send + Sync + 'static,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handler = Arc::new(handler);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let h = handler.clone();
                thread::spawn(move || {
                    let mut stream = stream;
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut reader = BufReader::new(&stream);
                    let mut head = String::new();
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        if line.trim_end().is_empty() {
                            break;
                        }
                        head.push_str(&line);
                    }
                    let size = head
                        .lines()
                        .filter_map(|l| l.split_once(':'))
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                        .and_then(|(_, n)| n.trim().parse().ok())
                        .unwrap_or(0);
                    let mut bytes = vec![0; size];
                    if reader.read_exact(&mut bytes).is_err() {
                        return;
                    }
                    let body = String::from_utf8_lossy(&bytes);
                    let mut lines = head.lines();
                    let first = lines.next().unwrap_or("");
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let target = parts.next().unwrap_or("/");
                    let (status, extra_headers, resp_body) = h(method, target, &head, &body);
                    let reason = match status {
                        200 => "OK",
                        400 => "Bad Request",
                        401 => "Unauthorized",
                        429 => "Too Many Requests",
                        _ => "Error",
                    };
                    let reply = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra_headers}Connection: close\r\n\r\n{resp_body}",
                        resp_body.len()
                    );
                    let _ = stream.write_all(reply.as_bytes());
                });
            }
        });
        format!("http://127.0.0.1:{}/api", addr.port())
    }

    fn model_reply(pick: &str, target: &str, refs: &[&str]) -> Value {
        let ratings: Vec<_> = refs
            .iter()
            .map(|r| json!({"ref":r,"reason":"Comparison"}))
            .collect();
        json!({"pick":pick,"reason":"Model reasoning","target":target,"ratings":ratings,
            "bundle":[], "alternativeBundle":[]})
    }

    fn reward_reply(pick: &str, alternative: &str, refs: &[&str]) -> Value {
        let mut reply = model_reply(pick, "", refs);
        reply["alternative"] = json!(alternative);
        for rating in reply["ratings"].as_array_mut().unwrap() {
            rating["betterWhen"] = json!(format!("Condition for {}", s(rating, "ref")));
        }
        reply
    }

    #[test]
    fn reward_uses_the_current_deck_and_preserves_conditional_comparisons() {
        let options = json!([
            {"key":"offer","kind":"card","name":"Offer","description":"Draw when a trigger fires."},
            {"key":"pass","kind":"skip","name":"Skip"}
        ]);
        let base = spawn_mock(|_, _, _, raw| {
            let body: Value = serde_json::from_str(raw).unwrap();
            let input: Value = serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
            let game = &input["game"];
            let schema = &body["output_config"]["format"]["schema"];
            assert_eq!(
                schema["properties"]["alternative"]["enum"],
                json!(["offer", "pass", ""])
            );
            assert!(items(&schema["properties"]["ratings"]["items"], "required")
                .contains(&json!("betterWhen")));
            assert_eq!(
                items(game, "options")[0]["description"],
                "Draw when a trigger fires."
            );
            let has_trigger = !items(&game["run"], "deck").is_empty();
            let reply = if has_trigger {
                reward_reply("offer", "pass", &["pass", "offer"])
            } else {
                reward_reply("uncertain", "", &["pass", "offer"])
            };
            (200, "", anthropic_response(&reply))
        });
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((base, Duration::from_secs(2)));
        for (deck, expected) in [
            (json!([]), None),
            (
                json!([{"description":"Repeat the trigger."}]),
                Some("offer"),
            ),
        ] {
            let frame = decision::semantic(
                &json!({"screen":"reward","run":{"deck":deck},"options":options}),
            );
            let advice = remote::advise(
                &http,
                &Profile::default(),
                "mock",
                &frame,
                &Value::Null,
                true,
                &|| true,
            )
            .unwrap();
            assert_eq!(advice.choice.as_deref(), expected);
            let saved = serde_json::to_value(&advice).unwrap();
            assert_eq!(saved["insights"][0]["key"], "pass");
            assert_eq!(saved["insights"][0]["better_when"], "Condition for pass");
            assert_eq!(serde_json::from_value::<Advice>(saved).unwrap(), advice);
        }
    }

    #[test]
    fn map_advice_compares_full_routes_with_the_players_run() {
        let frame = json!({
            "screen":"map", "run":{"hp":32, "maxHp":70, "gold":115,
                "deck":[{"id":"DEFEND"}], "potions":[{"id":"BLOCK"}], "relics":[{"id":"ANCHOR"}]},
            "map":{"current":{"col":1,"row":2}, "nodes":[
                {"col":0,"row":3,"kind":"Monster","children":[[1,4]]},
                {"col":2,"row":3,"kind":"Monster","children":[[2,4]]},
                {"col":1,"row":4,"kind":"Shop","children":[[1,5]]},
                {"col":2,"row":4,"kind":"RestSite","children":[[1,5]]},
                {"col":1,"row":5,"kind":"Boss","children":[]}]},
            "options":[{"key":"0,3","col":0,"row":3,"name":"Monster"},
                       {"key":"2,3","col":2,"row":3,"name":"Monster"}]
        });
        let expected_run = frame["run"].clone();
        let base = spawn_mock(move |_, _, _, body| {
            let body: Value = serde_json::from_str(body).unwrap();
            let input: Value = serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
            assert_eq!(input["game"]["run"], expected_run);
            let nodes = &input["game"]["map"]["nodes"];
            assert_eq!(nodes["2,3"]["next"], json!(["2,4"]));
            assert_eq!(nodes["2,4"]["kind"], "RestSite");
            assert_eq!(nodes["1,5"]["next"], json!([]));
            let analysis = &input["game"]["map"]["analysis"];
            assert_eq!(analysis["2,3"]["beforeFirstRest"]["canReachRest"], true);
            assert_eq!(analysis["2,3"]["beforeFirstRest"]["minCombats"], 1);
            assert_eq!(analysis["0,3"]["beforeFirstRest"]["canReachRest"], false);
            assert_eq!(
                analysis["2,3"]["referencePaths"][0]["path"],
                json!(["2,3", "2,4", "1,5"])
            );
            let rating =
                &body["output_config"]["format"]["schema"]["properties"]["ratings"]["items"];
            assert!(rating["required"]
                .as_array()
                .unwrap()
                .contains(&json!("path")));
            let mut reply = model_reply("2,3", "", &["0,3", "2,3"]);
            reply["ratings"][0]["path"] = json!(["0,3", "1,4", "1,5"]);
            reply["ratings"][1]["path"] = json!(["2,3", "2,4", "1,5"]);
            (200, "", anthropic_response(&reply))
        });
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((base, Duration::from_secs(2)));
        let advice = remote::advise(
            &http,
            &Profile::default(),
            "mock",
            &decision::semantic(&frame),
            &Value::Null,
            false,
            &|| true,
        )
        .unwrap();
        assert_eq!(advice.choice.as_deref(), Some("2,3"));
        assert_eq!(advice.routes.len(), 2);
        let route = advice
            .routes
            .iter()
            .find(|r| r.option_key == "2,3")
            .unwrap();
        assert_eq!(route.nodes, [(2, 3), (2, 4), (1, 5)]);
        assert_eq!(route.name, "전투 → 휴식 → 보스");
    }

    #[test]
    fn combat_changes_never_schedule_automatic_inference() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.settings.ai_enabled = true;
        let mut frame = json!({"screen":"combat","run":{"turn":1,"energy":3},
            "options":[{"key":"a","kind":"card","enabled":true}]});
        for energy in [3, 2, 1] {
            frame["run"]["energy"] = json!(energy);
            coach.update(&frame);
            // Only encounter statistics are scheduled; the model waits for a request.
            assert!(coach.due.is_none() || coach.stats_only);
            assert!(!coach.live_pending);
        }
    }

    fn anthropic_response(reply: &Value) -> String {
        json!({"stop_reason":"end_turn","content":[{"type":"text","text":reply.to_string()}]})
            .to_string()
    }

    #[test]
    fn a_flagged_combat_prompt_is_retried_once_without_display_names() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = calls.clone();
        let base = spawn_mock(move |_, _, _, raw| {
            let body: Value = serde_json::from_str(raw).unwrap();
            let input: Value = serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
            if seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                assert_eq!(input["game"]["options"][0]["name"], "목 조르기");
                let flagged = json!({"error":{"message":"Invalid prompt: your prompt was flagged as potentially violating our usage policy."}});
                return (400, "", flagged.to_string());
            }
            let game = input["game"].to_string();
            assert!(!game.contains("목 조르기") && !game.contains("시체 민달팽이"));
            assert_eq!(input["game"]["options"][0]["ref"], "hand:1:STRANGLE");
            assert!(s(&body["system"][0], "text").contains("Display names were removed"));
            (200, "", anthropic_response(&json!({"line":"ok"})))
        });
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((base, Duration::from_secs(2)));
        let input = json!({"game":{"screen":"combat",
            "enemies":[{"id":"e:1","name":"시체 민달팽이","hp":20}],
            "options":[{"ref":"hand:1:STRANGLE","id":"STRANGLE","name":"목 조르기","description":"피해를 8 줍니다."}]}});
        let schema = json!({"type":"object","properties":{"line":{"type":"string"}},"required":["line"],"additionalProperties":false});
        let reply = remote::generate_combat(&http, &Profile::default(), "mock", "Coach.", &input, &schema, &|| true)
            .unwrap();
        assert_eq!(reply["line"], "ok");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    fn finish_live(coach: &mut Coach) {
        if let Some(due) = &mut coach.due {
            *due = Instant::now();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        coach.poll();
        while coach.live_pending {
            assert!(Instant::now() < deadline, "live worker did not finish");
            thread::sleep(Duration::from_millis(5));
            coach.poll();
        }
    }

    #[test]
    fn one_manual_request_covers_three_plays_and_no_passive_frame_calls_the_model() {
        use super::combat::tests::{frame, play, reply};
        let calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let base = spawn_mock(move |_, path, _, body| {
            assert_eq!(path, "/api/model");
            count.fetch_add(1, Ordering::SeqCst);
            let body: Value = serde_json::from_str(body).unwrap();
            let input: Value = serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
            assert_eq!(items(&input["game"], "options").len(), 4);
            assert!(input["game"]["combatTurn"].is_null());
            (200, "", anthropic_response(&reply()))
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.queue = worker(coach.rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
            (remote::Codex::with_base_url(base), Ok(http))
        });
        let profile = coach.settings.profile(&coach.settings.live_profile).unwrap().clone();
        settings::write_key(&coach.dir, &profile, "test-key").unwrap();
        coach.settings.ai_enabled = true;
        coach.settings.combat_auto_mode = AutoMode::Manual;
        let mut f = frame();
        f["combatTurn"]["playerTurn"] = json!(false);
        coach.update(&f);
        coach.request_combat();
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::Idle);
        f["combatTurn"]["playerTurn"] = json!(true);
        coach.update(&f);
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::CombatReady);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        coach.request_combat();
        coach.request_combat();
        finish_live(&mut coach);
        for (key, target) in [("hand:a", ""), ("hand:c", "slug:2"), ("hand:b", "slug:1")] {
            let advice = coach.advice.as_ref().expect("current plan");
            assert_eq!(advice.choice.as_deref(), Some(key));
            assert_eq!(advice.combat_target().unwrap_or(""), target);
            coach.request_combat();
            play(&mut f, key, target);
            coach.update(&f);
            finish_live(&mut coach);
        }
        assert!(coach.advice.is_none());
        f["inCombat"] = json!(true);
        f["screen"] = json!("selection");
        coach.update(&f);
        finish_live(&mut coach);
        assert!(coach.advice.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn only_current_model_replies_become_live_advice() {
        let calls = Arc::new(AtomicU64::new(0));
        let stats_calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let stats_count = stats_calls.clone();
        let base = spawn_mock(move |_, path, _, body| {
            if path != "/api/model" {
                stats_count.fetch_add(1, Ordering::SeqCst);
                return (429, "Retry-After: 60\r\n", "{}".into());
            }
            let body: Value = serde_json::from_str(body).unwrap();
            let data: Value = serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
            let legal = items(&data["game"], "options");
            assert_eq!(legal.len(), 1);
            assert_eq!(legal[0]["ref"], "strike");
            let call = count.fetch_add(1, Ordering::SeqCst);
            let reply = match call {
                0 => reward_reply("strike", "", &["strike"]),
                1 => reward_reply("uncertain", "", &["strike"]),
                _ => return (401, "", "{}".into()),
            };
            (200, "", anthropic_response(&reply))
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.queue = worker(coach.rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
            (remote::Codex::with_base_url(base), Ok(http))
        });
        let mut frame = json!({"screen":"reward", "run":{"character":"IRONCLAD","energy":1},
            "enemies":[{"id":"enemy:2","name":"Slug"}],
            "options":[{"id":"strike","kind":"card","cost":1,"target":"AnyEnemy","targets":["enemy:2"]},
                       {"id":"expensive","kind":"card","cost":3,"enabled":false}]});
        coach.update(&frame);
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::NeedsSetup);
        coach.settings.ai_enabled = true;
        coach.refresh();
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::NeedsSetup);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        // Without a usable AI profile the scene still fetches public statistics, never the model.
        let public_only = stats_calls.load(Ordering::SeqCst);
        assert!(public_only > 0);
        let profile = coach
            .settings
            .profile(&coach.settings.live_profile)
            .unwrap()
            .clone();
        settings::write_key(&coach.dir, &profile, "mock-key").unwrap();
        coach.set_offline(true);
        finish_live(&mut coach);
        assert!(coach.advice.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(stats_calls.load(Ordering::SeqCst), public_only);

        coach.set_offline(false);
        assert_eq!(coach.live_state, LiveState::Waiting);
        finish_live(&mut coach);
        let accepted = coach.advice.clone().unwrap();
        assert_eq!(accepted.choice.as_deref(), Some("strike"));
        let old_rev = coach.rev.load(Ordering::Acquire);
        frame["turn"] = json!(2);
        coach.update(&frame);
        coach.handle(Event::Live(old_rev, Ok(accepted.clone())));
        assert!(coach.advice.is_none());
        finish_live(&mut coach);
        let abstention = coach.advice.as_ref().unwrap();
        assert!(abstention.choice.is_none());
        assert_eq!(abstention.detail, "Model reasoning");
        frame["turn"] = json!(3);
        coach.update(&frame);
        finish_live(&mut coach);
        assert!(matches!(&coach.live_state, LiveState::Failed(e) if e == "HTTP 401"));
        // A failed model keeps only the statistics preview, never a stale pick.
        assert!(coach.advice.as_ref().is_none_or(|a| a.choice.is_none() && a.detail.is_empty()));
        let old_rev = coach.rev.load(Ordering::Acquire);
        let mut disabled = coach.settings.clone();
        disabled.ai_enabled = false;
        coach.apply_settings(disabled, &profile.id, None).unwrap();
        coach.handle(Event::Live(old_rev, Ok(accepted)));
        finish_live(&mut coach);
        assert!(coach.advice.as_ref().is_none_or(|a| a.choice.is_none() && a.detail.is_empty()));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn model_validation_rejects_invalid_targets_bundles_and_incomplete_replies() {
        let combat = json!({"screen":"combat","run":{"energy":2},"options":[
            {"id":"attack","target":"AnyEnemy","targets":["enemy:1"]}]});
        let shop = json!({"screen":"shop","run":{"gold":10},"options":[
            {"id":"a","kind":"card","cost":8},{"id":"b","kind":"card","cost":8}]});
        let mut over_budget = model_reply("a", "", &["a", "b"]);
        let reward = json!({"screen":"reward","options":[{"id":"a"},{"id":"b"}]});
        let mut missing_condition = reward_reply("a", "b", &["a", "b"]);
        missing_condition["ratings"][0]["betterWhen"] = json!("   ");
        over_budget["bundle"] = json!(["a", "b"]);
        let mut incomplete = model_reply("uncertain", "", &["attack"]);
        incomplete.as_object_mut().unwrap().remove("bundle");
        for (frame, reply, expected) in [
            (
                &combat,
                json!({"steps":[{"ref":"attack","target":"enemy:2"}],"reason":"attack"}),
                "Target no longer available",
            ),
            (&shop, incomplete, "Invalid model advice format"),
            (&shop, over_budget, "Invalid purchase budget"),
            (&reward, reward_reply("a", "a", &["a","b"]), "Invalid reward alternative"),
            (&reward, reward_reply("uncertain", "b", &["a","b"]), "Invalid reward alternative"),
            (&reward, reward_reply("a", "b", &["a"]), "Missing option comparison"),
            (&reward, missing_condition, "Invalid reward condition"),
        ] {
            let base = spawn_mock(move |_, _, _, _| (200, "", anthropic_response(&reply)));
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((base, Duration::from_secs(2)));
            let result = remote::advise(
                &http,
                &Profile::default(),
                "mock",
                frame,
                &Value::Null,
                true,
                &|| true,
            );
            assert_eq!(result.unwrap_err(), expected);
        }
        let base = spawn_mock(|_, _, _, _| {
            thread::sleep(Duration::from_millis(300));
            (200, "", "{}".into())
        });
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((base, Duration::from_millis(50)));
        assert_eq!(
            remote::advise(
                &http,
                &Profile::default(),
                "mock",
                &combat,
                &Value::Null,
                true,
                &|| true
            )
            .unwrap_err(),
            "Request timed out"
        );
    }

    fn reward_frame(version: &str) -> Value {
        json!({
            "protocol": 1,
            "gameVersion": version,
            "session": "live-test",
            "connected": true,
            "screen": "reward",
            "run": {
                "character": "IRONCLAD",
                "players": 1,
                "floor": 4,
                "act": 1,
                "hp": 75,
                "maxHp": 80,
                "gold": 134,
                "deck": [
                    {"id": "STRIKE_IRONCLAD", "modelId": "STRIKE_IRONCLAD", "kind": "card", "name": "타격", "rarity": "Basic"},
                    {"id": "DARK_EMBRACE", "modelId": "DARK_EMBRACE", "kind": "card", "name": "어둠의 포옹", "rarity": "Rare"}
                ],
                "relics": [
                    {"id": "BURNING_BLOOD", "modelId": "BURNING_BLOOD", "kind": "relic", "name": "불타는 혈액"}
                ],
                "potions": []
            },
            "options": [
                {"id": "BODY_SLAM", "modelId": "BODY_SLAM", "kind": "card", "name": "몸통 박치기", "enabled": true, "cost": 1, "key": "reward:0:BODY_SLAM"},
                {"id": "ASHEN_STRIKE", "modelId": "ASHEN_STRIKE", "kind": "card", "name": "잿빛 타격", "enabled": true, "cost": 1, "key": "reward:1:ASHEN_STRIKE"},
                {"id": "IRON_WAVE", "modelId": "IRON_WAVE", "kind": "card", "name": "철의 파동", "enabled": true, "cost": 1, "key": "reward:2:IRON_WAVE"},
                {"id": "SKIP", "kind": "skip", "name": "넘기기", "enabled": true, "key": "reward:3:SKIP"}
            ],
            "enemies": [],
            "map": {},
            "seq": 1
        })
    }

    #[test]
    fn reward_combines_pick_coach_draft_advice_and_metrics_with_key_header() {
        let saw_key = Arc::new(AtomicBool::new(false));
        let saw_deck_field = Arc::new(AtomicBool::new(false));
        let model_calls = Arc::new(AtomicU64::new(0));
        let calls = model_calls.clone();
        let sk = saw_key.clone();
        let sd = saw_deck_field.clone();
        let base = spawn_mock(move |method, target, head, body| {
            if target == "/api/model" {
                calls.fetch_add(1, Ordering::SeqCst);
                let refs = [
                    "reward:3:SKIP",
                    "reward:1:ASHEN_STRIKE",
                    "reward:0:BODY_SLAM",
                    "reward:2:IRON_WAVE",
                ];
                return (
                    200,
                    "",
                    anthropic_response(&reward_reply("uncertain", "", &refs)),
                );
            }
            if head
                .to_ascii_lowercase()
                .contains("x-api-key: scx_live_test_key")
            {
                sk.store(true, Ordering::SeqCst);
            }
            if target.starts_with("/api/guides?search=IRONCLAD") {
                return (200, "", json!([
                    {"slug":"deck-guide","title":"Guide","summary":"Deck interactions","updated":null,"date":"2026-04-02"},
                    {"slug":"unrelated","title":"Other","summary":"Unrelated guide"}
                ]).to_string());
            }
            if target.starts_with("/api/guides/deck-guide") {
                return (200, "", json!({"content":"Unrelated text.\nAn option is [[Ashen Strike]].\nPair [[Ashen Strike]] with [[Dark Embrace]]."}).to_string());
            }
            if target.starts_with("/api/guides/unrelated") {
                return (200, "", json!({"content":"Another deck altogether."}).to_string());
            }
            if target.starts_with("/api/runs/metrics/cards") {
                return (
                    200,
                    "",
                    json!({
                        "entity_type": "cards",
                        "bracket": "solo:v0.111.1",
                        "character": "IRONCLAD",
                        "data_through": "2026-12-02",
                        "rows": [
                            {"id":"BODY_SLAM","upgraded":false,"score":69,"tier":"B","elo":1417.9,"win_rate":29.5,"pick_rate":11.7,"pick_rate_by_act":[10.9,11.1,15.9],"lift":-5.4,"picks":928,"offered":8186},
                            {"id":"ASHEN_STRIKE","upgraded":false,"score":74,"tier":"A","elo":1510.0,"win_rate":36.2,"pick_rate":18.4,"pick_rate_by_act":[18.0,19.1,17.5],"lift":2.3,"lift_n":1100,"picks":1120,"offered":6200},
                            {"id":"IRON_WAVE","upgraded":false,"score":47,"tier":"D","elo":1433.2,"win_rate":22.4,"pick_rate":13.8,"pick_rate_by_act":[15.4,13.1,8.7],"lift":-8.5,"picks":1139,"offered":8577}
                        ]
                    })
                    .to_string(),
                );
            }
            if target.starts_with("/api/runs/scores/cards") {
                return (
                    200,
                    "",
                    json!({
                        "SKIP": {"elo": 1666.6, "pick_rate": 30.2, "offered": 10000, "off_act": [5000, 3000, 2000], "pick_act": [1100, 900, 700]}
                    })
                    .to_string(),
                );
            }
            if target.starts_with("/api/runs/pick-coach") {
                return (
                    200,
                    "",
                    json!({
                        "available": true,
                        "character": "IRONCLAD",
                        "target": {"name": "소멸 아이언클래드", "similarity": 86.0},
                        "offers": [
                            {"id":"ASHEN_STRIKE","coach_score":14.5,"winner_support":42.0,"commitment_delta":3.2,"take_score":0.42,"take_base":0.20},
                            {"id":"BODY_SLAM","coach_score":6.0,"winner_support":15.0,"commitment_delta":-1.0,"take_score":0.14,"take_base":0.14},
                            {"id":"IRON_WAVE","coach_score":2.1,"winner_support":5.0,"commitment_delta":-2.1,"take_score":0.13,"take_base":0.13}
                        ]
                    })
                    .to_string(),
                );
            }
            if method == "POST" && target == "/api/draft-advice" {
                let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
                if parsed["deck"].is_array() && parsed["offered"].is_array() {
                    sd.store(true, Ordering::SeqCst);
                }
                return (
                    200,
                    "",
                    json!({
                        "ranked": [
                            {"id":"ASHEN_STRIKE","score":0.8236,"base":0.2038,"reasons":[{"from":"cards:DARK_EMBRACE","lift":1.92,"winrate":0.4495}]},
                            {"id":"BODY_SLAM","score":0.138,"base":0.138,"reasons":[]},
                            {"id":"IRON_WAVE","score":0.136,"base":0.136,"reasons":[]}
                        ]
                    })
                    .to_string(),
                );
            }
            (404, "", "{}".into())
        });

        let mut http = remote::client().unwrap();
        http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
        let mut codex = remote::Codex::with_base_url(base);
        codex.set_api_key(Some("scx_live_test_key".into()));
        let frame = decision::semantic(&reward_frame("v0.111.1"));
        let stats = codex.data(&http, &frame, true, false, || true);
        assert!(saw_key.load(Ordering::SeqCst));
        assert!(saw_deck_field.load(Ordering::SeqCst));
        assert_eq!(items(&stats, "guideOpinions").len(), 1);
        let guide = &stats["guideOpinions"][0];
        assert_eq!(guide["date"], "2026-04-02");
        assert_eq!(guide["excerpts"][0], "Pair [[Ashen Strike]] with [[Dark Embrace]].");
        let card = &stats["reward:1:ASHEN_STRIKE"];
        assert_eq!(stats["cardTiers"]["reward:1:ASHEN_STRIKE"][0]["grade"], "A");
        assert_eq!(card["winPct"], 36.2);
        assert_eq!(card["coachScore"], 14.5);
        assert!(items(card, "drivers")
            .iter()
            .any(|d| d.as_str().is_some_and(|text| text.contains("어둠의 포옹"))));
        assert_eq!(stats["reward:3:SKIP"]["count"], 5000);
        let advice = remote::advise(
            &http,
            &Profile::default(),
            "mock",
            &frame,
            &stats,
            false,
            &|| true,
        )
        .unwrap();
        assert_eq!(model_calls.load(Ordering::SeqCst), 1);
        assert!(advice.choice.is_none());
        let ash = advice
            .insights
            .iter()
            .find(|i| i.key == "reward:1:ASHEN_STRIKE")
            .unwrap();
        assert_eq!((ash.lift, ash.pick_or_buy_rate), (Some(2.3), Some(18.0)));
        assert_eq!(ash.tier_label(false).as_deref(), Some("티어 A"));
        assert_eq!(
            (ash.sample, ash.taken, ash.rate_act, ash.lift_sample),
            (Some(6200), Some(1120), Some(1), Some(1100))
        );
        let skip = advice
            .insights
            .iter()
            .find(|i| i.key == "reward:3:SKIP")
            .unwrap();
        assert_eq!(
            (skip.sample, skip.taken, skip.rate_act, skip.lift),
            (Some(5000), Some(1100), Some(1), None)
        );
        assert!(skip.tier_label(false).is_none());
        assert_eq!(stats["_meta"]["widened"], false);
        assert_eq!(stats["_meta"]["appliedScope"], "solo:v0.111.1");
        assert!(s(&stats["_meta"], "archetype").contains("소멸 아이언클래드"));
    }

    #[test]
    fn card_tiers_follow_cards_across_screens_and_keep_purchase_and_patch_samples_separate() {
        let reads = Arc::new(AtomicU64::new(0));
        let patch_reads = reads.clone();
        let base = spawn_mock(move |_, path, _, body| {
            if path.starts_with("/api/runs/metrics/cards?") {
                assert!(path.contains("character=IRONCLAD"));
                let exact = path.contains("2p%3Av1.2.3");
                let scope = if exact { "2p:v1.2.3" } else { "2p" };
                return (200, "", json!({"character":"IRONCLAD","bracket":scope,"rows":[
                    {"id":"GOOD","offered":100,"tier":"A"},
                    {"id":"GOOD","upgraded":true,"offered":2,"tier":"F"},
                    {"id":"STABLE","offered":if exact {99} else {200},"tier":if exact {"F"} else {"B"}},
                    {"id":"CHANGED","offered":if exact {24} else {300},"tier":"S"}
                ]}).to_string());
            }
            if path.starts_with("/api/changelogs/1.2.3") {
                patch_reads.fetch_add(1, Ordering::SeqCst);
                return (200, "", json!({"game_version":"1.2.3","categories":[
                    {"id":"cards","added":[],"removed":[],"changed":[{"id":"CHANGED","changes":[{"field":"cost"}]}]}
                ]}).to_string());
            }
            if path.starts_with("/api/runs/metrics/shops") {
                return (200, "", json!({"rows":[{"entity_type":"cards","id":"STABLE","seen":416,"bought":48,"buy_rate":11.5}]}).to_string());
            }
            if path == "/api/model" {
                let request: Value = serde_json::from_str(body).unwrap();
                let data: Value =
                    serde_json::from_str(s(&request["messages"][0], "content")).unwrap();
                let refs: Vec<_> = items(&data["game"], "options")
                    .iter()
                    .map(decision::key)
                    .collect();
                assert!(data["publicData"]["cardTiers"].is_object());
                assert!(s(&request, "system").contains("lower-tier card"));
                let reply = if data["game"]["screen"] == "reward" {
                    reward_reply("uncertain", "", &refs)
                } else {
                    model_reply("uncertain", "", &refs)
                };
                return (200, "", anthropic_response(&reply));
            }
            (404, "", "{}".into())
        });
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
        let mut codex = remote::Codex::with_base_url(base);
        let cards = json!([{"id":"GOOD","kind":"card","upgrade":1,"name":"Good+"},
            {"id":"STABLE","kind":"card","name":"Stable"},{"id":"CHANGED","kind":"card","name":"Changed"}]);
        for screen in ["reward", "shop", "selection", "upgrade", "event", "ancient"] {
            let nested = matches!(screen, "event" | "ancient" | "reward");
            let mut options = if nested {
                json!([{"id":"offer","kind":if screen == "reward" {"bundle"} else {"event"},"cards":cards}])
            } else {
                cards.clone()
            };
            if screen == "shop" {
                options[0]["cost"] = json!(75);
                options[1]["cost"] = json!(30);
            }
            let frame = decision::semantic(&json!({"gameVersion":"v1.2.3","screen":screen,
                "run":{"character":"IRONCLAD","playerCount":2,"gold":50},"options":options}));
            let stats = codex.data(&http, &frame, false, true, || true);
            let advice = remote::advise(
                &http,
                &Profile::default(),
                "mock",
                &frame,
                &stats,
                true,
                &|| true,
            )
            .unwrap();
            assert!(advice.choice.is_none());
            let tiers: Vec<_> = advice.insights.iter().flat_map(|i| &i.card_tiers).collect();
            assert_eq!(tiers.len(), 3);
            let by_id = |id: &str| *tiers.iter().find(|t| t.id == id).unwrap();
            assert_eq!(by_id("GOOD").grade.as_deref(), Some("A"));
            assert!(by_id("GOOD").base_card);
            assert_eq!(by_id("STABLE").grade.as_deref(), Some("B"));
            assert_eq!(by_id("STABLE").name.is_some(), nested);
            assert!(by_id("STABLE")
                .detail(true)
                .contains("Across patches · 2p · 200 offers"));
            assert_eq!(by_id("CHANGED").grade, None);
            assert!(by_id("CHANGED")
                .detail(false)
                .contains("패치 변경 후 표본 부족"));
            if screen == "shop" {
                let shelf = advice.insights.iter().find(|i| i.id == "STABLE").unwrap();
                assert_eq!(
                    (shelf.pick_or_buy_rate, shelf.sample),
                    (Some(11.5), Some(416))
                );
                assert!(!advice.options.iter().any(|(n, _)| n == "Good+"));
            }
        }
        assert_eq!(reads.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn reward_widens_scope_and_reports_fallback_when_patch_sample_is_insufficient() {
        let base = spawn_mock(|_, target, _, _| {
            if target.contains("solo%3Av0.999.0") || target.contains("solo:v0.999.0") {
                return (400, "", "{\"detail\":\"unknown bracket\"}".into());
            }
            if target.starts_with("/api/runs/metrics/cards") {
                return (
                    200,
                    "",
                    json!({
                        "bracket": "solo",
                        "character": "IRONCLAD",
                        "data_through": "2026-12-02",
                        "rows": [
                            {"id":"BODY_SLAM","upgraded":false,"score":69,"tier":"B","win_rate":30.2,"pick_rate":10.9,"offered":50000,"picks":5000},
                            {"id":"ASHEN_STRIKE","upgraded":false,"score":85,"tier":"S","win_rate":41.0,"pick_rate":24.0,"offered":40000,"picks":8000},
                            {"id":"IRON_WAVE","upgraded":false,"score":33,"tier":"F","win_rate":22.0,"pick_rate":11.6,"offered":50000,"picks":6000}
                        ]
                    })
                    .to_string(),
                );
            }
            (404, "", "{}".into())
        });

        let http = remote::client().unwrap();
        let mut codex = remote::Codex::with_base_url(base);
        let frame = decision::semantic(&reward_frame("v0.999.0"));
        let stats = codex.data(&http, &frame, false, false, || true);
        assert_eq!(stats["_meta"]["widened"], true);
        assert_eq!(stats["_meta"]["requestedScope"], "solo:v0.999.0");
        assert_eq!(stats["_meta"]["appliedScope"], "solo");
        assert!(stats["cardTiers"]["reward:1:ASHEN_STRIKE"][0]["grade"].is_null());
        assert_eq!(stats["cardTiers"]["reward:1:ASHEN_STRIKE"][0]["basis"], "patchUnverified");
    }

    #[test]
    fn neow_relic_offers_use_relic_pick_samples_instead_of_event_shares() {
        let base = spawn_mock(|_, target, _, body| {
            if target == "/api/model" {
                let body: Value = serde_json::from_str(body).unwrap();
                let input: Value =
                    serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
                let refs: Vec<_> = items(&input["game"], "options")
                    .iter()
                    .map(|o| s(o, "ref"))
                    .collect();
                return (
                    200,
                    "",
                    anthropic_response(&model_reply("uncertain", "", &refs)),
                );
            }
            if target.starts_with("/api/runs/metrics/relics")
                && target.contains("character=IRONCLAD")
            {
                let patch = target.contains("v0.111.1");
                let rows: Vec<_> = [("GOLDEN_PEARL", 4, 2, -4.7), ("WINGED_BOOTS", 4, 1, -5.6),
                    ("LARGE_CAPSULE", 6, 3, -1.5)].into_iter().map(|(id, offered, picked, lift)| {
                    json!({"id":id, "offered":if patch {0} else {offered}, "picked":if patch {0} else {picked},
                        "pick_rate":(!patch).then_some(100.0 * picked as f64 / offered as f64),
                        "picks":1200,"lift_n":1150,"win_rate":19.0,"lift":if patch {-11.2} else {lift}})
                }).collect();
                return (
                    200,
                    "",
                    json!({"bracket":if patch {"solo:v0.111.1"} else {"solo"},
                    "character":"IRONCLAD","entity_type":"relics","rows":rows})
                    .to_string(),
                );
            }
            (200, "", json!({"rows":[]}).to_string())
        });
        let options: Vec<_> = ["GOLDEN_PEARL","WINGED_BOOTS","LARGE_CAPSULE"].into_iter()
            .map(|id| json!({"id":format!("NEOW.pages.INITIAL.options.{id}"),"kind":"event","modelId":id}))
            .collect();
        let frame = decision::semantic(
            &json!({"screen":"ancient","eventId":"NEOW","gameVersion":"v0.111.1",
            "run":{"character":"IRONCLAD","players":1}, "options":options}),
        );
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
        let mut codex = remote::Codex::with_base_url(base);
        let stats = codex.data(&http, &frame, false, false, || true);
        let advice = remote::advise(
            &http,
            &Profile::default(),
            "mock",
            &frame,
            &stats,
            false,
            &|| true,
        )
        .unwrap();
        for (id, rate, offered, taken, lift) in [
            ("GOLDEN_PEARL", 50.0, 4, 2, -4.7),
            ("WINGED_BOOTS", 25.0, 4, 1, -5.6),
            ("LARGE_CAPSULE", 50.0, 6, 3, -1.5),
        ] {
            let opt = &stats[format!("NEOW.pages.INITIAL.options.{id}")];
            assert_eq!(opt["rate"], rate, "{id}");
            assert_eq!(opt["count"], offered);
            assert_eq!(opt["picks"], taken);
            assert_eq!(opt["lift"], lift);
            assert_eq!(opt["liftSample"], 1150);
            assert_eq!(opt["freeRelicOffer"], true);
            assert_eq!(opt["scope"], "solo");
            let insight = advice.insights.iter().find(|i| i.id == id).unwrap();
            assert!(insight.free_relic_offer);
            assert_eq!(insight.pick_or_buy_rate, Some(rate));
            assert_eq!(
                (insight.taken, insight.sample),
                (Some(taken), Some(offered))
            );
        }
        assert_eq!(stats["_meta"]["widened"], true);
    }

    #[test]
    fn map_reward_and_deck_screens_carry_preview_statistics() {
        let base = spawn_mock(move |_, target, _, _| {
            let body = if target.starts_with("/api/runs/encounter-stats") {
                json!({"encounters":[
                    {"encounter_id":"E1","room_type":"elite","total":100,"fatal":10,"avg_damage":20.0},
                    {"encounter_id":"E2","room_type":"elite","total":300,"fatal":10,"avg_damage":10.0},
                    {"encounter_id":"M1","room_type":"monster","total":1000,"fatal":5,"avg_damage":6.0},
                    {"encounter_id":"OTHER_BOSS","room_type":"boss","total":500,"fatal":250,"avg_damage":40.0}]})
            } else if target.starts_with("/api/runs/metrics/relics") {
                json!({"rows":[{"id":"ANCHOR","win_rate":33.0,"lift":1.5,"lift_n":900}]})
            } else if target.starts_with("/api/runs/metrics/potions") {
                json!({"rows":[{"id":"FIRE_POTION","lift":2.0,"lift_n":900},{"id":"BLOCK_POTION","lift":-1.0,"lift_n":900},
                    {"id":"SWIFT_POTION","win_rate":30.0,"lift":0.5,"lift_n":900}]})
            } else if target.starts_with("/api/runs/metrics/cards") {
                json!({"rows":[{"id":"STRIKE","lift":-4.0,"lift_n":500},{"id":"DEFEND","lift":-2.0,"lift_n":500},
                    {"id":"CINDER","lift":3.0,"lift_n":500}]})
            } else if target.starts_with("/api/runs/deck-advisor") {
                json!({"available":true,"items":[{"id":"CINDER","name":"잿불","support":41.0}]})
            } else {
                return (404, "", "{}".into());
            };
            (200, "", body.to_string())
        });
        let http = remote::client().unwrap();
        let mut codex = remote::Codex::with_base_url(base);
        let deck = json!([{"id":"STRIKE","name":"타격"},{"id":"DEFEND","name":"수비"},{"id":"CINDER","name":"잿불"}]);
        let run = json!({"character":"IRONCLAD","act":1,"bossId":"THE_BOSS","deck":deck,"relics":[],
            "potionCapacity":2,"potions":[{"id":"FIRE_POTION","name":"화염"},{"id":"BLOCK_POTION","name":"방어"}]});

        // Map nodes pool their room type in this act; other bosses stay out of the boss pool.
        let map = json!({"screen":"map","run":run,"options":[
            {"key":"0,1","mapKind":"Elite"},{"key":"1,1","mapKind":"Monster"},{"key":"2,1","mapKind":"RestSite"}]});
        let stats = codex.data(&http, &map, false, false, || true);
        assert_eq!(stats["0,1"]["fatalPct"], 5.0);
        assert_eq!(stats["0,1"]["avgDamage"], 12.5);
        assert_eq!(stats["0,1"]["count"], 400);
        assert_eq!(stats["actRoomStats"]["elite"]["avgDamage"], 12.5);
        assert_eq!(stats["actRoomStats"]["monster"]["avgDamage"], 6.0);
        assert!(stats["actRoomStats"]["boss"].is_null());
        assert!(stats["_meta"]["encounterRisks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str().unwrap_or("").starts_with("[전투] M1")));
        assert!(stats["2,1"].is_null());
        let early = remote::preview(&map, &stats, false).unwrap();
        assert_eq!(early.insights.len(), 2);
        assert_eq!(early.meta.unwrap().deck_suggestions, ["잿불 (41%)"]);

        // Claimed reward relics and potions are always taken, so they carry no win-rate preview.
        let reward = json!({"screen":"reward","run":run,"options":[
            {"key":"reward:0:ANCHOR","id":"ANCHOR","kind":"relic","info":true},
            {"key":"reward:1:SWIFT_POTION","id":"SWIFT_POTION","kind":"potion","info":true}]});
        let stats = codex.data(&http, &reward, false, false, || true);
        assert!(stats["reward:0:ANCHOR"].is_null());
        assert!(stats["reward:1:SWIFT_POTION"].is_null());
        assert!(remote::preview(&reward, &stats, false).is_none());
        assert!(!decision::legal(&reward["options"][0], &run, "reward"));

        // Removal points at the deck's weakest cards; upgrades show each card's win delta.
        let shop = json!({"screen":"shop","run":run,"options":[{"key":"REMOVE","id":"REMOVE","kind":"remove"}]});
        let stats = codex.data(&http, &shop, false, false, || true);
        assert_eq!(stats["REMOVE"]["hint"], "제거 후보 타격, 수비");
        let upgrade = json!({"screen":"upgrade","run":run,"options":[{"key":"upgrade:0:CINDER","id":"CINDER","kind":"card"}]});
        let stats = codex.data(&http, &upgrade, false, false, || true);
        assert_eq!(stats["upgrade:0:CINDER"]["lift"], 3.0);
    }

    #[test]
    fn shop_event_rest_and_combat_connect_to_codex_endpoints() {
        let saw_plural_pairings = Arc::new(AtomicBool::new(false));
        let sp = saw_plural_pairings.clone();
        let base = spawn_mock(move |_, target, _, _| {
            if target.starts_with("/api/runs/metrics/shops") {
                return (
                    200,
                    "",
                    json!({"bracket":"solo","rows":[{"entity_type":"cards","id":"POMMEL_STRIKE","seen":56470,"bought":1381,"buy_rate":2.4,"win_rate":39.4,"lift":-0.8}]}).to_string(),
                );
            }
            if target.starts_with("/api/runs/deck-advisor") {
                return (
                    200,
                    "",
                    json!({"available":true,"items":[{"id":"POMMEL_STRIKE","etype":"cards","support":48.7,"name":"폼멜 타격"}]}).to_string(),
                );
            }
            if target.starts_with("/api/pairings/cards/CINDER") {
                sp.store(true, Ordering::SeqCst);
                return (
                    200,
                    "",
                    json!({"partners":{"cards":[{"id":"POMMEL_STRIKE","npmi":0.22,"winrate":0.41}],"relics":[]}}).to_string(),
                );
            }
            if target.starts_with("/api/runs/metrics/events") {
                return (
                    200,
                    "",
                    json!({"bracket":"solo:v0.111.1","rows":[
                        {"event":"SPIRALING_WHIRLPOOL","option":"OBSERVE","chosen":79282,"share":64.5,"win_rate":25.2,"lift":-0.5},
                        {"event":"SPIRALING_WHIRLPOOL","option":"DRINK","chosen":43694,"share":35.5,"win_rate":18.0,"lift":-7.1}
                    ]}).to_string(),
                );
            }
            if target.starts_with("/api/runs/metrics/campfires") {
                return (
                    200,
                    "",
                    json!({"bracket":"solo:v0.111.1","rows":[
                        {"choice":"HEAL","chosen":3991541,"share":45.4,"win_rate":29.3,"lift":-10.2,"low_hp_share":68.1},
                        {"choice":"SMITH","chosen":4500000,"share":53.0,"win_rate":41.2,"lift":2.1,"low_hp_share":18.0}
                    ]}).to_string(),
                );
            }
            if target.starts_with("/api/runs/encounter-stats") {
                return (
                    200,
                    "",
                    json!({"encounters":[{"encounter_id":"SLUDGE_SPINNER_WEAK","act":1,"room_type":"monster","total":1000,"fatal":20,"avg_damage":7.5,"avg_turns":3.5,"characters":[{"character":"IRONCLAD","total":500,"fatal":10,"avg_damage":8.4,"avg_turns":4.0}]}]}).to_string(),
                );
            }
            (404, "", "{}".into())
        });

        let http = remote::client().unwrap();
        let mut codex = remote::Codex::with_base_url(base);

        // Shop
        let shop = decision::semantic(&json!({
            "protocol":1,"gameVersion":"v0.111.1","session":"s","screen":"shop",
            "run":{"character":"IRONCLAD","players":1,"act":1,"hp":75,"maxHp":80,"gold":134,"deck":[{"id":"CINDER","modelId":"CINDER","name":"잿불","rarity":"Common"}],"relics":[],"potions":[]},
            "options":[
                {"id":"POMMEL_STRIKE","modelId":"POMMEL_STRIKE","kind":"card","name":"폼멜 타격","cost":26,"energyCost":1,"onSale":true,"enabled":true,"key":"shop:0:POMMEL_STRIKE"},
                {"id":"LEAVE","kind":"leave","name":"나가기","enabled":true,"key":"LEAVE"}
            ]
        }));
        let shop_stats = codex.data(&http, &shop, false, false, || true);
        assert_eq!(shop_stats["shop:0:POMMEL_STRIKE"]["lift"], -0.8);
        assert!(saw_plural_pairings.load(Ordering::SeqCst));
        assert!(!items(&shop_stats["_meta"], "deckSuggestions").is_empty());

        // Event
        let event = decision::semantic(&json!({
            "protocol":1,"gameVersion":"v0.111.1","session":"s","screen":"event","eventId":"SPIRALING_WHIRLPOOL",
            "run":{"character":"IRONCLAD","players":1,"act":1,"hp":78,"maxHp":80,"gold":117,"deck":[],"relics":[],"potions":[]},
            "options":[
                {"id":"SPIRALING_WHIRLPOOL.pages.INITIAL.options.OBSERVE","key":"SPIRALING_WHIRLPOOL.pages.INITIAL.options.OBSERVE","kind":"event","name":"관찰한다","description":"관찰한다\n인챈트","enabled":true},
                {"id":"SPIRALING_WHIRLPOOL.pages.INITIAL.options.DRINK","key":"SPIRALING_WHIRLPOOL.pages.INITIAL.options.DRINK","kind":"event","name":"마신다","description":"마신다\n체력을 26 회복합니다.","enabled":true}
            ]
        }));
        let ev_stats = codex.data(&http, &event, false, false, || true);
        assert_eq!(
            ev_stats["SPIRALING_WHIRLPOOL.pages.INITIAL.options.DRINK"]["lift"],
            -7.1
        );
        assert!(ev_stats["SPIRALING_WHIRLPOOL.pages.INITIAL.options.OBSERVE"]["rate"].is_number());

        // Rest
        let rest = decision::semantic(&json!({
            "protocol":1,"gameVersion":"v0.111.1","session":"s","screen":"rest",
            "run":{"character":"IRONCLAD","players":1,"act":1,"hp":65,"maxHp":80,"gold":79,"deck":[],"relics":[],"potions":[]},
            "options":[
                {"id":"HEAL","key":"HEAL","kind":"rest","name":"휴식","heal":24,"enabled":true},
                {"id":"SMITH","key":"SMITH","kind":"rest","name":"재련","enabled":true}
            ]
        }));
        let rest_stats = codex.data(&http, &rest, false, false, || true);
        assert_eq!(rest_stats["HEAL"]["lift"], -10.2);
        assert_eq!(rest_stats["HEAL"]["count"], 3991541);

        // Combat encounter danger
        let combat = decision::semantic(&json!({
            "protocol":1,"gameVersion":"v0.111.1","session":"s","screen":"combat",
            "run":{"character":"IRONCLAD","players":1,"act":1,"hp":80,"maxHp":80,"energy":3,"block":0,"encounterId":"SLUDGE_SPINNER_WEAK","deck":[],"relics":[],"potions":[]},
            "options":[{"id":"STRIKE_IRONCLAD","modelId":"STRIKE_IRONCLAD","kind":"card","name":"타격","cost":1,"damage":6,"target":"AnyEnemy","targets":["SLUDGE_SPINNER:1"],"enabled":true,"playable":true,"key":"hand:0:STRIKE_IRONCLAD"}],
            "enemies":[{"id":"SLUDGE_SPINNER:1","modelId":"SLUDGE_SPINNER","name":"오물팽이","hp":39,"maxHp":39,"hittable":true,"damage":8,"hits":1,"intent":"Attack"}]
        }));
        let combat_stats = codex.data(&http, &combat, false, false, || true);
        // The panel shows the encounter's danger before any plan is requested.
        let early = remote::preview(&combat, &combat_stats, false).unwrap();
        assert!(early.detail.contains("SLUDGE_SPINNER_WEAK"), "{}", early.detail);
        assert!(early.choice.is_none() && early.combat_plan.is_none());
        assert!(items(&combat_stats["_meta"], "encounterRisks")
            .iter()
            .any(|v| v
                .as_str()
                .is_some_and(|s| s.contains("SLUDGE_SPINNER_WEAK"))));
    }

    #[test]
    fn public_data_reports_rate_limit_and_cancels_stale_requests() {
        let base = spawn_mock(|_, target, _, _| {
            if target.starts_with("/api/runs/metrics/cards") {
                return (429, "Retry-After: 45\r\n", "{\"detail\":\"rate limit\"}".into());
            }
            (429, "Retry-After: 45\r\n", "{}".into())
        });
        let http = remote::client().unwrap();
        let mut codex = remote::Codex::with_base_url(base);
        let frame = decision::semantic(&reward_frame("v0.111.1"));
        let stats = codex.data(&http, &frame, false, false, || true);
        assert!(s(&stats["_meta"], "statusNote").contains("45s"));

        // Stale request: active() returns false while server sleeps
        let slow_base = spawn_mock(|_, _, _, _| {
            thread::sleep(Duration::from_millis(250));
            (200, "", "{\"rows\":[]}".into())
        });
        let mut slow_codex = remote::Codex::with_base_url(slow_base);
        let active_flag = Arc::new(AtomicBool::new(true));
        let flag_clone = active_flag.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(40));
            flag_clone.store(false, Ordering::SeqCst);
        });
        let cancelled = slow_codex.data(&http, &frame, false, false, || {
            active_flag.load(Ordering::SeqCst)
        });
        assert!(cancelled["reward:0:BODY_SLAM"].is_null());
    }

    #[test]
    fn codex_key_lifecycle_and_connection_test_distinguish_errors() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(settings::optional_codex_key(dir.path()).unwrap(), None);
        settings::write_codex_key(dir.path(), "sk-codex-first_key_1234").unwrap();
        assert_eq!(
            settings::optional_codex_key(dir.path()).unwrap().as_deref(),
            Some("sk-codex-first_key_1234")
        );
        assert!(dir.path().join("spirepilot-keys/spire-codex.txt").is_file());
        settings::write_codex_key(dir.path(), "sk-codex-second_key_5678").unwrap();
        assert_eq!(
            settings::optional_codex_key(dir.path()).unwrap().as_deref(),
            Some("sk-codex-second_key_5678")
        );
        settings::write_codex_key(dir.path(), "").unwrap();
        assert!(!dir.path().join("spirepilot-keys/spire-codex.txt").exists());

        let base = spawn_mock(|_, target, head, _| {
            if target != "/api/runs/versions" {
                return (403, "", "Forbidden".into());
            }
            if head
                .to_ascii_lowercase()
                .contains("x-api-key: sk-codex-bad_key")
            {
                return (401, "", "{\"detail\":\"invalid key\"}".into());
            }
            if head
                .to_ascii_lowercase()
                .contains("x-api-key: sk-codex-rl_key")
            {
                return (
                    429,
                    "Retry-After: 12\r\n",
                    "{\"detail\":\"rate limited\"}".into(),
                );
            }
            if head
                .to_ascii_lowercase()
                .contains("x-api-key: sk-codex-wrong_body")
            {
                return (200, "", "{\"error\":\"unavailable\"}".into());
            }
            let headers = if head
                .to_ascii_lowercase()
                .contains("x-api-key: sk-codex-unknown_key")
            {
                "X-RateLimit-Remaining: 59\r\n"
            } else {
                ""
            };
            (200, headers, "{\"versions\":[\"v0.111.1\"]}".into())
        });
        let http = remote::client().unwrap();
        let ok_pub = remote::test_codex_at(&http, &base, None, false).unwrap();
        assert!(ok_pub.contains("공개 API"));
        let ok_key =
            remote::test_codex_at(&http, &base, Some("sk-codex-unknown_key"), false).unwrap();
        assert!(ok_key.contains("59"));
        assert!(ok_key.contains("키 유효성 미확인"));
        let no_quota =
            remote::test_codex_at(&http, &base, Some("sk-codex-no_quota"), true).unwrap();
        assert!(no_quota.contains("key validity unconfirmed"));
        assert!(remote::test_codex_at(&http, &base, Some("sk-codex-wrong_body"), false).is_err());
        let bad_key =
            remote::test_codex_at(&http, &base, Some("sk-codex-bad_key"), false).unwrap_err();
        assert!(bad_key.contains("거부"));
        let rl_key =
            remote::test_codex_at(&http, &base, Some("sk-codex-rl_key"), false).unwrap_err();
        assert!(rl_key.contains("12s"));
    }

    #[test]
    fn codex_draft_save_and_delete_keep_results_with_the_tested_key() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.set_offline(true);
        coach
            .save_codex_key_and_test(" sk-codex-saved-test ")
            .unwrap();
        assert!(matches!(
            coach.codex_connection,
            CodexConnection::Finished(Err(_))
        ));
        assert!(coach.save_codex_key_and_test("other-provider-key").is_err());
        assert_eq!(
            coach.codex_request_key("  ").unwrap().as_deref(),
            Some("sk-codex-saved-test")
        );
        assert_eq!(
            coach
                .codex_request_key(" sk-codex-draft-test ")
                .unwrap()
                .as_deref(),
            Some("sk-codex-draft-test")
        );
        assert!(coach.codex_request_key("sk-codex-").is_err());
        assert!(coach.codex_request_key("sk-codex-invalid key").is_err());

        let version = coach.codex_test_version;
        coach.codex_connection = CodexConnection::Checking;
        coach.status = "AI profile result".into();
        coach.handle(Event::CodexTest(version, Ok("Current result".into())));
        assert_eq!(
            coach.codex_connection,
            CodexConnection::Finished(Ok("Current result".into()))
        );
        assert_eq!(coach.status, "AI profile result");

        coach.remove_codex_key().unwrap();
        coach.handle(Event::CodexTest(version, Err("Obsolete result".into())));
        assert_eq!(coach.codex_connection, CodexConnection::Idle);
        assert_eq!(coach.codex_request_key("").unwrap(), None);
        coach.set_offline(false);
        coach.test_codex_connection("other-provider-key");
        assert!(matches!(
            coach.codex_connection,
            CodexConnection::Finished(Err(_))
        ));
        assert!(!coach.busy());
    }

    #[test]
    #[ignore = "contacts the live Spire Codex public API"]
    fn live_codex_connection_with_public_and_saved_key() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.settings.language = "en".into();
        coach.test_codex_connection("");
        let event = coach.rx.recv_timeout(Duration::from_secs(10)).unwrap();
        coach.handle(event);
        assert!(
            matches!(&coach.codex_connection, CodexConnection::Finished(Ok(m)) if m.contains("public API connected")),
            "{:?}",
            coach.codex_connection
        );

        coach
            .save_codex_key_and_test("sk-codex-spirepilot-diagnostic-placeholder-never-use")
            .unwrap();
        assert_eq!(coach.codex_connection, CodexConnection::Checking);
        let event = coach.rx.recv_timeout(Duration::from_secs(10)).unwrap();
        coach.handle(event);
        match coach.codex_connection {
            CodexConnection::Finished(Ok(ref msg)) => {
                assert!(msg.contains("key validity unconfirmed"))
            }
            CodexConnection::Finished(Err(ref msg)) => {
                assert!(msg.contains("denied access"), "{msg}")
            }
            ref state => panic!("Expected a completed request, got {state:?}"),
        }
    }

    #[test]
    fn claimed_rewards_proceed_and_single_choice_screens_skip_ai() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        let profile = coach
            .settings
            .profile(&coach.settings.live_profile)
            .unwrap()
            .clone();
        settings::write_key(&coach.dir, &profile, "mock-key").unwrap();
        coach.settings.ai_enabled = true;

        // 1. NRewardsScreen claimed relic/potion (`info: true`) must not schedule AI or stats.
        let claimed = json!({"protocol":1,"session":"s","screen":"reward","hudProtocol":2,"hudRevision":1,
            "run":{"character":"IRONCLAD","gold":50},"options":[
                {"key":"reward:0:ANCHOR","id":"ANCHOR","kind":"relic","info":true,"enabled":true},
                {"key":"reward:1:POT","id":"POT","kind":"potion","info":true,"enabled":true}]});
        coach.update(&claimed);
        assert_eq!(coach.live_state, LiveState::Idle);
        assert!(coach.due.is_none());

        // 2. Event screen with only a Proceed button must not request AI.
        let proceed = json!({"protocol":1,"session":"s","screen":"event","hudProtocol":2,"hudRevision":2,
            "run":{"character":"IRONCLAD"},"options":[
                {"key":"PROCEED","id":"PROCEED","kind":"event","proceed":true,"enabled":true}]});
        coach.update(&proceed);
        assert_eq!(coach.live_state, LiveState::Idle);

        // 3. Shop where nothing is affordable (only LEAVE legal) must not request AI.
        let broke_shop = json!({"protocol":1,"session":"s","screen":"shop","hudProtocol":2,"hudRevision":3,
            "run":{"character":"IRONCLAD","gold":10},"options":[
                {"key":"shop:0:CARD","id":"CARD","kind":"card","cost":50,"enabled":false},
                {"key":"LEAVE","id":"LEAVE","kind":"leave","enabled":true}]});
        coach.update(&broke_shop);
        assert_eq!(coach.live_state, LiveState::Idle);
        assert!(coach.stats_only);

        // 4. Forced 1-option map node must not request AI.
        let single_map = json!({"protocol":1,"session":"s","screen":"map","hudProtocol":2,"hudRevision":4,
            "run":{"character":"IRONCLAD"},"options":[
                {"key":"2,14","id":"2,14","kind":"map","mapKind":"Boss","col":2,"row":14,"enabled":true}]});
        coach.update(&single_map);
        assert_eq!(coach.live_state, LiveState::Idle);
        assert!(coach.stats_only);
    }

    #[test]
    fn reopening_same_decision_and_display_settings_hit_cache_without_ai_calls() {
        let calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let base = spawn_mock(move |_, path, _, body| {
            if path != "/api/model" {
                return (200, "", "{\"rows\":[]}".into());
            }
            count.fetch_add(1, Ordering::SeqCst);
            let req: Value = serde_json::from_str(body).unwrap();
            let data: Value = serde_json::from_str(s(&req["messages"][0], "content")).unwrap();
            let refs: Vec<_> = items(&data["game"], "options").iter().map(decision::key).collect();
            (200, "", anthropic_response(&reward_reply(refs[0], refs[1], &refs)))
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.queue = worker(coach.rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
            (remote::Codex::with_base_url(base), Ok(http))
        });
        let profile = coach.settings.profile(&coach.settings.live_profile).unwrap().clone();
        settings::write_key(&coach.dir, &profile, "mock-key").unwrap();
        coach.settings.ai_enabled = true;

        let mut frame = json!({"protocol":1,"session":"s","screen":"reward","hudProtocol":2,"hudRevision":10,
            "run":{"character":"IRONCLAD","gold":50},"options":[
                {"key":"reward:0:A","id":"A","kind":"card","name":"Card A","enabled":true},
                {"key":"reward:1:B","id":"B","kind":"card","name":"Card B","enabled":true}]});
        coach.update(&frame);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(coach.advice.as_ref().and_then(|a| a.choice.as_deref()), Some("reward:0:A"));

        // Changing display-only settings must not re-call AI.
        let mut display = coach.settings.clone();
        display.font_size = 18.0;
        display.position = "top-right".into();
        coach.apply_settings(display, &profile.id, None).unwrap();
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Peeking at Deck (`idle`) and returning (`hudRevision` bumped) must hit cache with 0 AI calls.
        coach.update(&json!({"protocol":1,"session":"s","screen":"idle","run":{},"options":[]}));
        assert!(coach.advice.is_none());
        frame["hudRevision"] = json!(11);
        coach.update(&frame);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(coach.advice.as_ref().and_then(|a| a.choice.as_deref()), Some("reward:0:A"));
    }

    #[test]
    fn shop_bundle_tracking_advances_after_purchase_without_extra_ai_call() {
        let calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let base = spawn_mock(move |_, path, _, _| {
            if path != "/api/model" {
                return (200, "", "{\"rows\":[]}".into());
            }
            count.fetch_add(1, Ordering::SeqCst);
            let reply = json!({
                "pick": "shop:0:A",
                "reason": "Buy A and B together.",
                "target": "",
                "ratings": [
                    {"ref": "shop:0:A", "reason": "Core card"},
                    {"ref": "shop:1:B", "reason": "Great relic"},
                    {"ref": "LEAVE", "reason": "Keep gold"}
                ],
                "bundle": ["shop:0:A", "shop:1:B"],
                "alternativeBundle": []
            });
            (200, "", anthropic_response(&reply))
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.queue = worker(coach.rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
            (remote::Codex::with_base_url(base), Ok(http))
        });
        let profile = coach.settings.profile(&coach.settings.live_profile).unwrap().clone();
        settings::write_key(&coach.dir, &profile, "mock-key").unwrap();
        coach.settings.ai_enabled = true;

        let shop1 = json!({"protocol":1,"session":"s","screen":"shop","hudProtocol":2,"hudRevision":1,
            "run":{"character":"IRONCLAD","gold":200},"options":[
                {"key":"shop:0:A","id":"A","modelId":"A","kind":"card","name":"Card A","cost":60,"enabled":true},
                {"key":"shop:1:B","id":"B","modelId":"B","kind":"relic","name":"Relic B","cost":120,"enabled":true},
                {"key":"LEAVE","id":"LEAVE","kind":"leave","name":"Leave","enabled":true}]});
        coach.update(&shop1);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(coach.advice.as_ref().and_then(|a| a.choice.as_deref()), Some("shop:0:A"));

        // Player buys A (60G); B shifts to index 0 (`shop:0:B`). Tracking must advance to B with 0 AI calls.
        let shop2 = json!({"protocol":1,"session":"s","screen":"shop","hudProtocol":2,"hudRevision":2,
            "run":{"character":"IRONCLAD","gold":140},"options":[
                {"key":"shop:0:B","id":"B","modelId":"B","kind":"relic","name":"Relic B","cost":120,"enabled":true},
                {"key":"LEAVE","id":"LEAVE","kind":"leave","name":"Leave","enabled":true}]});
        coach.update(&shop2);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(coach.advice.as_ref().and_then(|a| a.choice.as_deref()), Some("shop:0:B"));
        assert_eq!(coach.advice.as_ref().unwrap().purchases[0].remaining, 20);
    }

    #[test]
    fn stun_after_a_kill_invalidates_the_remaining_defend_but_normal_progress_keeps_it() {
        let mut f = combat::tests::frame();
        f["options"][0]["block"] = json!(3);
        f["options"][1]["damage"] = json!(6);
        f["enemies"] = json!([
            {"id":"slug:1","name":"Slug","hp":20,"damage":6,"hits":1},
            {"id":"slug:2","name":"Slug","hp":6,"damage":4,"hits":1}
        ]);
        let reply = json!({"headline":"Guard","summary":"Guard against the survivor","cardGuides":[],
            "openingSteps":[{"ref":"hand:b","target":"slug:2","why":"Finish"},
                            {"ref":"hand:a","target":"","why":"Prevent damage"}]});
        let (plan, _) = combat::parse(&f, reply).unwrap();
        let advice = Advice {
            combat_plan: Some(plan),
            ..Default::default()
        };
        let anchor = BriefingAnchor::start(&f, &advice).unwrap();
        let strategy = strategy::StrategyTracker::default();
        combat::tests::play(&mut f, "hand:b", "slug:2");
        f["enemies"].as_array_mut().unwrap().pop();
        let progress = anchor.reconciled(&f, false, &strategy);
        assert_eq!(progress.choice.as_deref(), Some("hand:a"));
        assert_eq!(
            progress
                .combat_plan
                .unwrap()
                .outcome
                .unwrap()
                .expected_kills,
            0
        );
        f["enemies"][0]["damage"] = json!(0);
        f["enemies"][0]["intent"] = json!("Stun");
        let live = anchor.reconciled(&f, false, &strategy);
        assert!(live.choice.is_none());
        assert!(live.combat_plan.unwrap().outcome.is_none());
    }

    #[test]
    fn losing_the_selected_guides_target_rechecks_even_with_a_playable_backup() {
        let mut frame = combat::tests::frame();
        let reply = json!({"headline":"Focus fire","summary":"Attack the priority target",
            "cardGuides":[{"ref":"hand:b","target":"slug:1","role":"core","priority":1},
                          {"ref":"hand:a","role":"defend","priority":2}]});
        let (plan, _) = combat::parse(&frame, reply).unwrap();
        let advice = Advice { combat_plan: Some(plan), ..Default::default() };
        let anchor = BriefingAnchor::start(&frame, &advice).unwrap();
        let strategy = strategy::StrategyTracker::default();
        assert_eq!(anchor.reconciled(&frame, false, &strategy).choice.as_deref(), Some("hand:b"));

        frame["enemies"].as_array_mut().unwrap().remove(0);
        let live = anchor.reconciled(&frame, false, &strategy);
        assert!(live.choice.is_none());
        assert!(live.combat_plan.unwrap().briefing.unwrap().needs_reassessment);
    }

    #[test]
    fn late_briefing_rechecks_its_request_board_and_spends_at_most_one_refresh() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.settings.ai_enabled = true;
        coach.settings.auto_strategy = false;
        coach.settings.auto_turn_budget = 1;
        let profile = coach
            .settings
            .profile(&coach.settings.live_profile)
            .unwrap()
            .clone();
        settings::write_key(&coach.dir, &profile, "mock-key").unwrap();
        let mut request = combat::tests::frame();
        request["options"][0]["block"] = json!(3);
        request["enemies"][0]["hp"] = json!(20);
        request["enemies"][0]["damage"] = json!(6);
        let reply = json!({"headline":"Guard","summary":"Prevent incoming damage",
            "cardGuides":[], "openingSteps":[{"ref":"hand:a","target":"","why":"Block"}]});
        let (plan, _) = combat::parse(&request, reply).unwrap();
        let old_advice = Advice {
            combat_plan: Some(plan),
            ..Default::default()
        };
        coach.pending_combat_frame = Some(request.clone());
        request["enemies"][0]["damage"] = json!(0);
        request["enemies"][0]["intent"] = json!("Stun");
        coach.current = Some(request.clone());
        let rev = coach.scene_revision();
        coach.handle(Event::Live(rev, Ok(old_advice)));
        assert!(coach.advice.as_ref().unwrap().choice.is_none());
        assert_eq!(coach.live_state, LiveState::Waiting);
        assert!(coach.due.is_some());
        assert!(!coach.claim_turn_budget());
        // The fresh model may still choose the same card for a different reason.
        let fresh = json!({"headline":"Guard","summary":"Preserve block with the current effect",
            "openingSteps":[{"ref":"hand:a","target":"","why":"Retain block"}]});
        let (plan, _) = combat::parse(&request, fresh).unwrap();
        coach.due = None;
        coach.pending_combat_frame = Some(request);
        coach.handle(Event::Live(
            rev,
            Ok(Advice {
                combat_plan: Some(plan),
                ..Default::default()
            }),
        ));
        assert_eq!(
            coach.advice.as_ref().unwrap().choice.as_deref(),
            Some("hand:a")
        );
        assert_eq!(coach.live_state, LiveState::Idle);
        assert!(coach.due.is_none());
    }

    #[test]
    fn combat_briefing_survives_multiplayer_ally_plays_and_supports_reanalyze_and_cancel() {
        use super::combat::tests::frame;
        let calls = Arc::new(AtomicU64::new(0));
        let last_focus = Arc::new(Mutex::new(String::new()));
        let count = calls.clone();
        let focus_seen = last_focus.clone();
        let base = spawn_mock(move |_, path, _, body| {
            if path != "/api/model" {
                return (200, "", "{\"encounters\":[]}".into());
            }
            let n = count.fetch_add(1, Ordering::SeqCst);
            let req: Value = serde_json::from_str(body).unwrap();
            let payload: Value = serde_json::from_str(s(&req["messages"][0], "content")).unwrap();
            *focus_seen.lock().unwrap() = s(&payload, "focus").to_owned();
            if n == 2 {
                // Slow 3rd call so we can test explicit cancel!
                thread::sleep(Duration::from_millis(250));
            }
            let reply = json!({
                "headline": format!("브리핑 #{n}"),
                "planStyle": if s(&payload, "focus") == "defensive" { "defensive" } else { "coop" },
                "summary": "아군 행동과 무관하게 유지되는 전략 브리핑입니다.",
                "priorityTarget": "slug:2",
                "targetReason": "위협 우선 차단",
                "cardGuides": [
                    {"ref": "hand:a", "role": "defend", "priority": 1, "target": "", "note": "방어 확보"},
                    {"ref": "hand:c", "role": "core", "priority": 2, "target": "slug:2", "note": "목표 집중"},
                    {"ref": "hand:b", "role": "optional", "priority": 3, "target": "slug:1", "note": "남은 에너지"}
                ],
                "contingencies": ["아군이 슬러그 #2 처치 시 #1로 전환"],
                "coopNote": "아군 1명이 공격 카드 보유",
                "openingSteps": [{"ref": "hand:a", "target": "", "why": "선 방어"}]
            });
            (200, "", anthropic_response(&reply))
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.queue = worker(coach.rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
            (remote::Codex::with_base_url(base), Ok(http))
        });
        let profile = coach.settings.profile(&coach.settings.live_profile).unwrap().clone();
        settings::write_key(&coach.dir, &profile, "mock-key").unwrap();
        coach.settings.ai_enabled = true;
        coach.settings.combat_auto_mode = AutoMode::Manual;

        let mut f = frame();
        f["allies"] = json!([
            {"id":"p:me","name":"Me","hp":60,"isSelf":true,"ready":false},
            {"id":"p:ally","name":"Ally","hp":55,"isSelf":false,"energy":3,"ready":false,"hand":[{"id":"BASH","name":"강타"}]}
        ]);
        coach.update(&f);
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::CombatReady);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        // Request briefing with coop focus. While waiting, ally plays a card and damages enemy!
        coach.request_combat_with_focus(Some("coop"), false);
        coach.poll();
        assert_eq!(coach.live_state, LiveState::Waiting);
        f["combatTurn"]["allyPlays"] = json!(1);
        f["allies"][1]["energy"] = json!(2);
        f["enemies"][1]["hp"] = json!(12);
        coach.update(&f);
        // MUST NOT cancel the in-flight request!
        assert_eq!(coach.live_state, LiveState::Waiting);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(last_focus.lock().unwrap().as_str(), "coop");
        assert_eq!(
            coach.advice.as_ref().unwrap().combat_plan.as_ref().unwrap().briefing.as_ref().unwrap().headline,
            "브리핑 #0"
        );

        // Ally plays another card and kills slug:2! Briefing MUST survive with 0 extra AI calls!
        f["combatTurn"]["allyPlays"] = json!(2);
        f["allies"][1]["ready"] = json!(true);
        f["enemies"].as_array_mut().unwrap().retain(|e| e["id"] != "slug:2");
        coach.update(&f);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let b = coach.advice.as_ref().unwrap().combat_plan.as_ref().unwrap().briefing.as_ref().unwrap();
        assert_eq!(b.headline, "브리핑 #0");
        assert!(b.priority_target.is_empty());
        assert!(b.stale_hint.is_some());

        // Force re-analyze with defensive focus!
        coach.request_combat_with_focus(Some("defensive"), true);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(last_focus.lock().unwrap().as_str(), "defensive");
        assert_eq!(
            coach.advice.as_ref().unwrap().combat_plan.as_ref().unwrap().briefing.as_ref().unwrap().headline,
            "브리핑 #1"
        );

        // Start a 3rd re-analyze and explicitly cancel it — previous briefing #1 is restored cleanly!
        coach.request_combat_with_focus(Some("aggressive"), true);
        coach.poll();
        assert_eq!(coach.live_state, LiveState::Waiting);
        coach.cancel_combat();
        assert_eq!(coach.live_state, LiveState::Idle);
        assert_eq!(
            coach.advice.as_ref().unwrap().combat_plan.as_ref().unwrap().briefing.as_ref().unwrap().headline,
            "브리핑 #1"
        );

        // With auto-continue on, draws re-analyze until the turn's automatic budget runs out; later draws just mark the briefing stale.
        thread::sleep(Duration::from_millis(300));
        coach.settings.combat_auto_continue = true;
        coach.settings.auto_turn_budget = 1;
        let before = calls.load(Ordering::SeqCst);
        f["combatTurn"]["interruptions"] = json!(1);
        coach.update(&f);
        assert_eq!(coach.live_state, LiveState::Waiting);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), before + 1);
        f["combatTurn"]["interruptions"] = json!(2);
        coach.update(&f);
        assert_ne!(coach.live_state, LiveState::Waiting);
        assert_eq!(calls.load(Ordering::SeqCst), before + 1);
    }

    #[test]
    fn map_route_persists_across_peeks_choke_points_and_provides_0ms_local_preview() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.settings.ai_enabled = false; // NeedsSetup mode

        let nodes = json!([
            {"col":1,"row":0,"kind":"Monster","children":[[1,1]]},
            {"col":1,"row":1,"kind":"RestSite","children":[[1,2]]},
            {"col":1,"row":2,"kind":"Shop","children":[[2,3]]},
            {"col":4,"row":0,"kind":"Elite","children":[[4,1]]},
            {"col":4,"row":1,"kind":"Elite","children":[[2,3]]},
            {"col":2,"row":3,"kind":"Boss","children":[]}
        ]);

        // 1. Even without AI (NeedsSetup), opening the map produces instant 0ms local routes!
        let floor0 = json!({
            "protocol":1,"session":"s1","screen":"map","hudProtocol":2,"hudRevision":1,
            "run":{"character":"IRONCLAD","act":1,"hp":30,"maxHp":80,"gold":120},
            "map":{"nodes":nodes},
            "options":[
                {"key":"1,0","id":"1,0","kind":"map","mapKind":"Monster","col":1,"row":0,"enabled":true},
                {"key":"4,0","id":"4,0","kind":"map","mapKind":"Elite","col":4,"row":0,"enabled":true}
            ]
        });
        coach.update(&floor0);
        assert_eq!(coach.live_state, LiveState::NeedsSetup);
        assert_eq!(coach.advice.as_ref().unwrap().routes.len(), 2);

        // 2. Simulate an AI-selected act route stored in map_tracking.
        let ai_advice = Advice {
            title: "지도".into(),
            detail: "Take left branch to rest and shop.".into(),
            source: "mock".into(),
            choice: Some("1,0".into()),
            routes: vec![Route {
                option_key: "1,0".into(),
                name: "전투 → 휴식 → 상점 → 보스".into(),
                nodes: vec![(1, 0), (1, 1), (1, 2), (2, 3)],
                stats: RouteStats::default(),
            }],
            ..Default::default()
        };
        coach.map_tracking = MapTracking::from_advice(&decision::semantic(&floor0), &ai_advice);

        // 3. Enter combat (non-map screen), then peek at the map (options: [], current: 1,0).
        let combat = json!({"protocol":1,"session":"s1","screen":"combat","hudProtocol":2,"hudRevision":2,
            "run":{"character":"IRONCLAD","act":1,"hp":25,"maxHp":80,"turn":1},"options":[]});
        coach.update(&combat);
        let peek = json!({
            "protocol":1,"session":"s1","screen":"map","hudProtocol":2,"hudRevision":3,
            "run":{"character":"IRONCLAD","act":1,"hp":25,"maxHp":80},
            "map":{"current":{"col":1,"row":0},"nodes":nodes},
            "options":[]
        });
        coach.update(&peek);
        let peek_route = coach.advice.as_ref().unwrap().recommended_route().unwrap();
        assert_eq!(peek_route.nodes, vec![(1, 1), (1, 2), (2, 3)]);

        // 4. Advance to single-exit choke point (1,1): tracked route continues with 0 AI calls!
        let choke = json!({
            "protocol":1,"session":"s1","screen":"map","hudProtocol":2,"hudRevision":4,
            "run":{"character":"IRONCLAD","act":1,"hp":25,"maxHp":80},
            "map":{"current":{"col":1,"row":0},"nodes":nodes},
            "options":[{"key":"1,1","id":"1,1","kind":"map","mapKind":"RestSite","col":1,"row":1,"enabled":true}]
        });
        coach.update(&choke);
        assert_eq!(coach.live_state, LiveState::Idle);
        let choke_route = coach.advice.as_ref().unwrap().recommended_route().unwrap();
        assert_eq!(choke_route.option_key, "1,1");
        assert_eq!(choke_route.nodes, vec![(1, 1), (1, 2), (2, 3)]);
    }

    /// Coach whose turn and strategy workers talk to `base`; profiles "fast" (realtime) and "deep"
    /// (analysis) share one stored Anthropic key.
    fn two_role_coach(dir: &Path, base: String) -> Coach {
        let mut coach = Coach::open(dir.to_owned());
        let turn_base = base.clone();
        coach.queue = worker(coach.rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{turn_base}/model"), Duration::from_secs(5)));
            (remote::Codex::with_base_url(turn_base), Ok(http))
        });
        coach.strategy_queue = strategy_worker(coach.strategy_rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{base}/strategy"), Duration::from_secs(5)));
            Ok(http)
        });
        settings::write_provider_key(&coach.dir, "anthropic", "shared-key").unwrap();
        let mut deep = Profile::default();
        deep.id = "deep".into();
        deep.model = "claude-opus-5-5".into();
        coach.settings.profiles.push(deep);
        coach.settings.analysis_profile = "deep".into();
        coach.settings.ai_enabled = true;
        coach
    }

    fn wait_for(coach: &mut Coach, done: impl Fn(&Coach) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done(coach) {
            assert!(Instant::now() < deadline, "condition not reached");
            thread::sleep(Duration::from_millis(5));
            coach.poll();
        }
    }

    #[test]
    fn slow_strategy_never_delays_turn_briefings_and_steers_later_ones() {
        use super::combat::tests::frame;
        let briefs = Arc::new(Mutex::new(Vec::<Value>::new()));
        let seen = briefs.clone();
        let base = spawn_mock(move |_, path, _, body| {
            let req: Value = serde_json::from_str(body).unwrap_or_default();
            let payload: Value =
                serde_json::from_str(s(&req["messages"][0], "content")).unwrap_or_default();
            match path {
                "/api/strategy" => {
                    thread::sleep(Duration::from_millis(800));
                    let plan = json!({"winCondition":"Kill slug 2 first","targetOrder":["slug:2","slug:1"],
                        "threats":[],"potionPolicy":"","hpBudget":-1,"holdCards":[]});
                    (200, "", anthropic_response(&plan))
                }
                "/api/model" => {
                    let target = items(&payload["game"], "enemies").last().unwrap()["id"].clone();
                    seen.lock().unwrap().push(payload);
                    let reply = json!({"headline":"Focus the living target","planStyle":"coop","summary":"Focus the slug the strategy names.",
                        "priorityTarget":target,"targetReason":"","contingencies":[],"coopNote":"",
                        "cardGuides":[{"ref":"hand:c","role":"core","priority":1,"target":target,"note":""}],
                        "openingSteps":[]});
                    (200, "", anthropic_response(&reply))
                }
                _ => (200, "", "{}".into()),
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = two_role_coach(dir.path(), base);
        let mut f = frame();
        f["allies"] = json!([
            {"id":"p:me","isSelf":true,"hp":60,"ready":false},
            {"id":"p:ally","isSelf":false,"hp":50,"ready":false}
        ]);
        f["enemies"][0]["intent"] = json!("Attack");
        f["enemies"][0]["hp"] = json!(30);

        coach.update(&f);
        assert_eq!(coach.live_state, LiveState::Waiting, "automatic mode briefs the turn unasked");
        assert!(coach.strategy_pending());
        assert_eq!(coach.combat_focus, "coop", "teammates make co-op the default focus");
        finish_live(&mut coach);
        assert!(coach.strategy_pending(), "the turn briefing arrived while strategy was still planning");
        assert!(briefs.lock().unwrap()[0]["strategy"].is_null());

        wait_for(&mut coach, |c| !c.strategy_pending());
        let briefing = |c: &Coach| c.advice.as_ref().unwrap().combat_plan.as_ref().unwrap().briefing.clone().unwrap();
        assert!(briefing(&coach).contingencies[0].contains("Kill slug 2 first"));

        // The strategy retargets immediately. The only recommended attack lost its target, so queue one re-brief.
        f["enemies"].as_array_mut().unwrap().retain(|e| e["id"] != "slug:2");
        coach.update(&f);
        assert_eq!(briefing(&coach).priority_target, "slug:1");
        assert!(coach.advice.as_ref().unwrap().choice.is_none());
        assert_eq!(coach.live_state, LiveState::Waiting);

        // A sharp rise in incoming damage queues one re-brief after the board settles;
        // further ally plays push it back, and it fires at once when every teammate is done.
        f["enemies"][0]["damage"] = json!(20);
        f["enemies"][0]["hits"] = json!(1);
        coach.update(&f);
        assert_eq!(coach.live_state, LiveState::Waiting);
        let settle = coach.due.unwrap();
        f["combatTurn"]["allyPlays"] = json!(1);
        coach.update(&f);
        assert!(coach.due.unwrap() >= settle);
        f["allies"][1]["ready"] = json!(true);
        coach.update(&f);
        assert!(coach.due.unwrap() <= Instant::now());
        finish_live(&mut coach);
        let briefs = briefs.lock().unwrap();
        assert_eq!(briefs.len(), 2);
        assert_eq!(briefs[1]["strategy"]["targetOrder"], json!(["slug:2", "slug:1"]));
    }

    #[test]
    fn off_mode_makes_no_model_calls_in_combat() {
        use super::combat::tests::frame;
        let calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let base = spawn_mock(move |_, path, _, _| {
            if path == "/api/model" || path == "/api/strategy" {
                count.fetch_add(1, Ordering::SeqCst);
            }
            (200, "", "{}".into())
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = two_role_coach(dir.path(), base);
        coach.settings.combat_auto_mode = AutoMode::Off;
        coach.update(&frame());
        coach.request_combat_with_focus(None, true);
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::Idle);
        assert!(!coach.strategy_pending());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn non_combat_decisions_follow_the_analysis_route() {
        let models = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = models.clone();
        let base = spawn_mock(move |_, path, _, body| {
            if path == "/api/model" {
                let req: Value = serde_json::from_str(body).unwrap_or_default();
                seen.lock().unwrap().push(s(&req, "model").to_owned());
            }
            (200, "", "{}".into())
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = two_role_coach(dir.path(), base);
        coach.update(&reward_frame("v1"));
        finish_live(&mut coach);
        coach.settings.decisions_use_analysis = true;
        coach.clear();
        coach.update(&reward_frame("v2"));
        finish_live(&mut coach);
        assert_eq!(*models.lock().unwrap(), ["claude-haiku-5-5", "claude-opus-5-5"]);
    }

    #[test]
    fn phase_transition_reruns_strategy_busy_tracks_it_and_leaving_combat_resets_it() {
        use super::combat::tests::frame;
        let strat_calls = Arc::new(AtomicU64::new(0));
        let sc = strat_calls.clone();
        let base = spawn_mock(move |_, path, _, _| match path {
            "/api/strategy" => {
                let n = sc.fetch_add(1, Ordering::SeqCst);
                let plan = json!({
                    "winCondition": format!("Phase {n} plan"),
                    "targetOrder": ["slug:1"],
                    "threats": [],
                    "potionPolicy": "",
                    "hpBudget": -1,
                    "holdCards": ["DEFEND", "HALLUCINATED_CARD"]
                });
                (200, "", anthropic_response(&plan))
            }
            "/api/model" => {
                let reply = json!({
                    "headline": "Turn brief",
                    "planStyle": "balanced",
                    "summary": "Keep fighting",
                    "priorityTarget": "slug:1",
                    "targetReason": "",
                    "contingencies": [],
                    "coopNote": "",
                    "cardGuides": [{"ref":"hand:a","role":"defend","priority":1,"target":"","note":""}],
                    "openingSteps": []
                });
                (200, "", anthropic_response(&reply))
            }
            _ => (200, "", "{}".into()),
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = two_role_coach(dir.path(), base);
        let mut f = frame();
        f["options"][0]["id"] = json!("DEFEND");
        coach.update(&f);
        assert!(coach.busy(), "busy() must be true while strategy is pending");
        wait_for(&mut coach, |c| !c.strategy_pending() && c.live_state != LiveState::Waiting);
        assert_eq!(strat_calls.load(Ordering::SeqCst), 1);
        assert_eq!(coach.strategy.strategy.as_ref().unwrap().hold_cards, vec!["DEFEND"]);

        // Spawning a new enemy triggers Phase 1 strategy even though Phase 0 strategy is Some!
        f["enemies"].as_array_mut().unwrap().push(json!({"id":"slug:3","name":"Slug","hp":20,"damage":5,"hits":1}));
        coach.update(&f);
        assert!(coach.strategy_pending());
        assert!(coach.busy(), "busy() must remain true while Phase 1 strategy is pending");
        wait_for(&mut coach, |c| !c.strategy_pending());
        assert_eq!(strat_calls.load(Ordering::SeqCst), 2);
        assert_eq!(coach.strategy.strategy.as_ref().unwrap().win_condition, "Phase 1 plan");

        // Leaving combat clears cached strategy cleanly.
        coach.update(&reward_frame("after-combat"));
        assert!(coach.strategy.strategy.is_none());
        assert!(!coach.strategy_pending());
    }

    #[test]
    fn planned_step_before_unsimulated_card_and_copy_swap_keep_briefing_intact() {
        let mut f = combat::tests::frame();
        f["options"][0] = json!({"key":"hand:a","id":"STRIKE","name":"Strike","kind":"card","cardType":"Attack",
            "cost":1,"damage":6,"damageByTarget":{"slug:1":6,"slug:2":6},"damageModel":{"slug:1":[6.0,1.0,null],"slug:2":[6.0,1.0,null]},
            "powered":true,"hits":1,"target":"AnyEnemy","targets":["slug:1","slug:2"],"playable":true,
            "applies":[{"power":"VULNERABLE_POWER","amount":2,"to":"target"}]});
        f["options"][1] = json!({"key":"hand:b","id":"STRIKE","name":"Strike","kind":"card","cardType":"Attack",
            "cost":1,"damage":6,"damageByTarget":{"slug:1":6,"slug:2":6},"damageModel":{"slug:1":[6.0,1.0,null],"slug:2":[6.0,1.0,null]},
            "powered":true,"hits":1,"target":"AnyEnemy","targets":["slug:1","slug:2"],"playable":true,
            "applies":[{"power":"VULNERABLE_POWER","amount":2,"to":"target"}]});
        f["options"][2] = json!({"key":"hand:c","id":"POMMEL","name":"Pommel","kind":"card","cardType":"Attack",
            "cost":1,"damage":9,"draw":1,"effectsIncomplete":true,"target":"AnyEnemy","targets":["slug:1","slug:2"],"playable":true});
        let reply = json!({
            "headline": "Apply Vulnerable then draw",
            "planStyle": "aggressive",
            "summary": "Debuff first, then Pommel Strike.",
            "priorityTarget": "slug:1",
            "targetReason": "Front target",
            "cardGuides": [
                {"ref":"hand:a","role":"opener","priority":1,"target":"slug:1","note":"Debuff"},
                {"ref":"hand:c","role":"core","priority":2,"target":"slug:1","note":"Draw"}
            ],
            "openingSteps": [
                {"ref":"hand:a","target":"slug:1","why":"Apply Vulnerable"},
                {"ref":"hand:c","target":"slug:1","why":"Hit and draw"}
            ]
        });
        let (plan, _) = combat::parse(&f, reply).unwrap();
        let advice = Advice { combat_plan: Some(plan), ..Default::default() };
        let anchor = BriefingAnchor::start(&f, &advice).unwrap();
        let strategy = strategy::StrategyTracker::default();

        // Play identical copy hand:b instead of hand:a on slug:1, which applies Vulnerable to slug:1.
        combat::tests::play(&mut f, "hand:b", "slug:1");
        f["enemies"][0]["hp"] = json!(12);
        f["enemies"][0]["powers"] = json!([{"id":"VULNERABLE_POWER","amount":2}]);
        let live = anchor.reconciled(&f, false, &strategy);
        let b = live.combat_plan.as_ref().unwrap().briefing.as_ref().unwrap();
        assert!(!b.needs_reassessment, "following step 0 before unsimulated step 1 must not self-invalidate");
        assert_eq!(live.choice.as_deref(), Some("hand:c"));
        assert_eq!(b.opening_next, 1);
    }

    #[test]
    fn failed_live_and_manual_cancel_do_not_auto_retrigger_in_same_turn() {
        use super::combat::tests::frame;
        let calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let base = spawn_mock(move |_, path, _, _| {
            if path == "/api/model" {
                let n = count.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    return (500, "", "{\"error\":{\"message\":\"boom\"}}".into());
                }
                thread::sleep(Duration::from_millis(120));
            }
            (200, "", "{}".into())
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = two_role_coach(dir.path(), base);
        coach.settings.auto_strategy = false;
        coach.settings.combat_auto_mode = AutoMode::Always;
        coach.settings.auto_turn_budget = 3;

        let mut f = frame();
        coach.update(&f);
        finish_live(&mut coach);
        assert!(matches!(coach.live_state, LiveState::Failed(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Board changes in the same turn must NOT auto-retry a failed request!
        f["combatTurn"]["allyPlays"] = json!(1);
        coach.update(&f);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(matches!(coach.live_state, LiveState::Failed(_)));

        // Manual retry starts a new request; cancelling it must NOT auto-restart when ready toggles.
        coach.request_combat_with_focus(None, true);
        coach.poll();
        assert_eq!(coach.live_state, LiveState::Waiting);
        coach.cancel_combat();
        assert_eq!(coach.live_state, LiveState::CombatReady);
        f["combatTurn"]["ready"] = json!(false);
        coach.update(&f);
        f["combatTurn"]["ready"] = json!(true);
        coach.update(&f);
        assert_eq!(coach.live_state, LiveState::CombatReady, "Cancel must stay suppressed for the rest of the turn");
    }

    #[test]
    fn skill_brackets_compose_and_custom_tier_pack_validates_patch_changes() {
        assert_eq!(CodexBracket::All.compose(1), "solo");
        assert_eq!(CodexBracket::A10.compose(1), "solo:a10");
        assert_eq!(CodexBracket::Wr50.compose(1), "solo:wr50");
        assert_eq!(CodexBracket::Wr50.compose(2), "2p:a10");

        let base = spawn_mock(|_, path, _, _| {
            if path.starts_with("/api/runs/metrics/cards?") {
                assert!(path.contains("bracket=solo%3Awr50%3Av0.114.0"));
                return (
                    200,
                    "",
                    json!({
                        "character": "IRONCLAD",
                        "bracket": "solo:wr50:v0.114.0",
                        "rows": [
                            {"id": "ASHEN_STRIKE", "offered": 250, "tier": "B", "win_rate": 52.0, "pick_rate": 21.0},
                            {"id": "BODY_SLAM", "offered": 220, "tier": "C", "win_rate": 48.0, "pick_rate": 14.0}
                        ]
                    })
                    .to_string(),
                );
            }
            if path.starts_with("/api/changelogs/0.114.0") {
                return (
                    200,
                    "",
                    json!({
                        "game_version": "0.114.0",
                        "categories": [{
                            "id": "cards",
                            "added": [],
                            "removed": [],
                            "changed": [{"id": "BODY_SLAM", "changes": [{"field": "cost"}]}]
                        }]
                    })
                    .to_string(),
                );
            }
            if path == "/api/tierlists/shared/test_share" {
                return (
                    200,
                    "",
                    json!({
                        "title": "Community A10",
                        "entity_type": "cards",
                        "username": "TopRunner",
                        "tiers": [
                            {"id": "s", "label": "S", "color": "#ffd700", "items": ["ASHEN_STRIKE"]}
                        ]
                    })
                    .to_string(),
                );
            }
            (404, "", "{}".into())
        });

        let (pack, _) = tier_pack::parse_pack_input(
            "[IRONCLAD]\nS: Ashen Strike - exhaust core\nA: Body Slam - block payoff\n",
            "My Pack",
            "Tester",
            "v0.113.1",
        )
        .unwrap();

        let http = remote::client().unwrap();
        let mut codex = remote::Codex::with_base_url(&base);
        let frame = decision::semantic(&json!({
            "gameVersion": "v0.114.0",
            "screen": "reward",
            "run": {"character": "IRONCLAD", "playerCount": 1, "act": 1},
            "options": [
                {"id": "ASHEN_STRIKE", "kind": "card", "name": "Ashen Strike"},
                {"id": "BODY_SLAM", "kind": "card", "name": "Body Slam"}
            ]
        }));

        // Both mode: Codex first, custom second; unchanged custom stays graded while changed card is invalidated.
        let stats_both = codex.data_with_tiers(
            &http,
            &frame,
            false,
            true,
            remote::TierQuery {
                bracket: CodexBracket::Wr50,
                display: TierDisplayMode::Both,
                custom_pack: Some(&pack),
            },
            || true,
        );
        let preview_both = remote::preview(&frame, &stats_both, true).unwrap();
        let ash = preview_both
            .insights
            .iter()
            .find(|i| i.id == "ASHEN_STRIKE")
            .unwrap();
        assert_eq!(ash.card_tiers.len(), 2);
        assert_eq!(ash.badge_tier().as_deref(), Some("B"));
        assert_eq!(ash.tier_label(true).as_deref(), Some("Tier B · My Pack S"));
        assert_eq!(ash.card_tiers[1].basis, card_tier::TierBasis::AcrossPatches);
        assert_eq!(ash.card_tiers[1].note.as_deref(), Some("exhaust core"));

        let slam = preview_both
            .insights
            .iter()
            .find(|i| i.id == "BODY_SLAM")
            .unwrap();
        assert_eq!(slam.card_tiers.len(), 2);
        assert_eq!(slam.card_tiers[1].basis, card_tier::TierBasis::CardChanged);
        assert!(slam.card_tiers[1].grade.is_none());

        // CustomFirst mode puts custom grade on the compact HUD badge.
        let stats_custom = codex.data_with_tiers(
            &http,
            &frame,
            false,
            true,
            remote::TierQuery {
                bracket: CodexBracket::Wr50,
                display: TierDisplayMode::CustomFirst,
                custom_pack: Some(&pack),
            },
            || true,
        );
        let preview_custom = remote::preview(&frame, &stats_custom, true).unwrap();
        let ash_custom = preview_custom
            .insights
            .iter()
            .find(|i| i.id == "ASHEN_STRIKE")
            .unwrap();
        assert_eq!(ash_custom.badge_tier().as_deref(), Some("S"));

        // Shared tier list endpoint fetch & parse.
        let shared = remote::fetch_shared_tierlist_at(&http, &base, None, "test_share", true).unwrap();
        let (shared_pack, report) = tier_pack::parse_codex_shared_tierlist("test_share", &shared).unwrap();
        assert_eq!(shared_pack.name, "Community A10");
        assert_eq!(report.matched, 1);

        // Offline custom-only stats keep older-patch grades visible as CustomUnverified.
        let offline_stats = remote::custom_only_stats(&frame, &pack);
        let offline_preview = remote::preview(&frame, &offline_stats, true).unwrap();
        let ash_offline = offline_preview
            .insights
            .iter()
            .find(|i| i.id == "ASHEN_STRIKE")
            .unwrap();
        assert_eq!(ash_offline.badge_tier().as_deref(), Some("S"));
        assert_eq!(
            ash_offline.card_tiers[0].basis,
            card_tier::TierBasis::CustomUnverified
        );
    }
}
