mod analysis;
mod route;

#[cfg(test)]
use super::decision::key;
use super::decision::{items, model, number, s, tr};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[cfg(test)]
pub(crate) use analysis::analyze;
pub(crate) use analysis::{analyze_with_context, compute_route_stats, reachable_subgraph};
#[cfg(test)]
pub(crate) use route::{route, slice_tracked_route};
pub(crate) use route::{local_routes, resolve_route};

pub(super) const GUIDANCE: &str = "\
Plan the remaining act for the current player. Each map.nodes key is a col,row room ref; next lists its direct exits and quests lists any marked quest/spoils objectives.
Use map.analysis (per-start reachable room ranges, path-consistent before-first-rest minimum combats, eliteBailoutPoints, usesBoots, and reference paths including lowest_combat, lowest_no_rest_stretch, most_rests, most_elites, and most_shops with noRestSegments) and publicData.actRoomStats (act-wide average damage and fatal rate per room type, including weakMonster for early act floors) so you do not miscount hops or cumulative combat stretches. You may choose a reference path or build any other valid connected path from map.nodes.
For each legal starting option, compare its branches to the boss or last known room. Return the best connected path for that start in ratings.path, including every room from the start to the end. Choose the start after comparing the whole paths.
Check survivability segment by segment between rest sites: compare each no-rest stretch's fights, elites, unknown rooms (weighing map.unknownOdds when supplied), and expected damage from actRoomStats against current HP, healing (note restHealBlocked if the player cannot heal at rest sites), defense, relics, potions and deck strength before committing to back-to-back combats or elites.
Weigh cumulative risk, timing of recovery, upgrades, spending gold at shops, quest nodes, Winged Boots charge cost (usesBoots), elite bailout options, and multiplayer teammates/votes (allies and option votes when present) against current HP, deck, relics, potions, gold and known boss(es). Explain the decisive downstream tradeoff and when the plan is worth reconsidering in one or two short sentences.
Treat unknown rooms and future outcomes as uncertain. Encounter statistics describe the act and cannot identify a specific room's enemy.
Use only supplied room refs. Follow next for every hop. Stop when no known successor remains. A legal first move may use a movement relic (usesBoots). Assume no future jumps.
If a start is missing from the graph, return an empty path for it. If the known map cannot support a recommendation, pick uncertain (you may still return valid comparison paths or empty paths).";

pub(super) fn is_zero(n: &u32) -> bool {
    *n == 0
}

pub(super) fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Serialize)]
pub(crate) struct Room<'a> {
    pub(super) kind: &'a str,
    pub(super) next: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) quests: Vec<String>,
    #[serde(skip)]
    pub(super) position: (i32, i32),
}

pub(crate) type Rooms<'a> = BTreeMap<String, Room<'a>>;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RoomDamage {
    pub monster: Option<f64>,
    pub weak_monster: Option<f64>,
    pub elite: Option<f64>,
    pub unknown_combat_prob: f64,
    pub weak_fights_left: u32,
}

impl RoomDamage {
    pub(super) fn from_stats_and_map(stats: &Value, map: &Value) -> Self {
        Self::from_context(stats, map, &Value::Null)
    }

    pub(crate) fn from_context(stats: &Value, map: &Value, run: &Value) -> Self {
        let act = &stats["actRoomStats"];
        let odds = &map["unknownOdds"];
        let unk_m = odds["monster"].as_f64().unwrap_or(0.0).max(0.0);
        let unk_e = odds["elite"].as_f64().unwrap_or(0.0).max(0.0);
        // In STS2, the first 2-3 fights of an Act come from the weak encounter pool.
        let act_floor = number(run, "actFloor").unwrap_or(99);
        let weak_fights_left = if act_floor >= 0 && act_floor < 3 {
            (3 - act_floor) as u32
        } else {
            0
        };
        Self {
            monster: act["monster"]["avgDamage"].as_f64(),
            weak_monster: act["weakMonster"]["avgDamage"].as_f64(),
            elite: act["elite"]["avgDamage"].as_f64(),
            unknown_combat_prob: (unk_m + unk_e).min(1.0),
            weak_fights_left,
        }
    }

