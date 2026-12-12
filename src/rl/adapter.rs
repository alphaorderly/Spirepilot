//! Translates Spire Visor `bridge-v1` snapshots into `sts2-advisor` wire JSON (with `"seedless": true`
//! and unordered `PileSummary` expansion so draw order / RNG seeds are never peeked), and maps
//! `sts2-advisor` responses back to Spire Visor option keys, enemy target IDs, and map routes.

use super::types::{RlCandidate, RlCoverage, RlRecommendation, RlStep};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug)]
pub struct TranslatedRequest {
    pub advice_for: &'static str,
    pub state: Value,
    pub mapping: KeyMap,
}

/// Maps `sts2-advisor` indices/slots back onto Spire Visor's wire keys.
#[derive(Clone, Debug, Default)]
pub struct KeyMap {
    /// Combat hand card index -> Spire Visor `hand:...` key.
    pub hand_keys: Vec<String>,
    /// Combat hand card index -> display label.
    pub hand_labels: Vec<String>,
    /// Combat potion belt slot -> Spire Visor `potion:...` key.
    pub potion_keys: Vec<Option<String>>,
    /// Combat potion belt slot -> display label.
    pub potion_labels: Vec<Option<String>>,
    /// Combat enemy index -> Spire Visor enemy `id` (e.g. `JAW_WORM:2`).
    pub enemy_ids: Vec<String>,
    /// Combat end-turn Spire Visor key (usually `END_TURN`).
    pub end_turn_key: String,
    /// Non-combat option index -> `(spire_visor_key, label)`.
    pub option_keys: Vec<(String, String)>,
    /// Non-combat skip option key (if present on reward/selection screens).
    pub skip_key: Option<(String, String)>,
    /// Non-combat alternative option index -> `(spire_visor_key, label)`.
    pub alt_keys: Vec<(String, String)>,
    /// Map `(col, row)` -> Spire Visor option key (`"col,row"`).
    pub map_coord_keys: Vec<((i32, i32), String, String)>,
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn i64_or(v: &Value, k: &str, default: i64) -> i64 {
    v.get(k).and_then(Value::as_i64).unwrap_or(default)
}

fn items<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// Normalize `gameVersion` into `"v<major>.<minor>.<patch>"` as expected by `sts2-advisor`.
pub fn normalize_game_version(raw: &str, character: &str) -> String {
    let trimmed = raw.trim();
    if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("unknown") {
        let stripped = trimmed.trim_start_matches(['v', 'V']);
        if stripped.split('.').count() >= 2
            && stripped.chars().all(|c| c.is_ascii_digit() || c == '.')
        {
            return format!("v{stripped}");
        }
    }
    if character.eq_ignore_ascii_case("FOOL") {
        sts2_advisor::instinct_advisor::FOOL_V0114_GAME_VERSION.to_owned()
    } else {
        sts2_advisor::instinct_advisor::INSTINCT_GAME_VERSION.to_owned()
    }
}

fn clean_character(raw: &str) -> String {
    raw.trim()
        .trim_start_matches("CHARACTER.")
        .to_ascii_uppercase()
}

fn clean_monster_id(enemy: &Value) -> String {
    let model = s(enemy, "modelId");
    if !model.is_empty() {
        return model.to_owned();
    }
    let id = s(enemy, "id");
    id.split(':').next().unwrap_or(id).to_owned()
}

fn has_keyword(card: &Value, kw: &str) -> bool {
    items(card, "keywords")
        .iter()
        .any(|v| v.as_str().is_some_and(|k| k.eq_ignore_ascii_case(kw)))
}

/// Translate a Spire Visor card object into `spire-mentor`'s Card schema.
fn translate_card(card: &Value, enemy_ids: Option<&[String]>) -> Value {
    let id = {
        let m = s(card, "modelId");
        if m.is_empty() {
            s(card, "id")
        } else {
            m
        }
    };
    let cost_x = card["costX"].as_bool().unwrap_or(false) || card["cost"].as_i64() == Some(-2);
    let cost = if cost_x {
        0
    } else {
        i64_or(card, "cost", 0).max(0)
    };
    let base_cost = card
        .get("baseCost")
        .and_then(Value::as_i64)
        .unwrap_or(if cost_x { -1 } else { cost });
    let upgrade = i64_or(card, "upgrade", 0).max(0);
    let card_type = {
        let t = s(card, "cardType");
        if t.is_empty() {
            "Skill"
        } else {
            t
        }
    };
    let rarity = {
        let r = s(card, "rarity");
        if r.is_empty() {
            "Common"
        } else {
            r
        }
    };
    let target_type = {
        let t = s(card, "target");
        if t.is_empty() {
            "None"
        } else {
            t
        }
    };
    let mut obj = Map::new();
    obj.insert("id".into(), json!(id));
    obj.insert("name".into(), json!(s(card, "name")));
    obj.insert("description".into(), json!(s(card, "description")));
    obj.insert("cost".into(), json!(cost));
    obj.insert("base_cost".into(), json!(base_cost));
    obj.insert("effective_cost".into(), json!(cost));
    obj.insert("costs_x".into(), json!(cost_x));
    if let Some(sc) = card.get("starCost").and_then(Value::as_i64) {
        if sc >= 0 && card["starCostX"] != true {
            obj.insert("star_cost".into(), json!(sc));
        }
    }
    obj.insert("type".into(), json!(card_type));
    obj.insert("rarity".into(), json!(rarity));
    obj.insert("target_type".into(), json!(target_type));
    obj.insert("upgrade_level".into(), json!(upgrade));
    if upgrade > 0 {
        obj.insert("upgraded".into(), json!(true));
    }
    obj.insert(
        "is_upgradable".into(),
        json!(card["upgradeable"].as_bool().unwrap_or(upgrade == 0)),
    );
    obj.insert(
        "is_removable".into(),
        json!(card
            .get("isRemovable")
            .and_then(Value::as_bool)
            .unwrap_or(!has_keyword(card, "Eternal"))),
    );
    obj.insert("exhaust".into(), json!(has_keyword(card, "Exhaust")));
    obj.insert("innate".into(), json!(has_keyword(card, "Innate")));
    obj.insert("retain".into(), json!(has_keyword(card, "Retain")));
    obj.insert("ethereal".into(), json!(has_keyword(card, "Ethereal")));
    obj.insert(
        "is_curse".into(),
        json!(card_type.eq_ignore_ascii_case("Curse")),
    );
    obj.insert(
        "is_status".into(),
        json!(card_type.eq_ignore_ascii_case("Status")),
    );

    let ench = s(card, "enchantment");
    if !ench.is_empty() {
        obj.insert("enchantment".into(), json!(ench));
        let amt = i64_or(card, "enchantmentAmount", 0);
        if amt != 0 {
            obj.insert("enchantment_amount".into(), json!(amt));
        }
    }
    let aff = s(card, "affliction");
    if !aff.is_empty() {
        obj.insert("affliction".into(), json!(aff));
    }

    let mut stats = Map::new();
    if let Some(d) = card
        .get("baseDamage")
        .or_else(|| card.get("damage"))
        .and_then(Value::as_i64)
    {
        stats.insert("damage".into(), json!(d));
    }
    if let Some(b) = card.get("block").and_then(Value::as_i64) {
        stats.insert("block".into(), json!(b));
    }
    if !stats.is_empty() {
        obj.insert("stats".into(), Value::Object(stats));
    }

    if let Some(enemies) = enemy_ids {
        let playable = card["playable"]
            .as_bool()
            .or_else(|| card["enabled"].as_bool())
            .unwrap_or(true);
        obj.insert("playable".into(), json!(playable));
        let valid_targets: Vec<usize> = items(card, "targets")
            .iter()
            .filter_map(|t| t.as_str())
            .filter_map(|tid| enemies.iter().position(|eid| eid == tid))
            .collect();
        obj.insert("valid_target_indices".into(), json!(valid_targets));
    }

    Value::Object(obj)
}

fn translate_powers(powers: &[Value]) -> Vec<Value> {
    powers
        .iter()
        .map(|p| {
            let amount = i64_or(p, "amount", 0);
            let display_amount = p
                .get("displayAmount")
                .and_then(Value::as_i64)
                .unwrap_or(amount);
            let mut vars = Map::new();
            if p["triggered"] == true {
                vars.insert("HasGainedBlockThisTurn".into(), json!(1));
            }
            let mut obj = json!({
                "id": s(p, "id"),
                "name": s(p, "name"),
                "amount": amount,
                "display_amount": display_amount,
                "type": s(p, "type"),
                "description": s(p, "description"),
            });
            if !vars.is_empty() {
                obj["vars"] = Value::Object(vars);
            }
            obj
        })
        .collect()
}

fn translate_relics(relics: &[Value]) -> Vec<Value> {
    relics
        .iter()
        .map(|r| {
            let id = {
                let m = s(r, "modelId");
                if m.is_empty() {
                    s(r, "id")
                } else {
                    m
                }
            };
            let status = match s(r, "status") {
                "used" | "disabled" => "disabled",
                "active" => "active",
                _ => "normal",
            };
            let mut obj = json!({
                "id": id,
                "name": s(r, "name"),
                "description": s(r, "description"),
                "status": status,
                "is_melted": s(r, "status") == "used",
            });
            if let Some(c) = r.get("counter").and_then(Value::as_i64) {
                obj["counter"] = json!(c);
            }
            obj
        })
        .collect()
}

fn translate_potion_entry(p: &Value, slot: usize) -> Value {
    let id = {
        let m = s(p, "modelId");
        if m.is_empty() {
            s(p, "id")
        } else {
            m
        }
    };
    if id.is_empty() {
        return json!({ "slot": slot, "empty": true });
    }
    let usage = {
        let u = s(p, "usage");
        if u.is_empty() {
            "CombatOnly"
        } else {
            u
        }
    };
    let target_type = {
        let t = s(p, "target");
        if t.is_empty() {
            "None"
        } else {
            t
        }
    };
    let can_use = p
        .get("playable")
        .or_else(|| p.get("enabled"))
        .and_then(Value::as_bool)
        .unwrap_or(!usage.eq_ignore_ascii_case("Automatic"));
    json!({
        "slot": slot,
        "empty": false,
        "id": id,
        "name": s(p, "name"),
        "description": s(p, "description"),
        "usage": usage,
        "can_use": can_use,
        "target_type": target_type,
        "requires_target": target_type.eq_ignore_ascii_case("AnyEnemy"),
    })
}

fn translate_potions(
    run: &Value,
    combat_potion_options: Option<&[&Value]>,
) -> (Vec<Value>, Vec<Option<String>>, Vec<Option<String>>) {
    let cap = i64_or(run, "potionCapacity", 3).clamp(0, 12) as usize;
    let source: Vec<&Value> = if let Some(opts) = combat_potion_options {
        opts.to_vec()
    } else {
        items(run, "potions").iter().collect()
    };
    let count = cap.max(source.len());
    let mut out = vec![json!({ "empty": true }); count];
    let mut keys: Vec<Option<String>> = vec![None; count];
    let mut labels: Vec<Option<String>> = vec![None; count];
    for (i, item) in out.iter_mut().enumerate() {
        item["slot"] = json!(i);
    }
    let mut next_free = 0usize;
    for p in source {
        let slot = p
            .get("slot")
            .and_then(Value::as_u64)
            .and_then(|u| usize::try_from(u).ok())
            .filter(|&s| s < count && out[s]["empty"] == true)
            .unwrap_or_else(|| {
                while next_free < count && out[next_free]["empty"] != true {
                    next_free += 1;
                }
                next_free
            });
        if slot >= count {
            continue;
        }
        out[slot] = translate_potion_entry(p, slot);
        let k = s(p, "key");
        if !k.is_empty() {
            keys[slot] = Some(k.to_owned());
        }
        let n = s(p, "name");
        labels[slot] = Some(if n.is_empty() {
            s(p, "id").to_owned()
        } else {
            n.to_owned()
        });
    }
    (out, keys, labels)
}

fn translate_map(frame: &Value) -> Option<Value> {
    let m = frame.get("map")?;
    let raw_nodes = items(m, "nodes");
    if raw_nodes.is_empty() {
        return None;
    }
    let run = &frame["run"];
    let mut nodes = Vec::with_capacity(raw_nodes.len());
    let mut visited = Vec::new();
    let mut boss_candidates: Vec<(i64, i64)> = Vec::new();
    let mut max_row = 0i64;
    let mut max_col = 0i64;

    for n in raw_nodes {
        let Some(col) = n.get("col").and_then(Value::as_i64) else {
            continue;
        };
        let Some(row) = n.get("row").and_then(Value::as_i64) else {
            continue;
        };
        let ty = s(n, "kind");
        if ty.is_empty() {
            continue;
        }
        max_row = max_row.max(row);
        max_col = max_col.max(col);
        if n["visited"] == true {
            visited.push(json!({ "col": col, "row": row }));
        }
        if ty == "Boss" {
            boss_candidates.push((col, row));
        }
        let children: Vec<Value> = items(n, "children")
            .iter()
            .filter_map(|c| {
                if let Some(arr) = c.as_array() {
                    if arr.len() >= 2 {
                        return Some(json!({ "col": arr[0].as_i64()?, "row": arr[1].as_i64()? }));
                    }
                } else if c.is_object() {
                    return Some(json!({
                        "col": c.get("col")?.as_i64()?,
                        "row": c.get("row")?.as_i64()?
                    }));
                }
                None
            })
            .collect();
        nodes.push(json!({
            "col": col,
            "row": row,
            "type": ty,
            "children": children,
        }));
    }

    boss_candidates.sort_by_key(|&(_, r)| r);
    let boss_coord = m
        .get("boss")
        .and_then(|b| Some((b.get("col")?.as_i64()?, b.get("row")?.as_i64()?)))
        .or_else(|| boss_candidates.first().copied())
        .unwrap_or((3, max_row + 1));

    let mut boss_obj = json!({ "col": boss_coord.0, "row": boss_coord.1 });
    let boss_id = s(run, "bossId");
    if !boss_id.is_empty() {
        boss_obj["id"] = json!(boss_id);
    }

    let mut out = json!({
        "row_count": max_row + 1,
        "col_count": max_col + 1,
        "boss": boss_obj,
        "visited": visited,
        "nodes": nodes,
    });
    if let Some(cur) = m.get("current").filter(|v| v.is_object()) {
        out["current"] = json!({
            "col": i64_or(cur, "col", 0),
            "row": i64_or(cur, "row", 0),
        });
    }
    let second_boss_coord = m
        .get("secondBoss")
        .and_then(|b| Some((b.get("col")?.as_i64()?, b.get("row")?.as_i64()?)))
        .or_else(|| boss_candidates.get(1).copied());
    if let Some((sc, sr)) = second_boss_coord {
        let mut sb = json!({ "col": sc, "row": sr });
        let sb_id = s(run, "secondBossId");
        if !sb_id.is_empty() {
            sb["id"] = json!(sb_id);
        }
        out["second_boss"] = sb;
    }
    Some(out)
}

/// Build the common `spire-mentor` envelope (`seedless: true`, `run_state`, `map`).
fn build_envelope(frame: &Value, msg_type: &str, potions: Vec<Value>) -> Map<String, Value> {
    let run = &frame["run"];
    let character = clean_character(s(run, "character"));
    let game_version = normalize_game_version(s(frame, "gameVersion"), &character);
    let players = run
        .get("playerCount")
        .and_then(Value::as_i64)
        .or_else(|| run.get("players").and_then(Value::as_i64))
        .unwrap_or(1)
        .max(items(frame, "allies").len() as i64)
        .max(1);
    let game_mode = {
        let raw = s(run, "gameMode");
        if raw.is_empty() {
            "standard".to_owned()
        } else {
            raw.to_ascii_lowercase()
        }
    };
    let master_deck: Vec<Value> = items(run, "deck")
        .iter()
        .map(|c| translate_card(c, None))
        .collect();
    let mut run_state = json!({
        "gold": i64_or(run, "gold", 0),
        "hp": i64_or(run, "hp", 1),
        "max_hp": i64_or(run, "maxHp", 1).max(1),
        "potions": potions,
        "potion_slot_count": i64_or(run, "potionCapacity", 3).max(0),
        "relics": translate_relics(items(run, "relics")),
        "master_deck": master_deck,
        "ascension": i64_or(run, "ascension", 0),
        "character": character,
        "game_mode": game_mode,
    });
    if let Some(last_act) = run.get("isLastAct").and_then(Value::as_bool) {
        run_state["is_last_act"] = json!(last_act);
    }
    if let Some(awaiting) = run.get("awaitingSecondBoss").and_then(Value::as_bool) {
        run_state["awaiting_second_boss"] = json!(awaiting);
    }
    let dom = s(&frame["dominion"], "id");
    if !dom.is_empty() {
        run_state["dominion"] = json!(dom);
    }

    let mut env = Map::new();
    env.insert("type".into(), json!(msg_type));
    env.insert("seed".into(), json!(s(run, "seed")));
    // Never peek RNG dice / draw order: rebuild strictly from player-visible state.
    env.insert("seedless".into(), json!(true));
    env.insert("act".into(), json!(i64_or(run, "act", 1).max(1)));
    env.insert("floor".into(), json!(i64_or(run, "floor", 0).max(0)));
    env.insert("game_version".into(), json!(game_version));
    env.insert("player_count".into(), json!(players));
    env.insert("run_state".into(), run_state);

    let room_type = s(run, "roomType");
    if !room_type.is_empty() {
        env.insert("current_room".into(), json!(room_type));
    }
    if let Some(map) = translate_map(frame) {
        env.insert("map".into(), map);
    }
    env
}

fn expand_draw_pile(run: &Value) -> Value {
    let mut cards = Vec::new();
    for entry in items(run, "drawPile") {
        let count = i64_or(entry, "count", 1).clamp(1, 64) as usize;
        let card = translate_card(entry, None);
        for _ in 0..count {
            cards.push(card.clone());
        }
    }
    let count = i64_or(run, "drawCount", cards.len() as i64).max(cards.len() as i64);
    json!({ "type": "Draw", "count": count, "cards": cards })
}

fn expand_id_pile(pile_type: &str, ids: &[Value]) -> Value {
    let cards: Vec<Value> = ids
        .iter()
        .filter_map(|v| {
            if let Some(id) = v.as_str() {
                Some(json!({ "id": id, "name": id, "cost": 0, "upgrade_level": 0 }))
            } else if v.is_object() {
                Some(translate_card(v, None))
            } else {
                None
            }
        })
        .collect();
    json!({ "type": pile_type, "count": cards.len(), "cards": cards })
}

fn map_intent_type(raw: &str) -> (&'static str, &'static str) {
    match raw.to_ascii_lowercase().as_str() {
        "attack" | "singleattack" | "multiattack" => ("SingleAttackIntent", "Attack"),
        "buff" => ("BuffIntent", "Buff"),
        "debuff" => ("DebuffIntent", "Debuff"),
        "debuffstrong" => ("DebuffIntent", "DebuffStrong"),
        "defend" | "block" => ("DefendIntent", "Defend"),
        "heal" => ("HealIntent", "Heal"),
        "escape" => ("EscapeIntent", "Escape"),
        "summon" => ("SummonIntent", "Summon"),
        "sleep" => ("SleepIntent", "Sleep"),
        "stun" | "stunned" => ("StunIntent", "Stun"),
        "statuscard" | "status" => ("StatusIntent", "StatusCard"),
        "carddebuff" => ("CardDebuffIntent", "CardDebuff"),
        "deathblow" => ("DeathBlowIntent", "DeathBlow"),
        "hidden" => ("HiddenIntent", "Hidden"),
        _ => ("UnknownIntent", "Unknown"),
    }
}

fn translate_enemies(raw_enemies: &[Value]) -> (Vec<Value>, Vec<String>) {
    let mut enemies = Vec::with_capacity(raw_enemies.len());
    let mut enemy_ids = Vec::with_capacity(raw_enemies.len());
    for (idx, e) in raw_enemies.iter().enumerate() {
        let hp = i64_or(e, "hp", 0);
        let max_hp = i64_or(e, "maxHp", hp).max(1);
        let id = s(e, "id").to_owned();
        enemy_ids.push(id);
        let model_id = clean_monster_id(e);
        let intents: Vec<Value> = items(e, "intents")
            .iter()
            .map(|intent| {
                let raw_kind = s(intent, "kind");
                let (kind_cls, itype) = map_intent_type(raw_kind);
                let mut obj = json!({
                    "kind": kind_cls,
                    "intent_type": itype,
                });
                if let Some(dmg) = intent.get("damage").and_then(Value::as_i64) {
                    let hits = i64_or(intent, "hits", 1).max(1);
                    obj["kind"] = json!(if hits > 1 {
                        "MultiAttackIntent"
                    } else {
                        "SingleAttackIntent"
                    });
                    obj["damage"] = json!(dmg);
                    obj["hits"] = json!(hits);
                    obj["total_damage"] = json!(dmg * hits);
                }
                obj
            })
            .collect();
        let mut row = json!({
            "id": model_id,
            "name": s(e, "name"),
            "side": "Enemy",
            "is_player": false,
            "is_monster": true,
            "is_alive": hp > 0,
            "is_hittable": e.get("hittable").and_then(Value::as_bool).unwrap_or(hp > 0),
            "hp": hp,
            "max_hp": max_hp,
            "block": i64_or(e, "block", 0),
            "slot": idx,
            "powers": translate_powers(items(e, "powers")),
            "intents": intents,
        });
        let mv = s(e, "moveId");
        if !mv.is_empty() {
            row["next_move_id"] = json!(mv);
        }
        enemies.push(row);
    }
    (enemies, enemy_ids)
}

fn infer_selection_prompt_key(frame: &Value) -> Option<String> {
    let direct = s(frame, "promptKey").trim();
    if !direct.is_empty() {
        return Some(direct.to_owned());
    }
    let screen = s(frame, "screen");
    let sub = s(frame, "subscreen");
    if screen == "upgrade" || sub == "NDeckUpgradeSelectScreen" {
        return Some("TO_UPGRADE".into());
    }
    match sub {
        "NDeckTransformSelectScreen" => Some("TO_TRANSFORM".into()),
        "NDeckEnchantSelectScreen" => Some("TO_ENCHANT".into()),
        _ => {
            let prompt = s(frame, "prompt").to_ascii_lowercase();
            if prompt.contains("exhaust") || prompt.contains("소멸") {
                Some("TO_EXHAUST".into())
            } else if prompt.contains("discard")
                || prompt.contains("버릴")
                || prompt.contains("버리")
            {
                Some("TO_DISCARD".into())
            } else if prompt.contains("replace") || prompt.contains("교체") {
                Some("GAMBLERS_BREW.selectionScreenPrompt".into())
            } else if prompt.contains("retain") || prompt.contains("보류") {
                Some("WELL_LAID_PLANS_POWER.selectionScreenPrompt".into())
            } else if prompt.contains("remove") || prompt.contains("제거") {
                Some("TO_REMOVE".into())
            } else if prompt.contains("upgrade") || prompt.contains("강화") {
                Some("TO_UPGRADE".into())
            } else if prompt.contains("transform")
                || prompt.contains("변환")
                || prompt.contains("변화")
            {
                Some("TO_TRANSFORM".into())
            } else if prompt.contains("enchant")
                || prompt.contains("마법부여")
                || prompt.contains("부여")
            {
                Some("TO_ENCHANT".into())
            } else if prompt.contains("copy") || prompt.contains("복사") {
                Some("DOLLYS_MIRROR.selectionScreenPrompt".into())
            } else if prompt.contains("obtain")
                || prompt.contains("add to your deck")
                || prompt.contains("획득")
                || prompt.contains("덱에 추가")
            {
                Some("TO_OBTAIN".into())
            } else if prompt.contains("put into your hand")
                || prompt.contains("add into your hand")
                || prompt.contains("손으로 가져")
                || prompt.contains("손패로")
            {
                Some("HOLOGRAM.selectionScreenPrompt".into())
            } else if prompt.contains("top of your draw") || prompt.contains("뽑을 카드 더미 맨 위")
            {
                Some("HEADBUTT.selectionScreenPrompt".into())
            } else {
                None
            }
        }
    }
}

/// Convert a Spire Visor `bridge-v1` frame into a `sts2-advisor` request, or return a clear
/// `Unsupported` reason when RL should defer to manual LLM fallback.
pub fn translate_frame(frame: &Value, en: bool) -> Result<TranslatedRequest, String> {
    let tr = |ko: &'static str, eng: &'static str| if en { eng } else { ko };
    let run = &frame["run"];
    let players = run
        .get("playerCount")
        .and_then(Value::as_i64)
        .or_else(|| run.get("players").and_then(Value::as_i64))
        .unwrap_or(1)
        .max(items(frame, "allies").len() as i64);
    if players > 1 {
        return Err(tr(
            "멀티플레이(협동) 모드는 RL 미지원 — AI 추천/설명을 사용하세요.",
            "Co-op multiplayer is not covered by RL — use AI advice instead.",
        )
        .into());
    }

    let screen = s(frame, "screen");
    let options = items(frame, "options");
    if options.is_empty() {
        return Err(tr("선택 가능한 항목이 없습니다.", "No actionable options.").into());
    }

    match screen {
        "combat" => translate_combat(frame, run, options),
        "reward" => translate_reward(frame, run, options),
        "shop" => translate_shop(frame, run, options),
        "map" => translate_map_select(frame, run, options),
        "event" | "ancient" => translate_event(frame, run, options),
        "rest" => translate_rest(frame, run, options),
        "upgrade" | "selection" => translate_selection(frame, run, options, en),
        "relic" => translate_relic_choice(frame, run, options, "boss_relic", "pick_relic"),
        "treasure" => translate_relic_choice(frame, run, options, "treasure", "collect_treasure"),
        "potion_swap" => translate_potion_swap(frame, run, options),
        other => Err(format!("Unsupported screen for RL: {other}")),
    }
}

fn attach_combat_fields(
    env: &mut Map<String, Value>,
    _frame: &Value,
    run: &Value,
    hand: Vec<Value>,
    enemies: Vec<Value>,
    potions: Vec<Value>,
) {
    let character = clean_character(s(run, "character"));
    let mut player = json!({
        "hp": i64_or(run, "hp", 1),
        "max_hp": i64_or(run, "maxHp", 1).max(1),
        "block": i64_or(run, "block", 0),
        "energy": i64_or(run, "energy", 0),
        "max_energy": i64_or(run, "maxEnergy", 3),
        "powers": translate_powers(items(run, "powers")),
    });
    if character == "REGENT"
        || run
            .get("stars")
            .and_then(Value::as_i64)
            .is_some_and(|n| n > 0)
    {
        player["stars"] = json!(i64_or(run, "stars", 0));
    }
    if let Some(arr) = run.get("cardsPlayedThisTurn").filter(|v| v.is_array()) {
        player["cards_played_this_turn"] = arr.clone();
    }
    for (src, dst) in [
        ("cardsExhaustedThisCombat", "cards_exhausted_this_combat"),
        ("cardsExhaustedThisTurn", "cards_exhausted_this_turn"),
        ("discardsThisTurn", "discards_this_turn"),
        ("cardsDrawnThisCombat", "cards_drawn_this_combat"),
        ("cardsGeneratedThisCombat", "cards_generated_this_combat"),
        ("unblockedHitsThisCombat", "unblocked_hits_this_combat"),
        ("cardBlockGainsThisTurn", "card_block_gains_this_turn"),
        (
            "cardPlaysFinishedThisCombat",
            "card_plays_finished_this_combat",
        ),
        ("extraTurnsTakenThisCombat", "extra_turns_taken_this_combat"),
    ] {
        if let Some(v) = run.get(src).and_then(Value::as_i64) {
            player[dst] = json!(v);
        }
    }

    let orbs: Vec<Value> = items(run, "orbs")
        .iter()
        .enumerate()
        .map(|(i, o)| {
            json!({
                "index": i,
                "id": s(o, "id"),
                "name": s(o, "name"),
                "passive_value": i64_or(o, "passive", 0),
                "evoke_value": i64_or(o, "evoke", 0),
            })
        })
        .collect();

    let mut pets = Vec::new();
    if let Some(osty) = run.get("osty").filter(|o| o.is_object()) {
        pets.push(json!({
            "id": "OSTY",
            "name": s(osty, "name"),
            "side": "Player",
            "is_player": false,
            "is_monster": false,
            "is_alive": osty["alive"].as_bool().unwrap_or(i64_or(osty, "hp", 0) > 0),
            "is_hittable": false,
            "hp": i64_or(osty, "hp", 0),
            "max_hp": i64_or(osty, "maxHp", 1).max(1),
            "block": i64_or(osty, "block", 0),
            "powers": translate_powers(items(osty, "powers")),
        }));
    }
    for pet in items(run, "pets") {
        let hp = i64_or(pet, "hp", 0);
        pets.push(json!({
            "id": clean_monster_id(pet),
            "name": s(pet, "name"),
            "side": "Player",
            "is_player": false,
            "is_monster": false,
            "is_alive": hp > 0,
            "is_hittable": false,
            "hp": hp,
            "max_hp": i64_or(pet, "maxHp", hp).max(1),
            "block": i64_or(pet, "block", 0),
            "powers": translate_powers(items(pet, "powers")),
        }));
    }

    let mut avail = vec![json!("PLAY"), json!("END_TURN")];
    if potions
        .iter()
        .any(|p| p["empty"] == false && p["can_use"] == true)
    {
        avail.push(json!("POTION"));
    }

    let draw_pile = expand_draw_pile(run);
    let discard_pile = expand_id_pile("Discard", items(run, "discardPile"));
    let exhaust_pile = expand_id_pile("Exhaust", items(run, "exhaustPile"));
    let play_pile = expand_id_pile("Play", items(run, "playPile"));

    env.insert("player".into(), player);
    env.insert("hand".into(), Value::Array(hand));
    env.insert("draw_pile".into(), draw_pile.clone());
    env.insert("draw_pile_count".into(), draw_pile["count"].clone());
    env.insert("discard_pile".into(), discard_pile.clone());
    env.insert("discard_pile_count".into(), discard_pile["count"].clone());
    env.insert("exhaust_pile".into(), exhaust_pile.clone());
    env.insert("exhaust_pile_count".into(), exhaust_pile["count"].clone());
    if !items(run, "playPile").is_empty() {
        env.insert("play_pile".into(), play_pile);
    }
    env.insert("enemies".into(), Value::Array(enemies));
    env.insert("orbs".into(), Value::Array(orbs));
    env.insert("orb_capacity".into(), json!(i64_or(run, "orbCapacity", 0)));
    env.insert("pets".into(), Value::Array(pets));
    env.insert("potions".into(), Value::Array(potions));
    env.insert("available_actions".into(), Value::Array(avail));
    env.insert(
        "round".into(),
        json!(run
            .get("round")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| i64_or(run, "turn", 1))
            .max(1)),
    );
    let room_type = {
        let rt = s(run, "roomType");
        if rt.is_empty() {
            "Monster"
        } else {
            rt
        }
    };
    env.insert("room_type".into(), json!(room_type));
    let enc = s(run, "encounterId");
    if !enc.is_empty() {
        env.insert("encounter_id".into(), json!(enc));
    }
}

