use super::*;
pub(super) fn role(o: &Value) -> Option<usize> {
    let printed = printed(o)?;
    let text = plain(s(printed, "description"));
    let cost = number(printed, "cost")?;
    if !(0..=3).contains(&cost) {
        return None;
    }
    let damage = effect_amount(&text, "deal", "damage").unwrap_or(0);
    let block = effect_amount(&text, "gain", "block").unwrap_or(0);
    let draw = effect_amount(&text, "draw", "card").unwrap_or(0);
    if damage >= 8.max(7 * cost) {
        Some(0)
    } else if block >= 7.max(6 * cost) {
        Some(1)
    } else if draw > cost {
        Some(2)
    } else {
        None
    }
}
pub(super) fn assess(frame: &Value, o: &Value, en: bool) -> Assessment {
    let run = &frame["run"];
    let deck = items(run, "deck");
    let mut out = Assessment::default();
    let roles = deck_counts(run);
    let complete = !deck.is_empty()
        && deck
            .iter()
            .all(|c| printed(c).is_some() && c["enchantment"].is_null());
    if s(o, "kind") == "skip" || model(o).eq_ignore_ascii_case("skip") {
        out.notes.push(format!(
            "{} {}",
            tr(en, "현재 덱 유지 · 장수", "Keep deck · cards"),
            deck.len()
        ));
        let offered: Vec<_> = items(frame, "options")
            .iter()
            .filter(|c| s(c, "kind") != "skip" && legal(c, run, "reward"))
            .collect();
        if complete
            && deck.len() >= 16
            && roles[0] >= 4
            && roles[1] >= 4
            && !offered.is_empty()
            && offered.iter().all(|c| {
                s(c, "kind") == "card"
                    && !upgraded(c)
                    && role(c).is_some_and(|r| roles[r] >= 4)
                    && deck.iter().any(|old| model(old) == model(c))
            })
        {
            out.score = Some(3.);
            out.notes.push(format!(
                "{} {} · {} {}",
                tr(en, "추가 공격 카드", "Additional attacks"),
                roles[0],
                tr(en, "추가 방어 카드", "Additional block cards"),
                roles[1]
            ));
        }
        return out;
    }
    if s(o, "kind") == "bundle" {
        for c in items(o, "cards") {
            out.notes.push(format!("{} · {}", name(c), desc(c)));
        }
        return out;
    }
    if s(o, "kind") != "card" {
        return out;
    }
    let copies = deck.iter().filter(|c| model(c) == model(o)).count();
    out.notes.push(format!(
        "{} {copies} → {}",
        tr(en, "덱의 사본", "Deck copies"),
        copies + 1
    ));
    if complete
        && role(o).is_some_and(|r| roles[r] == 0 && (r != 0 || number(run, "act") == Some(1)))
    {
        out.notes
            .push(tr(en, "덱에 부족한 역할", "Fills a deck role").into());
        out.score = Some(1.);
    }
    if let Some(record) = printed(o) {
        let text = plain(s(record, "description")).to_lowercase();
        if let Some(relic) = items(run, "relics").iter().find(|r| model(r) == "AKABEKO") {
            let hits = number(o, "hits").or_else(|| {
                if text.contains("damage twice") {
                    return Some(2);
                }
                let words: Vec<_> = text.trim_end_matches('.').split_whitespace().collect();
                words.windows(2).find_map(|w| {
                    (w[1].trim_end_matches('.') == "times")
                        .then(|| w[0].parse::<i64>().ok())
                        .flatten()
                })
            });
            if let Some(hits) =
                hits.filter(|n| *n > 1 && effect_amount(&text, "deal", "damage").is_some())
            {
                out.notes.push(format!(
                    "{} · {} × {hits}",
                    name(relic),
                    tr(
                        en,
                        "첫 공격으로 쓰면 활력이 타격마다 적용됩니다",
                        "Vigor applies per hit when played as the first attack"
                    )
                ));
                out.score = Some(out.score.unwrap_or(0.) + 1.5);
            }
        }
        for relic in items(run, "relics") {
            let rule = desc(relic).to_lowercase();
            if [
                ("exhaust", "소멸"),
                ("discard", "버릴"),
                ("poison", "중독"),
                ("shiv", "단도"),
            ]
            .iter()
            .any(|(english, korean)| {
                text.contains(english) && (rule.contains(english) || rule.contains(korean))
            }) {
                out.notes.push(format!(
                    "{} {} · {}",
                    tr(en, "관련 유물", "Related relic"),
                    name(relic),
                    desc(relic)
                ));
            }
        }
    }
    out
}
