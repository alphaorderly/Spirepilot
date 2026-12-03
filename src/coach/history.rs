use super::{
    decision::{items, key, model, name, s},
    signature, Advice,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryRow {
    pub id: String,
    pub title: String,
    pub advice: Option<Advice>,
    pub review: Option<Advice>,
    pub actual: Option<String>,
    pub(crate) input: Value,
}
fn legacy_options(row: &Value) -> Vec<Value> {
    let old = &row["input"];
    let choices = items(row, "choices");
    let raw = items(old, "options");
    (0..choices.len().max(raw.len())).map(|i|{
        let option=&old["options"][i];
        let item=&option["item"];
        let choice=&row["choices"][i];
        let card=&row["screen"]["cards"][i];
        let label=option["name"].as_str().or(choice["name"].as_str()).or(item["name"].as_str()).unwrap_or("?");
        let id=option["id"].as_str().or(item["id"].as_str()).or(choice["cardId"].as_str()).or(card[0].as_str());
        let kind=option["type"].as_str().unwrap_or(if id.is_some(){"card"}else{"skip"});
        let mut entry=json!({"id":id.unwrap_or(if kind=="skip"{"SKIP"}else{label}),"name":label,"kind":kind,
            "key":option["ref"].as_str().map(str::to_string).unwrap_or_else(||format!("o{i}")),
            "description":option["text"].as_str().or(item["text"].as_str()).or(choice["description"].as_str()).or(choice["context"].as_str()).unwrap_or(""),
            "enabled":option["enabled"].as_bool().or(choice["enabled"].as_bool()).unwrap_or(true)});
        for (src,dst) in [("upgradeLevel","upgrade"),("upgrades","upgrade"),("enchantment","enchantment"),("type","cardType"),("cost","cost")] {
            if let Some(value)=item.get(src){entry[dst]=value.clone();}
        }
        if !card[1].is_null(){entry["upgrade"]=card[1].clone();}
        if !card[2].is_null(){entry["enchantment"]=card[2].clone();}
        if let Some(v)=option.get("costGold").or_else(||option.get("costEnergy")) {entry["cost"]=v.clone();}
        if let Some(up)=option["afterUpgrade"]["text"].as_str(){entry["upgradedDescription"]=up.into();}
        entry
    }).collect()
}
fn retained_answer(base: &Advice, answer: &Value, options: &[Value]) -> Advice {
    let mut out = base.clone();
    if let Some(reason) = answer["reason"].as_str().filter(|s| !s.is_empty()) {
        out.detail = reason.into();
    }
    if let Some(pick) = answer["pick"].as_str() {
        out.choice = (pick != "uncertain").then(|| pick.to_owned());
    }
    for rating in items(answer, "ratings") {
        let id = s(rating, "ref");
        if let Some(i) = options.iter().position(|o| key(o) == id) {
            if let Some(reason) = rating["reason"].as_str().filter(|s| !s.is_empty()) {
                out.options[i].1 = reason.into();
            }
        }
    }
    out
}
fn legacy_row(row: &Value) -> Option<HistoryRow> {
    let old = &row["input"];
    let screen = &row["screen"];
    let kind = match screen["kind"]
        .as_str()
        .or(old["kind"].as_str())
        .unwrap_or("reward")
    {
        "cardReward" => "reward",
        "merchant" => "shop",
        v => v,
    };
    let options = legacy_options(row);
    if options.is_empty() {
        return None;
    }
    let input_run = &old["run"];
    let mut run = if input_run.is_object() {
        input_run.clone()
    } else {
        json!({})
    };
    for (from, to) in [
        ("health", "hp"),
        ("maxHealth", "maxHp"),
        ("characterId", "character"),
    ] {
        if let Some(value) = input_run.get(from) {
            run[to] = value.clone();
        }
    }
    for field in ["floor", "act", "character"] {
        if run[field].is_null() {
            run[field] = screen[field].clone();
        }
    }
    run["startTime"] = screen["runStartTime"].clone();
    if let Some(deck) = input_run["deck"].as_array() {
        let mut expanded = Vec::new();
        for c in deck {
            let mut c = c.clone();
            if let Some(text) = c["text"].as_str() {
                c["description"] = text.into();
            }
            let copies = c["copies"].as_u64().unwrap_or(1).clamp(1, 999);
            expanded.extend((0..copies).map(|_| c.clone()));
        }
        run["deck"] = json!(expanded);
    }
    let room = &old["roomFacts"];
    for k in ["energy", "block", "powers"] {
        if let Some(v) = room["player"].get(k) {
            run[k] = v.clone();
        }
    }
    let mut frame = json!({"session":"import","screen":kind,"run":run,"options":options,"gameVersion":input_run["gameVersion"],"eventId":old["event"]});
    if let Some(es) = room["enemies"].as_array() {
        frame["enemies"] = json!(es);
    }
    let input = super::decision::semantic(&frame);
    let id = format!("legacy-{}", signature(row.get("key").unwrap_or(&input)));
    let title = run["floor"]
        .as_i64()
        .map(|f| format!("{f}F · {kind}"))
        .unwrap_or_else(|| kind.to_owned());
    let choice = row["choice"]
        .as_u64()
        .and_then(|i| options.get(i as usize))
        .map(|o| key(o).to_owned());
    let details = ["line", "explanation", "updateNote"]
        .iter()
        .filter_map(|k| row[*k].as_str())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let base = Advice {
        combat_plan: None,
        id: id.clone(),
        title: title.clone(),
        detail: details,
        source: row["basis"].as_str().unwrap_or("Spiresmith").into(),
        options: options
            .iter()
            .map(|o| (name(o).to_owned(), s(o, "description").to_owned()))
            .collect(),
        choice,
        routes: vec![],
        insights: vec![],
        meta: None,
    };
    let advice = if row["answer"].is_object() {
        retained_answer(&base, &row["answer"], &options)
    } else {
        base
    };
    let review = row["review"]
        .get("answer")
        .filter(|v| v.is_object())
        .map(|a| {
            let mut review = retained_answer(&advice, a, &options);
            review.source = row["review"]["profileName"]
                .as_str()
                .unwrap_or("Review")
                .into();
            review
        });
    let actual = match s(&row["actual"], "kind") {
        "skip" => Some("Skip".into()),
        "card" => Some(s(&row["actual"], "id").into()),
        _ => None,
    };
    Some(HistoryRow {
        id,
        title,
        advice: Some(advice),
        review,
        actual,
        input,
    })
}
pub fn from_legacy(rows: &Value) -> Vec<HistoryRow> {
    let mut seen = HashSet::new();
    rows.as_array()
        .into_iter()
        .flatten()
        .filter_map(legacy_row)
        .filter(|row| seen.insert(row.id.clone()))
        .take(24)
        .collect()
}
fn str_id(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        Some(s.to_owned())
    } else {
        v.as_u64().map(|n| n.to_string())
    }
}
fn variant(v: &Value) -> (String, i64, String) {
    let enchant = v
        .get("enchantment")
        .and_then(|e| e.as_str().or_else(|| e["id"].as_str()))
        .unwrap_or("")
        .rsplit('.')
        .next()
        .unwrap_or("");
    (
        model(v).to_owned(),
        [
            "current_upgrade_level",
            "upgradeLevel",
            "upgrade",
            "upgrades",
        ]
        .iter()
        .find_map(|f| v[*f].as_i64())
        .unwrap_or(0),
        enchant.into(),
    )
}
pub fn saved_choice(input: &Value, save: &Value) -> Option<String> {
    if s(input, "screen") != "reward" {
        return None;
    }
    let run = &input["run"];
    if str_id(&run["startTime"]).or_else(|| str_id(&run["runStartTime"]))?
        != str_id(&save["start_time"])?
    {
        return None;
    }
    let floor = usize::try_from(run["floor"].as_u64()?)
        .ok()?
        .checked_sub(1)?;
    let rooms = save["map_point_history"]
        .as_array()?
        .iter()
        .filter_map(Value::as_array)
        .flatten()
        .nth(floor)?;
    let stats = rooms["player_stats"].as_array()?;
    let player = if stats.len() == 1 && save["players"].as_array()?.len() == 1 {
        &stats[0]
    } else {
        let local = str_id(&run["playerId"])?;
        stats
            .iter()
            .find(|p| str_id(&p["player_id"]).as_deref() == Some(local.as_str()))?
    };
    let recorded = player["card_choices"].as_array()?;
    let options = items(input, "options");
    let offers: Vec<_> = options
        .iter()
        .filter(|o| s(o, "kind").eq_ignore_ascii_case("card"))
        .collect();
    if offers.is_empty() || offers.len() > recorded.len() {
        return None;
    }
    let mut expected: Vec<_> = offers.iter().map(|c| variant(c)).collect();
    let unordered = expected.len() == recorded.len();
    if unordered {
        expected.sort();
    }
    let mut matches = recorded.windows(offers.len()).filter(|w| {
        let mut actual: Vec<_> = w.iter().map(|r| variant(&r["card"])).collect();
        if unordered {
            actual.sort();
        }
        actual == expected
    });
    let matched = matches.next()?;
    if matches.next().is_some() || matched.iter().any(|r| !r["was_picked"].is_boolean()) {
        return None;
    }
    let mut picked = matched.iter().filter(|r| r["was_picked"] == true);
    if let Some(p) = picked.next() {
        if picked.next().is_some() {
            return None;
        }
        let v = variant(&p["card"]);
        return offers
            .iter()
            .find(|o| variant(o) == v)
            .map(|o| name(o).to_owned());
    }
    options
        .iter()
        .find(|o| s(o, "kind").eq_ignore_ascii_case("skip") || key(o).eq_ignore_ascii_case("skip"))
        .map(|o| name(o).to_owned())
}