/// Build an embedded `combat` board for in-combat selection / choose-a-card screens.
fn build_embedded_combat(frame: &Value, run: &Value) -> Value {
    let (enemies, enemy_ids) = translate_enemies(items(frame, "enemies"));
    let hand: Vec<Value> = items(run, "hand")
        .iter()
        .map(|c| translate_card(c, Some(&enemy_ids)))
        .collect();
    let (potions, _, _) = translate_potions(run, None);
    let mut env = build_envelope(frame, "combat_action", potions.clone());
    attach_combat_fields(&mut env, frame, run, hand, enemies, potions);
    Value::Object(env)
}

fn attach_combat_select_source(env: &mut Map<String, Value>, frame: &Value) {
    let src = s(frame, "selectionSource");
    if !src.is_empty() {
        env.insert("source".into(), json!(src));
    }
    let sm = s(frame, "sourceModel");
    if !sm.is_empty() {
        env.insert("source_model".into(), json!(sm));
    }
    let sk = s(frame, "sourceKind");
    if !sk.is_empty() {
        env.insert("source_kind".into(), json!(sk));
    }
    if let Some(ti) = frame.get("sourceTargetIndex").and_then(Value::as_i64) {
        env.insert("source_target_index".into(), json!(ti));
    }
    if let Some(up) = frame.get("sourceUpgraded").and_then(Value::as_bool) {
        env.insert("source_upgraded".into(), json!(up));
    }
}

