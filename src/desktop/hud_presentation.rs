use super::{
    art_cache::option_key,
    live::option_name,
    reward::is_skip,
    style_kit::{
        choice_rate_label, choice_sample, format_encounter_risk, format_pct, observed_win_label,
        win_delta,
    },
    theme::{screen_name, tr},
};
use crate::coach::{map_entry_label, Advice, OptionInsight};
use serde_json::{json, Value};

fn choice_metrics(ins: &OptionInsight, screen: &str, en: bool) -> String {
    let mut metrics: Vec<_> = ins.tier_label(en).into_iter().collect();
    if let Some(rate) = ins.pick_or_buy_rate {
        let mut pick = format!(
            "{} {}",
            choice_rate_label(ins, screen, en),
            format_pct(rate)
        );
        if ins.free_relic_offer {
            if let (Some(taken), Some(offered)) = (ins.taken, ins.sample) {
                pick.push_str(&format!(" ({taken}/{offered})"));
            }
        }
        metrics.push(pick);
    }
    if let Some(lift) = ins.lift {
        metrics.push(format!(
            "{} {}",
            tr(en, "승률 차이", "Win Δ"),
            win_delta(lift, en)
        ));
    }
    metrics.join(" · ")
}

fn evidence_notes(advice: &Advice, screen: &str, en: bool) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(plan) = &advice.combat_plan {
        notes.extend(plan.lines());
    }
    if let Some(ins) = advice
        .choice
        .as_ref()
        .and_then(|key| advice.insights.iter().find(|i| &i.key == key))
    {
        if !ins.drivers.is_empty() {
            notes.push(format!(
                "{}: {}",
                tr(en, "시너지", "Synergy"),
                ins.drivers.join(", ")
            ));
        }
    }
    if let Some(meta) = &advice.meta {
        if let Some(arch) = &meta.archetype {
            notes.push(format!("{}: {arch}", tr(en, "유사 아키타입", "Archetype")));
        }
        if let Some(risk) = meta.encounter_risks.first() {
            notes.push(format_encounter_risk(risk, screen, en));
        }
        if !meta.deck_suggestions.is_empty() {
            notes.push(format!(
                "{}: {}",
                tr(en, "유사 승리 덱 핵심", "Winning deck staples"),
                meta.deck_suggestions
                    .iter()
                    .take(4)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    if !advice.detail.is_empty() {
        notes.push(advice.detail.clone());
    }
    if let Some(route) = advice.recommended_route().filter(|_| screen == "map") {
        notes.push(route.name.clone());
    }
    if let Some(meta) = &advice.meta {
        if meta.widened && !meta.requested_scope.is_empty() && !meta.applied_scope.is_empty() {
            notes.push(format!(
                "{}: {} -> {}",
                tr(en, "표본 부족으로 범위 확장", "Scope widened"),
                meta.requested_scope,
                meta.applied_scope
            ));
        } else if let Some(note) = &meta.status_note {
            notes.push(note.clone());
        }
    }
    if advice.insights.is_empty() {
        notes.extend(
            advice
                .options
                .iter()
                .filter(|(_, reason)| !reason.is_empty())
                .map(|(name, reason)| format!("{name} · {reason}")),
        );
    }
    notes
}

fn option_data(ins: &OptionInsight, screen: &str, selected: bool, en: bool) -> Value {
    let key = &ins.key;
    let metrics = choice_metrics(ins, screen, en);
    let badge = if let Some(condition) = &ins.better_when {
        [ins.tier_label(en).as_deref(), Some(condition.as_str())]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        metrics.clone()
    };
    let tier_details: Vec<_> = ins.card_tiers.iter().map(|tier| tier.detail(en)).collect();
    let mut details = tier_details.clone();
    if let Some(win) = ins.win_rate {
        details.push(format!("{} {win:.1}%", observed_win_label(ins, en)));
    }
    details.extend([
        choice_sample(ins, screen, en),
        ins.scope.clone(),
        ins.summary.clone(),
    ]);
    let mut entry = json!({"key":key, "badge":badge, "selected":selected,
        "metrics":metrics, "condition":ins.better_when,
        "facts":details.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")});
    if screen == "reward" {
        let mut stats = Vec::new();
        for (kind, label, rate) in [
            (
                "pick",
                choice_rate_label(ins, screen, en),
                ins.pick_or_buy_rate,
            ),
            ("win", observed_win_label(ins, en), ins.win_rate),
        ] {
            if let Some(rate) = rate {
                stats.push(
                    json!({"kind":kind, "label":label, "value":format_pct(rate), "percent":rate}),
                );
            }
        }
        if let Some(lift) = ins.lift {
            stats.push(json!({"kind":"delta", "label":tr(en, "승률 차이", "Win Δ"), "value":win_delta(lift, en)}));
        }
        for (label, value) in [
            (tr(en, "표본", "Sample"), choice_sample(ins, screen, en)),
            (tr(en, "집계 범위", "Scope"), ins.scope.clone()),
        ] {
            if !value.is_empty() {
                stats.push(json!({"kind":"evidence", "label":label, "value":value}));
            }
        }
        entry["stats"] = json!(stats);
        entry["tier"] = json!(ins.tier_label(en));
        entry["tierDetails"] = json!(tier_details);
        entry["reason"] = json!(ins.summary);
    }
    entry
}

pub(super) fn presentation(state: &Value, advice: &Advice, en: bool) -> Value {
    let screen = state["screen"].as_str().unwrap_or("");
    let selected = advice.choice.as_deref();
    let options = state["options"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let selected_option =
        selected.and_then(|key| options.iter().find(|opt| option_key(opt) == key));
    let corner_tab = if selected_option.is_some_and(is_skip) {
        tr(en, "★ 넘기기", "★ Skip")
    } else if selected.is_some() {
        match screen {
            "combat" => tr(en, "추천 플레이", "PLAY"),
            "map" => tr(en, "★ 추천 경로", "★ Route"),
            _ => tr(en, "★ AI 추천", "★ AI pick"),
        }
    } else {
        tr(en, "비교", "COMPARE")
    };

    let screen_name = screen_name(screen, en);
    let header = if advice.source.is_empty() {
        screen_name.to_owned()
    } else {
        format!("{screen_name}  ·  {}", advice.source)
    };

    let current_step = advice
        .combat_plan
        .as_ref()
        .and_then(|plan| plan.steps.get(plan.next))
        .filter(|step| Some(step.key.as_str()) == selected && !step.label.is_empty());
    let hero_title = if let Some(step) = current_step {
        step.label.clone()
    } else if let Some(opt) = selected_option {
        if screen == "map" {
            map_entry_label(opt, en)
        } else {
            option_name(opt).to_owned()
        }
    } else if selected.is_some() {
        advice.title.clone()
    } else {
        tr(en, "뚜렷한 우위 없음", "No clear favorite").to_owned()
    };

    let options: Vec<_> = options
        .iter()
        .filter_map(|option| {
            let key = option_key(option);
            let ins = advice.insights.iter().find(|i| i.key == key)?;
            Some(option_data(ins, screen, selected == Some(key), en))
        })
        .collect();
    let routes: Vec<_> = advice
        .routes
        .iter()
        .map(|r| {
            json!({
                "key":r.option_key, "name":r.name, "nodes":r.nodes,
                "reason":advice.insights.iter().find(|i| i.key == r.option_key).map(|i| &i.summary)
            })
        })
        .collect();
    let mut sources = vec![(
        "SOURCE",
        advice
            .meta
            .as_ref()
            .map_or(advice.source.as_str(), |meta| &meta.source),
    )];
    if let Some(meta) = advice.meta.as_ref().filter(|m| !m.applied_scope.is_empty()) {
        sources.push(("FILTER", &meta.applied_scope));
    }
    if advice.insights.iter().any(|i| i.lift.is_some()) {
        sources.push((
            tr(en, "승률 차이", "Win Δ"),
            tr(
                en,
                "관측 승률 − 기대 승률",
                "Observed minus expected win rate",
            ),
        ));
    }
    let ledger: Vec<_> = sources
        .iter()
        .map(|(label, value)| format!("{label}  {value}"))
        .collect();
    let mut presentation = json!({"title":hero_title, "tab":corner_tab, "summary":advice.detail,
        "notes":evidence_notes(advice, screen, en), "ledger":ledger, "options":options, "routes":routes,
        "plan":advice.combat_plan, "purchases":advice.purchases, "source":header});
    if screen == "reward" {
        presentation["sources"] = json!(sources
            .iter()
            .map(|&(label, value)| {
                let label = match label {
                    "SOURCE" => tr(en, "출처", "Source"),
                    "FILTER" => tr(en, "집계 조건", "Filter"),
                    other => other,
                };
                json!({"kind":"evidence", "label":label, "value":value})
            })
            .collect::<Vec<_>>());
    }
    presentation
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coach::CodexMeta;

    #[test]
    fn reward_hud_keeps_rates_separate_from_deltas_and_missing_values() {
        let state = json!({"screen":"reward", "options":[
            {"id":"SKIP", "key":"reward:3:SKIP", "name":"Skip", "kind":"skip"}
        ]});
        let mut advice = Advice {
            insights: vec![OptionInsight {
                key: "reward:3:SKIP".into(),
                sample: Some(1840),
                pick_or_buy_rate: Some(0.0),
                lift: Some(-2.5),
                better_when: Some("Keep the deck small.".into()),
                ..Default::default()
            }],
            meta: Some(CodexMeta {
                source: "Spire Codex · Pick Coach".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        for choice in [Some("reward:3:SKIP"), None] {
            advice.choice = choice.map(str::to_owned);
            for en in [false, true] {
                let hud = presentation(&state, &advice, en);
                let option = hud["options"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|o| o["key"] == "reward:3:SKIP")
                    .unwrap();
                let rows = option["stats"].as_array().unwrap();
                assert_eq!(option["selected"], choice.is_some());
                assert_eq!(option["condition"], "Keep the deck small.");
                assert_eq!(rows[0]["percent"], 0.0);
                assert_eq!(rows[0]["value"], "0%");
                assert!(!rows.iter().any(|r| r["kind"] == "win"));
                assert_eq!(rows[1]["value"], win_delta(-2.5, en));
                assert!(rows[1].get("percent").is_none());
                assert!(rows
                    .iter()
                    .any(|r| r["value"].as_str().unwrap().contains("1840")));
                assert_eq!(hud["sources"][0]["value"], "Spire Codex · Pick Coach");
            }
        }
    }
}
