use super::*;
pub(super) fn incoming(frame: &Value) -> Option<i64> {
    let mut sum = 0;
    for e in items(frame, "enemies")
        .iter()
        .filter(|e| number(e, "hp") != Some(0))
    {
        if let Some(n) = number(e, "damage") {
            sum += n.max(0) * number(e, "hits").unwrap_or(1).max(1)
        } else if s(e, "intent").is_empty() || s(e, "intent").to_lowercase().contains("attack") {
            return None;
        }
    }
    Some(sum)
}

fn has_power(actor: &Value, id: &str) -> bool {
    power(actor, id) > 0
}
fn power(actor: &Value, id: &str) -> i64 {
    items(actor, "powers")
        .iter()
        .find(|p| model(p) == id)
        .and_then(|p| number(p, "amount"))
        .unwrap_or(0)
}
pub(super) fn assess(frame: &Value, o: &Value, en: bool) -> Assessment {
    let mut out = Assessment::default();
    let run = &frame["run"];
    let incoming = incoming(frame);
    let gap = incoming.map(|n| (n - number(run, "block").unwrap_or(0)).max(0));
    let kind = s(o, "kind");
    if kind == "endTurn" {
        if !items(frame, "options")
            .iter()
            .any(|c| s(c, "kind") != "endTurn" && legal(c, run, "combat"))
        {
            out.score = Some(1.);
        }
        return out;
    }
    let mut block = number(o, "block").unwrap_or(0);
    let mut damage = number(o, "damage")
        .or_else(|| number(o, "baseDamage"))
        .unwrap_or(0);
    if model(o) == "BODY_SLAM" {
        damage = number(run, "block").unwrap_or(0);
    }
    if model(o) == "SECOND_WIND" {
        let eligible: Vec<_> = items(run, "hand")
            .iter()
            .filter(|c| {
                key(c) != key(o)
                    && !s(c, "cardType").is_empty()
                    && !s(c, "cardType").eq_ignore_ascii_case("attack")
            })
            .collect();
        let names: Vec<_> = eligible.iter().map(|p| name(p)).collect();
        if !names.is_empty() {
            out.notes.push(format!(
                "{} · {}",
                tr(en, "소멸", "Exhaust"),
                names.join(", ")
            ));
        }
        block = (block + power(run, "FEEL_NO_PAIN_POWER").max(0)) * eligible.len() as i64;
    }
    let targets: Vec<_> = items(frame, "enemies")
        .iter()
        .filter(|e| {
            number(e, "hp").is_some_and(|n| n > 0)
                && e["hittable"] != false
                && items(o, "targets")
                    .iter()
                    .any(|t| t.as_str() == Some(s(e, "id")))
        })
        .collect();
    let hits = number(o, "hits").unwrap_or(1).max(1);
    let mut prevented = 0;
    let mut target = None;
    if damage > 0 {
        target = targets
            .iter()
            .copied()
            .min_by_key(|e| number(e, "hp").unwrap_or(0) + number(e, "block").unwrap_or(0));
        out.notes.push(format!(
            "{} {damage} × {hits}",
            tr(en, "기본 피해", "Base damage")
        ));
    }
    let all = s(o, "target") == "AllEnemies";
    if let Some(loss) = strength_loss(o) {
        let mut total = 0;
        for e in items(frame, "enemies") {
            if !all && !targets.contains(&e) {
                continue;
            }
            let Some(cut) = strength_reduction(run, e, loss) else {
                continue;
            };
            if all {
                total += cut;
            } else if cut > total {
                total = cut;
                target = Some(e);
            }
        }
        prevented = total;
        if let Some(n) = incoming.filter(|_| prevented > 0) {
            out.notes.push(format!(
                "{} {n} → {}",
                tr(
                    en,
                    "힘 감소 반영 공격 합계",
                    "Attack total after Strength loss"
                ),
                (n - prevented).max(0)
            ));
        }
    }
    if let Some(enemy) = target {
        out.notes
            .push(format!("{} {}", tr(en, "대상", "Target"), name(enemy)));
    }
    if block > 0 {
        out.notes
            .push(format!("{} +{block}", tr(en, "방어도", "Block")));
    }
    let cover = gap.unwrap_or(0).min(block.max(prevented)).max(0);
    let setup = i64::from(
        (incoming == Some(0) || items(frame, "enemies").is_empty())
            && s(o, "cardType").eq_ignore_ascii_case("power"),
    );
    let target_hp = target.and_then(|e| number(e, "hp")).unwrap_or(i64::MAX);
    let effective = damage.saturating_mul(hits).min(target_hp);
    if cover > 0 || setup > 0 || effective > 0 {
        let cost = number(o, "cost").unwrap_or(0).max(0);
        out.score = Some(
            cover as f64 * 1_000_000. + setup as f64 * 10_000. + effective.min(9999) as f64
                - cost as f64 * 0.001,
        );
    }
    out
}
fn strength_loss(o: &Value) -> Option<i64> {
    let printed = printed(o)?;
    let text = plain(s(printed, "description")).to_ascii_lowercase();
    if !text.contains("this turn") || text.contains("whenever") || text.contains(" if ") {
        return None;
    }
    let parts: Vec<_> = text.split_whitespace().collect();
    parts.windows(3).find_map(|w| {
        (matches!(w[0], "lose" | "loses") && w[2].starts_with("strength"))
            .then(|| w[1].parse().ok())
            .flatten()
    })
}
fn strength_reduction(run: &Value, e: &Value, loss: i64) -> Option<i64> {
    if has_power(e, "ARTIFACT_POWER") {
        return Some(0);
    }
    if has_power(e, "WEAK_POWER")
        || has_power(e, "VIGOR_POWER")
        || has_power(run, "VULNERABLE_POWER")
        || has_power(run, "SURROUNDED_POWER")
    {
        return None;
    }
    let cap = has_power(run, "INTANGIBLE_POWER");
    let mut reduced = 0;
    for intent in items(e, "intents") {
        if let Some(damage) = number(intent, "damage") {
            if cap && damage <= 1 {
                return None;
            }
            let limit = if cap { 1 } else { i64::MAX };
            reduced += (damage.min(limit) - (damage - loss).max(0).min(limit))
                * number(intent, "hits").unwrap_or(1).max(1);
        } else if s(intent, "kind").to_ascii_lowercase().contains("attack") {
            return None;
        }
    }
    Some(reduced)
}
