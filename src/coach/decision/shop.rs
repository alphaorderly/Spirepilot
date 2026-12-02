use super::*;
pub(super) fn assess(frame: &Value, o: &Value, en: bool) -> Assessment {
    let run = &frame["run"];
    let mut out = Assessment::default();
    let kind = s(o, "kind");
    if matches!(kind, "pass" | "leave") {
        out.notes.push(tr(en, "골드 유지", "Keep gold").into());
        return out;
    }
    if let (Some(gold), Some(price)) = (number(run, "gold"), number(o, "cost")) {
        out.notes
            .push(format!("{} {price}", tr(en, "가격", "Price")));
        if price <= gold {
            out.notes.push(format!(
                "{} {}",
                tr(en, "구매 후 골드", "Gold remaining"),
                gold - price
            ));
        }
    }
    if kind == "card" {
        let card = super::reward::assess(frame, o, en);
        out.notes.extend(card.notes);
        out.score = card.score;
    }
    if kind == "remove" {
        if let Some(c) = items(run, "deck")
            .iter()
            .find(|c| s(c, "cardType").eq_ignore_ascii_case("curse"))
        {
            out.notes.push(format!(
                "{} {}",
                tr(en, "제거 후보", "Removal candidate"),
                name(c)
            ));
            out.score = Some(2.);
        }
    }
    out
}

// Compare combinations that solve different observed deck needs; always retain saving the gold.
pub(super) fn budget(frame: &Value, chosen: &Value, en: bool) -> Option<String> {
    let run = &frame["run"];
    let gold = number(run, "gold")?;
    let base_cost = number(chosen, "cost")?;
    if !legal(chosen, run, "shop") || base_cost < 0 || base_cost > gold {
        return None;
    }
    let group = |o: &Value| match s(o, "kind") {
        "card" => super::reward::role(o),
        "remove" => Some(3),
        _ => None,
    };
    let used = group(chosen).map_or(0, |g| 1usize << g);
    let mut plans: Vec<Option<(i64, Vec<&Value>)>> = vec![None; 16];
    plans[used] = Some((base_cost, vec![chosen]));
    for offer in items(frame, "options") {
        if key(offer) == key(chosen)
            || !legal(offer, run, "shop")
            || assess(frame, offer, en).score.is_none()
        {
            continue;
        }
        let Some(bit) = group(offer).map(|g| 1usize << g) else {
            continue;
        };
        let Some(price) = number(offer, "cost").filter(|c| *c >= 0) else {
            continue;
        };
        for mask in 0..plans.len() {
            if mask & bit != 0 {
                continue;
            }
            let Some((spent, members)) = &plans[mask] else {
                continue;
            };
            let total = spent + price;
            if total > gold
                || plans[mask | bit]
                    .as_ref()
                    .is_some_and(|(cost, _)| *cost <= total)
            {
                continue;
            }
            let mut members = members.clone();
            members.push(offer);
            plans[mask | bit] = Some((total, members));
        }
    }
    let mut feasible: Vec<_> = plans.into_iter().flatten().collect();
    feasible.sort_by_key(|(cost, items)| (std::cmp::Reverse(items.len()), *cost));
    let (spent, plan) = feasible.first()?;
    let names = plan.iter().map(|o| name(o)).collect::<Vec<_>>().join(" + ");
    Some(format!(
        "{} {names} · {} {spent} G · {} {} G · {} {gold} G",
        tr(en, "구매안", "Purchase"),
        tr(en, "합계", "Total"),
        tr(en, "잔액", "Remaining"),
        gold - spent,
        tr(en, "구매하지 않을 때", "If you leave")
    ))
}