fn translate_combat(
    frame: &Value,
    run: &Value,
    options: &[Value],
) -> Result<TranslatedRequest, String> {
    let (enemies, enemy_ids) = translate_enemies(items(frame, "enemies"));
    let mut hand = Vec::new();
    let mut hand_keys = Vec::new();
    let mut hand_labels = Vec::new();
    let mut potion_opts = Vec::new();
    let mut end_turn_key = "END_TURN".to_owned();

    for opt in options {
        match s(opt, "kind") {
            "card" => {
                hand_keys.push(s(opt, "key").to_owned());
                hand_labels.push(s(opt, "name").to_owned());
                hand.push(translate_card(opt, Some(&enemy_ids)));
            }
            "potion" => potion_opts.push(opt),
            "endTurn" => {
                let k = s(opt, "key");
                if !k.is_empty() {
                    end_turn_key = k.to_owned();
                }
            }
            _ => {}
        }
    }

    let (potions, potion_keys, potion_labels) = translate_potions(run, Some(&potion_opts));
    let mut env = build_envelope(frame, "combat_action", potions.clone());
    attach_combat_fields(&mut env, frame, run, hand, enemies, potions);

    Ok(TranslatedRequest {
        advice_for: "combat_action",
        state: Value::Object(env),
        mapping: KeyMap {
            hand_keys,
            hand_labels,
            potion_keys,
            potion_labels,
            enemy_ids,
            end_turn_key,
            ..Default::default()
        },
    })
}

