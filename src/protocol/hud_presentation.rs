use super::format::{
    choice_rate_label, choice_sample, format_encounter_risk, format_pct, is_leave, is_skip,
    observed_win_label, option_key, option_name, win_delta,
};
use crate::coach::{
    map_entry_label_in_context, screen_name, tr, Advice, OptionInsight, Route, RouteStats,
};
use serde_json::{json, Value};

fn choice_metrics(ins: &OptionInsight, screen: &str, en: bool) -> String {
    let mut metrics: Vec<String> = Vec::new();
    if let Some(prob) = ins.rl_prob {
        metrics.push(format!("RL {prob:.0}%"));
    }
    if let Some(delta) = ins.rl_delta_wr {
        metrics.push(format!("RL ΔWR {}", win_delta(delta, en)));
    }
    if let Some(dl) = ins.rl_delta_logit {
        if dl.abs() >= 0.01 {
            metrics.push(format!("Δlogit {dl:+.2}"));
        }
    }
    if ins.rl_banned {
        metrics.push(tr(en, "차단됨", "Banned").to_owned());
    }
    metrics.extend(ins.tier_label(en));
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
    if let Some(win) = ins.win_rate {
        metrics.push(format!(
            "{} {}",
            observed_win_label(ins, en),
            format_pct(win)
        ));
    }
    if let Some(lift) = ins.lift {
        metrics.push(format!(
            "{} {}",
            tr(en, "승률 차이", "Win Δ"),
            win_delta(lift, en)
        ));
    }
    metrics.extend(risk_parts(ins, en));
    metrics.extend(ins.hint.clone());
    metrics.join(" · ")
}

/// Map node outcome for its room type in this act: run-ending share and average damage taken.
fn risk_parts(ins: &OptionInsight, en: bool) -> Vec<String> {
    let mut parts = Vec::new();
    if let Some(fatal) = ins.fatal_rate {
        parts.push(format!("{} {}", tr(en, "사망", "Fatal"), format_pct(fatal)));
    }
    if let Some(damage) = ins.avg_damage {
        parts.push(format!("{} {damage:.0}", tr(en, "피해", "Dmg")));
    }
    parts
}

/// A rate observed over fewer cases than this is left off the choice badge.
const MIN_BADGE_SAMPLE: i64 = 30;

fn compact_delta(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if rounded == 0.0 {
        "0.0".into()
    } else {
        format!("{rounded:+.1}")
    }
}

