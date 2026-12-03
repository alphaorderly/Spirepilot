use super::decision::{items, key, number, s, tr};
use super::Route;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

pub(super) const GUIDANCE: &str = "\
Plan the remaining act for the current player. Each map.nodes key is a col,row room ref. The next list contains its direct exits.
Use map.analysis (per-start reachable room ranges, before-first-rest minimum combats, and reference paths with noRestSegments) and publicData.actRoomStats (act-wide average damage and fatal rate per room type) so you do not miscount hops or cumulative combat stretches. You may choose a reference path or build any other valid connected path from map.nodes.
For each legal starting option, compare its branches to the boss or last known room. Return the best connected path for that start in ratings.path, including every room from the start to the end. Choose the start after comparing the whole paths.
Check survivability segment by segment between rest sites: compare each no-rest stretch's fights, elites and expected damage from actRoomStats against current HP, healing, defense, relics, potions and deck strength before committing to back-to-back combats or elites.
Weigh cumulative risk, timing of recovery, upgrades, spending and rewards, forced stretches, unknown rooms as risk-mitigation or variance options, and opportunities to bail out or change direction against current HP, deck, relics, potions, gold and known boss. Explain the decisive downstream tradeoff and when the plan is worth reconsidering in one or two short sentences.
Treat unknown rooms and future outcomes as uncertain. Encounter statistics describe the act and cannot identify a specific room's enemy.
Use only supplied room refs. Follow next for every hop. Stop when no known successor remains. A legal first move may use a movement relic. Assume no future jumps.
If a start is missing from the graph, return an empty path for it. If the known map cannot support a recommendation, pick uncertain and return empty paths for all starts.";

#[derive(Serialize)]
pub(super) struct Room<'a> {
    kind: &'a str,
    next: Vec<String>,
    #[serde(skip)]
    position: (i32, i32),
}

pub(super) type Rooms<'a> = BTreeMap<String, Room<'a>>;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct RoomDamage {
    pub monster: Option<f64>,
    pub elite: Option<f64>,
}

impl RoomDamage {
    pub(super) fn from_stats(stats: &Value) -> Self {
        let act = &stats["actRoomStats"];
        Self {
            monster: act["monster"]["avgDamage"].as_f64(),
            elite: act["elite"]["avgDamage"].as_f64(),
        }
    }

