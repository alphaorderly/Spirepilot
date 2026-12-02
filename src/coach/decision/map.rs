use super::*;
fn route(frame: &Value, o: &Value, en: bool) -> (f64, Route) {
    let nodes = items(&frame["map"], "nodes");
    let coords = |v: &Value| Some((number(v, "col")?, number(v, "row")?));
    let mut route = Route {
        name: name(o).into(),
        option_key: key(o).into(),
        nodes: vec![],
    };
    let Some(start) = coords(o).or_else(|| {
        let (a, b) = key(o).split_once(',')?;
        Some((a.parse().ok()?, b.parse().ok()?))
    }) else {
        return (0., route);
    };
    let by: HashMap<_, _> = nodes.iter().filter_map(|n| Some((coords(n)?, n))).collect();
    let run = &frame["run"];
    let injured = number(run, "hp")
        .zip(number(run, "maxHp"))
        .is_some_and(|(h, m)| 2 * h < m);
    fn walk(
        pos: (i64, i64),
        map: &HashMap<(i64, i64), &Value>,
        injured: bool,
        gold: i64,
        memo: &mut HashMap<(i64, i64), (f64, Vec<(i64, i64)>)>,
    ) -> (f64, Vec<(i64, i64)>) {
        if let Some(hit) = memo.get(&pos) {
            return hit.clone();
        }
        let Some(node) = map.get(&pos) else {
            return (0., vec![]);
        };
        let kind = s(node, "kind");
        let local = match kind.to_ascii_lowercase().as_str() {
            "rest" | "restsite" | "rest_site" => {
                if injured {
                    4.
                } else {
                    2.
                }
            }
            "elite" => {
                if injured {
                    -4.
                } else {
                    2.5
                }
            }
            "treasure" => 3.5,
            "shop" | "merchant" => {
                if gold >= 100 {
                    3.
                } else {
                    0.2
                }
            }
            "monster" | "combat" => {
                if injured {
                    -1.
                } else {
                    0.5
                }
            }
            _ => 1.,
        };
        let mut path = vec![pos];
        let mut total = local;
        let next = items(node, "children")
            .iter()
            .filter_map(|xy| Some((xy.get(0)?.as_i64()?, xy.get(1)?.as_i64()?)))
            .filter(|p| p.1 > pos.1)
            .map(|p| walk(p, map, injured, gold, memo))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((score, rest)) = next {
            total += score * 0.75;
            path.extend(rest);
        }
        memo.insert(pos, (total, path.clone()));
        (total, path)
    }
    let (score, path) = walk(
        start,
        &by,
        injured,
        number(run, "gold").unwrap_or(0),
        &mut HashMap::new(),
    );
    let names = path
        .iter()
        .filter_map(|p| by.get(p).map(|n| s(n, "kind")))
        .collect::<Vec<_>>();
    route.name = format!(
        "{} {}",
        tr(en, "연결 경로", "Connected route"),
        names.join(" → ")
    );
    route.nodes = coords(&frame["map"]["current"])
        .into_iter()
        .chain(path)
        .filter_map(|(c, r)| Some((i32::try_from(c).ok()?, i32::try_from(r).ok()?)))
        .collect();
    (score, route)
}

pub(super) fn assess(frame: &Value, o: &Value, en: bool) -> Assessment {
    let (value, path) = route(frame, o, en);
    Assessment {
        score: (!path.nodes.is_empty()).then_some(value),
        notes: vec![path.name.clone()],
        route: Some(path),
    }
}