fn translate_reward(
    frame: &Value,
    run: &Value,
    options: &[Value],
) -> Result<TranslatedRequest, String> {
    let (potions, _, _) = translate_potions(run, None);
    let is_bundle = s(frame, "subscreen") == "NChooseABundleSelectionScreen"
        || options.iter().any(|o| s(o, "kind") == "bundle");

    if is_bundle {
        let mut env = build_envelope(frame, "card_bundle", potions);
        let mut bundles = Vec::new();
        let mut option_keys = Vec::new();
        for o in options {
            if s(o, "kind") != "bundle" {
                continue;
            }
            let idx = bundles.len();
            let cards: Vec<Value> = items(o, "cards")
                .iter()
                .map(|c| translate_card(c, None))
                .collect();
            bundles.push(json!({
                "index": idx,
                "action": "pick_card_bundle",
                "cards": cards,
                "enabled": o["enabled"].as_bool().unwrap_or(true),
            }));
            option_keys.push((s(o, "key").to_owned(), s(o, "name").to_owned()));
        }
        env.insert("bundles".into(), Value::Array(bundles));
        return Ok(TranslatedRequest {
            advice_for: "card_bundle",
            state: Value::Object(env),
            mapping: KeyMap {
                option_keys,
                ..Default::default()
            },
        });
    }

    let mut env = build_envelope(frame, "card_reward", potions);
    let mut cards = Vec::new();
    let mut option_keys = Vec::new();
    let mut skip_key = None;
    let mut alternatives = Vec::new();
    let mut alt_keys = Vec::new();

    for o in options {
        let kind = s(o, "kind");
        if kind == "skip" || s(o, "id").eq_ignore_ascii_case("SKIP") {
            skip_key = Some((s(o, "key").to_owned(), s(o, "name").to_owned()));
        } else if kind == "alternative" {
            let idx = alternatives.len();
            alternatives.push(json!({
                "index": idx,
                "id": s(o, "id"),
                "label": s(o, "name"),
            }));
            alt_keys.push((s(o, "key").to_owned(), s(o, "name").to_owned()));
        } else {
            let idx = cards.len();
            let mut card = translate_card(o, None);
            card["index"] = json!(idx);
            cards.push(card);
            option_keys.push((s(o, "key").to_owned(), s(o, "name").to_owned()));
        }
    }

    env.insert("cards".into(), Value::Array(cards));
    env.insert("can_skip".into(), json!(skip_key.is_some()));
    if !alternatives.is_empty() {
        env.insert("alternatives".into(), Value::Array(alternatives));
    }
    if s(frame, "subscreen") == "NChooseACardSelectionScreen" {
        env.insert("surface".into(), json!("choose_a_card"));
        if frame["inCombat"] == true {
            env.insert("combat".into(), build_embedded_combat(frame, run));
            env.insert(
                "cancelable".into(),
                json!(frame
                    .get("cancelable")
                    .and_then(Value::as_bool)
                    .unwrap_or(skip_key.is_some())),
            );
            if let Some(pk) = infer_selection_prompt_key(frame) {
                env.insert("prompt_key".into(), json!(pk));
            }
            attach_combat_select_source(&mut env, frame);
            env.entry("source".to_owned())
                .or_insert_with(|| json!("FromChooseACardScreen"));
        }
    }

    Ok(TranslatedRequest {
        advice_for: "card_reward",
        state: Value::Object(env),
        mapping: KeyMap {
            option_keys,
            skip_key,
            alt_keys,
            ..Default::default()
        },
    })
}

