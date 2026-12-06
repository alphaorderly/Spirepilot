use super::decision::{self, items, s, tr};
use super::settings::{CodexBracket, TierDisplayMode};
use super::{map, Advice, CodexMeta, Purchase};
use serde_json::Value;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct AdviceCacheKey {
    pub(super) input: String,
    pub(super) profile_id: String,
    pub(super) provider: String,
    pub(super) model: String,
    pub(super) effort: String,
    pub(super) thinking: String,
    pub(super) max_tokens: u32,
    pub(super) codex_bracket: CodexBracket,
    pub(super) tier_display: TierDisplayMode,
    pub(super) active_tier_pack: String,
    pub(super) en: bool,
}

pub(super) const ADVICE_CACHE_LIMIT: usize = 16;

#[derive(Clone)]
struct ShopItemSpec {
    id: String,
    kind: String,
    cost: i64,
}

pub(super) struct ShopTracking {
    gold: i64,
    remaining: Vec<ShopItemSpec>,
    advice: Advice,
}

impl ShopTracking {
    pub(super) fn start(frame: &Value, advice: &Advice) -> Option<Self> {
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

    pub(super) fn observe(&mut self, frame: &Value) -> Option<Option<Advice>> {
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

#[derive(Clone, Debug)]
pub(crate) struct MapPlanContext {
    pub(crate) next_key: Option<String>,
    pub(crate) remaining_summary: String,
    pub(crate) remaining_path: Vec<String>,
    pub(crate) detail: String,
    pub(crate) baseline: Value,
    pub(crate) replan_reason: Option<String>,
    pub(crate) diverged: bool,
}

fn count_labels(list: &[Value], include_upgrade: bool) -> std::collections::BTreeMap<String, u32> {
    let mut counts = std::collections::BTreeMap::new();
    for item in list {
        if item.is_null() {
            continue;
        }
        let id = decision::model(item);
        if id.is_empty() {
            continue;
        }
        let label = if include_upgrade && decision::upgraded(item) {
            format!("{id}+")
        } else {
            id.to_owned()
        };
        *counts.entry(label).or_insert(0) += 1;
    }
    counts
}

fn format_counted(counts: &std::collections::BTreeMap<String, u32>) -> Vec<String> {
    counts
        .iter()
        .map(|(k, &n)| if n > 1 { format!("{k} x{n}") } else { k.clone() })
        .collect()
}

fn diff_counted(
    before: &std::collections::BTreeMap<String, u32>,
    after: &std::collections::BTreeMap<String, u32>,
) -> (Vec<String>, Vec<String>) {
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for (k, &n) in after {
        let prev = before.get(k).copied().unwrap_or(0);
        if n > prev {
            let d = n - prev;
            added.push(if d > 1 { format!("{k} x{d}") } else { k.clone() });
        }
    }
    for (k, &n) in before {
        let now = after.get(k).copied().unwrap_or(0);
        if n > now {
            let d = n - now;
            removed.push(if d > 1 { format!("{k} x{d}") } else { k.clone() });
        }
    }
    (added, removed)
}

pub(crate) fn compact_map_snapshot(frame: &Value) -> Value {
    let run = &frame["run"];
    let deck = count_labels(items(run, "deck"), true);
    let relics = count_labels(items(run, "relics"), false);
    let potions = count_labels(items(run, "potions"), false);
    let mut snap = serde_json::json!({
        "floor": run["floor"],
        "actFloor": run["actFloor"],
        "hp": run["hp"],
        "maxHp": run["maxHp"],
        "gold": run["gold"],
        "deckSize": items(run, "deck").len(),
        "deck": deck,
        "relics": relics,
        "potions": potions,
    });
    if let Some(boots) = decision::number(&frame["map"], "boots").filter(|&b| b > 0) {
        snap["boots"] = serde_json::json!(boots);
    }
    let allies: Vec<Value> = items(frame, "allies")
        .iter()
        .filter(|a| a["isSelf"] == false)
        .map(|a| {
            serde_json::json!({
                "id": a["id"],
                "character": a["character"],
                "hp": a["hp"],
                "maxHp": a["maxHp"],
                "gold": a["gold"],
            })
        })
        .collect();
    if !allies.is_empty() {
        snap["allies"] = Value::Array(allies);
    }
    snap
}

fn map_from_json_counts(v: &Value) -> std::collections::BTreeMap<String, u32> {
    v.as_object()
        .map(|m| {
            m.iter()
                .filter_map(|(k, val)| Some((k.clone(), val.as_u64()? as u32)))
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn compact_map_diff(before: &Value, now: &Value) -> Value {
    let hp_before = decision::number(before, "hp");
    let hp_now = decision::number(now, "hp");
    let max_hp_before = decision::number(before, "maxHp");
    let max_hp_now = decision::number(now, "maxHp");
    let gold_before = decision::number(before, "gold");
    let gold_now = decision::number(now, "gold");
    let floor_before = decision::number(before, "floor");
    let floor_now = decision::number(now, "floor");

    let (deck_added, deck_removed) = diff_counted(
        &map_from_json_counts(&before["deck"]),
        &map_from_json_counts(&now["deck"]),
    );
    let (relics_added, relics_removed) = diff_counted(
        &map_from_json_counts(&before["relics"]),
        &map_from_json_counts(&now["relics"]),
    );
    let (potions_added, potions_removed) = diff_counted(
        &map_from_json_counts(&before["potions"]),
        &map_from_json_counts(&now["potions"]),
    );

    let mut out = serde_json::Map::new();
    if let (Some(a), Some(b)) = (floor_before, floor_now) {
        out.insert("floorsElapsed".into(), serde_json::json!(b - a));
    }
    if let (Some(a), Some(b)) = (hp_before, hp_now) {
        if a != b {
            out.insert("hpDelta".into(), serde_json::json!(b - a));
        }
    }
    if let (Some(a), Some(b)) = (max_hp_before, max_hp_now) {
        if a != b {
            out.insert("maxHpDelta".into(), serde_json::json!(b - a));
        }
    }
    if let (Some(a), Some(b)) = (gold_before, gold_now) {
        if a != b {
            out.insert("goldDelta".into(), serde_json::json!(b - a));
        }
    }
    if !deck_added.is_empty() {
        out.insert("cardsAdded".into(), serde_json::json!(deck_added));
    }
    if !deck_removed.is_empty() {
        out.insert("cardsRemoved".into(), serde_json::json!(deck_removed));
    }
    if !relics_added.is_empty() {
        out.insert("relicsAdded".into(), serde_json::json!(relics_added));
    }
    if !relics_removed.is_empty() {
        out.insert("relicsRemoved".into(), serde_json::json!(relics_removed));
    }
    if !potions_added.is_empty() {
        out.insert("potionsAdded".into(), serde_json::json!(potions_added));
    }
    if !potions_removed.is_empty() {
        out.insert("potionsRemoved".into(), serde_json::json!(potions_removed));
    }
    if before["boots"] != now["boots"] {
        out.insert("bootsBefore".into(), before["boots"].clone());
        out.insert("bootsNow".into(), now["boots"].clone());
    }
    if before["allies"] != now["allies"] {
        out.insert("alliesBefore".into(), before["allies"].clone());
        out.insert("alliesNow".into(), now["allies"].clone());
    }
    Value::Object(out)
}

pub(crate) fn compact_run_view(snapshot: &Value) -> Value {
    let mut out = serde_json::json!({
        "floor": snapshot["floor"],
        "hp": snapshot["hp"],
        "maxHp": snapshot["maxHp"],
        "gold": snapshot["gold"],
        "deckSize": snapshot["deckSize"],
        "relics": format_counted(&map_from_json_counts(&snapshot["relics"])),
        "potions": format_counted(&map_from_json_counts(&snapshot["potions"])),
    });
    if !snapshot["boots"].is_null() {
        out["boots"] = snapshot["boots"].clone();
    }
    if snapshot["allies"].is_array() {
        out["allies"] = snapshot["allies"].clone();
    }
    out
}

pub(super) struct MapTracking {
    session: String,
    act: i64,
    planned_nodes: Vec<(i32, i32)>,
    detail: String,
    source: String,
    meta: Option<CodexMeta>,
    baseline: Value,
}

impl MapTracking {
    pub(super) fn from_advice(frame: &Value, advice: &Advice) -> Option<Self> {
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
            baseline: compact_map_snapshot(frame),
        })
    }

    pub(super) fn matches(&self, frame: &Value) -> bool {
        let session = s(frame, "session");
        if self.session != session {
            return false;
        }
        // Preserve Act 2/3 tracking across brief room-transition frames where `run.act` is absent.
        match decision::number(&frame["run"], "act") {
            Some(act) => self.act == act,
            None => true,
        }
    }

    pub(super) fn preview_advice(&self, frame: &Value, en: bool, keep_choice: bool) -> Option<Advice> {
        let graph = map::rooms(&frame["map"]);
        if graph.is_empty() {
            return None;
        }
        let cur = decision::number(&frame["map"]["current"], "col")
            .zip(decision::number(&frame["map"]["current"], "row"))
            .and_then(|(c, r)| Some((c.try_into().ok()?, r.try_into().ok()?)));
        let options = items(frame, "options");
        let damage = map::RoomDamage::from_context(&Value::Null, &frame["map"], &frame["run"]);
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

    pub(super) fn plan_context(
        &self,
        frame: &Value,
        en: bool,
        replan_reason: Option<String>,
    ) -> Option<MapPlanContext> {
        let graph = map::rooms(&frame["map"]);
        if graph.is_empty() {
            return None;
        }
        let cur = decision::number(&frame["map"]["current"], "col")
            .zip(decision::number(&frame["map"]["current"], "row"))
            .and_then(|(c, r)| Some((c.try_into().ok()?, r.try_into().ok()?)));
        let options = items(frame, "options");
        let damage = map::RoomDamage::from_context(&Value::Null, &frame["map"], &frame["run"]);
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
        let remaining_path = primary
            .nodes
            .iter()
            .map(|(c, r)| format!("{c},{r}"))
            .collect();
        Some(MapPlanContext {
            next_key: Some(primary.option_key),
            remaining_summary: primary.name,
            remaining_path,
            detail: self.detail.clone(),
            baseline: self.baseline.clone(),
            replan_reason,
            diverged: false,
        })
    }

    pub(super) fn off_route_context(&self) -> MapPlanContext {
        let remaining_path = self
            .planned_nodes
            .iter()
            .map(|(c, r)| format!("{c},{r}"))
            .collect();
        MapPlanContext {
            next_key: None,
            remaining_summary: String::new(),
            remaining_path,
            detail: self.detail.clone(),
            baseline: self.baseline.clone(),
            replan_reason: Some("Player diverged from the previously planned route.".into()),
            diverged: true,
        }
    }
}

pub(super) fn local_map_preview(frame: &Value, en: bool) -> Option<Advice> {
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
