use serde_json::{json, Value};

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
pub fn player_count(frame: &Value) -> i64 {
    let run = &frame["run"];
    let explicit = number(run, "playerCount")
        .or_else(|| number(run, "players"))
        .unwrap_or(1);
    let allies = items(frame, "allies").len() as i64;
    explicit.max(allies).max(1)
}
pub fn is_multiplayer(frame: &Value) -> bool {
    player_count(frame) > 1
}
pub fn in_combat(frame: &Value) -> bool {
    s(frame, "screen") == "combat" || frame["inCombat"] == true
}
pub(super) fn is_decision_screen(frame: &Value) -> bool {
    matches!(
        s(frame, "screen"),
        "combat"
            | "reward"
            | "shop"
            | "map"
            | "event"
            | "ancient"
            | "rest"
            | "upgrade"
            | "selection"
            | "relic"
            | "treasure"
            | "potion_swap"
    ) && !items(frame, "options").is_empty()
}

/// Automatic inference waits for the player's turn. Manual requests only need a decision screen.
pub(super) fn can_infer(frame: &Value) -> bool {
    let turn = &frame["combatTurn"];
    is_decision_screen(frame)
        && (s(frame, "screen") != "combat"
            || turn.is_null()
            || (turn["ready"] == true && turn["playerTurn"] == true))
}