fn translate_shop(
    frame: &Value,
    run: &Value,
    options: &[Value],
) -> Result<TranslatedRequest, String> {
    let (potions, _, _) = translate_potions(run, None);
    let mut env = build_envelope(frame, "shop", potions);

    let mut shop_options = Vec::new();
    let mut option_keys = Vec::new();
    let mut purge_cost: Option<i64> = None;

    // Index 0 is always leave_shop per PROTOCOL.md.
    let leave_opt = options
        .iter()
        .find(|o| matches!(s(o, "kind"), "leave" | "pass"));
    let leave_key = leave_opt
        .map(|o| s(o, "key").to_owned())
        .unwrap_or_else(|| "LEAVE".to_owned());
    let leave_name = leave_opt
        .map(|o| s(o, "name").to_owned())
        .unwrap_or_else(|| "Leave shop".to_owned());
    shop_options.push(json!({
        "index": 0,
        "id": "leave_shop",
        "action": "leave_shop",
        "label": leave_name,
        "enabled": true,
        "price": 0,
    }));
    option_keys.push((leave_key, leave_name));

    for o in options {
        let kind = s(o, "kind");
        if matches!(kind, "leave" | "pass") {
            continue;
        }
        let idx = shop_options.len();
        let price = i64_or(o, "cost", 0);
        let enabled = o["enabled"].as_bool().unwrap_or(true);
        let (action, item_val) = match kind {
            "card" => {
                let mut card_src = o.clone();
                if let Some(ec) = o.get("energyCost").cloned() {
                    card_src["cost"] = ec;
                }
                ("buy_card", Some(translate_card(&card_src, None)))
            }
            "relic" => (
                "buy_relic",
                Some(json!({
                    "id": if s(o, "modelId").is_empty() { s(o, "id") } else { s(o, "modelId") },
                    "name": s(o, "name"),
                    "description": s(o, "description"),
                })),
            ),
            "potion" => ("buy_potion", Some(translate_potion_entry(o, 0))),
            "remove" => {
                purge_cost = Some(price);
                ("remove_card", None)
            }
            _ => continue,
        };
        let mut entry = json!({
            "index": idx,
            "id": action,
            "action": action,
            "label": s(o, "name"),
            "description": s(o, "description"),
            "enabled": enabled,
            "price": price,
        });
        if let Some(item) = item_val {
            entry["item"] = item;
        }
        if o["onSale"] == true {
            entry["on_sale"] = json!(true);
        }
        shop_options.push(entry);
        option_keys.push((s(o, "key").to_owned(), s(o, "name").to_owned()));
    }

    env.insert("options".into(), Value::Array(shop_options));
    env.insert("player_gold".into(), json!(i64_or(run, "gold", 0)));
    if let Some(pc) = purge_cost {
        env.insert("purge_cost".into(), json!(pc));
    }

    Ok(TranslatedRequest {
        advice_for: "shop",
        state: Value::Object(env),
        mapping: KeyMap {
            option_keys,
            ..Default::default()
        },
    })
}

