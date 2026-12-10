use super::decision::{self, items, s, tr};
use super::settings::{CodexBracket, TierDisplayMode};
use super::{map, Advice, OptionInsight, Purchase};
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
    stock_before: usize,
}

fn count_shop_stock(options: &[Value], id: &str, kind: &str, cost: i64) -> usize {
    options
        .iter()
        .filter(|o| {
            decision::model(o) == id
                && s(o, "kind") == kind
                && decision::number(o, "cost") == Some(cost)
        })
        .count()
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
        if bundle.keys.is_empty() {
            return None;
        }
        let options = items(frame, "options");
        let mut remaining = Vec::with_capacity(bundle.keys.len());
        for k in &bundle.keys {
            let opt = options.iter().find(|o| decision::key(o) == k)?;
            let id = decision::model(opt).to_owned();
            let kind = s(opt, "kind").to_owned();
            let cost = decision::number(opt, "cost")?;
            let stock_before = count_shop_stock(options, &id, &kind, cost);
            remaining.push(ShopItemSpec {
                id,
                kind,
                cost,
                stock_before,
            });
        }
        Some(Self {
            gold,
            remaining,
            advice: advice.clone(),
        })
    }

    pub(super) fn observe(&mut self, frame: &Value, en: bool) -> Option<Option<Advice>> {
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
        if spent < 0 {
            return None;
        }
        if spent == 0 {
            if self.remaining.is_empty() {
                let leave_present = self
                    .advice
                    .choice
                    .as_deref()
                    .is_some_and(|k| items(frame, "options").iter().any(|o| decision::key(o) == k));
                return leave_present.then(|| Some(self.advice.clone()));
            }
            return Some(None);
        }
        if self.remaining.is_empty() {
            return None;
        }
        let options = items(frame, "options");
        // Try dropping one purchased bundle item whose price matches the gold delta and whose shelf stock dropped.
        let mut chosen_drop = None;
        for (idx, item) in self.remaining.iter().enumerate() {
            if item.cost != spent {
                continue;
            }
            let current_stock = count_shop_stock(options, &item.id, &item.kind, item.cost);
            if current_stock >= item.stock_before {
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
        for item in &mut self.remaining {
            item.stock_before = count_shop_stock(options, &item.id, &item.kind, item.cost);
        }
        self.gold = new_gold;
        if matched_keys.is_empty() {
            let leave_opt = options.iter().find(|o| {
                (matches!(s(o, "kind"), "leave" | "pass")
                    || s(o, "id").eq_ignore_ascii_case("LEAVE"))
                    && decision::legal(o, &frame["run"], "shop")
            })?;
            let leave_key = decision::key(leave_opt).to_owned();
            let done_msg = tr(
                en,
                "계획한 구매를 마쳤습니다. 상점을 나가세요.",
                "Planned purchases complete. Leave the shop.",
            )
            .to_owned();
            let mut next_advice = self.advice.clone();
            next_advice.choice = Some(leave_key.clone());
            next_advice.purchases.clear();
            next_advice.detail = done_msg.clone();
            next_advice.insights = vec![OptionInsight {
                key: leave_key,
                id: decision::model(leave_opt).to_owned(),
                name: tr(en, "상점 나가기", "Leave shop").to_owned(),
                summary: done_msg,
                ..Default::default()
            }];
            self.advice = next_advice.clone();
            return Some(Some(next_advice));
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

#[derive(Clone)]
struct SelectItemSpec {
    id: String,
    upgraded: bool,
}

/// Tracks remaining planned cards on a non-combat multi-card selection screen (e.g. Transform 2 /
/// Remove 2 / Upgrade 2) so picking the first card in Co-op / LLM fallback updates the remaining
/// recommendations locally without losing advice or making extra LLM calls.
pub(super) struct MultiSelectTracking {
    screen: String,
    subscreen: String,
    selected_count: i64,
    remaining: Vec<SelectItemSpec>,
    advice: Advice,
}

impl MultiSelectTracking {
    pub(super) fn start(frame: &Value, advice: &Advice) -> Option<Self> {
        let screen = s(frame, "screen");
        if decision::in_combat(frame)
            || !matches!(screen, "selection" | "upgrade")
            || advice.choices.len() < 2
        {
            return None;
        }
        let options = items(frame, "options");
        let mut remaining = Vec::with_capacity(advice.choices.len());
        for k in &advice.choices {
            let opt = options.iter().find(|o| decision::key(o) == k)?;
            remaining.push(SelectItemSpec {
                id: decision::model(opt).to_owned(),
                upgraded: decision::upgraded(opt),
            });
        }
        Some(Self {
            screen: screen.to_owned(),
            subscreen: s(frame, "subscreen").to_owned(),
            selected_count: decision::number(frame, "selectedCount").unwrap_or(0),
            remaining,
            advice: advice.clone(),
        })
    }

    pub(super) fn observe(&mut self, frame: &Value) -> Option<Option<Advice>> {
        let screen = s(frame, "screen");
        if decision::in_combat(frame) {
            return None;
        }
        if screen != self.screen || s(frame, "subscreen") != self.subscreen {
            if screen == "idle" || (screen == "map" && items(frame, "options").is_empty()) {
                return Some(None);
            }
            return None;
        }
        let new_selected = decision::number(frame, "selectedCount").unwrap_or(0);
        if new_selected == self.selected_count {
            return Some(None);
        }
        if new_selected < self.selected_count {
            return None;
        }
        let delta = (new_selected - self.selected_count) as usize;
        let options = items(frame, "options");
        let non_skip_present = options
            .iter()
            .any(|o| s(o, "kind") != "skip" && !s(o, "id").eq_ignore_ascii_case("SKIP"));
        if !non_skip_present || delta >= self.remaining.len() {
            return None;
        }

        // Remove the newly picked card(s) from `self.remaining` if they match `selectedCards`,
        // or by dropping `delta` planned item(s) whose remaining siblings are all still offered.
        let picked_specs: Vec<(String, bool)> = items(frame, "selectedCards")
            .iter()
            .map(|c| (decision::model(c).to_owned(), decision::upgraded(c)))
            .collect();

        let mut next_remaining = self.remaining.clone();
        if !picked_specs.is_empty() {
            let mut dropped = 0usize;
            for (pid, pup) in picked_specs.iter().rev() {
                if dropped >= delta {
                    break;
                }
                if let Some(pos) = next_remaining
                    .iter()
                    .position(|r| r.id == *pid && r.upgraded == *pup)
                {
                    next_remaining.remove(pos);
                    dropped += 1;
                }
            }
            if dropped < delta {
                return None;
            }
        } else if delta == 1 {
            // Fallback when `selectedCards` is absent: drop the first planned item whose remaining
            // items all exist in the current `options`.
            let mut found_drop = None;
            for drop_idx in 0..next_remaining.len() {
                let mut used = vec![false; options.len()];
                let mut ok = true;
                for (j, item) in next_remaining.iter().enumerate() {
                    if j == drop_idx {
                        continue;
                    }
                    if let Some((oi, _)) = options.iter().enumerate().find(|(oi, o)| {
                        !used[*oi]
                            && s(o, "kind") != "skip"
                            && decision::model(o) == item.id
                            && decision::upgraded(o) == item.upgraded
                    }) {
                        used[oi] = true;
                    } else {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    found_drop = Some(drop_idx);
                    break;
                }
            }
            next_remaining.remove(found_drop?);
        } else {
            return None;
        }

        // Map every remaining planned item to its updated option key in the new frame.
        let mut used = vec![false; options.len()];
        let mut matched_keys = Vec::with_capacity(next_remaining.len());
        for item in &next_remaining {
            let (oi, opt) = options.iter().enumerate().find(|(oi, o)| {
                !used[*oi]
                    && s(o, "kind") != "skip"
                    && decision::model(o) == item.id
                    && decision::upgraded(o) == item.upgraded
            })?;
            used[oi] = true;
            matched_keys.push(decision::key(opt).to_owned());
        }
        if matched_keys.is_empty() {
            return None;
        }

        self.remaining = next_remaining;
        self.selected_count = new_selected;

        let mut next_advice = self.advice.clone();
        next_advice.choice = matched_keys.first().cloned();
        next_advice.choices = if matched_keys.len() > 1 {
            matched_keys
        } else {
            Vec::new()
        };

        let mut used_insights = vec![false; next_advice.insights.len()];
        let mut remapped = Vec::new();
        for o in options {
            let id = decision::model(o);
            let name = decision::name(o);
            if let Some((ii, ins)) = next_advice.insights.iter().enumerate().find(|(ii, i)| {
                !used_insights[*ii] && (i.id == id || (!name.is_empty() && i.name == name))
            }) {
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