pub fn legal_option_count(frame: &Value) -> usize {
    let screen = s(frame, "screen");
    items(frame, "options")
        .iter()
        .filter(|v| !key(v).is_empty() && legal(v, &frame["run"], screen))
        .count()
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
pub fn screen_name(key: &str, en: bool) -> &str {
    match key {
        "combat" => tr(en, "전투", "Combat"),
        "reward" => tr(en, "카드 보상", "Card reward"),
        "shop" => tr(en, "상점", "Shop"),
        "map" => tr(en, "지도", "Map"),
        "event" => tr(en, "이벤트", "Event"),
        "rest" => tr(en, "휴식", "Rest site"),
        "ancient" => tr(en, "고대인", "Ancient"),
        "upgrade" => tr(en, "카드 강화", "Card upgrade"),
        "selection" => tr(en, "카드 선택", "Card selection"),
        "relic" => tr(en, "유물 선택", "Relic choice"),
        "treasure" => tr(en, "보물상자", "Treasure"),
        "potion_swap" => tr(en, "포션 교체", "Potion swap"),
        "idle" | "" => tr(en, "대기", "Idle"),
        other => other,
    }
}

pub fn card(id: &str) -> Option<&'static Value> {
    super::catalog::card_by_id(id)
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
                        clean.push_str("[E]");
                    } else if path.contains("star") {
                        clean.push_str("[S]");
                    }
                    rest = after_image;
                }
            }
            "E" => clean.push_str("[E]"),
            "STAR" => clean.push_str("[S]"),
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
    // Informational rows (claimed rewards) and post-event proceed buttons are never choices.
    if key(v).is_empty()
        || v["enabled"] == false
        || v["playable"] == false
        || v["info"] == true
        || v["proceed"] == true
    {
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
        if super::combat::needs_target(v) && items(v, "targets").is_empty() {
            return false;
        }
        let pay_with_stars = run["payEnergyWithStars"] == true;
        let star_cost = number(v, "starCost").unwrap_or(0).max(0);
        let energy_excess = match (number(run, "energy"), number(v, "cost")) {
            (Some(energy), Some(cost)) if cost > energy => {
                if !pay_with_stars {
                    return false;
                }
                cost - energy
            }
            _ => 0,
        };
        if let Some(stars) = number(run, "stars") {
            if star_cost + energy_excess > stars {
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
    "info",
    "target",
    "targets",
    "amount",
    "cost",
    "energyCost",
    "starCost",
    "starCostX",
    "onSale",
    "costsX",
    "costX",
    "keywords",
    "usage",
    "count",
    "ready",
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
    "damageByTarget",
    "damageModel",
    "powered",
    "selfHpLoss",
    "xHits",
    "xBonus",
    "effectsIncomplete",
    "starGain",
    "applies",
    "energyGain",
    "baseDamage",
    "hits",
    "block",
    "draw",
    "heal",
    "hp",
    "maxHp",
    "intent",
    "intents",
    "pattern",
    "powers",
    "stacks",
    "enchantment",
    "affliction",
    "rarity",
    "currentDescription",
    "upgradedDescription",
    "upgradedCost",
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
    "isSelf",
    "hand",
    "character",
    "stars",
    "usesBoots",
    "quests",
    "votes",
    "isSecondary",
    "stunned",
    "moveId",
    "ostyAttack",
    "turnEndInHand",
    "replay",
    "passive",
    "evoke",
    "alive",
    "orbs",
    "osty",
    "availableArrows",
    "baseCost",
    "isRemovable",
    "displayAmount",
    "slot",
    "triggered",
];
pub fn semantic(frame: &Value) -> Value {
    let mut out = only(
        frame,
        &[
            "protocol",
            "inCombat",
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
            "promptKey",
            "minSelect",
            "maxSelect",
            "cancelable",
            "selectedCount",
            "pendingEnchantment",
            "selectionSource",
            "sourceModel",
            "sourceKind",
            "sourceTargetIndex",
            "sourceUpgraded",
            "runStartTime",
            "playerId",
        ],
    );
    if frame["rewardPotion"].is_object() {
        out["rewardPotion"] = only(&frame["rewardPotion"], ITEM_FIELDS);
    }
    if frame["hudProtocol"] == 2 {
        out["hudRevision"] = frame["hudRevision"].clone();
    }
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
            "round",
            "playerCount",
            "players",
            "drawCount",
            "stars",
            "endTurnBlock",
            "orbCapacity",
            "ostySoak",
            "arrows",
            "availableArrows",
            "payEnergyWithStars",
            "penNibActive",
            "tungstenRod",
            "orichalcumBlock",
            "beatingRemnantLeft",
            "enemyWeakMultiplier",
            "enemyVulnerableMultiplier",
            "potionCapacity",
            "ascension",
            "seed",
            "runStartTime",
            "startTime",
            "boss",
            "bossName",
            "roomType",
            "currentRoom",
            "nextRooms",
            "bossId",
            "secondBossId",
            "isLastAct",
            "awaitingSecondBoss",
            "actId",
            "actFloor",
            "gameMode",
            "encounterId",
            "maxEnergy",
            "playerId",
            "cardsPlayedThisTurn",
            "cardsExhaustedThisTurn",
            "cardsExhaustedThisCombat",
            "discardsThisTurn",
            "cardsDrawnThisCombat",
            "unblockedHitsThisCombat",
            "cardBlockGainsThisTurn",
            "cardsGeneratedThisCombat",
            "cardPlaysFinishedThisCombat",
            "extraTurnsTakenThisCombat",
        ],
    );
    if r["osty"].is_object() {
        run["osty"] = only(&r["osty"], ITEM_FIELDS);
    }
    for f in [
        "deck",
        "relics",
        "potions",
        "hand",
        "powers",
        "drawPile",
        "discardPile",
        "exhaustPile",
        "playPile",
        "orbs",
        "pets",
    ] {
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
    if let Some(sel) = frame["selectedCards"].as_array() {
        if !sel.is_empty() {
            out["selectedCards"] = sel.iter().map(|i| only(i, ITEM_FIELDS)).collect();
        }
    }
    if frame["dominion"].is_object() {
        out["dominion"] = only(&frame["dominion"], &["id", "name", "description"]);
    }
    if s(frame, "screen") == "combat" {
        if let Some(mods) = frame["combatModifiers"].as_array() {
            if !mods.is_empty() {
                out["combatModifiers"] = mods
                    .iter()
                    .map(|m| only(m, &["id", "name", "description"]))
                    .collect();
            }
        }
        out["allies"] = items(frame, "allies")
            .iter()
            .map(|v| only(v, ITEM_FIELDS))
            .collect();
        if frame["combatTurn"].is_object() {
            let turn = &frame["combatTurn"];
            out["combatTurn"] = only(
                turn,
                &[
                    "combatId",
                    "playerTurn",
                    "ready",
                    "interruptions",
                    "allyPlays",
                ],
            );
            if let Some(plays) = turn["plays"].as_array() {
                out["combatTurn"]["plays"] =
                    plays.iter().map(|p| only(p, &["key", "target"])).collect();
            }
        }
    }
    if s(frame, "screen") != "combat"
        && (s(frame, "screen") == "map"
            || s(frame, "screen") == "ancient"
            || !items(&frame["map"], "nodes").is_empty())
    {
        out["map"] = only(
            &frame["map"],
            &[
                "current",
                "boss",
                "secondBoss",
                "boots",
                "act",
                "col",
                "row",
                "visited",
                "unknownOdds",
            ],
        );
        out["map"]["nodes"] = items(&frame["map"], "nodes")
            .iter()
            .map(|n| {
                only(
                    n,
                    &[
                        "col",
                        "row",
                        "kind",
                        "available",
                        "visited",
                        "children",
                        "quests",
                    ],
                )
            })
            .collect();
    }
    if s(frame, "screen") != "combat" && !items(frame, "allies").is_empty() {
        out["allies"] = items(frame, "allies")
            .iter()
            .map(|v| {
                let mut ally = only(
                    v,
                    &[
                        "id",
                        "name",
                        "character",
                        "isSelf",
                        "hp",
                        "maxHp",
                        "gold",
                        "maxEnergy",
                    ],
                );
                for field in ["deck", "relics", "potions"] {
                    if let Some(arr) = v[field].as_array() {
                        ally[field] = arr
                            .iter()
                            .filter(|i| i.is_object())
                            .map(|i| only(i, ITEM_FIELDS))
                            .collect();
                    }
                }
                ally
            })
            .collect();
    }
    out
}

/// Comparison key for deciding whether a new semantic frame requires re-running recommendations.
/// On non-combat screens, strips volatile multiplayer teammate telemetry (`allies` HP/gold and
/// map option `votes`) so ally activity does not wipe active advice or trigger duplicate LLM calls.
pub fn decision_identity(semantic_frame: &Value) -> Value {
    let mut id = semantic_frame.clone();
    if !in_combat(&id) {
        if let Some(m) = id.as_object_mut() {
            m.remove("allies");
        }
        if let Some(opts) = id.get_mut("options").and_then(Value::as_array_mut) {
            for opt in opts {
                if let Some(om) = opt.as_object_mut() {
                    om.remove("votes");
                }
            }
        }
    }
    id
}

pub fn remote_input(input: &Value) -> Value {
    let mut safe = input.clone();
    if let Some(m) = safe.as_object_mut() {
        for k in [
            "session",
            "runStartTime",
            "screenId",
            "playerId",
            "combatTurn",
            "hudRevision",
        ] {
            m.remove(k);
        }
    }
    if let Some(m) = safe["run"].as_object_mut() {
        for k in ["runStartTime", "startTime", "playerId"] {
            m.remove(k);
        }
    }
    let screen = s(input, "screen");
    if screen != "combat" {
        if let Some(allies) = safe.get_mut("allies").and_then(Value::as_array_mut) {
            for ally in allies {
                if let Some(obj) = ally.as_object_mut() {
                    // Never send raw platform NetIds or player usernames to remote LLMs.
                    obj.remove("id");
                    obj.remove("name");
                }
                for field in ["deck", "relics", "potions"] {
                    if let Some(list) = ally.get_mut(field).and_then(Value::as_array_mut) {
                        for item in list {
                            if let Some(raw) = item.get("description").and_then(Value::as_str) {
                                let clean = plain(raw);
                                if clean.is_empty() {
                                    if let Some(m) = item.as_object_mut() {
                                        m.remove("description");
                                    }
                                } else {
                                    item["description"] = json!(clean);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    safe["options"] = items(input, "options")
        .iter()
        .filter(|v| !key(v).is_empty() && (screen == "combat" || legal(v, &input["run"], screen)))
        .map(|o| {
            let mut opt = o.clone();
            opt["ref"] = json!(key(o));
            if screen == "combat" {
                opt["playable"] = json!(legal(o, &input["run"], screen));
            }
            if opt["description"].as_str().unwrap_or("").is_empty() {
                opt["description"] = json!(desc(o));
            }
            opt
        })
        .collect();
    safe
}

#[cfg(test)]
mod hud_tests {
    use super::*;

    #[test]
    fn a_reopened_reward_invalidates_advice_but_moving_its_cards_does_not() {
        let mut frame = json!({"protocol":1,"session":"s","screen":"reward","hudProtocol":2,
            "hudRevision":12,"run":{},"options":[{"key":"a","x":0.4}]});
        let key = semantic(&frame);
        frame["options"][0]["x"] = json!(0.6);
        assert_eq!(key, semantic(&frame));
        frame["hudRevision"] = json!(13);
        assert_ne!(key, semantic(&frame));
        assert!(remote_input(&key).get("hudRevision").is_none());
    }
}
