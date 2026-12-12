use super::super::decision::{key, number};
use super::super::Route;
use super::analysis::{
    analyze_start, compute_route_stats, format_room_sequence, known_next, option_start,
};
#[cfg(test)]
use super::position;
use super::{rest_heal_blocked, room_name, RoomDamage, Rooms};
use serde_json::Value;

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
    let has_more = path
        .last()
        .and_then(|id| rooms.get(id))
        .is_some_and(|last| !last.next.is_empty());
    let stats = compute_route_stats(rooms, path, damage, uses_boots, no_rest_heal);
    Ok(Route {
        name: format_room_sequence(&names, has_more),
        option_key: option_key.into(),
        nodes,
        stats,
    })
}

#[cfg(test)]
pub(crate) fn route(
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
        let bridge = room.next.iter().find(|mid| {
            rooms
                .get(mid.as_str())
                .is_some_and(|m| m.next.contains(next))
        });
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
pub(crate) fn resolve_route(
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
        if let Ok(valid) = build_route_from_path(
            rooms,
            opt_key,
            &fallback,
            damage,
            uses_boots,
            no_rest_heal,
            en,
        ) {
            return Ok(Some(valid));
        }
        return Ok(None);
    }
    Err("Disconnected map route".into())
}

/// 0ms deterministic local route preview for every offered start.
/// Picks an appropriate reference profile based on current HP and Gold.
pub(crate) fn local_routes(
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
#[cfg(test)]
pub(crate) fn slice_tracked_route(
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
