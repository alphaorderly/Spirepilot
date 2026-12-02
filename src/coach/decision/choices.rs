use super::*;

fn upgrade_change(card_value: &Value, en: bool) -> Option<(i64, String)> {
    if card_value["upgradeable"] == false {
        return None;
    }
    let base = card(model(card_value)).unwrap_or(&Value::Null);
    let next = &base["upgrade"];
    let before = desc(card_value);
    let shown = card_value["upgradedDescription"]
        .as_str()
        .filter(|s| !s.is_empty());
    let after = plain(shown.unwrap_or(s(next, "description")));
    let cost = number(card_value, "cost").or_else(|| number(base, "cost"));
    let next_cost = number(card_value, "upgradedCost").or_else(|| number(next, "cost"));
    if after.is_empty() || (before == after && cost == next_cost) {
        return None;
    }
    let energy = cost.zip(next_cost).map(|(a, b)| a - b).unwrap_or(0);
    let value = |text: &str| {
        ["damage", "block", "card"]
            .iter()
            .zip(["deal", "gain", "draw"])
            .map(|(noun, verb)| effect_amount(text, verb, noun).unwrap_or(0))
            .sum::<i64>()
            + [("피해를", "줍"), ("방어도를", "얻"), ("카드를", "뽑")]
                .iter()
                .filter_map(|(start, end)| {
                    text.split(['.', '\n']).find_map(|clause| {
                        let rest = clause.trim().strip_prefix(start)?.trim_start();
                        let (value, tail) = digits(rest)?;
                        (tail.trim_start_matches(['장', ' ']).starts_with(end)).then_some(value)
                    })
                })
                .sum::<i64>()
    };
    let mut gain = value(&after) - value(&before);
    // The bundled English printing can fill in unchanged game descriptions from the same card.
    if shown.is_none() {
        gain = value(&after) - value(&plain(s(base, "description")));
    }
    let cost_label = match cost.zip(next_cost) {
        Some((a, b)) if a != b => format!(" · {} {a} → {b}", tr(en, "에너지", "Energy")),
        _ => String::new(),
    };
    Some((
        energy * 12 + gain,
        format!(
            "{} · {} → {}{}",
            name(card_value),
            before,
            after,
            cost_label
        ),
    ))
}
fn upgrade_preview(run: &Value, en: bool) -> Option<String> {
    items(run, "deck")
        .iter()
        .filter(|c| c["upgradeable"] == true || (c["upgradeable"].is_null() && !upgraded(c)))
        .filter_map(|c| upgrade_change(c, en))
        .max_by_key(|(v, _)| *v)
        .map(|(_, text)| text)
}
pub(super) fn rest(frame: &Value, o: &Value, en: bool) -> Assessment {
    let run = &frame["run"];
    let token = model(o).to_ascii_lowercase();
    let hp = number(run, "hp");
    let max = number(run, "maxHp");
    let mut out = Assessment::default();
    if let Some(heal) = number(o, "heal") {
        if let Some((hp, max)) = hp.zip(max) {
            let gain = heal.max(0).min((max - hp).max(0));
            out.notes.push(format!("HP {hp} → {}", hp + gain));
            if hp * 2 < max && gain > 0 {
                out.score = Some(2.);
            }
        }
    } else if token.contains("smith") || token.contains("upgrade") {
        if let Some(preview) = upgrade_preview(run, en) {
            out.notes.push(preview);
            if let Some(n) = items(frame, "options")
                .iter()
                .find_map(|c| number(c, "heal"))
            {
                out.notes.push(format!(
                    "{} {n} HP",
                    tr(en, "대신 포기하는 회복", "Forgone healing")
                ));
            }
            if hp.is_some() && hp == max {
                out.score = Some(2.);
            }
        }
    }
    out
}