/// Short in-game badge: grade (`D`), pick/buy rate, and win rate with delta (`승 36% (+2.3)`).
/// Pick rate counts offers (`sample`); win rate and delta count runs that took the option
/// (`lift_sample`), which can be far larger, so each is judged on its own sample.
/// When every rate is too thin and no tier is shown, the badge says `표본↓` / `Low n`.
fn compact_badge(ins: &OptionInsight, screen: &str, en: bool) -> String {
    let enough = |n: Option<i64>| n.is_none_or(|n| n >= MIN_BADGE_SAMPLE);
    let tier = ins.badge_tier();
    let rl_tag = ins.rl_prob.map(|p| format!("RL {p:.0}%"));
    if screen == "shop" {
        let mut parts: Vec<String> = rl_tag.into_iter().chain(tier).collect();
        if let Some(rate) = ins.pick_or_buy_rate.filter(|_| enough(ins.sample)) {
            parts.push(format!("{} {}", tr(en, "구매", "Buy"), format_pct(rate)));
        }
        return parts.join(" · ");
    }
    let mut rates = Vec::new();
    if let Some(rate) = ins.pick_or_buy_rate.filter(|_| enough(ins.sample)) {
        rates.push(format!("{} {}", tr(en, "선택", "Pick"), format_pct(rate)));
    }
    if enough(ins.lift_sample.or(ins.sample)) {
        match (ins.win_rate, ins.lift) {
            (Some(win), Some(lift)) => rates.push(format!(
                "{} {win:.0}% ({})",
                tr(en, "승", "W"),
                compact_delta(lift)
            )),
            (Some(win), None) => rates.push(format!("{} {win:.0}%", tr(en, "승", "W"))),
            (None, Some(lift)) => {
                rates.push(format!("{}{}", compact_delta(lift), tr(en, "%p", "pp")))
            }
            (None, None) => {}
        }
    }
    if enough(ins.sample) {
        rates.extend(risk_parts(ins, en));
    }
    let has_rates = ins.pick_or_buy_rate.is_some()
        || ins.win_rate.is_some()
        || ins.lift.is_some()
        || ins.fatal_rate.is_some();
    if has_rates && rates.is_empty() && tier.is_none() && rl_tag.is_none() {
        rates.push(tr(en, "표본↓", "Low n").to_owned());
    }
    rl_tag
        .into_iter()
        .chain(tier)
        .chain(rates)
        .chain(ins.hint.clone())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn evidence_notes(advice: &Advice, screen: &str, en: bool) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(rl) = &advice.rl {
        if rl.coverage.is_supported() {
            let mut metric_parts = Vec::new();
            if let Some(wr) = rl.win_rate {
                let mut s = format!("P(Win) {wr:.1}%");
                if let Some(d) = rl.win_rate_delta.filter(|d| d.abs() >= 0.05) {
                    s.push_str(&format!(" ({d:+.1}%)"));
                }
                metric_parts.push(s);
            }
            if let Some(v) = rl.state_value {
                metric_parts.push(format!("V {v:.2}"));
            }
            if let Some(hp) = rl.expected_hp {
                metric_parts.push(format!("{} {hp:.0}", tr(en, "전투 후 HP", "Post-HP")));
            }
            if let Some(fl) = rl.floors_pred {
                metric_parts.push(format!("{} {fl:.1}", tr(en, "예상 층", "Est. Fl")));
            }
            if let Some(ent) = rl.entropy_norm {
                metric_parts.push(format!(
                    "{} {:.0}%",
                    tr(en, "엔트로피", "Entropy"),
                    ent * 100.0
                ));
            }
            metric_parts.push(format!("{}ms", rl.latency_ms));
            if !metric_parts.is_empty() {
                notes.push(metric_parts.join(" · "));
            }
            if rl.is_close_call {
                notes.push(
                    tr(
                        en,
                        "접전 분기점 — R(AI 설명)으로 근거를 확인해 보세요.",
                        "Close decision — press R (AI Explain) to inspect trade-offs.",
                    )
                    .to_owned(),
                );
            }
        }
    }
    if let Some(exp) = &advice.explanation {
        if !exp.summary.is_empty() && exp.summary != advice.detail {
            notes.push(format!(
                "{}: {}",
                tr(en, "AI 설명", "AI Explanation"),
                exp.summary
            ));
        }
        if !exp.alternative_note.is_empty() {
            notes.push(format!(
                "{}: {}",
                tr(en, "차선책 비교", "Alternative"),
                exp.alternative_note
            ));
        }
        if !exp.caveat.is_empty() {
            notes.push(format!("{}: {}", tr(en, "주의", "Caveat"), exp.caveat));
        }
    }
    if let Some(plan) = &advice.combat_plan {
        if plan.steps.len() > 1 {
            notes.extend(plan.lines());
        }
        if let Some(alt) = &plan.alternative {
            let steps: Vec<_> = alt
                .steps
                .iter()
                .enumerate()
                .map(|(i, s)| format!("{}. {}", i + 1, s.label))
                .collect();
            notes.push(format!(
                "{} ({}): {} — {}",
                tr(en, "대안 플랜", "Alternative"),
                alt.label,
                steps.join(" → "),
                alt.reason
            ));
        }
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
    if let Some(meta) = &advice.meta {
        notes.extend(
            meta.notes
                .iter()
                .filter(|n| !advice.detail.contains(n.as_str()))
                .cloned(),
        );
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

fn map_route_badge(stats: &RouteStats, en: bool) -> String {
    let mut parts = Vec::new();
    if en {
        parts.push(format!("E{}", stats.elites));
        parts.push(format!("R{}", stats.rests));
        if stats.shops > 0 {
            parts.push(format!("S{}", stats.shops));
        }
        if stats.quests > 0 {
            parts.push(format!("Q{}", stats.quests));
        }
        if stats.uses_boots {
            parts.push("Boots".into());
        }
    } else {
        parts.push(format!("엘{}", stats.elites));
        parts.push(format!("휴{}", stats.rests));
        if stats.shops > 0 {
            parts.push(format!("상{}", stats.shops));
        }
        if stats.quests > 0 {
            parts.push(format!("퀘{}", stats.quests));
        }
        if stats.uses_boots {
            parts.push("날개".into());
        }
    }
    parts.join(" · ")
}

fn map_route_summary_line(stats: &RouteStats, en: bool) -> String {
    let mut parts = Vec::new();
    if en {
        parts.push(format!("Elites {}", stats.elites));
        parts.push(format!("Rests {}", stats.rests));
        parts.push(format!("Shops {}", stats.shops));
        parts.push(format!("Fights {}", stats.fights));
        if stats.unknowns > 0 {
            parts.push(format!("? {}", stats.unknowns));
        }
        if stats.quests > 0 {
            parts.push(format!("Quests {}", stats.quests));
        }
        if stats.max_no_rest_combats > 0 {
            match stats.max_no_rest_est_damage {
                Some(dmg) => parts.push(format!(
                    "Max stretch {} ({dmg:.0} dmg)",
                    stats.max_no_rest_combats
                )),
                None => parts.push(format!("Max stretch {}", stats.max_no_rest_combats)),
            }
        }
        if stats.uses_boots {
            parts.push("Uses Winged Boots".into());
        }
    } else {
        parts.push(format!("엘리트 {}", stats.elites));
        parts.push(format!("휴식 {}", stats.rests));
        parts.push(format!("상점 {}", stats.shops));
        parts.push(format!("전투 {}", stats.fights));
        if stats.unknowns > 0 {
            parts.push(format!("물음표 {}", stats.unknowns));
        }
        if stats.quests > 0 {
            parts.push(format!("퀘스트 {}", stats.quests));
        }
        if stats.max_no_rest_combats > 0 {
            match stats.max_no_rest_est_damage {
                Some(dmg) => parts.push(format!(
                    "무휴식 최대 {}전투 (예상 피해 {dmg:.0})",
                    stats.max_no_rest_combats
                )),
                None => parts.push(format!("무휴식 최대 {}전투", stats.max_no_rest_combats)),
            }
        }
        if stats.uses_boots {
            parts.push("날개 장화 사용".into());
        }
    }
    parts.join(" · ")
}

fn option_data(ins: &OptionInsight, screen: &str, selected: bool, en: bool) -> Value {
    let key = &ins.key;
    let metrics = choice_metrics(ins, screen, en);
    // The reward condition travels separately as `condition`, so rates stay on the badge after the model answers.
    let badge = compact_badge(ins, screen, en);
    // Avoid repeating the tier label and "Spire Codex" already shown in `metrics` and the source ledger.
    let tier_details: Vec<_> = ins
        .card_tiers
        .iter()
        .map(|tier| {
            let mut line = match (&tier.grade, &tier.source) {
                (Some(grade), Some(src)) => match &tier.name {
                    Some(name) => format!("{name} {grade} · {src} · {}", tier.basis_summary(en)),
                    None => format!("{grade} · {src} · {}", tier.basis_summary(en)),
                },
                (None, Some(src)) => {
                    format!("{} · {src} · {}", tier.label(en), tier.basis_summary(en))
                }
                (Some(grade), None) => match &tier.name {
                    Some(name) => format!("{name} {grade} · {}", tier.basis_summary(en)),
                    None => format!("{grade} · {}", tier.basis_summary(en)),
                },
                (None, None) => format!("{} · {}", tier.label(en), tier.basis_summary(en)),
            };
            if let Some(note) = &tier.note {
                if !note.is_empty() {
                    line.push_str(" · ");
                    line.push_str(note);
                }
            }
            line
        })
        .collect();
    let mut details: Vec<String> = ins
        .card_tiers
        .iter()
        .map(|tier| {
            if tier.is_custom() {
                tier.detail(en)
            } else {
                tier.basis_summary(en)
            }
        })
        .collect();
    details.extend([
        choice_sample(ins, screen, en),
        ins.scope.clone(),
        ins.summary.clone(),
    ]);
    let mut entry = json!({"key":key, "badge":badge, "selected":selected,
        "metrics":metrics, "condition":ins.better_when,
        "reason": (!ins.summary.is_empty()).then_some(ins.summary.as_str()),
        "facts":details.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")});
    if screen == "reward" {
        let mut stats = Vec::new();
        for (kind, label, rate) in [
            (
                "pick",
                choice_rate_label(ins, screen, en),
                ins.pick_or_buy_rate,
            ),
            ("win", tr(en, "승률", "Win"), ins.win_rate),
        ] {
            if let Some(rate) = rate {
                stats.push(
                    json!({"kind":kind, "label":label, "value":format_pct(rate), "percent":rate}),
                );
            }
        }
        if let Some(lift) = ins.lift {
            stats.push(json!({"kind":"delta", "label":tr(en, "승률 Δ", "Win Δ"), "value":win_delta(lift, en)}));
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
        entry["tier"] = json!(ins.badge_tier());
        entry["tierDetails"] = json!(tier_details);
        entry["reason"] = json!(ins.summary);
    } else if screen == "shop" {
        entry["tier"] = json!(ins.badge_tier());
    }
    entry
}

fn map_option_data(
    key: &str,
    ins: Option<&OptionInsight>,
    route: Option<&Route>,
    selected: bool,
    en: bool,
) -> Option<Value> {
    if ins.is_none() && route.is_none() {
        return None;
    }
    let mut entry = match ins {
        Some(i) => option_data(i, "map", selected, en),
        None => json!({
            "key": key,
            "badge": "",
            "selected": selected,
            "metrics": "",
            "condition": Value::Null,
            "reason": Value::Null,
            "facts": "",
        }),
    };
    if let Some(r) = route {
        // Show compact route-level counts on map node badges instead of duplicate single-room act averages.
        entry["badge"] = json!(map_route_badge(&r.stats, en));
        entry["routeSummary"] = json!(map_route_summary_line(&r.stats, en));
    }
    Some(entry)
}

pub(crate) fn presentation(state: &Value, advice: &Advice, en: bool) -> Value {
    let screen = state["screen"].as_str().unwrap_or("");
    let in_combat = crate::coach::in_combat(state);
    let selected = advice.choice.as_deref();
    let multi_choices = !in_combat && advice.choices.len() > 1;
    let options = state["options"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let selected_option =
        selected.and_then(|key| options.iter().find(|opt| option_key(opt) == key));
    let briefing = advice
        .combat_plan
        .as_ref()
        .and_then(|plan| plan.briefing.as_ref());
    let corner_tab = if let Some(b) = briefing {
        match b.plan_style.as_str() {
            "defensive" => tr(en, "방어", "DEFEND"),
            "aggressive" => tr(en, "공세", "OFFENSE"),
            "setup" => tr(en, "세팅", "SETUP"),
            _ => tr(en, "브리핑", "BRIEF"),
        }
        .to_owned()
    } else if multi_choices {
        if en {
            format!("Pick {}", advice.choices.len())
        } else {
            format!("{}장 추천", advice.choices.len())
        }
    } else if selected_option.is_some_and(is_leave) {
        tr(en, "나가기", "Leave").to_owned()
    } else if selected_option.is_some_and(is_skip) {
        tr(en, "넘기기", "Skip").to_owned()
    } else if selected.is_some() {
        match screen {
            "combat" => tr(en, "플레이", "PLAY"),
            "map" => tr(en, "경로", "Route"),
            _ => tr(en, "추천", "Pick"),
        }
        .to_owned()
    } else {
        tr(en, "비교", "COMPARE").to_owned()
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
    let hero_title = if let Some(b) = briefing.filter(|b| !b.headline.is_empty()) {
        b.headline.clone()
    } else if let Some(step) = current_step {
        step.label.clone()
    } else if multi_choices {
        let names: Vec<String> = advice
            .choices
            .iter()
            .filter_map(|ck| {
                options
                    .iter()
                    .find(|opt| option_key(opt) == ck)
                    .map(|opt| option_name(opt).to_owned())
            })
            .collect();
        if !names.is_empty() {
            names.join(" + ")
        } else {
            advice.title.clone()
        }
    } else if let Some(opt) = selected_option {
        if screen == "map" {
            map_entry_label_in_context(opt, options, en)
        } else if is_leave(opt) {
            tr(en, "상점 나가기", "Leave shop").to_owned()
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
            let ins = advice.insights.iter().find(|i| i.key == key);
            let is_selected = if multi_choices {
                advice.is_chosen(key)
            } else {
                selected == Some(key)
            };
            if screen == "map" {
                let route = advice.routes.iter().find(|r| r.option_key == key);
                return map_option_data(key, ins, route, is_selected, en);
            }
            Some(option_data(ins?, screen, is_selected, en))
        })
        .collect();
    let routes: Vec<_> = advice
        .routes
        .iter()
        .map(|r| {
            json!({
                "key":r.option_key, "name":r.name, "nodes":r.nodes, "stats":r.stats,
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
    let summary = if screen == "combat" && advice.combat_plan.is_none() {
        advice
            .detail
            .lines()
            .map(|line| format_encounter_risk(line, screen, en))
            .collect::<Vec<_>>()
            .join("\n")
    } else if screen == "shop" && !advice.purchases.is_empty() {
        // The main panel already displays Gold / Total / Remaining metrics; keep the full purchase plan in notes.
        let marker = if en {
            " · Purchase "
        } else {
            " · 구매 계획 "
        };
        advice
            .detail
            .split_once(marker)
            .map(|(head, _)| head.to_owned())
            .unwrap_or_else(|| advice.detail.clone())
    } else {
        advice.detail.clone()
    };
    let mut presentation = json!({"title":hero_title, "tab":corner_tab, "summary":summary,
    "notes":evidence_notes(advice, screen, en), "ledger":ledger, "options":options, "routes":routes,
    "plan":advice.combat_plan, "purchases":advice.purchases, "source":header,
    "model":advice.source,
    "explanation": advice.explanation.as_ref().map(|e| json!({
        "headline": e.headline,
        "summary": e.summary,
        "alternativeNote": e.alternative_note,
        "caveat": e.caveat,
        "modelLabel": e.model,
    }))});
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
    fn map_risk_and_hints_reach_the_badge_and_reward_rates_survive_the_model() {
        let node = OptionInsight {
            key: "0,1".into(),
            fatal_rate: Some(5.0),
            avg_damage: Some(12.5),
            sample: Some(400),
            ..Default::default()
        };
        assert_eq!(
            option_data(&node, "map", false, false)["badge"],
            "사망 5% · 피해 12"
        );
        let thin = OptionInsight {
            sample: Some(8),
            ..node
        };
        assert_eq!(option_data(&thin, "map", false, false)["badge"], "표본↓");
        let removal = OptionInsight {
            key: "REMOVE".into(),
            hint: Some("제거 후보 타격".into()),
            ..Default::default()
        };
        let removal_opt = option_data(&removal, "shop", false, false);
        assert_eq!(removal_opt["badge"], "");
        assert!(removal_opt["metrics"]
            .as_str()
            .unwrap()
            .contains("제거 후보 타격"));
        let card = OptionInsight {
            key: "reward:0:A".into(),
            tier: Some("D".into()),
            pick_or_buy_rate: Some(18.0),
            win_rate: Some(36.2),
            lift: Some(2.3),
            sample: Some(6200),
            better_when: Some("Needs strength.".into()),
            ..Default::default()
        };
        let option = option_data(&card, "reward", true, false);
        assert_eq!(option["badge"], "D · 선택 18% · 승 36% (+2.3)");
        assert_eq!(option["condition"], "Needs strength.");
        let shop_card = option_data(&card, "shop", false, false);
        assert_eq!(shop_card["badge"], "D · 구매 18%");
        assert_eq!(shop_card["tier"], "D");
        assert!(shop_card["metrics"]
            .as_str()
            .unwrap()
            .contains("관측 승률 36.2%"));
    }

    #[test]
    fn shop_badges_show_only_tier_and_buy_rate_while_keeping_full_details() {
        let card = OptionInsight {
            key: "shop:0:OFFERING".into(),
            tier: Some("S".into()),
            pick_or_buy_rate: Some(41.5),
            win_rate: Some(58.2),
            lift: Some(6.4),
            sample: Some(1200),
            lift_sample: Some(900),
            ..Default::default()
        };
        let ko = option_data(&card, "shop", true, false);
        assert_eq!(ko["badge"], "S · 구매 41.5%");
        assert_eq!(ko["tier"], "S");
        assert!(ko["metrics"].as_str().unwrap().contains("관측 승률 58.2%"));
        assert!(ko["metrics"].as_str().unwrap().contains("+6.4%p"));
        assert_eq!(
            option_data(&card, "shop", true, true)["badge"],
            "S · Buy 41.5%"
        );

        let relic = OptionInsight {
            key: "shop:7:BAG_OF_PREP".into(),
            pick_or_buy_rate: Some(24.0),
            win_rate: Some(49.0),
            lift: Some(3.1),
            sample: Some(500),
            ..Default::default()
        };
        assert_eq!(
            option_data(&relic, "shop", false, false)["badge"],
            "구매 24%"
        );

        let low_sample_relic = OptionInsight {
            sample: Some(10),
            ..relic
        };
        assert_eq!(
            option_data(&low_sample_relic, "shop", false, false)["badge"],
            ""
        );

        let tier_only_card = OptionInsight {
            sample: Some(5),
            ..card
        };
        assert_eq!(
            option_data(&tier_only_card, "shop", false, false)["badge"],
            "S"
        );
    }

    #[test]
    fn choice_badges_are_compact_and_mark_low_samples() {
        let mut ins = OptionInsight {
            key: "boots".into(),
            free_relic_offer: true,
            pick_or_buy_rate: Some(25.0),
            win_rate: Some(31.4),
            lift: Some(-5.5),
            sample: Some(120),
            taken: Some(30),
            ..Default::default()
        };
        let option = option_data(&ins, "ancient", false, false);
        assert_eq!(option["badge"], "선택 25% · 승 31% (-5.5)");
        assert_eq!(
            option["metrics"],
            "무료 유물 선택률 25% (30/120) · 유물 획득 런 승률 31.4% · 승률 차이 -5.5%p"
        );
        assert!(!option["facts"].as_str().unwrap().contains("31.4"));

        // Few offers hide only the pick rate; win stats keep their own large run sample.
        ins.sample = Some(4);
        ins.taken = Some(1);
        ins.lift_sample = Some(7805);
        assert_eq!(
            option_data(&ins, "ancient", false, false)["badge"],
            "승 31% (-5.5)"
        );

        ins.lift_sample = Some(12);
        assert_eq!(option_data(&ins, "ancient", false, false)["badge"], "표본↓");
        assert_eq!(option_data(&ins, "ancient", false, true)["badge"], "Low n");
    }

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

    #[test]
    fn map_presentation_populates_option_reason_and_compact_route_badge() {
        use crate::coach::{Route, RouteStats};
        let state = json!({"screen":"map","options":[
            {"key":"0,1","col":0,"row":1,"mapKind":"Monster"},
            {"key":"4,1","col":4,"row":1,"mapKind":"RestSite","usesBoots":true}
        ]});
        let advice = Advice {
            choice: Some("4,1".into()),
            detail: "Heal early before elite.".into(),
            routes: vec![
                Route {
                    option_key: "0,1".into(),
                    name: "전투 → 엘리트 → 보스".into(),
                    nodes: vec![(0, 1), (0, 2), (2, 3)],
                    stats: RouteStats {
                        fights: 1,
                        elites: 1,
                        rests: 0,
                        shops: 0,
                        max_no_rest_combats: 2,
                        ..Default::default()
                    },
                },
                Route {
                    option_key: "4,1".into(),
                    name: "휴식 → 상점 → 보스".into(),
                    nodes: vec![(4, 1), (4, 2), (2, 3)],
                    stats: RouteStats {
                        rests: 1,
                        shops: 1,
                        uses_boots: true,
                        ..Default::default()
                    },
                },
            ],
            insights: vec![
                OptionInsight {
                    key: "0,1".into(),
                    summary: "Too risky at low HP.".into(),
                    ..Default::default()
                },
                OptionInsight {
                    key: "4,1".into(),
                    summary: "Safe rest and shop.".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let hud = presentation(&state, &advice, false);
        assert_eq!(hud["title"], "오른쪽 (5열) · 휴식 · 날개 장화");
        let opts = hud["options"].as_array().unwrap();
        assert_eq!(opts.len(), 2);
        assert_eq!(opts[0]["reason"], "Too risky at low HP.");
        assert_eq!(opts[0]["badge"], "엘1 · 휴0");
        assert_eq!(opts[1]["reason"], "Safe rest and shop.");
        assert_eq!(opts[1]["badge"], "엘0 · 휴1 · 상1 · 날개");
        assert!(opts[1]["routeSummary"]
            .as_str()
            .unwrap()
            .contains("날개 장화 사용"));
    }

    #[test]
    fn shop_leave_presentation_uses_leave_tab_and_localized_title() {
        let state = json!({"screen":"shop","options":[
            {"key":"shop:0:SHRUG_IT_OFF","id":"SHRUG_IT_OFF","kind":"card","name":"Shrug It Off","cost":75,"enabled":true},
            {"key":"LEAVE","id":"LEAVE","kind":"leave","name":"Leave shop","enabled":true}
        ]});
        let advice = Advice {
            choice: Some("LEAVE".into()),
            detail: "골드를 아끼세요.".into(),
            insights: vec![OptionInsight {
                key: "LEAVE".into(),
                id: "LEAVE".into(),
                name: "Leave shop".into(),
                rl_prob: Some(82.0),
                ..Default::default()
            }],
            ..Default::default()
        };
        let ko = presentation(&state, &advice, false);
        assert_eq!(ko["tab"], "나가기");
        assert_eq!(ko["title"], "상점 나가기");
        let en = presentation(&state, &advice, true);
        assert_eq!(en["tab"], "Leave");
        assert_eq!(en["title"], "Leave shop");
    }
}