    pub(super) fn monster_tenths(self) -> Option<u32> {
        self.monster.map(|d| (d.max(0.0) * 10.0).round() as u32)
    }

    pub(super) fn elite_tenths(self) -> Option<u32> {
        self.elite.map(|d| (d.max(0.0) * 10.0).round() as u32)
    }

    fn expected_damage(self, fights: u32, elites: u32) -> Option<f64> {
        let mut total = 0.0;
        let mut has_any = false;
        if fights > 0 {
            let weak_count = if self.weak_monster.is_some() {
                fights.min(self.weak_fights_left)
            } else {
                0
            };
            let hard_count = fights - weak_count;
            if weak_count > 0 {
                total += self.weak_monster? * weak_count as f64;
                has_any = true;
            }
            if hard_count > 0 {
                total += self.monster? * hard_count as f64;
                has_any = true;
            }
        }
        if elites > 0 {
            total += self.elite? * elites as f64;
            has_any = true;
        }
        has_any.then(|| (total * 10.0).round() / 10.0)
    }

    fn expected_damage_tenths(self, fights: u32, elites: u32) -> Option<u32> {
        let mut total = 0u32;
        let mut has_any = false;
        if fights > 0 {
            total = total.saturating_add(self.monster_tenths()?.saturating_mul(fights));
            has_any = true;
        }
        if elites > 0 {
            total = total.saturating_add(self.elite_tenths()?.saturating_mul(elites));
            has_any = true;
        }
        has_any.then_some(total)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RoomCategory {
    Monster,
    Elite,
    Rest,
    Shop,
    Unknown,
    Other,
}

pub(super) fn categorize(kind: &str) -> RoomCategory {
    match kind.to_ascii_lowercase().as_str() {
        "monster" | "combat" => RoomCategory::Monster,
        "elite" => RoomCategory::Elite,
        "restsite" | "rest_site" | "rest" => RoomCategory::Rest,
        "shop" | "merchant" => RoomCategory::Shop,
        "unknown" => RoomCategory::Unknown,
        _ => RoomCategory::Other,
    }
}

pub(crate) fn rest_heal_blocked(run: &Value) -> bool {
    items(run, "relics")
        .iter()
        .any(|r| model(r).eq_ignore_ascii_case("COFFEE_DRIPPER"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StartAnalysis {
    pub(super) reachable_rooms: RoomRanges,
    pub(super) before_first_rest: BeforeRestFacts,
    pub(super) min_longest_no_rest_combats: u32,
    branch_points: usize,
    pub(super) elite_bailout_points: usize,
    #[serde(skip_serializing_if = "is_false")]
    pub(super) uses_boots: bool,
    #[serde(skip_serializing_if = "is_false")]
    rest_heal_blocked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    unknown_combat_pct: Option<f64>,
    pub(super) reference_paths: Vec<ReferencePath>,
}

#[derive(Serialize)]
pub(super) struct RoomRanges {
    pub(super) fights: [u32; 2],
    pub(super) elites: [u32; 2],
    pub(super) rests: [u32; 2],
    pub(super) shops: [u32; 2],
    pub(super) unknowns: [u32; 2],
    #[serde(skip_serializing_if = "is_zero_range")]
    pub(super) quests: [u32; 2],
}

pub(super) fn is_zero_range(r: &[u32; 2]) -> bool {
    r[0] == 0 && r[1] == 0
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BeforeRestFacts {
    can_reach_rest: bool,
    pub(super) min_combats: u32,
    pub(super) min_fights: u32,
    pub(super) min_elites: u32,
    max_combats: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) min_est_damage: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ReferencePath {
    profiles: Vec<&'static str>,
    pub(super) summary: String,
    pub(super) counts: PathCounts,
    pub(super) max_no_rest_combats: u32,
    max_no_rest_elites: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) max_no_rest_est_damage: Option<f64>,
    pub(super) no_rest_segments: Vec<NoRestSegment>,
    pub(super) path: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct PathCounts {
    pub(super) fights: u32,
    pub(super) elites: u32,
    pub(super) rests: u32,
    pub(super) shops: u32,
    pub(super) unknowns: u32,
    #[serde(skip_serializing_if = "is_zero")]
    pub(super) quests: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct NoRestSegment {
    pub(super) fights: u32,
    pub(super) elites: u32,
    #[serde(skip_serializing_if = "is_zero")]
    pub(super) unknowns: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) est_damage: Option<f64>,
}


pub(super) fn position(value: &Value) -> Option<(i32, i32)> {
    Some((
        number(value, "col")?.try_into().ok()?,
        number(value, "row")?.try_into().ok()?,
    ))
}

pub(crate) fn rooms(map: &Value) -> Rooms<'_> {
    items(map, "nodes")
        .iter()
        .filter_map(|node| {
            let (col, row) = position(node)?;
            let mut next: Vec<String> = items(node, "children")
                .iter()
                .filter_map(|child| {
                    let (c, r): (i32, i32) = serde_json::from_value(child.clone()).ok()?;
                    (r > row).then(|| format!("{c},{r}"))
                })
                .collect();
            next.sort();
            next.dedup();
            let quests: Vec<String> = items(node, "quests")
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            Some((
                format!("{col},{row}"),
                Room {
                    kind: s(node, "kind"),
                    next,
                    quests,
                    position: (col, row),
                },
            ))
        })
        .collect()
}

pub(crate) fn room_name(kind: &str, en: bool) -> &str {
    match kind.to_ascii_lowercase().as_str() {
        "monster" | "combat" => tr(en, "전투", "Fight"),
        "restsite" | "rest_site" | "rest" => tr(en, "휴식", "Rest"),
        "elite" => tr(en, "엘리트", "Elite"),
        "treasure" => tr(en, "보물", "Treasure"),
        "shop" | "merchant" => tr(en, "상점", "Shop"),
        "unknown" => tr(en, "물음표", "?"),
        "boss" => tr(en, "보스", "Boss"),
        "ancient" => tr(en, "고대인", "Ancient"),
        "" => "?",
        _ => kind,
    }
}

/// Relative direction + column label when comparing 2–3 map starts side by side.
pub(crate) fn entry_label_in_context(option: &Value, options: &[Value], en: bool) -> String {
    let kind = option["mapKind"]
        .as_str()
        .unwrap_or_else(|| s(option, "name"));
    let room = room_name(kind, en);
    let col = number(option, "col");
    let mut cols: Vec<i64> = options.iter().filter_map(|o| number(o, "col")).collect();
    cols.sort_unstable();
    cols.dedup();
    let dir = col.and_then(|c| {
        let pos = cols.iter().position(|&x| x == c)?;
        match cols.len() {
            2 => Some(if pos == 0 {
                tr(en, "왼쪽", "Left")
            } else {
                tr(en, "오른쪽", "Right")
            }),
            3 => Some(match pos {
                0 => tr(en, "왼쪽", "Left"),
                1 => tr(en, "가운데", "Center"),
                _ => tr(en, "오른쪽", "Right"),
            }),
            _ => None,
        }
    });
    let mut base = match (dir, col.and_then(|c| c.checked_add(1))) {
        (Some(d), Some(column)) if en => format!("{d} (Column {column}) · {room}"),
        (Some(d), Some(column)) => format!("{d} ({column}열) · {room}"),
        (_, Some(column)) if en => format!("Column {column} · {room}"),
        (_, Some(column)) => format!("{column}열 · {room}"),
        _ => room.to_owned(),
    };
    if option["usesBoots"] == true {
        base.push_str(tr(en, " · 날개 장화", " · Boots"));
    }
    base
}


#[cfg(test)]
mod tests;
