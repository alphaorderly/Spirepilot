use super::decision::{items, key, number, s, tr};
use super::Route;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) const GUIDANCE: &str = "\
Plan the remaining act for the current player. Each map.nodes key is a col,row room ref. The next list contains its direct exits.
For each legal starting option, compare its branches to the boss or last known room. Return the best connected path for that start in ratings.path, including every room from the start to the end. Choose the start after comparing the whole paths.
Weigh cumulative risk, timing of recovery, upgrades, spending and rewards, forced stretches and opportunities to change direction against current HP, deck, relics, potions, gold and known boss. Explain the decisive downstream tradeoff and when the plan is worth reconsidering in one or two short sentences.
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
}
