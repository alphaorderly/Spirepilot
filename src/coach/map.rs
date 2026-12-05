use super::decision::{items, key, model, number, s, tr};
use super::{Route, RouteStats};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) const GUIDANCE: &str = "\
Plan the remaining act for the current player. Each map.nodes key is a col,row room ref; next lists its direct exits and quests lists any marked quest/spoils objectives.
Use map.analysis (per-start reachable room ranges, path-consistent before-first-rest minimum combats, eliteBailoutPoints, usesBoots, and reference paths including lowest_combat, lowest_no_rest_stretch, most_rests, most_elites, and most_shops with noRestSegments) and publicData.actRoomStats (act-wide average damage and fatal rate per room type, including weakMonster for early act floors) so you do not miscount hops or cumulative combat stretches. You may choose a reference path or build any other valid connected path from map.nodes.
For each legal starting option, compare its branches to the boss or last known room. Return the best connected path for that start in ratings.path, including every room from the start to the end. Choose the start after comparing the whole paths.
Check survivability segment by segment between rest sites: compare each no-rest stretch's fights, elites, unknown rooms (weighing map.unknownOdds when supplied), and expected damage from actRoomStats against current HP, healing (note restHealBlocked if the player cannot heal at rest sites), defense, relics, potions and deck strength before committing to back-to-back combats or elites.
Weigh cumulative risk, timing of recovery, upgrades, spending gold at shops, quest nodes, Winged Boots charge cost (usesBoots), elite bailout options, and multiplayer teammates/votes (allies and option votes when present) against current HP, deck, relics, potions, gold and known boss(es). Explain the decisive downstream tradeoff and when the plan is worth reconsidering in one or two short sentences.
Treat unknown rooms and future outcomes as uncertain. Encounter statistics describe the act and cannot identify a specific room's enemy.
Use only supplied room refs. Follow next for every hop. Stop when no known successor remains. A legal first move may use a movement relic (usesBoots). Assume no future jumps.
If a start is missing from the graph, return an empty path for it. If the known map cannot support a recommendation, pick uncertain (you may still return valid comparison paths or empty paths).";

fn is_zero(n: &u32) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Serialize)]
pub(super) struct Room<'a> {
    kind: &'a str,
    next: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    quests: Vec<String>,
    #[serde(skip)]
    position: (i32, i32),
}