fn translate_map_select(
    frame: &Value,
    run: &Value,
    options: &[Value],
) -> Result<TranslatedRequest, String> {
    let (potions, _, _) = translate_potions(run, None);
    let mut env = build_envelope(frame, "map_select", potions);
    let mut nodes = Vec::new();
    let mut option_keys = Vec::new();
    let mut map_coord_keys = Vec::new();

    for (idx, o) in options.iter().enumerate() {
        let col = i64_or(o, "col", 0);
        let row = i64_or(o, "row", 0);
        let ty = {
            let mk = s(o, "mapKind");
            if mk.is_empty() {
                s(o, "name")
            } else {
                mk
            }
        };
        nodes.push(json!({
            "index": idx,
            "type": ty,
            "col": col,
            "row": row,
        }));
        let key = s(o, "key").to_owned();
        let label = format!("{ty} ({col},{row})");
        option_keys.push((key.clone(), label.clone()));
        map_coord_keys.push(((col as i32, row as i32), key, label));
    }

    env.insert("nodes".into(), Value::Array(nodes));
    Ok(TranslatedRequest {
        advice_for: "map_select",
        state: Value::Object(env),
        mapping: KeyMap {
            option_keys,
            map_coord_keys,
            ..Default::default()
        },
    })
}

fn translate_event(
    frame: &Value,
    run: &Value,
    options: &[Value],
) -> Result<TranslatedRequest, String> {
    let (potions, _, _) = translate_potions(run, None);
    let mut env = build_envelope(frame, "event", potions);
    let event_id = s(frame, "eventId");
    let mut ev_options = Vec::new();
    let mut option_keys = Vec::new();

    for (idx, o) in options.iter().enumerate() {
        let relic_id = s(o, "modelId");
        ev_options.push(json!({
            "index": idx,
            "id": "event_choice",
            "action": "event_choice",
            "label": s(o, "name"),
            "description": s(o, "description"),
            "enabled": o["enabled"].as_bool().unwrap_or(true),
            "event_id": event_id,
            "text_key": s(o, "id"),
            "relic_id": relic_id,
            "will_kill_player": false,
            "is_proceed": o["proceed"].as_bool().unwrap_or(false),
        }));
        option_keys.push((s(o, "key").to_owned(), s(o, "name").to_owned()));
    }

    env.insert("options".into(), Value::Array(ev_options));
    Ok(TranslatedRequest {
        advice_for: "event",
        state: Value::Object(env),
        mapping: KeyMap {
            option_keys,
            ..Default::default()
        },
    })
}

fn translate_rest(
    frame: &Value,
    run: &Value,
    options: &[Value],
) -> Result<TranslatedRequest, String> {
    let (potions, _, _) = translate_potions(run, None);
    let mut env = build_envelope(frame, "rest_site", potions);
    let mut rest_opts = Vec::new();
    let mut option_keys = Vec::new();

    for (idx, o) in options.iter().enumerate() {
        rest_opts.push(json!({
            "index": idx,
            "option_index": idx,
            "id": s(o, "id"),
            "action": "rest_option",
            "label": s(o, "name"),
            "description": s(o, "description"),
            "enabled": o["enabled"].as_bool().unwrap_or(true),
        }));
        option_keys.push((s(o, "key").to_owned(), s(o, "name").to_owned()));
    }

    env.insert("options".into(), Value::Array(rest_opts));
    Ok(TranslatedRequest {
        advice_for: "rest_site",
        state: Value::Object(env),
        mapping: KeyMap {
            option_keys,
            ..Default::default()
        },
    })
}

