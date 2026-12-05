use super::super::decision::key;
use super::super::RouteStats;
use super::{
    categorize, position, rest_heal_blocked, room_name, BeforeRestFacts, NoRestSegment, PathCounts,
    ReferencePath, RoomCategory, RoomDamage, RoomRanges, Rooms, StartAnalysis,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

#[cfg(test)]
pub(crate) fn analyze(
    rooms: &Rooms<'_>,
    options: &[Value],
    stats: &Value,
) -> BTreeMap<String, StartAnalysis> {
    analyze_with_context(rooms, options, stats, &Value::Null, &Value::Null)
}

pub(crate) fn analyze_with_context(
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
pub(crate) fn reachable_subgraph<'a>(rooms: &Rooms<'a>, options: &[Value]) -> Rooms<'a> {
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

pub(super) fn option_start(option: &Value) -> String {
    position(option)
        .map(|(col, row)| format!("{col},{row}"))
        .unwrap_or_else(|| key(option).to_owned())
}

pub(super) fn known_next<'a>(rooms: &'a Rooms<'a>, id: &str) -> Vec<&'a str> {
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

pub(super) fn format_room_sequence(names: &[&str], has_more: bool) -> String {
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
    if has_more {
        sequence.push("…".into());
    }
    sequence.join(" → ")
}

fn summarize_path(rooms: &Rooms<'_>, path: &[String], en: bool) -> String {
    let names: Vec<&str> = path
        .iter()
        .filter_map(|id| rooms.get(id).map(|r| room_name(r.kind, en)))
        .collect();
    let has_more = path
        .last()
        .and_then(|id| rooms.get(id))
        .is_some_and(|last| !last.next.is_empty());
    format_room_sequence(&names, has_more)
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

pub(crate) fn compute_route_stats(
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

pub(super) fn analyze_start(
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
        to_end[u] = (best_end.unwrap_or_else(SegmentCost::zero), max_end_c);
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
                    let Some((child_key, _)) = dp.get(v).and_then(|entry| *entry) else {
                        continue;
                    };
                    let cand = step(u, child_key);
                    if best.is_none_or(|(b, _)| cand < b) {
                        best = Some((cand, Some(v)));
                    }
                }
                dp[u] = best.or_else(|| Some((leaf(u), None)));
            }
        }
        let mut path = Vec::new();
        let mut cur = Some(start_idx);
        let mut guard = 0usize;
        while let Some(u) = cur {
            if guard >= n || u >= order.len() {
                break;
            }
            guard += 1;
            path.push(order[u].to_owned());
            cur = dp.get(u).and_then(|entry| *entry).and_then(|(_, next)| next);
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
                        let Some((
                            (
                                peak_c,
                                peak_e,
                                tot_e,
                                tot_f,
                                std::cmp::Reverse(tot_r),
                                std::cmp::Reverse(tot_sh),
                            ),
                            _,
                        )) = stretch_dp.get(idx(v, next_c, next_e)).and_then(|x| *x)
                        else {
                            continue;
                        };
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
    let min_longest_no_rest_combats = stretch_dp
        .get(idx(start_idx, 0, 0))
        .and_then(|x| *x)
        .map(|(k, _)| k.0)
        .unwrap_or(0);
    let mut lowest_no_rest_stretch = Vec::new();
    let mut cur = Some((start_idx, 0usize, 0usize));
    let mut stretch_guard = 0usize;
    while let Some((u, c, e)) = cur {
        if stretch_guard >= n || u >= order.len() {
            break;
        }
        stretch_guard += 1;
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
        cur = stretch_dp
            .get(idx(u, c, e))
            .and_then(|x| *x)
            .and_then(|(_, next)| next)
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
