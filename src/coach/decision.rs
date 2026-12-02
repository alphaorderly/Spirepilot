mod choices;
mod combat;
mod map;
mod reward;
mod shop;

use super::{Advice, Route};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};

pub fn items<'a>(v: &'a Value, field: &str) -> &'a [Value] {
    v[field].as_array().map(Vec::as_slice).unwrap_or_default()
}
pub fn s<'a>(v: &'a Value, field: &str) -> &'a str {
    v[field].as_str().unwrap_or("")
}
pub fn number(v: &Value, field: &str) -> Option<i64> {
    v[field]
        .as_i64()
        .or_else(|| v[field].as_str()?.parse().ok())
}
pub fn key(v: &Value) -> &str {
    v["key"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| s(v, "id"))
}
pub fn model(v: &Value) -> &str {
    v["modelId"]
        .as_str()
        .or(v["id"].as_str())
        .or(v.as_str())
        .unwrap_or("")
        .rsplit('.')
        .next()
        .unwrap_or("")
}
pub fn name(v: &Value) -> &str {
    v["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| model(v))
}
pub fn tr<'a>(en: bool, ko: &'a str, eng: &'a str) -> &'a str {
    if en {
        eng
    } else {
        ko
    }
}
pub fn card(id: &str) -> Option<&'static Value> {
    static CATALOG: OnceLock<HashMap<String, Value>> = OnceLock::new();
    CATALOG
        .get_or_init(|| {
            let cards: Vec<Value> = serde_json::from_str(include_str!("../../assets/cards.json"))
                .expect("valid bundled card catalog");
            cards
                .into_iter()
                .map(|v| (s(&v, "id").to_owned(), v))
                .collect()
        })
        .get(id)
}
pub(super) fn upgraded(v: &Value) -> bool {
    [
        "upgrades",
        "upgrade",
        "upgradeLevel",
        "current_upgrade_level",
    ]
    .iter()
    .any(|k| number(v, k).is_some_and(|n| n > 0))
        || v["upgraded"] == true
}
fn printed(v: &Value) -> Option<&'static Value> {
    let c = card(model(v))?;
    if upgraded(v) {
        c.get("upgrade").filter(|x| x.is_object())
    } else {
        Some(c)
    }
}
pub fn plain(t: &str) -> String {
    let mut clean = String::new();
    let mut rest = t;
    while let Some((before, tag)) = rest.split_once('[') {
        clean.push_str(before);
        let Some((name, after)) = tag.split_once(']') else {
            clean.push('[');
            rest = tag;
            break;
        };
        rest = after;
        match name {
            "img" => {
                if let Some((path, after_image)) = rest.split_once("[/img]") {
                    if path.contains("energy") {
                        clean.push('⚡');
                    } else if path.contains("star") {
                        clean.push('★');
                    }
                    rest = after_image;
                }
            }
            "E" => clean.push('⚡'),
            "STAR" => clean.push('★'),
            _ => {}
        }
    }
    clean.push_str(rest);
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn desc(v: &Value) -> String {
    let text = v["description"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| printed(v)?.get("description")?.as_str())
        .unwrap_or("");
    plain(text)
}
pub fn legal(v: &Value, run: &Value, screen: &str) -> bool {
    if key(v).is_empty() || v["enabled"] == false || v["playable"] == false {
        return false;
    }
    if screen == "shop" {
        if let (Some(gold), Some(cost)) = (number(run, "gold"), number(v, "cost")) {
            if gold < cost {
                return false;
            }
        }
        if s(v, "kind") == "potion" {
            if let Some(cap) = number(run, "potionCapacity") {
                if (items(run, "potions")
                    .iter()
                    .filter(|p| !p.is_null())
                    .count() as i64)
                    >= cap
                {
                    return false;
                }
            }
        }
    }
    if screen == "combat" {
        if s(v, "target") == "AnyEnemy" && items(v, "targets").is_empty() {
            return false;
        }
        if let (Some(energy), Some(cost)) = (number(run, "energy"), number(v, "cost")) {
            if cost > energy {
                return false;
            }
        }
    }
    true
}
fn only(v: &Value, fields: &[&str]) -> Value {
    Value::Object(
        fields
            .iter()
            .filter_map(|k| Some(((*k).to_owned(), v.get(k)?.clone())))
            .collect(),
    )
}
// Screen coordinates and process/user identifiers never enter model inputs or decision identity.
const ITEM_FIELDS: &[&str] = &[
    "id",
    "key",
    "modelId",
    "name",
    "description",
    "kind",
    "enabled",
    "playable",
    "target",
    "targets",
    "amount",
    "cost",
    "costsX",
    "costX",
    "upgrade",
    "upgradeable",
    "enchantmentAmount",
    "hittable",
    "mapKind",
    "proceed",
    "cards",
    "cardType",
    "type",
    "upgrades",
    "upgradeLevel",
    "upgraded",
    "damage",
    "baseDamage",
    "hits",
    "block",
    "draw",
    "heal",
    "hp",
    "maxHp",
    "intent",
    "intents",
    "powers",
    "stacks",
    "enchantment",
    "affliction",
    "rarity",
    "currentDescription",
    "upgradedDescription",
    "energy",
    "maxEnergy",
    "counter",
    "storedCards",
    "col",
    "row",
    "route",
    "healthChange",
    "goldChange",
    "status",
    "currentPrice",
    "roomType",
    "effect",
    "choices",
    "riders",
    "modifiers",
];
pub fn semantic(frame: &Value) -> Value {
    let mut out = only(
        frame,
        &[
            "protocol",
            "gameVersion",
            "session",
            "screen",
            "eventId",
            "room",
            "turn",
            "canSkip",
            "description",
            "screenId",
            "subscreen",
            "prompt",
            "runStartTime",
            "playerId",
        ],
    );
    let r = &frame["run"];
    let mut run = only(
        r,
        &[
            "character",
            "floor",
            "act",
            "hp",
            "maxHp",
            "gold",
            "energy",
            "block",
            "turn",
            "playerCount",
            "players",
            "drawCount",
            "discardPile",
            "exhaustPile",
            "stars",
            "potionCapacity",
            "ascension",
            "runStartTime",
            "startTime",
            "boss",
            "bossName",
            "roomType",
            "currentRoom",
            "nextRooms",
            "bossId",
            "maxEnergy",
            "playerId",
        ],
    );
    for f in ["deck", "relics", "potions", "hand", "powers"] {
        if let Some(a) = r[f].as_array() {
            run[f] = a
                .iter()
                .map(|i| {
                    if i.is_object() {
                        only(i, ITEM_FIELDS)
                    } else {
                        i.clone()
                    }
                })
                .collect();
        }
    }
    out["run"] = run;
    for f in ["options", "enemies"] {
        out[f] = items(frame, f)
            .iter()
            .map(|i| only(i, ITEM_FIELDS))
            .collect();
    }
    if s(frame, "screen") == "map" || s(frame, "screen") == "ancient" {
        out["map"] = only(
            &frame["map"],
            &["current", "boots", "act", "col", "row", "visited"],
        );
        out["map"]["nodes"] = items(&frame["map"], "nodes")
            .iter()
            .map(|n| only(n, &["col", "row", "kind", "available", "children"]))
            .collect();
    }
    out
}

fn effect_amount(text: &str, verb: &str, noun: &str) -> Option<i64> {
    let text = text.to_ascii_lowercase();
    for sentence in text.split(['.', '\n']) {
        let Some(amount) = sentence
            .trim()
            .strip_prefix(verb)
            .and_then(|t| t.strip_prefix(' '))
        else {
            continue;
        };
        let mut words = amount.split_whitespace();
        if let (Some(n), Some(effect)) = (words.next().and_then(|n| n.parse().ok()), words.next()) {
            if effect.starts_with(noun) {
                return Some(n);
            }
        }
    }
    None
}
fn card_roles(v: &Value) -> (bool, bool, bool) {
    let printed = printed(v);
    let text = plain(
        printed
            .and_then(|c| c["description"].as_str())
            .unwrap_or(""),
    );
    let kind = v["cardType"]
        .as_str()
        .or_else(|| card(model(v))?["type"].as_str())
        .unwrap_or("");
    (
        kind.eq_ignore_ascii_case("attack") || number(v, "damage").is_some_and(|n| n > 0),
        effect_amount(&text, "gain", "block").is_some()
            || number(v, "block").is_some_and(|n| n > 0),
        effect_amount(&text, "draw", "card").is_some() || number(v, "draw").is_some_and(|n| n > 0),
    )
}
fn deck_counts(run: &Value) -> [usize; 3] {
    let mut counts = [0; 3];
    for c in items(run, "deck") {
        if card(model(c)).is_some_and(|r| r["rarity"] == "Basic") {
            continue;
        }
        let (a, b, d) = card_roles(c);
        counts[0] += a as usize;
        counts[1] += b as usize;
        counts[2] += d as usize;
    }
    counts
}
#[derive(Default)]
struct Assessment {
    score: Option<f64>,
    notes: Vec<String>,
    route: Option<Route>,
}
type Rule = fn(&Value, &Value, bool) -> Assessment;
fn feature(screen: &str, en: bool) -> Option<(&'static str, Rule)> {
    Some(match screen {
        "combat" => (tr(en, "이번 턴", "Combat"), combat::assess),
        "reward" => (tr(en, "카드 보상", "Card reward"), reward::assess),
        "shop" => (tr(en, "상점", "Merchant"), shop::assess),
        "map" => (tr(en, "지도 경로", "Map route"), map::assess),
        "rest" => (tr(en, "휴식과 강화", "Rest site"), choices::rest),
        "upgrade" => (tr(en, "카드 강화", "Card upgrade"), choices::upgrade),
        "selection" => (tr(en, "카드 선택", "Card selection"), choices::event),
        "event" => (tr(en, "이벤트 선택", "Event"), choices::event),
        "ancient" => (tr(en, "고대인 선택", "Ancient"), choices::event),
        _ => return None,
    })
}
pub fn local(frame: &Value, en: bool, id: &str, stats: &Value) -> Option<Advice> {
    let screen = s(frame, "screen");
    let (title, assess) = feature(screen, en)?;
    let run = &frame["run"];
    let candidates = items(frame, "options");
    let mut options = Vec::new();
    let mut ranked = Vec::new();
    let mut seen = HashSet::new();
    let mut routes = Vec::new();
    for o in candidates {
        let oid = key(o);
        if oid.is_empty() || !seen.insert(oid) {
            continue;
        }
        let available = legal(o, run, screen);
        let detail = desc(o);
        let Assessment {
            score,
            mut notes,
            route,
        } = assess(frame, o, en);
        if let Some(path) = route.filter(|_| available) {
            routes.push(path);
        }
        let data = &stats[oid];
        let pct = data["rate"].as_f64().filter(|n| (0.0..=100.0).contains(n));
        let n = number(data, "count").unwrap_or(0);
        if let Some(p) = pct {
            notes.push(format!(
                "Spire Codex · {} {p:.1}% · n={n} · {}",
                tr(
                    en,
                    if screen == "shop" {
                        "구매율"
                    } else {
                        "선택률"
                    },
                    if screen == "shop" {
                        "buy rate"
                    } else {
                        "pick rate"
                    }
                ),
                s(data, "scope")
            ));
        }
        if !s(data, "tier").is_empty() {
            notes.push(format!(
                "Spire Codex · {} {}",
                tr(en, "등급", "Tier"),
                s(data, "tier")
            ));
        }
        if !detail.is_empty() {
            notes.push(detail);
        }
        if !available {
            notes.insert(0, tr(en, "선택 불가", "Unavailable").into());
        }
        if available {
            ranked.push((oid.to_owned(), score, pct, n, s(data, "tier").to_owned()));
        }
        options.push((name(o).to_owned(), notes.join(" · ")));
    }
    if options.is_empty() {
        return None;
    }
    let mut selection = None;
    let mut source = tr(en, "로컬 비교", "Local comparison").to_owned();
    let mut scope_note = String::new();
    if ranked.len() == 1 {
        selection = Some(ranked[0].0.clone());
    } else if !ranked.is_empty() {
        if matches!(screen, "reward" | "shop") && ranked.iter().all(|r| r.2.is_some() && r.3 >= 100)
        {
            ranked.sort_by(|a, b| b.2.unwrap().total_cmp(&a.2.unwrap()));
            if ranked[0].2.unwrap() - ranked[1].2.unwrap() >= 8. {
                selection = Some(ranked[0].0.clone());
                source = "Spire Codex".into();
            }
        }
        if selection.is_none() {
            ranked.sort_by(|a, b| {
                b.1.unwrap_or(f64::NEG_INFINITY)
                    .total_cmp(&a.1.unwrap_or(f64::NEG_INFINITY))
            });
            if ranked[0].1.is_some() && ranked[0].1 != ranked[1].1 {
                selection = Some(ranked[0].0.clone());
            }
        }
        if selection.is_none() && matches!(screen, "reward" | "shop") {
            let comparable: Vec<_> = ranked
                .iter()
                .filter(|r| {
                    candidates
                        .iter()
                        .find(|o| key(o) == r.0)
                        .is_some_and(|o| matches!(s(o, "kind"), "card" | "relic" | "potion"))
                })
                .collect();
            if comparable.len() >= 2 && comparable.iter().all(|r| r.2.is_some() && r.3 >= 100) {
                let mut by_rate = comparable.clone();
                by_rate.sort_by(|a, b| b.2.unwrap().total_cmp(&a.2.unwrap()));
                if by_rate[0].2.unwrap() - by_rate[1].2.unwrap() >= 8. {
                    selection = Some(by_rate[0].0.clone());
                    source = "Spire Codex".into();
                    scope_note = tr(
                        en,
                        "통계가 있는 제시 항목끼리 비교한 순위입니다.",
                        "Ranked among the measured offers.",
                    )
                    .into();
                }
            } else if screen == "reward" && comparable.len() >= 2 {
                let mut tiers: Vec<_> = comparable
                    .iter()
                    .filter_map(|r| {
                        Some((
                            ["F", "E", "D", "C", "B", "A", "S"]
                                .iter()
                                .position(|t| *t == r.4)?,
                            r,
                        ))
                    })
                    .collect();
                if tiers.len() == comparable.len() {
                    tiers.sort_by(|a, b| b.0.cmp(&a.0));
                    if tiers[0].0 > tiers[1].0 {
                        selection = Some(tiers[0].1 .0.clone());
                        source = "Spire Codex".into();
                        scope_note = tr(
                            en,
                            "제시된 카드 중 보유 런 성적 기준 등급이 가장 높습니다.",
                            "Highest held-run tier among the offered cards.",
                        )
                        .into();
                    }
                }
            }
        }
    }
    let chosen = selection
        .as_ref()
        .and_then(|k| candidates.iter().find(|o| key(o) == k.as_str()));
    let mut detail = chosen
        .map(|o| format!("{} · {}", tr(en, "추천", "Suggested"), name(o)))
        .unwrap_or_else(|| {
            tr(
                en,
                "확실한 우위가 없어 선택지별 근거를 표시합니다.",
                "No clear preference; compare the available evidence.",
            )
            .into()
        });
    if screen == "combat" {
        if let Some(n) = combat::incoming(frame) {
            detail = format!(
                "{} {n} · {} {} · {detail}",
                tr(en, "예고 피해", "Incoming attack"),
                tr(en, "방어도", "Block"),
                number(run, "block").unwrap_or(0)
            );
        }
    }
    if let Some(c) = chosen {
        if let Some((_, d)) = options.iter().find(|(n, _)| n == name(c)) {
            if !d.is_empty() {
                detail.push_str(" · ");
                detail.push_str(d);
            }
        }
        if screen == "shop" {
            if let Some(plan) = shop::budget(frame, c, en) {
                detail.push_str(" · ");
                detail.push_str(&plan);
            }
        }
    }
    if !s(frame, "prompt").is_empty() {
        detail = format!("{} · {detail}", plain(s(frame, "prompt")));
    }
    if !scope_note.is_empty() {
        detail.push_str(" · ");
        detail.push_str(&scope_note);
    }
    Some(Advice {
        id: id.to_owned(),
        title: title.into(),
        detail,
        source,
        options,
        choice: selection,
        routes,
    })
}

pub fn remote_input(input: &Value) -> Value {
    let mut safe = input.clone();
    if let Some(m) = safe.as_object_mut() {
        for k in ["session", "runStartTime", "screenId", "playerId"] {
            m.remove(k);
        }
    }
    if let Some(m) = safe["run"].as_object_mut() {
        for k in ["runStartTime", "startTime", "playerId"] {
            m.remove(k);
        }
    }
    let screen = s(input, "screen");
    safe["options"] = items(input, "options")
        .iter()
        .filter(|v| legal(v, &input["run"], screen))
        .map(|o| {
            let mut opt = o.clone();
            opt["ref"] = json!(key(o));
            if opt["description"].as_str().unwrap_or("").is_empty() {
                opt["description"] = json!(desc(o));
            }
            opt
        })
        .collect();
    safe
}
