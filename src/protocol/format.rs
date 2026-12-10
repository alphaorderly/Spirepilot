use crate::coach::{tr, OptionInsight};
use serde_json::Value;

pub fn option_key(option: &Value) -> &str {
    option["key"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| option["id"].as_str())
        .unwrap_or("")
}

pub fn option_name(option: &Value) -> &str {
    option["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| option["id"].as_str())
        .unwrap_or("—")
}

pub fn is_skip(option: &Value) -> bool {
    option["kind"]
        .as_str()
        .is_some_and(|k| k.eq_ignore_ascii_case("skip"))
        || option["id"]
            .as_str()
            .is_some_and(|id| id.eq_ignore_ascii_case("skip"))
}

pub fn is_leave(option: &Value) -> bool {
    option["kind"]
        .as_str()
        .is_some_and(|k| k.eq_ignore_ascii_case("leave"))
        || option["id"]
            .as_str()
            .is_some_and(|id| id.eq_ignore_ascii_case("leave"))
}

pub fn format_pct(v: f64) -> String {
    if v > 0.0 && v < 0.05 {
        return "<0.1%".into();
    }
    if v > 99.95 && v < 100.0 {
        return ">99.9%".into();
    }
    let rounded = format!("{v:.1}");
    format!("{}%", rounded.strip_suffix(".0").unwrap_or(&rounded))
}

pub fn choice_rate_label(ins: &OptionInsight, screen: &str, en: bool) -> &'static str {
    if ins.free_relic_offer {
        tr(en, "무료 유물 선택률", "Free relic pick rate")
    } else if screen == "shop" {
        tr(en, "구매율", "Buy rate")
    } else {
        tr(en, "선택률", "Pick rate")
    }
}

pub fn observed_win_label(ins: &OptionInsight, en: bool) -> &'static str {
    if ins.free_relic_offer {
        tr(en, "유물 획득 런 승률", "Relic-run win rate")
    } else {
        tr(en, "관측 승률", "Observed wins")
    }
}

pub fn win_delta(value: f64, en: bool) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    let unit = tr(en, "%p", " pp");
    if rounded == 0.0 {
        format!("0.0{unit}")
    } else {
        format!("{rounded:+.1}{unit}")
    }
}

/// Each endpoint counts a different population. In card rewards an act-specific rate
/// can be accompanied by all-act counts, while SKIP has per-act counts of its own.
pub fn choice_sample(ins: &OptionInsight, screen: &str, en: bool) -> String {
    let mut parts = Vec::new();
    if let Some(act) = ins.rate_act {
        parts.push(if en {
            format!("Act {act} pick rate")
        } else {
            format!("{act}막 선택률")
        });
    }
    if let Some(n) = ins.sample {
        let label = match screen {
            "reward" if ins.rate_act.is_some() && !ins.id.eq_ignore_ascii_case("skip") => {
                tr(en, "전체 막 제시", "Offered across acts")
            }
            "ancient" if ins.free_relic_offer => tr(en, "무료 유물 제시", "Free offers"),
            "reward" => tr(en, "제시", "Offered"),
            "shop" => tr(en, "진열", "Stocked"),
            "event" | "ancient" | "rest" => tr(en, "선택", "Chosen"),
            _ => tr(en, "표본", "Sample"),
        };
        parts.push(format!("{label} {n}{}", tr(en, "회", "")));
    }
    if let Some(n) = ins.taken {
        let label = if screen == "shop" {
            tr(en, "구매", "Bought")
        } else {
            tr(en, "선택", "Chosen")
        };
        parts.push(format!("{label} {n}{}", tr(en, "회", "")));
    }
    if let Some(n) = ins.lift_sample.filter(|_| ins.lift.is_some()) {
        parts.push(format!(
            "{} {n}",
            tr(en, "승률 차이 표본", "Win difference sample")
        ));
    }
    parts.join(" · ")
}

/// Humanizes internal encounter risk lines (`CORPSE_SLUGS_WEAK · ...` -> clean label).
pub fn format_encounter_risk(raw: &str, screen: &str, en: bool) -> String {
    fn is_internal(token: &str) -> bool {
        !token.is_empty()
            && token.contains('_')
            && token
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    }
    fn humanize(id: &str) -> String {
        let trimmed = id
            .trim_end_matches("_WEAK")
            .trim_end_matches("_NORMAL")
            .trim_end_matches("_ELITE")
            .trim_end_matches("_BOSS");
        trimmed
            .split('_')
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(first) => {
                        first.to_ascii_uppercase().to_string()
                            + &chars.as_str().to_ascii_lowercase()
                    }
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
    if screen == "combat" {
        if let Some((head, rest)) = raw.split_once(" · ") {
            if is_internal(head.trim()) {
                return format!("{} · {rest}", tr(en, "현재 전투 통계", "Fight stats"));
            }
        }
    }
    if let Some((head, rest)) = raw.split_once(" · ") {
        if let Some((tag, id)) = head.rsplit_once(' ') {
            if is_internal(id) {
                return format!("{tag} {} · {rest}", humanize(id));
            }
        } else if is_internal(head.trim()) {
            return format!("{} · {rest}", humanize(head.trim()));
        }
    }
    raw.to_owned()
}