fn translate_selection(
    frame: &Value,
    run: &Value,
    options: &[Value],
    en: bool,
) -> Result<TranslatedRequest, String> {
    let tr = |ko: &'static str, eng: &'static str| if en { eng } else { ko };
    let sub = s(frame, "subscreen");
    let in_combat =
        frame["inCombat"] == true || matches!(sub, "NCombatPileCardSelectScreen" | "NPlayerHand");
    let prompt_key = infer_selection_prompt_key(frame);
    if !in_combat && prompt_key.is_none() {
        return Err(tr(
            "이 카드 선택 화면의 종류를 RL이 판별할 수 없습니다 — AI 설명 버튼을 사용하세요.",
            "RL cannot identify this card selection screen — press AI Explain for LLM advice.",
        )
        .into());
    }
    let (potions, _, _) = translate_potions(run, None);
    let mut env = build_envelope(frame, "card_select", potions);
    let mut cards = Vec::new();
    let mut option_keys = Vec::new();
    let mut skip_key = None;

    for o in options {
        if s(o, "kind") == "skip" || s(o, "id").eq_ignore_ascii_case("SKIP") {
            skip_key = Some((s(o, "key").to_owned(), s(o, "name").to_owned()));
            continue;
        }
        let idx = cards.len();
        let mut card = translate_card(o, None);
        card["index"] = json!(idx);
        cards.push(card);
        option_keys.push((s(o, "key").to_owned(), s(o, "name").to_owned()));
    }

    let min_select = frame
        .get("minSelect")
        .and_then(Value::as_i64)
        .unwrap_or(if skip_key.is_some() { 0 } else { 1 });
    let max_select = frame
        .get("maxSelect")
        .and_then(Value::as_i64)
        .unwrap_or(1)
        .max(min_select);
    let cancelable = frame
        .get("cancelable")
        .and_then(Value::as_bool)
        .unwrap_or(skip_key.is_some() || min_select <= 0);

    // For non-combat multi-card selections, replay already-selected cards via `picked_indices`
    // placed after the selectable cards so selectable `card["index"]` stays 1-to-1 with `option_keys`.
    let mut picked_indices: Vec<usize> = Vec::new();
    if !in_combat && !cards.is_empty() {
        for sel in items(frame, "selectedCards") {
            let idx = cards.len();
            let mut card = translate_card(sel, None);
            card["index"] = json!(idx);
            cards.push(card);
            picked_indices.push(idx);
        }
    }

    env.insert("cards".into(), Value::Array(cards));
    if !in_combat && (max_select > 1 || !picked_indices.is_empty()) {
        env.insert("picked_indices".into(), json!(picked_indices));
    }
    if let Some(pk) = prompt_key {
        env.insert("prompt_key".into(), json!(pk));
    }
    env.insert("min_select".into(), json!(min_select));
    env.insert("max_select".into(), json!(max_select));
    env.insert("min_count".into(), json!(min_select));
    env.insert("max_count".into(), json!(max_select));
    env.insert("cancelable".into(), json!(cancelable));
    if !sub.is_empty() {
        env.insert("screen".into(), json!(sub));
    }
    if let Some(sc) = frame.get("selectedCount").and_then(Value::as_i64) {
        if sc > 0 {
            env.insert("selected_count".into(), json!(sc));
        }
    }
    let pend_ench = s(frame, "pendingEnchantment");
    if !pend_ench.is_empty() {
        env.insert("pending_enchantment".into(), json!(pend_ench));
    }
    if in_combat {
        env.insert("combat".into(), build_embedded_combat(frame, run));
        attach_combat_select_source(&mut env, frame);
    }

    Ok(TranslatedRequest {
        advice_for: "card_select",
        state: Value::Object(env),
        mapping: KeyMap {
            option_keys,
            skip_key,
            ..Default::default()
        },
    })
}

fn translate_relic_choice(
    frame: &Value,
    run: &Value,
    options: &[Value],
    advice_for: &'static str,
    action: &'static str,
) -> Result<TranslatedRequest, String> {
    let (potions, _, _) = translate_potions(run, None);
    let mut env = build_envelope(frame, advice_for, potions);
    let mut out = Vec::new();
    let mut option_keys = Vec::new();

    for (idx, o) in options.iter().enumerate() {
        let id = {
            let m = s(o, "modelId");
            if m.is_empty() {
                s(o, "id")
            } else {
                m
            }
        };
        let name = s(o, "name");
        out.push(json!({
            "index": idx,
            "id": action,
            "action": action,
            "label": name,
            "description": s(o, "description"),
            "enabled": o["enabled"].as_bool().unwrap_or(true),
            "relic": {
                "id": id,
                "name": name,
                "description": s(o, "description"),
            },
        }));
        option_keys.push((s(o, "key").to_owned(), name.to_owned()));
    }
    if advice_for == "treasure" {
        env.insert("surface".into(), json!("treasure"));
    }
    env.insert("options".into(), Value::Array(out));
    Ok(TranslatedRequest {
        advice_for,
        state: Value::Object(env),
        mapping: KeyMap {
            option_keys,
            ..Default::default()
        },
    })
}

fn translate_potion_swap(
    frame: &Value,
    run: &Value,
    options: &[Value],
) -> Result<TranslatedRequest, String> {
    let (potions, _, _) = translate_potions(run, None);
    let mut env = build_envelope(frame, "potion_swap", potions);
    let reward_potion = frame
        .get("rewardPotion")
        .filter(|v| v.is_object())
        .map(|p| translate_potion_entry(p, 0))
        .unwrap_or(Value::Null);
    let mut swap_opts = Vec::new();
    let mut option_keys = Vec::new();

    for (idx, o) in options.iter().enumerate() {
        let kind = s(o, "kind");
        let discard_slot = if kind == "skip" || s(o, "id").eq_ignore_ascii_case("DECLINE") {
            Value::Null
        } else {
            o.get("slot")
                .cloned()
                .unwrap_or_else(|| json!(idx.saturating_sub(1)))
        };
        let label = s(o, "name");
        swap_opts.push(json!({
            "index": idx,
            "id": s(o, "id"),
            "action": "potion_swap",
            "label": label,
            "description": s(o, "description"),
            "enabled": o["enabled"].as_bool().unwrap_or(true),
            "reward": reward_potion,
            "reward_button": 0,
            "discard_slot": discard_slot,
        }));
        option_keys.push((s(o, "key").to_owned(), label.to_owned()));
    }
    env.insert("options".into(), Value::Array(swap_opts));
    Ok(TranslatedRequest {
        advice_for: "potion_swap",
        state: Value::Object(env),
        mapping: KeyMap {
            option_keys,
            ..Default::default()
        },
    })
}

fn extract_win_rate_pct(advice: &Value) -> Option<f64> {
    if let Some(p) = advice.get("p_win").and_then(Value::as_f64) {
        return Some((p * 100.0).clamp(0.0, 100.0));
    }
    let est = advice.get("estimate")?;
    for key in ["p_run", "p_win", "win_prob", "win_rate", "p"] {
        if let Some(p) = est.get(key).and_then(Value::as_f64) {
            let pct = if p <= 1.0 { p * 100.0 } else { p };
            return Some(pct.clamp(0.0, 100.0));
        }
    }
    None
}

fn resolve_combat_move(step: &Value, map: &KeyMap) -> Option<(String, Option<String>, String)> {
    let action = s(step, "action");
    let target = step
        .get("target_index")
        .and_then(Value::as_u64)
        .and_then(|u| usize::try_from(u).ok())
        .and_then(|ti| map.enemy_ids.get(ti).cloned());
    match action {
        "play" => {
            let ci = usize::try_from(step.get("card_index")?.as_u64()?).ok()?;
            let key = map.hand_keys.get(ci)?.clone();
            let label = map
                .hand_labels
                .get(ci)
                .cloned()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| s(step, "label").to_owned());
            Some((key, target, label))
        }
        "potion" => {
            let slot = usize::try_from(step.get("slot")?.as_u64()?).ok()?;
            let key = map.potion_keys.get(slot)?.clone()?;
            let label = map
                .potion_labels
                .get(slot)
                .and_then(|o| o.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| s(step, "label").to_owned());
            Some((key, target, label))
        }
        "end_turn" => Some((
            map.end_turn_key.clone(),
            None,
            if s(step, "label").is_empty() {
                "End turn".into()
            } else {
                s(step, "label").to_owned()
            },
        )),
        _ => None,
    }
}

fn resolve_screen_option(opt: &Value, map: &KeyMap) -> Option<(String, String)> {
    match s(opt, "action") {
        "skip" | "leave" | "confirm" => map.skip_key.clone().or_else(|| {
            map.option_keys
                .first()
                .filter(|(k, _)| k.eq_ignore_ascii_case("LEAVE") || k.eq_ignore_ascii_case("SKIP"))
                .cloned()
        }),
        "alternative" => {
            let idx = usize::try_from(opt.get("index")?.as_u64()?).ok()?;
            map.alt_keys.get(idx).cloned()
        }
        _ => {
            if let (Some(col), Some(row)) = (
                opt.get("col").and_then(Value::as_i64),
                opt.get("row").and_then(Value::as_i64),
            ) {
                if let Some((_, k, l)) = map
                    .map_coord_keys
                    .iter()
                    .find(|((c, r), _, _)| *c == col as i32 && *r == row as i32)
                {
                    return Some((k.clone(), l.clone()));
                }
            }
            let raw_idx = opt.get("index").and_then(Value::as_u64).or_else(|| {
                opt.get("indices")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(Value::as_u64)
            })?;
            let idx = usize::try_from(raw_idx).ok()?;
            map.option_keys.get(idx).cloned()
        }
    }
}