    fn expected_damage(self, fights: u32, elites: u32) -> Option<f64> {
        let mut total = 0.0;
        let mut has_any = false;
        if fights > 0 {
            total += self.monster? * fights as f64;
            has_any = true;
        }
        if elites > 0 {
            total += self.elite? * elites as f64;
            has_any = true;
        }
        has_any.then(|| (total * 10.0).round() / 10.0)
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StartAnalysis {
    reachable_rooms: RoomRanges,
    before_first_rest: BeforeRestFacts,
    min_longest_no_rest_combats: u32,
    branch_points: usize,
    reference_paths: Vec<ReferencePath>,
}

#[derive(Serialize)]
struct RoomRanges {
    fights: [u32; 2],
    elites: [u32; 2],
    rests: [u32; 2],
    shops: [u32; 2],
    unknowns: [u32; 2],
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
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NoRestSegment {
    fights: u32,
    elites: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    est_damage: Option<f64>,
}

pub(super) fn analyze(
    rooms: &Rooms<'_>,
    options: &[Value],
    stats: &Value,
) -> BTreeMap<String, StartAnalysis> {
    let damage = RoomDamage::from_stats(stats);
    let mut out = BTreeMap::new();
    for option in options {
        let start = position(option)
            .map(|(col, row)| format!("{col},{row}"))
            .unwrap_or_else(|| key(option).to_owned());
        if !rooms.contains_key(&start) {
            continue;
        }
        let analysis = analyze_start(rooms, &start, damage);
        out.insert(key(option).to_owned(), analysis);
    }
    out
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
    let mut visited = std::collections::HashSet::new();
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

fn build_reference_path(
    rooms: &Rooms<'_>,
    profile: &'static str,
    path: Vec<String>,
    damage: RoomDamage,
) -> ReferencePath {
    let mut fights = 0;
    let mut elites = 0;
    let mut rests = 0;
    let mut shops = 0;
    let mut unknowns = 0;
    let mut segments = Vec::new();
    let mut seg_fights = 0;
    let mut seg_elites = 0;

    for id in &path {
        let Some(room) = rooms.get(id) else {
            continue;
        };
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
                if seg_fights > 0 || seg_elites > 0 {
                    segments.push(NoRestSegment {
                        fights: seg_fights,
                        elites: seg_elites,
                        est_damage: damage.expected_damage(seg_fights, seg_elites),
                    });
                    seg_fights = 0;
                    seg_elites = 0;
                }
            }
            RoomCategory::Shop => shops += 1,
            RoomCategory::Unknown => unknowns += 1,
            RoomCategory::Other => {}
        }
    }
    if seg_fights > 0 || seg_elites > 0 {
        segments.push(NoRestSegment {
            fights: seg_fights,
            elites: seg_elites,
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

    ReferencePath {
        profiles: vec![profile],
        summary: summarize_path(rooms, &path, true),
        counts: PathCounts {
            fights,
            elites,
            rests,
            shops,
            unknowns,
        },
        max_no_rest_combats,
        max_no_rest_elites,
        max_no_rest_est_damage,
        no_rest_segments: segments,
        path,
    }
}

fn analyze_start(rooms: &Rooms<'_>, start: &str, damage: RoomDamage) -> StartAnalysis {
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
            known_next(rooms, id)
                .into_iter()
                .filter_map(|next| idx_of.get(next).copied())
                .collect()
        })
        .collect();
    let cats: Vec<RoomCategory> = order
        .iter()
        .map(|&id| categorize(rooms[id].kind))
        .collect();
    let branch_points = children.iter().filter(|c| c.len() >= 2).count();

    // Reverse topological DP for [min, max] counts of each room category.
    let mut ranges = vec![([0u32; 5], [0u32; 5]); n];
    for u in (0..n).rev() {
        let mut mins = if children[u].is_empty() {
            [0u32; 5]
        } else {
            [u32::MAX; 5]
        };
        let mut maxs = [0u32; 5];
        for &v in &children[u] {
            for k in 0..5 {
                mins[k] = mins[k].min(ranges[v].0[k]);
                maxs[k] = maxs[k].max(ranges[v].1[k]);
            }
        }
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
        ranges[u] = (mins, maxs);
    }

    // Reverse DP for combats encountered before the first rest site (or end if no rest site).
    // (can_reach_rest, min_combats, min_fights, min_elites, max_combats, min_est_dmg_tenths)
    let m_tenths = damage.monster.map(|d| (d * 10.0).round() as u32);
    let e_tenths = damage.elite.map(|d| (d * 10.0).round() as u32);
    let has_dmg = m_tenths.is_some() && e_tenths.is_some();
    let mut before_rest = vec![(false, 0u32, 0u32, 0u32, 0u32, 0u32); n];
    for u in (0..n).rev() {
        if cats[u] == RoomCategory::Rest {
            before_rest[u] = (true, 0, 0, 0, 0, 0);
            continue;
        }
        let add_f = u32::from(cats[u] == RoomCategory::Monster);
        let add_e = u32::from(cats[u] == RoomCategory::Elite);
        let add_c = add_f + add_e;
        let add_d = if has_dmg {
            add_f * m_tenths.unwrap() + add_e * e_tenths.unwrap()
        } else {
            0
        };
        if children[u].is_empty() {
            before_rest[u] = (false, add_c, add_f, add_e, add_c, add_d);
            continue;
        }
        let mut can_rest = false;
        let mut min_c = u32::MAX;
        let mut min_f = u32::MAX;
        let mut min_e = u32::MAX;
        let mut max_c = 0u32;
        let mut min_d = u32::MAX;
        for &v in &children[u] {
            let (cr, mc, mf, me, xc, md) = before_rest[v];
            can_rest |= cr;
            min_c = min_c.min(mc);
            min_f = min_f.min(mf);
            min_e = min_e.min(me);
            max_c = max_c.max(xc);
            min_d = min_d.min(md);
        }
        before_rest[u] = (
            can_rest,
            min_c + add_c,
            min_f + add_f,
            min_e + add_e,
            max_c + add_c,
            min_d + add_d,
        );
    }

    // Helper for deterministic lexicographic optimal-path DP on the DAG.
    // Objective returns a comparable tuple (smaller is better) combining node u with child value.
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

    // 1) Lowest combat / expected-damage path (tie-break: fewer elites, fewer fights, more rests)
    let lowest_combat = best_path(
        n,
        &children,
        start_idx,
        &order,
        |u| {
            let f = u32::from(cats[u] == RoomCategory::Monster);
            let e = u32::from(cats[u] == RoomCategory::Elite);
            let r = u32::from(cats[u] == RoomCategory::Rest);
            let d = if has_dmg {
                f * m_tenths.unwrap() + e * e_tenths.unwrap()
            } else {
                0
            };
            (d, e, f, std::cmp::Reverse(r))
        },
        |u, (d, e, f, std::cmp::Reverse(r))| {
            let af = u32::from(cats[u] == RoomCategory::Monster);
            let ae = u32::from(cats[u] == RoomCategory::Elite);
            let ar = u32::from(cats[u] == RoomCategory::Rest);
            let ad = if has_dmg {
                af * m_tenths.unwrap() + ae * e_tenths.unwrap()
            } else {
                0
            };
            (d + ad, e + ae, f + af, std::cmp::Reverse(r + ar))
        },
    );

    // 2) Most rest sites path (tie-break: fewer elites, fewer fights)
    let most_rests = best_path(
        n,
        &children,
        start_idx,
        &order,
        |u| {
            let f = u32::from(cats[u] == RoomCategory::Monster);
            let e = u32::from(cats[u] == RoomCategory::Elite);
            let r = u32::from(cats[u] == RoomCategory::Rest);
            (std::cmp::Reverse(r), e, f)
        },
        |u, (std::cmp::Reverse(r), e, f)| {
            let af = u32::from(cats[u] == RoomCategory::Monster);
            let ae = u32::from(cats[u] == RoomCategory::Elite);
            let ar = u32::from(cats[u] == RoomCategory::Rest);
            (std::cmp::Reverse(r + ar), e + ae, f + af)
        },
    );

    // 3) Most elites path (tie-break: more rests, fewer regular fights)
    let most_elites = best_path(
        n,
        &children,
        start_idx,
        &order,
        |u| {
            let f = u32::from(cats[u] == RoomCategory::Monster);
            let e = u32::from(cats[u] == RoomCategory::Elite);
            let r = u32::from(cats[u] == RoomCategory::Rest);
            (std::cmp::Reverse(e), std::cmp::Reverse(r), f)
        },
        |u, (std::cmp::Reverse(e), std::cmp::Reverse(r), f)| {
            let af = u32::from(cats[u] == RoomCategory::Monster);
            let ae = u32::from(cats[u] == RoomCategory::Elite);
            let ar = u32::from(cats[u] == RoomCategory::Rest);
            (std::cmp::Reverse(e + ae), std::cmp::Reverse(r + ar), f + af)
        },
    );

    // 4) Shortest longest-no-rest-combat-stretch path via exact (node, current_run) DP.
    let max_run = n;
    // Key: (peak_combats, total_elites_neg? -> prefer fewer total combats, more rests)
    type StretchKey = (u32, u32, std::cmp::Reverse<u32>);
    let mut stretch_dp: Vec<Vec<Option<(StretchKey, Option<usize>)>>> =
        vec![vec![None; max_run + 1]; n];
    for u in (0..n).rev() {
        let is_rest = cats[u] == RoomCategory::Rest;
        let is_combat = matches!(cats[u], RoomCategory::Monster | RoomCategory::Elite);
        for c in 0..=max_run {
            let next_c = if is_rest {
                0
            } else if is_combat {
                (c + 1).min(max_run)
            } else {
                c
            };
            let self_combats = u32::from(is_combat);
            let self_rests = u32::from(is_rest);
            if children[u].is_empty() {
                let key = (next_c as u32, self_combats, std::cmp::Reverse(self_rests));
                stretch_dp[u][c] = Some((key, None));
            } else {
                let mut best: Option<(StretchKey, Option<usize>)> = None;
                for &v in &children[u] {
                    let (peak, tot_c, std::cmp::Reverse(tot_r)) =
                        stretch_dp[v][next_c].unwrap().0;
                    let cand = (
                        peak.max(next_c as u32),
                        tot_c + self_combats,
                        std::cmp::Reverse(tot_r + self_rests),
                    );
                    if best.is_none_or(|(b, _)| cand < b) {
                        best = Some((cand, Some(v)));
                    }
                }
                stretch_dp[u][c] = best;
            }
        }
    }
    let min_longest_no_rest_combats = stretch_dp[start_idx][0].unwrap().0 .0;
    let mut lowest_no_rest_stretch = Vec::new();
    let mut cur = Some((start_idx, 0usize));
    while let Some((u, c)) = cur {
        lowest_no_rest_stretch.push(order[u].to_owned());
        let next_c = if cats[u] == RoomCategory::Rest {
            0
        } else if matches!(cats[u], RoomCategory::Monster | RoomCategory::Elite) {
            (c + 1).min(max_run)
        } else {
            c
        };
        cur = stretch_dp[u][c].unwrap().1.map(|v| (v, next_c));
    }

    let mut reference_paths: Vec<ReferencePath> = Vec::new();
    for (profile, path) in [
        ("lowest_combat", lowest_combat),
        ("lowest_no_rest_stretch", lowest_no_rest_stretch),
        ("most_rests", most_rests),
        ("most_elites", most_elites),
    ] {
        if let Some(existing) = reference_paths.iter_mut().find(|rp| rp.path == path) {
            existing.profiles.push(profile);
        } else {
            reference_paths.push(build_reference_path(rooms, profile, path, damage));
        }
    }

    let (mins, maxs) = ranges[start_idx];
    let (can_reach_rest, min_combats, min_fights, min_elites, max_combats, min_d_tenths) =
        before_rest[start_idx];
    StartAnalysis {
        reachable_rooms: RoomRanges {
            fights: [mins[0], maxs[0]],
            elites: [mins[1], maxs[1]],
            rests: [mins[2], maxs[2]],
            shops: [mins[3], maxs[3]],
            unknowns: [mins[4], maxs[4]],
        },
        before_first_rest: BeforeRestFacts {
            can_reach_rest,
            min_combats,
            min_fights,
            min_elites,
            max_combats,
            min_est_damage: (has_dmg && min_combats > 0).then(|| min_d_tenths as f64 / 10.0),
        },
        min_longest_no_rest_combats,
        branch_points,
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
            let next = items(node, "children")
                .iter()
                .filter_map(|child| {
                    let (c, r): (i32, i32) = serde_json::from_value(child.clone()).ok()?;
                    (r > row).then(|| format!("{c},{r}"))
                })
                .collect();
            Some((
                format!("{col},{row}"),
                Room {
                    kind: s(node, "kind"),
                    next,
                    position: (col, row),
                },
            ))
        })
        .collect()
}

fn room_name(kind: &str, en: bool) -> &str {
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

pub(crate) fn entry_label(option: &Value, en: bool) -> String {
    let kind = option["mapKind"]
        .as_str()
        .unwrap_or_else(|| s(option, "name"));
    let room = room_name(kind, en);
    match number(option, "col").and_then(|c| c.checked_add(1)) {
        Some(column) if en => format!("Column {column} · {room}"),
        Some(column) => format!("{column}열 · {room}"),
        None => room.to_owned(),
    }
}

pub(super) fn route(
    rooms: &Rooms<'_>,
    option: &Value,
    path: &[String],
    pick: &str,
    en: bool,
) -> Result<Option<Route>, String> {
    let start = position(option)
        .map(|(col, row)| format!("{col},{row}"))
        .unwrap_or_else(|| key(option).to_owned());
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
    Ok(Some(Route {
        name: sequence.join(" → "),
        option_key: key(option).into(),
        nodes,
    }))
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
}