fn digits(s: &str) -> Option<(i64, &str)> {
    let count = s.bytes().take_while(u8::is_ascii_digit).count();
    if count == 0 {
        return None;
    }
    Some((s[..count].parse().ok()?, &s[count..]))
}
// A projection requires every clause to be an unconditional printed resource change.
fn resource_clause(clause: &str) -> Option<(usize, i64)> {
    let words: Vec<_> = clause.split_whitespace().collect();
    if let [verb, amount, unit] = words.as_slice() {
        let sign = match *verb {
            "gain" | "heal" | "recover" => 1,
            "lose" | "pay" => -1,
            _ => 0,
        };
        if sign != 0 {
            let n: i64 = amount.parse().ok()?;
            let index = match *unit {
                "health" | "hp" => 0,
                "gold" => 1,
                _ => return None,
            };
            return (n >= 0).then_some((index, sign * n));
        }
    }
    let (index, after) = ["체력", "골드"]
        .iter()
        .enumerate()
        .find_map(|(i, prefix)| Some((i, clause.strip_prefix(prefix)?)))?;
    let (n, tail) = digits(after.trim_start_matches(['을', '를', ' ']))?;
    let tail = tail.trim_start();
    let action = tail
        .strip_prefix("만큼")
        .or_else(|| tail.strip_prefix("개"))
        .unwrap_or(tail)
        .trim();
    let verb = ["습니다", "합니다", "한다", "는다", "고"]
        .iter()
        .find_map(|suffix| action.strip_suffix(suffix))
        .unwrap_or(action);
    let sign = match verb {
        "얻" | "회복" => 1,
        "잃" | "지불" => -1,
        _ => return None,
    };
    Some((index, sign * n))
}
fn resources(frame: &Value, o: &Value) -> Option<([i64; 2], [bool; 2])> {
    let run = &frame["run"];
    let max = number(run, "maxHp")?;
    let mut totals = [number(run, "hp")?, number(run, "gold")?];
    let mut changed = [false, false];
    let mut apply = |resource: usize, amount: i64| {
        totals[resource] = totals[resource].saturating_add(amount).max(0);
        if resource == 0 {
            totals[resource] = totals[resource].min(max);
        }
        changed[resource] = true;
    };
    let hp = number(o, "healthChange");
    let gold = number(o, "goldChange");
    if hp.is_some() || gold.is_some() {
        if let Some(n) = hp {
            apply(0, n);
        }
        if let Some(n) = gold {
            apply(1, n);
        }
        return Some((totals, changed));
    }
    let raw = plain(s(o, "description"));
    // Some game controls include the title followed by the description.
    let text = raw
        .strip_prefix(name(o))
        .filter(|t| !t.trim().is_empty())
        .unwrap_or(&raw)
        .trim_start_matches([' ', ':', '·', '-'])
        .to_lowercase();
    if o["proceed"] == true
        || matches!(
            text.trim_end_matches('.'),
            "leave"
                | "proceed"
                | "nothing happens"
                | "떠난다"
                | "지나간다"
                | "아무 일도 일어나지 않습니다"
        )
    {
        return Some((totals, changed));
    }
    let separated = text.replace(" and ", ".").replace("고 ", "고.");
    for part in separated
        .split(['.', ',', ';'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        let (resource, delta) = resource_clause(part)?;
        apply(resource, delta);
    }
    changed.iter().any(|x| *x).then_some((totals, changed))
}
pub(super) fn event(frame: &Value, o: &Value, en: bool) -> Assessment {
    let mut out = Assessment::default();
    if !matches!(s(frame, "screen"), "event" | "ancient") {
        return out;
    }
    let Some((totals, changed)) = resources(frame, o) else {
        return out;
    };
    let run = &frame["run"];
    for (i, key, label) in [(0, "hp", "HP"), (1, "gold", tr(en, "골드", "Gold"))] {
        if changed[i] {
            out.notes
                .push(format!("{label} {} → {}", run[key], totals[i]));
        }
    }
    if changed[0] && totals[0] == 0 {
        out.notes
            .push(tr(en, "현재 체력으로 생존 불가", "Lethal at current HP").into());
    }
    let others: Option<Vec<_>> = items(frame, "options")
        .iter()
        .filter(|alt| key(alt) != key(o) && legal(alt, run, s(frame, "screen")))
        .map(|alt| resources(frame, alt).map(|r| r.0))
        .collect();
    if let Some(others) = others {
        let dominates = |other: &[i64; 2]| {
            totals[0] > 0
                && (other[0] == 0
                    || (totals[0] >= other[0] && totals[1] >= other[1] && totals != *other))
        };
        if !others.is_empty() && others.iter().all(dominates) {
            out.score = Some(1.);
        }
    }
    out
}
pub(super) fn upgrade(_frame: &Value, o: &Value, en: bool) -> Assessment {
    let mut out = Assessment::default();
    if let Some((score, change)) = upgrade_change(o, en) {
        out.notes.push(change);
        if score > 0 {
            out.score = Some(score as f64);
        }
    }
    out
}