pub(super) type Rooms<'a> = BTreeMap<String, Room<'a>>;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct RoomDamage {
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

    pub(super) fn from_context(stats: &Value, map: &Value, run: &Value) -> Self {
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

    fn monster_tenths(self) -> Option<u32> {
        self.monster.map(|d| (d.max(0.0) * 10.0).round() as u32)
    }

    fn elite_tenths(self) -> Option<u32> {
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
enum RoomCategory {
    Monster,
    Elite,
    Rest,
    Shop,
    Unknown,
    Other,
}

fn categorize(kind: &str) -> RoomCategory {
    match kind.to_ascii_lowercase().as_str() {
        "monster" | "combat" => RoomCategory::Monster,
        "elite" => RoomCategory::Elite,
        "restsite" | "rest_site" | "rest" => RoomCategory::Rest,
        "shop" | "merchant" => RoomCategory::Shop,
        "unknown" => RoomCategory::Unknown,
        _ => RoomCategory::Other,
    }
}

pub(super) fn rest_heal_blocked(run: &Value) -> bool {
    items(run, "relics")
        .iter()
        .any(|r| model(r).eq_ignore_ascii_case("COFFEE_DRIPPER"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StartAnalysis {
    reachable_rooms: RoomRanges,
    before_first_rest: BeforeRestFacts,
    min_longest_no_rest_combats: u32,
    branch_points: usize,
    elite_bailout_points: usize,
    #[serde(skip_serializing_if = "is_false")]
    uses_boots: bool,
    #[serde(skip_serializing_if = "is_false")]
    rest_heal_blocked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    unknown_combat_pct: Option<f64>,
    reference_paths: Vec<ReferencePath>,
}

#[derive(Serialize)]
struct RoomRanges {
    fights: [u32; 2],
    elites: [u32; 2],
    rests: [u32; 2],
    shops: [u32; 2],
    unknowns: [u32; 2],
    #[serde(skip_serializing_if = "is_zero_range")]
    quests: [u32; 2],
}

fn is_zero_range(r: &[u32; 2]) -> bool {
    r[0] == 0 && r[1] == 0
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BeforeRestFacts {
    can_reach_rest: bool,
    min_combats: u32,
    min_fights: u32,
    min_elites: u32,
    max_combats: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_est_damage: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReferencePath {
    profiles: Vec<&'static str>,
    summary: String,
    counts: PathCounts,
    max_no_rest_combats: u32,
    max_no_rest_elites: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_no_rest_est_damage: Option<f64>,
    no_rest_segments: Vec<NoRestSegment>,
    path: Vec<String>,
}

#[derive(Serialize)]
struct PathCounts {
    fights: u32,
    elites: u32,
    rests: u32,
    shops: u32,
    unknowns: u32,
    #[serde(skip_serializing_if = "is_zero")]
    quests: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NoRestSegment {
    fights: u32,
    elites: u32,
    #[serde(skip_serializing_if = "is_zero")]
    unknowns: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    est_damage: Option<f64>,
}

#[cfg(test)]
pub(super) fn analyze(
    rooms: &Rooms<'_>,
    options: &[Value],
    stats: &Value,
) -> BTreeMap<String, StartAnalysis> {
    analyze_with_context(rooms, options, stats, &Value::Null, &Value::Null)
}

pub(super) fn analyze_with_context(
    rooms: &Rooms<'_>,
    options: &[Value],
    stats: &Value,
    map: &Value,
    run: &Value,
) -> BTreeMap<String, StartAnalysis> {
    let damage = RoomDamage::from_context(stats, map, run);
    let no_rest_heal = rest_heal_blocked(run);
    let mut out = BTreeMap::new();
    for option in options {
        let start = option_start(option);
        if !rooms.contains_key(&start) {
            continue;
        }
        let uses_boots = option["usesBoots"] == true;
        let analysis = analyze_start(rooms, &start, damage, uses_boots, no_rest_heal);
        out.insert(key(option).to_owned(), analysis);
    }
    out
}

/// Prunes `rooms` down to only nodes reachable from at least one offered starting option.
/// Prevents past/visited floors and dead branches from bloating LLM prompts and JSON schema enums.
pub(super) fn reachable_subgraph<'a>(rooms: &Rooms<'a>, options: &[Value]) -> Rooms<'a> {
    let mut visited: HashSet<&str> = HashSet::new();
    let mut stack: Vec<&str> = Vec::new();
    for option in options {
        let start = option_start(option);
        if let Some((k, _)) = rooms.get_key_value(&start) {
            stack.push(k.as_str());
        }
    }
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        if let Some(room) = rooms.get(id) {
            for next in &room.next {
                if let Some((nk, _)) = rooms.get_key_value(next.as_str()) {
                    stack.push(nk.as_str());
                }
            }
        }
    }
    if visited.is_empty() {
        return rooms.clone();
    }
    rooms
        .iter()
        .filter(|(k, _)| visited.contains(k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn option_start(option: &Value) -> String {
    position(option)
        .map(|(col, row)| format!("{col},{row}"))
        .unwrap_or_else(|| key(option).to_owned())
}

fn known_next<'a>(rooms: &'a Rooms<'a>, id: &str) -> Vec<&'a str> {
    rooms
        .get(id)
        .map(|room| {
            room.next
                .iter()
                .map(String::as_str)
                .filter(|next| rooms.contains_key(*next))
                .collect()
        })
        .unwrap_or_default()
}

fn topo_order<'a>(rooms: &'a Rooms<'a>, start: &'a str) -> Vec<&'a str> {
    let mut visited = HashSet::new();
    let mut stack = vec![start];
    let mut reachable = Vec::new();
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        reachable.push(id);
        for next in known_next(rooms, id) {
            stack.push(next);
        }
    }
    // Rooms only have edges to strictly higher rows, so sorting by (row, col) is topological.
    reachable.sort_by_key(|id| {
        let (c, r) = rooms[*id].position;
        (r, c)
    });
    reachable
}

fn summarize_path(rooms: &Rooms<'_>, path: &[String], en: bool) -> String {
    let names: Vec<&str> = path
        .iter()
        .filter_map(|id| rooms.get(id).map(|r| room_name(r.kind, en)))
        .collect();
    let mut sequence = names
        .chunk_by(|a, b| a == b)
        .map(|run| {
            if run.len() == 1 {
                run[0].to_owned()
            } else {
                format!("{} ×{}", run[0], run.len())
            }
        })
        .collect::<Vec<_>>();
    if path
        .last()
        .and_then(|id| rooms.get(id))
        .is_some_and(|last| !last.next.is_empty())
    {
        sequence.push("…".into());
    }
    sequence.join(" → ")
}

fn compute_path_segments(
    rooms: &Rooms<'_>,
    path: &[String],
    damage: RoomDamage,
    no_rest_heal: bool,
) -> (PathCounts, Vec<NoRestSegment>, u32, u32, Option<f64>) {
    let mut fights = 0;
    let mut elites = 0;
    let mut rests = 0;
    let mut shops = 0;
    let mut unknowns = 0;
    let mut quests = 0;
    let mut segments = Vec::new();
    let mut seg_fights = 0;
    let mut seg_elites = 0;
    let mut seg_unknowns = 0;

    for id in path {
        let Some(room) = rooms.get(id) else {
            continue;
        };
        if !room.quests.is_empty() {
            quests += 1;
        }
        match categorize(room.kind) {
            RoomCategory::Monster => {
                fights += 1;
                seg_fights += 1;
            }
            RoomCategory::Elite => {
                elites += 1;
                seg_elites += 1;
            }
            RoomCategory::Rest => {
                rests += 1;
                if !no_rest_heal && (seg_fights > 0 || seg_elites > 0) {
                    segments.push(NoRestSegment {
                        fights: seg_fights,
                        elites: seg_elites,
                        unknowns: seg_unknowns,
                        est_damage: damage.expected_damage(seg_fights, seg_elites),
                    });
                    seg_fights = 0;
                    seg_elites = 0;
                    seg_unknowns = 0;
                } else if !no_rest_heal {
                    seg_unknowns = 0;
                }
            }
            RoomCategory::Shop => shops += 1,
            RoomCategory::Unknown => {
                unknowns += 1;
                seg_unknowns += 1;
            }
            RoomCategory::Other => {}
        }
    }
    if seg_fights > 0 || seg_elites > 0 {
        segments.push(NoRestSegment {
            fights: seg_fights,
            elites: seg_elites,
            unknowns: seg_unknowns,
            est_damage: damage.expected_damage(seg_fights, seg_elites),
        });
    }

    let max_no_rest_combats = segments
        .iter()
        .map(|seg| seg.fights + seg.elites)
        .max()
        .unwrap_or(0);
    let max_no_rest_elites = segments.iter().map(|seg| seg.elites).max().unwrap_or(0);
    let max_no_rest_est_damage = segments
        .iter()
        .filter_map(|seg| seg.est_damage)
        .reduce(f64::max);

    (
        PathCounts {
            fights,
            elites,
            rests,
            shops,
            unknowns,
            quests,
        },
        segments,
        max_no_rest_combats,
        max_no_rest_elites,
        max_no_rest_est_damage,
    )
}

pub(super) fn compute_route_stats(
    rooms: &Rooms<'_>,
    path: &[String],
    damage: RoomDamage,
    uses_boots: bool,
    no_rest_heal: bool,
) -> RouteStats {
    let (counts, _, max_no_rest_combats, _, max_no_rest_est_damage) =
        compute_path_segments(rooms, path, damage, no_rest_heal);
    RouteStats {
        fights: counts.fights,
        elites: counts.elites,
        rests: counts.rests,
        shops: counts.shops,
        unknowns: counts.unknowns,
        quests: counts.quests,
        max_no_rest_combats,
        max_no_rest_est_damage,
        uses_boots,
    }
}

fn build_reference_path(
    rooms: &Rooms<'_>,
    profile: &'static str,
    path: Vec<String>,
    damage: RoomDamage,
    no_rest_heal: bool,
) -> ReferencePath {
    let (counts, segments, max_no_rest_combats, max_no_rest_elites, max_no_rest_est_damage) =
        compute_path_segments(rooms, &path, damage, no_rest_heal);

    ReferencePath {
        profiles: vec![profile],
        summary: summarize_path(rooms, &path, true),
        counts,
        max_no_rest_combats,
        max_no_rest_elites,
        max_no_rest_est_damage,
        no_rest_segments: segments,
        path,
    }
}

#[derive(Clone, Copy, Debug)]
struct SegmentCost {
    fights: u32,
    elites: u32,
    dmg_tenths: Option<u32>,
}

impl SegmentCost {
    fn zero() -> Self {
        Self {
            fights: 0,
            elites: 0,
            dmg_tenths: Some(0),
        }
    }

    fn add(self, add_f: u32, add_e: u32, damage: RoomDamage) -> Self {
        let fights = self.fights + add_f;
        let elites = self.elites + add_e;
        let dmg_tenths = if fights == 0 && elites == 0 {
            Some(0)
        } else {
            damage.expected_damage_tenths(fights, elites)
        };
        Self {
            fights,
            elites,
            dmg_tenths,
        }
    }

    fn combats(self) -> u32 {
        self.fights + self.elites
    }

    /// Comparable sort key for picking a single path-consistent minimum combat stretch.
    fn rank_key(self) -> (u32, u32, u32, u32) {
        match self.dmg_tenths {
            Some(d) => (0, d, self.combats(), self.elites),
            None => (1, self.combats(), self.elites, self.fights),
        }
    }
}

fn analyze_start(
    rooms: &Rooms<'_>,
    start: &str,
    damage: RoomDamage,
    uses_boots: bool,
    no_rest_heal: bool,
) -> StartAnalysis {
    let order = topo_order(rooms, start);
    let idx_of: HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, i))
        .collect();
    let n = order.len();
    let children: Vec<Vec<usize>> = order
        .iter()
        .map(|&id| {
            let mut ch: Vec<usize> = known_next(rooms, id)
                .into_iter()
                .filter_map(|next| idx_of.get(next).copied())
                .collect();
            // Deterministic child ordering by topological (row, col) index.
            ch.sort_unstable();
            ch.dedup();
            ch
        })
        .collect();
    let cats: Vec<RoomCategory> = order
        .iter()
        .map(|&id| categorize(rooms[id].kind))
        .collect();
    let has_quest: Vec<u32> = order
        .iter()
        .map(|&id| u32::from(!rooms[id].quests.is_empty()))
        .collect();
    let branch_points = children.iter().filter(|c| c.len() >= 2).count();
    let elite_bailout_points = children
        .iter()
        .filter(|ch| {
            ch.len() >= 2
                && ch.iter().any(|&v| cats[v] == RoomCategory::Elite)
                && ch.iter().any(|&v| cats[v] != RoomCategory::Elite)
        })
        .count();

    // Reverse topological DP for [min, max] counts of each room category + quests.
    let mut ranges = vec![([0u32; 6], [0u32; 6]); n];
    let mut max_depth = vec![1usize; n];
    for u in (0..n).rev() {
        let mut mins = if children[u].is_empty() {
            [0u32; 6]
        } else {
            [u32::MAX; 6]
        };
        let mut maxs = [0u32; 6];
        let mut depth = 1usize;
        for &v in &children[u] {
            depth = depth.max(max_depth[v] + 1);
            for k in 0..6 {
                mins[k] = mins[k].min(ranges[v].0[k]);
                maxs[k] = maxs[k].max(ranges[v].1[k]);
            }
        }
        max_depth[u] = depth;
        let cat_idx = match cats[u] {
            RoomCategory::Monster => Some(0),
            RoomCategory::Elite => Some(1),
            RoomCategory::Rest => Some(2),
            RoomCategory::Shop => Some(3),
            RoomCategory::Unknown => Some(4),
            RoomCategory::Other => None,
        };
        if let Some(k) = cat_idx {
            mins[k] += 1;
            maxs[k] += 1;
        }
        if has_quest[u] > 0 {
            mins[5] += 1;
            maxs[5] += 1;
        }
        ranges[u] = (mins, maxs);
    }

    // Path-consistent reverse DP for combats encountered before the first healing rest site.
    // Never mixes non-rest branches into rest-reaching minimums, and keeps (combats == fights + elites) consistent.
    let mut to_rest: Vec<Option<(SegmentCost, u32)>> = vec![None; n];
    let mut to_end: Vec<(SegmentCost, u32)> = vec![(SegmentCost::zero(), 0); n];
    for u in (0..n).rev() {
        let add_f = u32::from(cats[u] == RoomCategory::Monster);
        let add_e = u32::from(cats[u] == RoomCategory::Elite);
        let add_c = add_f + add_e;
        if cats[u] == RoomCategory::Rest && !no_rest_heal {
            to_rest[u] = Some((SegmentCost::zero(), 0));
            to_end[u] = (SegmentCost::zero(), 0);
            continue;
        }
        if children[u].is_empty() {
            to_rest[u] = None;
            to_end[u] = (SegmentCost::zero().add(add_f, add_e, damage), add_c);
            continue;
        }
        let mut best_rest: Option<SegmentCost> = None;
        let mut max_rest_c = 0u32;
        let mut best_end: Option<SegmentCost> = None;
        let mut max_end_c = 0u32;
        for &v in &children[u] {
            if let Some((rc, rmax)) = to_rest[v] {
                let cand = rc.add(add_f, add_e, damage);
                if best_rest.is_none_or(|b| cand.rank_key() < b.rank_key()) {
                    best_rest = Some(cand);
                }
                max_rest_c = max_rest_c.max(rmax + add_c);
            }
            let (ec, emax) = to_end[v];
            let ecand = ec.add(add_f, add_e, damage);
            if best_end.is_none_or(|b| ecand.rank_key() < b.rank_key()) {
                best_end = Some(ecand);
            }
            max_end_c = max_end_c.max(emax + add_c);
        }
        to_rest[u] = best_rest.map(|c| (c, max_rest_c));
        to_end[u] = (best_end.unwrap(), max_end_c);
    }

    // Helper for deterministic lexicographic optimal-path DP on the DAG.
    fn best_path<K: Ord + Copy>(
        n: usize,
        children: &[Vec<usize>],
        start_idx: usize,
        order: &[&str],
        leaf: impl Fn(usize) -> K,
        step: impl Fn(usize, K) -> K,
    ) -> Vec<String> {
        let mut dp: Vec<Option<(K, Option<usize>)>> = vec![None; n];
        for u in (0..n).rev() {
            if children[u].is_empty() {
                dp[u] = Some((leaf(u), None));
            } else {
                let mut best: Option<(K, Option<usize>)> = None;
                for &v in &children[u] {
                    let child_key = dp[v].unwrap().0;
                    let cand = step(u, child_key);
                    if best.is_none_or(|(b, _)| cand < b) {
                        best = Some((cand, Some(v)));
                    }
                }
                dp[u] = best;
            }
        }
        let mut path = Vec::new();
        let mut cur = Some(start_idx);
        while let Some(u) = cur {
            path.push(order[u].to_owned());
            cur = dp[u].unwrap().1;
        }
        path
    }

    let start_idx = idx_of[start];
    let m_tenths = damage.monster_tenths();
    let e_tenths = damage.elite_tenths();
    // Estimate expected damage for Unknown rooms using unknownOdds when available (only as secondary weight).
    let unk_tenths = m_tenths
        .map(|m| ((m as f64) * damage.unknown_combat_prob).round() as u32)
        .unwrap_or(0);

    // 1) Lowest combat / expected-damage path (tie-break: fewer elites, fewer fights, more rests, more shops, more quests)
    let lowest_combat = best_path(
        n,
        &children,
        start_idx,
        &order,
        |u| {
            let f = u32::from(cats[u] == RoomCategory::Monster);
            let e = u32::from(cats[u] == RoomCategory::Elite);
            let r = u32::from(cats[u] == RoomCategory::Rest);
            let sh = u32::from(cats[u] == RoomCategory::Shop);
            let unk = u32::from(cats[u] == RoomCategory::Unknown);
            let q = has_quest[u];
            let d = match (m_tenths, e_tenths) {
                (Some(mt), Some(et)) => f * mt + e * et + unk * unk_tenths,
                (Some(mt), None) => f * mt + e * (mt * 3) + unk * unk_tenths,
                _ => 0,
            };
            (
                d,
                e,
                f,
                std::cmp::Reverse(r),
                std::cmp::Reverse(sh),
                std::cmp::Reverse(q),
            )
        },
        |u, (d, e, f, std::cmp::Reverse(r), std::cmp::Reverse(sh), std::cmp::Reverse(q))| {
            let af = u32::from(cats[u] == RoomCategory::Monster);
            let ae = u32::from(cats[u] == RoomCategory::Elite);
            let ar = u32::from(cats[u] == RoomCategory::Rest);
            let ash = u32::from(cats[u] == RoomCategory::Shop);
            let aunk = u32::from(cats[u] == RoomCategory::Unknown);
            let aq = has_quest[u];
            let ad = match (m_tenths, e_tenths) {
                (Some(mt), Some(et)) => af * mt + ae * et + aunk * unk_tenths,
                (Some(mt), None) => af * mt + ae * (mt * 3) + aunk * unk_tenths,
                _ => 0,
            };
            (
                d + ad,
                e + ae,
                f + af,
                std::cmp::Reverse(r + ar),
                std::cmp::Reverse(sh + ash),
                std::cmp::Reverse(q + aq),
            )
        },
    );

    // 2) Most rest sites path (tie-break: fewer elites, fewer fights, more shops, more quests)
    let most_rests = best_path(
        n,
        &children,
        start_idx,
        &order,
        |u| {
            let f = u32::from(cats[u] == RoomCategory::Monster);
            let e = u32::from(cats[u] == RoomCategory::Elite);
            let r = u32::from(cats[u] == RoomCategory::Rest);
            let sh = u32::from(cats[u] == RoomCategory::Shop);
            let q = has_quest[u];
            (
                std::cmp::Reverse(r),
                e,
                f,
                std::cmp::Reverse(sh),
                std::cmp::Reverse(q),
            )
        },
        |u, (std::cmp::Reverse(r), e, f, std::cmp::Reverse(sh), std::cmp::Reverse(q))| {
            let af = u32::from(cats[u] == RoomCategory::Monster);
            let ae = u32::from(cats[u] == RoomCategory::Elite);
            let ar = u32::from(cats[u] == RoomCategory::Rest);
            let ash = u32::from(cats[u] == RoomCategory::Shop);
            let aq = has_quest[u];
            (
                std::cmp::Reverse(r + ar),
                e + ae,
                f + af,
                std::cmp::Reverse(sh + ash),
                std::cmp::Reverse(q + aq),
            )
        },
    );

    // 3) Most elites path (tie-break: more rests, more shops, fewer regular fights, more quests)
    let most_elites = best_path(
        n,
        &children,
        start_idx,
        &order,
        |u| {
            let f = u32::from(cats[u] == RoomCategory::Monster);
            let e = u32::from(cats[u] == RoomCategory::Elite);
            let r = u32::from(cats[u] == RoomCategory::Rest);
            let sh = u32::from(cats[u] == RoomCategory::Shop);
            let q = has_quest[u];
            (
                std::cmp::Reverse(e),
                std::cmp::Reverse(r),
                std::cmp::Reverse(sh),
                f,
                std::cmp::Reverse(q),
            )
        },
        |u,
         (
            std::cmp::Reverse(e),
            std::cmp::Reverse(r),
            std::cmp::Reverse(sh),
            f,
            std::cmp::Reverse(q),
        )| {
            let af = u32::from(cats[u] == RoomCategory::Monster);
            let ae = u32::from(cats[u] == RoomCategory::Elite);
            let ar = u32::from(cats[u] == RoomCategory::Rest);
            let ash = u32::from(cats[u] == RoomCategory::Shop);
            let aq = has_quest[u];
            (
                std::cmp::Reverse(e + ae),
                std::cmp::Reverse(r + ar),
                std::cmp::Reverse(sh + ash),
                f + af,
                std::cmp::Reverse(q + aq),
            )
        },
    );

    // 4) Most shops path (tie-break: more rests, fewer elites, fewer fights, more quests)
    let most_shops = best_path(
        n,
        &children,
        start_idx,
        &order,
        |u| {
            let f = u32::from(cats[u] == RoomCategory::Monster);
            let e = u32::from(cats[u] == RoomCategory::Elite);
            let r = u32::from(cats[u] == RoomCategory::Rest);
            let sh = u32::from(cats[u] == RoomCategory::Shop);
            let q = has_quest[u];
            (
                std::cmp::Reverse(sh),
                std::cmp::Reverse(r),
                e,
                f,
                std::cmp::Reverse(q),
            )
        },
        |u, (std::cmp::Reverse(sh), std::cmp::Reverse(r), e, f, std::cmp::Reverse(q))| {
            let af = u32::from(cats[u] == RoomCategory::Monster);
            let ae = u32::from(cats[u] == RoomCategory::Elite);
            let ar = u32::from(cats[u] == RoomCategory::Rest);
            let ash = u32::from(cats[u] == RoomCategory::Shop);
            let aq = has_quest[u];
            (
                std::cmp::Reverse(sh + ash),
                std::cmp::Reverse(r + ar),
                e + ae,
                f + af,
                std::cmp::Reverse(q + aq),
            )
        },
    );

    // 5) Shortest longest-no-rest-combat-stretch path via exact (node, cur_combats, cur_elites) DP.
    // Distinguishes elites from regular fights so 3 elites never ties with 3 regular fights.
    let max_run = max_depth[start_idx].min(24);
    let max_e_run = max_run.min(8);
    type StretchKey = (
        u32,
        u32,
        u32,
        u32,
        std::cmp::Reverse<u32>,
        std::cmp::Reverse<u32>,
    );
    let stride_e = max_e_run + 1;
    let stride_u = (max_run + 1) * stride_e;
    let mut stretch_dp: Vec<Option<(StretchKey, Option<usize>)>> = vec![None; n * stride_u];
    let idx = |u: usize, c: usize, e: usize| u * stride_u + c * stride_e + e;
    for u in (0..n).rev() {
        let is_rest = cats[u] == RoomCategory::Rest && !no_rest_heal;
        let is_elite = cats[u] == RoomCategory::Elite;
        let is_monster = cats[u] == RoomCategory::Monster;
        let is_combat = is_monster || is_elite;
        let self_e = u32::from(is_elite);
        let self_f = u32::from(is_monster);
        let self_r = u32::from(cats[u] == RoomCategory::Rest);
        let self_sh = u32::from(cats[u] == RoomCategory::Shop);
        for c in 0..=max_run {
            for e in 0..=c.min(max_e_run) {
                let (next_c, next_e) = if is_rest {
                    (0, 0)
                } else if is_elite {
                    ((c + 1).min(max_run), (e + 1).min(max_e_run))
                } else if is_combat {
                    ((c + 1).min(max_run), e)
                } else {
                    (c, e)
                };
                if children[u].is_empty() {
                    let k = (
                        next_c as u32,
                        next_e as u32,
                        self_e,
                        self_f,
                        std::cmp::Reverse(self_r),
                        std::cmp::Reverse(self_sh),
                    );
                    stretch_dp[idx(u, c, e)] = Some((k, None));
                } else {
                    let mut best: Option<(StretchKey, Option<usize>)> = None;
                    for &v in &children[u] {
                        let (
                            peak_c,
                            peak_e,
                            tot_e,
                            tot_f,
                            std::cmp::Reverse(tot_r),
                            std::cmp::Reverse(tot_sh),
                        ) = stretch_dp[idx(v, next_c, next_e)].unwrap().0;
                        let cand = (
                            peak_c.max(next_c as u32),
                            peak_e.max(next_e as u32),
                            tot_e + self_e,
                            tot_f + self_f,
                            std::cmp::Reverse(tot_r + self_r),
                            std::cmp::Reverse(tot_sh + self_sh),
                        );
                        if best.is_none_or(|(b, _)| cand < b) {
                            best = Some((cand, Some(v)));
                        }
                    }
                    stretch_dp[idx(u, c, e)] = best;
                }
            }
        }
    }
    let min_longest_no_rest_combats = stretch_dp[idx(start_idx, 0, 0)].unwrap().0 .0;
    let mut lowest_no_rest_stretch = Vec::new();
    let mut cur = Some((start_idx, 0usize, 0usize));
    while let Some((u, c, e)) = cur {
        lowest_no_rest_stretch.push(order[u].to_owned());
        let (next_c, next_e) = if cats[u] == RoomCategory::Rest && !no_rest_heal {
            (0, 0)
        } else if cats[u] == RoomCategory::Elite {
            ((c + 1).min(max_run), (e + 1).min(max_e_run))
        } else if cats[u] == RoomCategory::Monster {
            ((c + 1).min(max_run), e)
        } else {
            (c, e)
        };
        cur = stretch_dp[idx(u, c, e)]
            .unwrap()
            .1
            .map(|v| (v, next_c, next_e));
    }

    let mut reference_paths: Vec<ReferencePath> = Vec::new();
    for (profile, path) in [
        ("lowest_combat", lowest_combat),
        ("lowest_no_rest_stretch", lowest_no_rest_stretch),
        ("most_rests", most_rests),
        ("most_elites", most_elites),
        ("most_shops", most_shops),
    ] {
        if let Some(existing) = reference_paths.iter_mut().find(|rp| rp.path == path) {
            existing.profiles.push(profile);
        } else {
            reference_paths.push(build_reference_path(
                rooms,
                profile,
                path,
                damage,
                no_rest_heal,
            ));
        }
    }

    let (mins, maxs) = ranges[start_idx];
    let (can_reach_rest, chosen_before, max_combats) = match to_rest[start_idx] {
        Some((cost, max_c)) => (true, cost, max_c),
        None => {
            let (cost, max_c) = to_end[start_idx];
            (false, cost, max_c)
        }
    };
    let min_combats = chosen_before.combats();
    StartAnalysis {
        reachable_rooms: RoomRanges {
            fights: [mins[0], maxs[0]],
            elites: [mins[1], maxs[1]],
            rests: [mins[2], maxs[2]],
            shops: [mins[3], maxs[3]],
            unknowns: [mins[4], maxs[4]],
            quests: [mins[5], maxs[5]],
        },
        before_first_rest: BeforeRestFacts {
            can_reach_rest,
            min_combats,
            min_fights: chosen_before.fights,
            min_elites: chosen_before.elites,
            max_combats,
            min_est_damage: (min_combats > 0)
                .then(|| chosen_before.dmg_tenths.map(|d| d as f64 / 10.0))
                .flatten(),
        },
        min_longest_no_rest_combats,
        branch_points,
        elite_bailout_points,
        uses_boots,
        rest_heal_blocked: no_rest_heal,
        unknown_combat_pct: (damage.unknown_combat_prob > 0.0)
            .then(|| (damage.unknown_combat_prob * 1000.0).round() / 10.0),
        reference_paths,
    }
}

fn position(value: &Value) -> Option<(i32, i32)> {
    Some((
        number(value, "col")?.try_into().ok()?,
        number(value, "row")?.try_into().ok()?,
    ))
}

pub(super) fn rooms(map: &Value) -> Rooms<'_> {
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

fn build_route_from_path(
    rooms: &Rooms<'_>,
    option_key: &str,
    path: &[String],
    damage: RoomDamage,
    uses_boots: bool,
    no_rest_heal: bool,
    en: bool,
) -> Result<Route, String> {
    let mut nodes = Vec::with_capacity(path.len());
    let mut names = Vec::with_capacity(path.len());
    for (index, id) in path.iter().enumerate() {
        let room = rooms.get(id).ok_or("Map route contains an unknown room")?;
        match path.get(index + 1) {
            Some(next) if !room.next.contains(next) => return Err("Disconnected map route".into()),
            None if room.next.iter().any(|next| rooms.contains_key(next)) => {
                return Err("Map route ends before the last known room".into());
            }
            _ => {}
        }
        nodes.push(room.position);
        names.push(room_name(room.kind, en));
    }
    let mut sequence = names
        .chunk_by(|a, b| a == b)
        .map(|run| {
            if run.len() == 1 {
                run[0].to_owned()
            } else {
                format!("{} ×{}", run[0], run.len())
            }
        })
        .collect::<Vec<_>>();
    if path
        .last()
        .and_then(|id| rooms.get(id))
        .is_some_and(|last| !last.next.is_empty())
    {
        sequence.push("…".into());
    }
    let stats = compute_route_stats(rooms, path, damage, uses_boots, no_rest_heal);
    Ok(Route {
        name: sequence.join(" → "),
        option_key: option_key.into(),
        nodes,
        stats,
    })
}

#[cfg(test)]
pub(super) fn route(
    rooms: &Rooms<'_>,
    option: &Value,
    path: &[String],
    pick: &str,
    en: bool,
) -> Result<Option<Route>, String> {
    let start = option_start(option);
    if pick == "uncertain" || !rooms.contains_key(&start) {
        return if path.is_empty() && key(option) != pick {
            Ok(None)
        } else {
            Err("Map route is unsupported by the known map".into())
        };
    }
    if path.first() != Some(&start) {
        return Err("Map route must begin at its offered room".into());
    }
    let uses_boots = option["usesBoots"] == true;
    build_route_from_path(
        rooms,
        key(option),
        path,
        RoomDamage::default(),
        uses_boots,
        false,
        en,
    )
    .map(Some)
}

/// Extends a valid prefix ending at `tail_id` to the last known room via deterministic DP.
fn extend_suffix(
    rooms: &Rooms<'_>,
    tail_id: &str,
    damage: RoomDamage,
    no_rest_heal: bool,
) -> Vec<String> {
    let analysis = analyze_start(rooms, tail_id, damage, false, no_rest_heal);
    analysis
        .reference_paths
        .iter()
        .find(|rp| rp.profiles.contains(&"lowest_no_rest_stretch"))
        .or_else(|| analysis.reference_paths.first())
        .map(|rp| rp.path.clone())
        .unwrap_or_else(|| vec![tail_id.to_owned()])
}

/// Attempts to repair minor LLM coordinate slips (single skipped hop, truncated tail) into a valid path.
fn repair_path(
    rooms: &Rooms<'_>,
    start: &str,
    raw_path: &[String],
    damage: RoomDamage,
    no_rest_heal: bool,
) -> Option<Vec<String>> {
    if !rooms.contains_key(start) {
        return None;
    }
    let mut fixed = vec![start.to_owned()];
    let mut cur = start.to_owned();
    let start_offset = usize::from(raw_path.first().map(String::as_str) == Some(start));
    for next in raw_path.iter().skip(start_offset) {
        if next == &cur {
            continue;
        }
        let Some(room) = rooms.get(&cur) else {
            break;
        };
        if room.next.contains(next) && rooms.contains_key(next) {
            fixed.push(next.clone());
            cur = next.clone();
            continue;
        }
        // Check for a 2-hop bridge cur -> mid -> next (common LLM off-by-one hop skip).
        let bridge = room
            .next
            .iter()
            .find(|mid| rooms.get(mid.as_str()).is_some_and(|m| m.next.contains(next)));
        if let Some(mid) = bridge {
            if rooms.contains_key(next) {
                fixed.push(mid.clone());
                fixed.push(next.clone());
                cur = next.clone();
                continue;
            }
        }
        break;
    }
    // If the repaired path stops before a terminal room, complete the suffix deterministically.
    if !known_next(rooms, &cur).is_empty() {
        let suffix = extend_suffix(rooms, &cur, damage, no_rest_heal);
        fixed.extend(suffix.into_iter().skip(1));
    }
    Some(fixed)
}

/// Resilient route parser for LLM map advice:
/// - Accepts valid comparison paths even when `pick == "uncertain"` (and still accepts empty paths).
/// - Repairs single-hop slips and truncated tails deterministically.
/// - For non-picked alternative branches, falls back to the deterministic reference path instead of
///   discarding the entire recommendation.
pub(super) fn resolve_route(
    rooms: &Rooms<'_>,
    option: &Value,
    path: &[String],
    pick: &str,
    damage: RoomDamage,
    no_rest_heal: bool,
    en: bool,
) -> Result<Option<Route>, String> {
    let start = option_start(option);
    let opt_key = key(option);
    let uses_boots = option["usesBoots"] == true;
    if !rooms.contains_key(&start) {
        return if path.is_empty() && opt_key != pick {
            Ok(None)
        } else {
            Err("Map route is unsupported by the known map".into())
        };
    }
    if pick == "uncertain" && path.is_empty() {
        return Ok(None);
    }
    if path.first() == Some(&start) {
        if let Ok(valid) =
            build_route_from_path(rooms, opt_key, path, damage, uses_boots, no_rest_heal, en)
        {
            return Ok(Some(valid));
        }
    }
    // Try deterministic repair when the LLM slipped a hop or stopped early.
    if !path.is_empty() {
        if let Some(repaired) = repair_path(rooms, &start, path, damage, no_rest_heal) {
            if let Ok(valid) = build_route_from_path(
                rooms,
                opt_key,
                &repaired,
                damage,
                uses_boots,
                no_rest_heal,
                en,
            ) {
                return Ok(Some(valid));
            }
        }
    }
    // If an unchosen alternative branch (or uncertain comparison) still failed, fall back cleanly.
    if opt_key != pick {
        let fallback = extend_suffix(rooms, &start, damage, no_rest_heal);
        if let Ok(valid) =
            build_route_from_path(rooms, opt_key, &fallback, damage, uses_boots, no_rest_heal, en)
        {
            return Ok(Some(valid));
        }
        return Ok(None);
    }
    Err("Disconnected map route".into())
}

/// 0ms deterministic local route preview for every offered start.
/// Picks an appropriate reference profile based on current HP and Gold.
pub(super) fn local_routes(
    rooms: &Rooms<'_>,
    options: &[Value],
    stats: &Value,
    map: &Value,
    run: &Value,
    en: bool,
) -> Vec<Route> {
    let damage = RoomDamage::from_context(stats, map, run);
    let no_rest_heal = rest_heal_blocked(run);
    let hp = number(run, "hp");
    let max_hp = number(run, "maxHp").filter(|&m| m > 0);
    let low_hp = hp
        .zip(max_hp)
        .is_some_and(|(h, m)| (h as f64) / (m as f64) < 0.55);
    let high_gold = number(run, "gold").is_some_and(|g| g >= 300);

    let mut out = Vec::new();
    for option in options {
        let start = option_start(option);
        if !rooms.contains_key(&start) {
            continue;
        }
        let uses_boots = option["usesBoots"] == true;
        let analysis = analyze_start(rooms, &start, damage, uses_boots, no_rest_heal);
        let preferred_order: &[&str] = if low_hp {
            &["lowest_no_rest_stretch", "lowest_combat", "most_rests"]
        } else if high_gold {
            &["most_shops", "lowest_no_rest_stretch", "most_elites"]
        } else {
            &["lowest_no_rest_stretch", "most_elites", "most_rests"]
        };
        let chosen = preferred_order
            .iter()
            .find_map(|prof| {
                analysis
                    .reference_paths
                    .iter()
                    .find(|rp| rp.profiles.contains(prof))
            })
            .or_else(|| analysis.reference_paths.first());
        if let Some(rp) = chosen {
            if let Ok(r) = build_route_from_path(
                rooms,
                key(option),
                &rp.path,
                damage,
                uses_boots,
                no_rest_heal,
                en,
            ) {
                out.push(r);
            }
        }
    }
    out.sort_by_key(|r| r.nodes.first().copied());
    out
}

/// Slices a previously planned act route to continue cleanly during map peeks,
/// single-exit choke points, or after stepping along the planned path.
pub(super) fn slice_tracked_route(
    rooms: &Rooms<'_>,
    tracked_nodes: &[(i32, i32)],
    current: Option<(i32, i32)>,
    options: &[Value],
    damage: RoomDamage,
    no_rest_heal: bool,
    en: bool,
) -> Option<Route> {
    if tracked_nodes.is_empty() {
        return None;
    }
    // Determine the first remaining node in tracked_nodes:
    // 1) If an offered option matches a node in tracked_nodes, start there.
    // 2) Else if `current` is on tracked_nodes, start at the node immediately after `current`.
    // 3) Else if `current` is absent (floor 0 peek), keep the full tracked_nodes.
    let start_idx = if !options.is_empty() {
        options.iter().find_map(|o| {
            let pos = position(o)?;
            tracked_nodes.iter().position(|&n| n == pos)
        })?
    } else if let Some(cur) = current {
        if let Some(pos) = tracked_nodes.iter().position(|&n| n == cur) {
            pos + 1
        } else {
            // Keep only nodes strictly above current row when peeking after diverging or before start.
            tracked_nodes.iter().position(|&(_, r)| r > cur.1)?
        }
    } else {
        0
    };
    if start_idx >= tracked_nodes.len() {
        return None;
    }
    let slice: Vec<String> = tracked_nodes[start_idx..]
        .iter()
        .map(|(c, r)| format!("{c},{r}"))
        .collect();
    if slice.iter().any(|id| !rooms.contains_key(id)) {
        return None;
    }
    let first_id = &slice[0];
    let matching_opt = options.iter().find(|o| option_start(o) == *first_id);
    let opt_key = matching_opt.map(key).unwrap_or(first_id.as_str());
    let uses_boots = matching_opt.is_some_and(|o| o["usesBoots"] == true);
    build_route_from_path(rooms, opt_key, &slice, damage, uses_boots, no_rest_heal, en).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn paths_must_follow_known_exits_from_the_offered_room_to_the_end() {
        let map = json!({"nodes":[
            {"col":2,"row":8,"kind":"Treasure","children":[[2,9],[1,9]]},
            {"col":2,"row":9,"kind":"Unknown","children":[[1,10]]},
            {"col":1,"row":9,"kind":"Shop","children":[[1,10]]},
            {"col":1,"row":10,"kind":"Boss","children":[]}]});
        let graph = rooms(&map);
        let offered = json!({"key":"offered","col":2,"row":8});
        let parse = |ids: &[&str], pick: &str| {
            let path = ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
            route(&graph, &offered, &path, pick, true)
        };
        for invalid in [
            vec![],
            vec!["1,9", "1,10"],
            vec!["2,8", "2,9"],
            vec!["2,8", "1,10"],
            vec!["2,8", "2,9", "1,9", "1,10"],
            vec!["2,8", "1,9", "1,10", "9,11"],
        ] {
            assert!(parse(&invalid, "offered").is_err(), "{invalid:?}");
        }
        let valid = ["2,8", "2,9", "1,10"];
        assert_eq!(
            parse(&valid, "offered").unwrap().unwrap().name,
            "Treasure → ? → Boss"
        );
        assert!(parse(&valid, "uncertain").is_err());
        assert!(parse(&[], "uncertain").unwrap().is_none());
    }

    #[test]
    fn a_partial_graph_only_supports_observed_rooms() {
        let map = json!({"nodes":[{"col":1,"row":4,"kind":"RestSite","children":[[2,5]]}]});
        let graph = rooms(&map);
        let rest = json!({"key":"1,4"}); // Older input can identify an option by coordinate alone.
        let route_to_rest = route(&graph, &rest, &["1,4".into()], "1,4", false)
            .unwrap()
            .unwrap();
        assert_eq!(route_to_rest.nodes, [(1, 4)]);
        assert_eq!(route_to_rest.name, "휴식 → …");
        assert!(route(&graph, &rest, &["1,4".into(), "2,5".into()], "1,4", false).is_err());
        let missing = json!({"key":"0,4"});
        assert!(route(&graph, &missing, &[], "1,4", false)
            .unwrap()
            .is_none());
        assert!(route(&graph, &missing, &[], "0,4", false).is_err());
    }

    #[test]
    fn analysis_surfaces_no_rest_combat_stretches_and_valid_reference_paths() {
        // Left branch from 0,0 forces 5 monsters + 2 elites with no rest.
        // Right branch from 2,0 offers a split after 2 fights into Rest -> Elite or straight Elite.
        let map = json!({"nodes":[
            {"col":0,"row":0,"kind":"Monster","children":[[0,1]]},
            {"col":0,"row":1,"kind":"Monster","children":[[0,2]]},
            {"col":0,"row":2,"kind":"Monster","children":[[0,3]]},
            {"col":0,"row":3,"kind":"Monster","children":[[0,4]]},
            {"col":0,"row":4,"kind":"Monster","children":[[0,5]]},
            {"col":0,"row":5,"kind":"Elite","children":[[0,6]]},
            {"col":0,"row":6,"kind":"Elite","children":[[1,7]]},

            {"col":2,"row":0,"kind":"Monster","children":[[2,1]]},
            {"col":2,"row":1,"kind":"Monster","children":[[2,2],[3,2]]},
            {"col":2,"row":2,"kind":"RestSite","children":[[2,3],[3,3]]},
            {"col":3,"row":2,"kind":"Elite","children":[[3,3]]},
            {"col":2,"row":3,"kind":"Unknown","children":[[1,7]]},
            {"col":3,"row":3,"kind":"Elite","children":[[1,7]]},

            {"col":1,"row":7,"kind":"Boss","children":[]}
        ]});
        let options = vec![
            json!({"key":"0,0","col":0,"row":0,"mapKind":"Monster"}),
            json!({"key":"2,0","col":2,"row":0,"mapKind":"Monster"}),
        ];
        let stats = json!({
            "actRoomStats": {
                "monster": {"avgDamage": 8.0, "fatalPct": 1.0, "count": 500},
                "elite": {"avgDamage": 22.0, "fatalPct": 12.0, "count": 200}
            }
        });
        let graph = rooms(&map);
        let result = analyze(&graph, &options, &stats);

        let left = &result["0,0"];
        assert!(!left.before_first_rest.can_reach_rest);
        assert_eq!(left.before_first_rest.min_combats, 7);
        assert_eq!(left.before_first_rest.min_fights, 5);
        assert_eq!(left.before_first_rest.min_elites, 2);
        assert_eq!(left.before_first_rest.min_est_damage, Some(84.0));
        assert_eq!(left.min_longest_no_rest_combats, 7);
        assert_eq!(left.reachable_rooms.elites, [2, 2]);
        assert_eq!(left.reference_paths.len(), 1);
        assert_eq!(left.reference_paths[0].no_rest_segments.len(), 1);
        assert_eq!(left.reference_paths[0].no_rest_segments[0].fights, 5);
        assert_eq!(left.reference_paths[0].no_rest_segments[0].elites, 2);
        assert_eq!(
            left.reference_paths[0].no_rest_segments[0].est_damage,
            Some(84.0)
        );

        let right = &result["2,0"];
        assert!(right.before_first_rest.can_reach_rest);
        assert_eq!(right.before_first_rest.min_combats, 2);
        assert_eq!(right.before_first_rest.min_elites, 0);
        assert_eq!(right.before_first_rest.min_est_damage, Some(16.0));
        assert_eq!(right.min_longest_no_rest_combats, 2);
        assert_eq!(right.reachable_rooms.elites, [0, 2]);
        assert_eq!(right.reachable_rooms.rests, [0, 1]);
        assert_eq!(right.branch_points, 2);
        assert_eq!(right.elite_bailout_points, 2);

        // Every generated reference path must pass strict map::route validation.
        for opt in &options {
            let k = key(opt);
            for rp in &result[k].reference_paths {
                let validated = route(&graph, opt, &rp.path, k, true);
                assert!(validated.is_ok(), "invalid reference path {:?}", rp.path);
            }
        }
        let stretch = right
            .reference_paths
            .iter()
            .find(|rp| rp.profiles.contains(&"lowest_no_rest_stretch"))
            .unwrap();
        assert_eq!(stretch.max_no_rest_combats, right.min_longest_no_rest_combats);
    }

    #[test]
    fn analysis_handles_partial_graph_and_missing_start() {
        let map = json!({"nodes":[
            {"col":1,"row":4,"kind":"Monster","children":[[1,5]]},
            {"col":1,"row":5,"kind":"RestSite","children":[[2,6]]}
        ]});
        let options = vec![
            json!({"key":"1,4","col":1,"row":4,"mapKind":"Monster"}),
            json!({"key":"0,4","col":0,"row":4,"mapKind":"Monster"}),
        ];
        let graph = rooms(&map);
        let result = analyze(&graph, &options, &Value::Null);
        assert!(!result.contains_key("0,4"));
        let entry = &result["1,4"];
        assert!(entry.before_first_rest.can_reach_rest);
        assert_eq!(entry.before_first_rest.min_combats, 1);
        assert_eq!(entry.before_first_rest.min_est_damage, None);
        assert_eq!(entry.reference_paths[0].path, vec!["1,4", "1,5"]);
        assert!(route(&graph, &options[0], &entry.reference_paths[0].path, "1,4", true).is_ok());
    }

    #[test]
    fn before_first_rest_is_not_polluted_by_non_rest_branches_or_mixed_paths() {
        // Branch A reaches a RestSite after 3 Monsters.
        // Branch B skips RestSite completely via Unknown -> Boss (0 combats).
        // Before the fix, before_first_rest reported canReachRest=true with minCombats=0!
        let map = json!({"nodes":[
            {"col":1,"row":0,"kind":"Unknown","children":[[0,1],[2,1]]},
            {"col":0,"row":1,"kind":"Monster","children":[[0,2]]},
            {"col":0,"row":2,"kind":"Monster","children":[[0,3]]},
            {"col":0,"row":3,"kind":"Monster","children":[[0,4]]},
            {"col":0,"row":4,"kind":"RestSite","children":[[1,5]]},
            {"col":2,"row":1,"kind":"Unknown","children":[[1,5]]},
            {"col":1,"row":5,"kind":"Boss","children":[]}
        ]});
        let options = vec![json!({"key":"1,0","col":1,"row":0,"mapKind":"Unknown"})];
        let stats = json!({"actRoomStats":{"monster":{"avgDamage":7.0}}});
        let graph = rooms(&map);
        let entry = &analyze(&graph, &options, &stats)["1,0"];
        assert!(entry.before_first_rest.can_reach_rest);
        assert_eq!(entry.before_first_rest.min_combats, 3);
        assert_eq!(entry.before_first_rest.min_fights, 3);
        assert_eq!(entry.before_first_rest.min_elites, 0);
        // Monster-only stats still compute expected damage when elites == 0.
        assert_eq!(entry.before_first_rest.min_est_damage, Some(21.0));
    }

    #[test]
    fn lowest_no_rest_stretch_prefers_monsters_over_elites_of_equal_length() {
        let map = json!({"nodes":[
            {"col":1,"row":0,"kind":"Unknown","children":[[0,1],[2,1]]},
            {"col":0,"row":1,"kind":"Elite","children":[[0,2]]},
            {"col":0,"row":2,"kind":"Elite","children":[[1,3]]},
            {"col":2,"row":1,"kind":"Monster","children":[[2,2]]},
            {"col":2,"row":2,"kind":"Monster","children":[[1,3]]},
            {"col":1,"row":3,"kind":"Boss","children":[]}
        ]});
        let options = vec![json!({"key":"1,0","col":1,"row":0,"mapKind":"Unknown"})];
        let graph = rooms(&map);
        let entry = &analyze(&graph, &options, &Value::Null)["1,0"];
        let stretch = entry
            .reference_paths
            .iter()
            .find(|rp| rp.profiles.contains(&"lowest_no_rest_stretch"))
            .unwrap();
        assert_eq!(stretch.path, vec!["1,0", "2,1", "2,2", "1,3"]);
        assert_eq!(stretch.max_no_rest_elites, 0);
    }

    #[test]
    fn resolve_route_repairs_skipped_hop_and_truncated_tail_and_allows_uncertain_paths() {
        let map = json!({"nodes":[
            {"col":0,"row":0,"kind":"Monster","children":[[0,1]]},
            {"col":0,"row":1,"kind":"Shop","children":[[1,2]]},
            {"col":1,"row":2,"kind":"RestSite","children":[[1,3]]},
            {"col":1,"row":3,"kind":"Boss","children":[]}
        ]});
        let graph = rooms(&map);
        let opt = json!({"key":"0,0","col":0,"row":0,"mapKind":"Monster"});
        // Skipped hop (0,0 -> 1,2) and truncated before Boss (1,3)
        let repaired = resolve_route(
            &graph,
            &opt,
            &["0,0".into(), "1,2".into()],
            "0,0",
            RoomDamage::default(),
            false,
            true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(repaired.nodes, vec![(0, 0), (0, 1), (1, 2), (1, 3)]);
        assert_eq!(repaired.stats.shops, 1);
        assert_eq!(repaired.stats.rests, 1);

        // Uncertain pick still allows valid comparison paths instead of erroring.
        let uncertain = resolve_route(
            &graph,
            &opt,
            &["0,0".into(), "0,1".into(), "1,2".into(), "1,3".into()],
            "uncertain",
            RoomDamage::default(),
            false,
            true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(uncertain.nodes.len(), 4);
    }

    #[test]
    fn reachable_subgraph_prunes_past_and_unreachable_nodes() {
        let map = json!({"nodes":[
            {"col":0,"row":0,"kind":"Monster","children":[[0,1],[2,1]]},
            {"col":0,"row":1,"kind":"Monster","children":[[0,2]]},
            {"col":2,"row":1,"kind":"Elite","children":[[2,2]]},
            {"col":0,"row":2,"kind":"Boss","children":[]},
            {"col":2,"row":2,"kind":"Boss","children":[]}
        ]});
        let graph = rooms(&map);
        let options = vec![json!({"key":"0,1","col":0,"row":1,"mapKind":"Monster"})];
        let pruned = reachable_subgraph(&graph, &options);
        assert!(pruned.contains_key("0,1"));
        assert!(pruned.contains_key("0,2"));
        assert!(!pruned.contains_key("0,0"));
        assert!(!pruned.contains_key("2,1"));
    }

    #[test]
    fn slice_tracked_route_continues_across_peek_and_choke_point() {
        let map = json!({"nodes":[
            {"col":1,"row":0,"kind":"Monster","children":[[1,1]]},
            {"col":1,"row":1,"kind":"Shop","children":[[1,2]]},
            {"col":1,"row":2,"kind":"RestSite","children":[[1,3]]},
            {"col":1,"row":3,"kind":"Boss","children":[]}
        ]});
        let graph = rooms(&map);
        let planned = vec![(1, 0), (1, 1), (1, 2), (1, 3)];
        // Peeking while standing at (1,0) with no travel options
        let peeked = slice_tracked_route(
            &graph,
            &planned,
            Some((1, 0)),
            &[],
            RoomDamage::default(),
            false,
            false,
        )
        .unwrap();
        assert_eq!(peeked.nodes, vec![(1, 1), (1, 2), (1, 3)]);
        // Choke point with single offered option (1,1)
        let choke = slice_tracked_route(
            &graph,
            &planned,
            Some((1, 0)),
            &[json!({"key":"1,1","col":1,"row":1,"mapKind":"Shop"})],
            RoomDamage::default(),
            false,
            false,
        )
        .unwrap();
        assert_eq!(choke.option_key, "1,1");
        assert_eq!(choke.nodes, vec![(1, 1), (1, 2), (1, 3)]);
    }
}