fn fingerprint_recommendation(
    brain: &str,
    choice: Option<&str>,
    choices: &[String],
    target: Option<&str>,
    pv: &[RlStep],
) -> String {
    let mut h = Sha256::new();
    h.update(brain.as_bytes());
    h.update(b"|");
    if let Some(c) = choice {
        h.update(c.as_bytes());
    }
    for c in choices {
        h.update(b",");
        h.update(c.as_bytes());
    }
    h.update(b"|");
    if let Some(t) = target {
        h.update(t.as_bytes());
    }
    for step in pv {
        h.update(b"|");
        h.update(step.key.as_bytes());
        h.update(b":");
        h.update(step.target.as_bytes());
    }
    format!("{:x}", h.finalize())[..16].to_owned()
}

/// Extract the chosen card index from a `card_select` RL reply when `best` picks a card
/// (returns `None` when the advisor chooses `skip` / `confirm` / `leave`).
pub fn extract_chosen_card_index(advice: &Value) -> Option<usize> {
    let best = advice.get("best").filter(|v| v.is_object())?;
    if matches!(s(best, "action"), "skip" | "leave" | "confirm") {
        return None;
    }
    let raw_idx = best.get("index").and_then(Value::as_u64).or_else(|| {
        best.get("indices")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_u64)
    })?;
    usize::try_from(raw_idx).ok()
}

/// Extract the probability reported for `card_index` in an RL `card_select` reply.
pub fn extract_card_prob(advice: &Value, card_index: usize) -> f64 {
    items(advice, "options")
        .iter()
        .find(|o| {
            !matches!(s(o, "action"), "skip" | "leave" | "confirm")
                && o.get("index").and_then(Value::as_u64) == Some(card_index as u64)
        })
        .and_then(|o| {
            o.get("prob")
                .or_else(|| o.get("visit_share"))
                .and_then(Value::as_f64)
        })
        .unwrap_or(0.0)
}

/// Attach a multi-pick list to a non-combat `RlRecommendation` and refresh its fingerprint.
pub fn with_multi_choices(
    mut rec: RlRecommendation,
    choices: Vec<String>,
    extra_candidates: Vec<(String, String, f64)>,
) -> RlRecommendation {
    if choices.len() > 1 {
        rec.choice = choices.first().cloned().or(rec.choice);
        rec.choices = choices;
        for (key, label, prob) in extra_candidates {
            if !rec.candidates.iter().any(|c| c.key == key) {
                rec.candidates.push(RlCandidate {
                    key,
                    label,
                    target: None,
                    prob,
                    win_rate: None,
                    delta_wr: None,
                    delta_logit: None,
                    banned: false,
                    is_best: false,
                });
            }
        }
        rec.fingerprint = fingerprint_recommendation(
            &rec.brain,
            rec.choice.as_deref(),
            &rec.choices,
            rec.target.as_deref(),
            &rec.pv,
        );
    }
    rec
}

/// Convert a raw `sts2-advisor` JSON `advice` reply back into Spire Visor's `RlRecommendation`.
pub fn parse_advice(
    advice: &Value,
    advice_for: &str,
    map: &KeyMap,
    latency_ms: u32,
    is_lethal: bool,
) -> Result<RlRecommendation, String> {
    let brain = {
        let b = s(advice, "brain");
        if b.is_empty() {
            "instinct".to_owned()
        } else {
            b.to_owned()
        }
    };
    let win_rate = extract_win_rate_pct(advice);
    let note = s(advice, "note").to_owned();

    let mut choice: Option<String> = None;
    let mut target: Option<String> = None;
    let mut pv: Vec<RlStep> = Vec::new();
    let mut candidates: Vec<RlCandidate> = Vec::new();
    let mut route_nodes: Vec<(i32, i32)> = Vec::new();

    if advice_for == "combat_action" {
        if let Some(best) = advice.get("best").filter(|v| v.is_object()) {
            if let Some((k, t, _)) = resolve_combat_move(best, map) {
                choice = Some(k);
                target = t;
            }
        }
        for step in items(advice, "plan") {
            if let Some((k, t, label)) = resolve_combat_move(step, map) {
                pv.push(RlStep {
                    key: k,
                    target: t.unwrap_or_default(),
                    label,
                });
            }
        }
        let best_wr = items(advice, "options")
            .iter()
            .filter_map(|o| o.get("p_win").and_then(Value::as_f64))
            .reduce(f64::max)
            .map(|p| p * 100.0);
        for opt in items(advice, "options") {
            let Some((k, t, label)) = resolve_combat_move(opt, map) else {
                continue;
            };
            let prob = opt
                .get("prob")
                .or_else(|| opt.get("visit_share"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let opt_wr = opt.get("p_win").and_then(Value::as_f64).map(|p| p * 100.0);
            let delta = match (opt_wr, best_wr) {
                (Some(w), Some(b)) => Some(((w - b) * 10.0).round() / 10.0),
                _ => None,
            };
            candidates.push(RlCandidate {
                key: k,
                label,
                target: t,
                prob,
                win_rate: opt_wr,
                delta_wr: delta,
                delta_logit: None,
                banned: false,
                is_best: opt["is_best"] == true,
            });
        }
        if choice.is_none() {
            if let Some(first) = candidates.first() {
                choice = Some(first.key.clone());
                target = first.target.clone();
            }
        }
    } else {
        if let Some(best) = advice.get("best").filter(|v| v.is_object()) {
            if let Some((k, _)) = resolve_screen_option(best, map) {
                choice = Some(k);
            }
        }
        for opt in items(advice, "options") {
            let Some((k, fallback_label)) = resolve_screen_option(opt, map) else {
                continue;
            };
            let label = {
                let l = s(opt, "label");
                if l.is_empty() {
                    fallback_label
                } else {
                    l.to_owned()
                }
            };
            let prob = opt
                .get("prob")
                .or_else(|| opt.get("visit_share"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            candidates.push(RlCandidate {
                key: k,
                label,
                target: None,
                prob,
                win_rate: None,
                delta_wr: None,
                delta_logit: None,
                banned: false,
                is_best: opt["is_best"] == true,
            });
        }
        if choice.is_none() {
            choice = candidates.first().map(|c| c.key.clone());
        }
        if advice_for == "map_select" {
            for pt in items(advice, "path") {
                if let (Some(c), Some(r)) = (
                    pt.get("col").and_then(Value::as_i64),
                    pt.get("row").and_then(Value::as_i64),
                ) {
                    route_nodes.push((c as i32, r as i32));
                }
            }
        }
    }

    if choice.is_none() && candidates.is_empty() {
        return Err(if note.is_empty() {
            "RL returned no mapped options".into()
        } else {
            note
        });
    }

    let fingerprint =
        fingerprint_recommendation(&brain, choice.as_deref(), &[], target.as_deref(), &pv);
    let model_label = if brain == "mcts" {
        "Spire Mentor (MCTS)".to_owned()
    } else {
        "Spire Mentor (Instinct)".to_owned()
    };
    let mut rec = RlRecommendation {
        engine_kind: super::types::RlEngineKind::SpireMentor,
        brain,
        coverage: RlCoverage::Exact,
        choice,
        choices: Vec::new(),
        target,
        win_rate,
        win_rate_delta: None,
        state_value: None,
        expected_hp: None,
        floors_pred: None,
        entropy: None,
        entropy_norm: None,
        is_close_call: false,
        model_label,
        pv,
        is_lethal,
        candidates,
        route_nodes,
        latency_ms,
        note,
        fingerprint,
    };
    rec.populate_derived_metrics();
    Ok(rec)
}
