use super::{
    art_cache::option_key,
    style_kit::{
        choice_rate_label, choice_sample, format_pct, measure_bar_note, measure_plaque_badge,
        paint_bar_note, paint_bevel_panel, paint_corner_tab, paint_divider, paint_ledger_row,
        paint_plaque_badge, win_delta, FrameTone,
    },
    theme::{
        self, bold_font, tr, CAUTION, DANGER, DIM, GOLD, GOLD_DIM, INK, MUTED, POSITIVE,
        SURFACE_ALT,
    },
};
use crate::coach::{map_entry_label, Advice, LiveState, OptionInsight, Route, Settings};
use eframe::egui::{self, pos2, vec2, Color32, FontId, Galley, Pos2, Rect, Stroke};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

const PANEL_MARGIN: f32 = 16.0;
const PANEL_PAD_X: f32 = 14.0;
const PANEL_PAD_TOP: f32 = 12.0;
const PANEL_PAD_BOTTOM: f32 = 11.0;

fn anchor(value: &Value, rect: Rect) -> Option<Pos2> {
    let x = value["x"].as_f64()? as f32;
    let y = value["y"].as_f64()? as f32;
    // Hand cards in 5+ card hands can have hitbox centers slightly past the bottom screen edge
    // while the upper half of the card is clearly visible on screen.
    if !(-0.25..=1.25).contains(&x) || !(-0.25..=1.25).contains(&y) {
        return None;
    }
    Some(pos2(
        rect.min.x + x * rect.width(),
        rect.min.y + y * rect.height(),
    ))
}

fn option_rect(value: &Value, screen: Rect) -> Option<Rect> {
    let point = anchor(value, screen)?;
    let w = value["width"]
        .as_f64()
        .or_else(|| value["w"].as_f64())
        .unwrap_or(0.10) as f32;
    let h = value["height"]
        .as_f64()
        .or_else(|| value["h"].as_f64())
        .unwrap_or(0.15) as f32;
    let rect = Rect::from_center_size(
        point,
        vec2(
            screen.width() * w.clamp(0.01, 1.0),
            screen.height() * h.clamp(0.01, 1.0),
        ),
    );
    rect.intersects(screen).then_some(rect)
}

fn draw_map_route(painter: &egui::Painter, map: &Value, route: &Route, bounds: Rect) {
    let coord = |node: &Value| -> Option<(i32, i32)> {
        Some((
            node["col"].as_i64()?.try_into().ok()?,
            node["row"].as_i64()?.try_into().ok()?,
        ))
    };
    let anchors: HashMap<_, _> = map["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|node| {
            let center = anchor(node, bounds)?;
            let width = node["width"].as_f64().unwrap_or(0.03) as f32 * bounds.width();
            let height = node["height"].as_f64().unwrap_or(0.05) as f32 * bounds.height();
            let radius = (width.min(height) * 0.45).clamp(7.0, 36.0);
            Some((coord(node)?, (center, radius)))
        })
        .collect();
    let mut previous = coord(&map["current"]).and_then(|id| anchors.get(&id));
    for (step, id) in route.nodes.iter().enumerate() {
        let next = anchors.get(id);
        if let (Some(&(from, r1)), Some(&(to, r2))) = (previous, next) {
            let span = to - from;
            if span.length() > r1 + r2 {
                let dir = span.normalized();
                let line = [from + dir * r1, to - dir * r2];
                let width: f32 = if step == 0 { 4.0 } else { 2.5 };
                painter.line_segment(
                    line,
                    Stroke::new(width + 2.0, Color32::from_black_alpha(190)),
                );
                painter.line_segment(line, Stroke::new(width, GOLD));
            }
        }
        if step == 0 {
            if let Some(&(point, radius)) = next {
                painter.circle_stroke(
                    point,
                    radius,
                    Stroke::new(5.0_f32, Color32::from_black_alpha(190)),
                );
                painter.circle_stroke(point, radius, Stroke::new(3.0_f32, GOLD));
            }
        }
        previous = next;
    }
}

fn option_name<'a>(option: &'a Value) -> &'a str {
    option["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| option["id"].as_str())
        .unwrap_or("—")
}

fn is_skip_option(option: &Value) -> bool {
    option["kind"]
        .as_str()
        .is_some_and(|k| k.eq_ignore_ascii_case("skip"))
        || option["id"]
            .as_str()
            .is_some_and(|id| id.eq_ignore_ascii_case("skip"))
}

fn choice_metrics(ins: &OptionInsight, screen: &str, en: bool) -> String {
    let mut metrics = Vec::new();
    if let Some(rate) = ins.pick_or_buy_rate {
        let mut pick = format!("{} {}", choice_rate_label(ins, screen, en), format_pct(rate));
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

fn clamp_badge_center(center: Pos2, size: Vec2, screen: Rect) -> Pos2 {
    let half_w = size.x * 0.5 + 6.0;
    let half_h = size.y * 0.5 + 6.0;
    pos2(
        center.x.clamp(
            screen.left() + half_w,
            (screen.right() - half_w).max(screen.left() + half_w),
        ),
        center.y.clamp(
            screen.top() + half_h,
            (screen.bottom() - half_h).max(screen.top() + half_h),
        ),
    )
}

use eframe::egui::Vec2;

struct Badge {
    rect: Rect,
    label: String,
    tone: FrameTone,
}

/// Draw the whole set together so a missing anchor or a crowded layout can fall
/// back to the comparison panel without orphaning a caption on the game board.
fn draw_reward_captions(
    painter: &egui::Painter,
    state: &Value,
    advice: &Advice,
    bounds: Rect,
    panel: Rect,
    font: f32,
) -> Option<()> {
    let options = state["options"].as_array()?;
    let hitboxes: Vec<_> = options
        .iter()
        .map(|option| option_rect(option, bounds))
        .collect::<Option<_>>()?;
    let mut captions: Vec<(Rect, Arc<Galley>, FrameTone)> = Vec::new();
    for (option, hitbox) in options.iter().zip(&hitboxes) {
        if option["enabled"] == false || option["playable"] == false {
            continue;
        }
        let key = option_key(option);
        let insight = advice.insights.iter().find(|i| i.key == key)?;
        let condition = insight.better_when.as_ref()?;
        let selected = advice.choice.as_deref() == Some(key);
        let tone = if selected {
            FrameTone::Gold
        } else {
            FrameTone::Iron
        };
        let text = if selected {
            format!("★ {condition}")
        } else {
            condition.clone()
        };
        let galley = painter.layout(
            text,
            FontId::proportional(font),
            tone.accent_text(),
            (hitbox.width() * 1.22).clamp(110.0, 280.0),
        );
        let size = galley.size() + vec2(18.0, 10.0);
        let gap = size.y / 2.0 + 6.0;
        let rect = [hitbox.bottom() + gap, hitbox.top() - gap]
            .into_iter()
            .map(|y| Rect::from_center_size(pos2(hitbox.center().x, y), size))
            .find(|rect| {
                bounds.shrink(4.0).contains_rect(*rect)
                    && !rect.intersects(panel)
                    && !hitboxes.iter().any(|h| rect.intersects(*h))
                    && !captions
                        .iter()
                        .any(|(r, _, _)| rect.intersects(r.expand(3.0)))
            })?;
        captions.push((rect, galley, tone));
    }
    for (rect, galley, tone) in captions {
        paint_bevel_panel(painter, rect, tone, tone.plaque_fill(), false);
        painter.galley(rect.min + vec2(9.0, 5.0), galley, tone.accent_text());
    }
    Some(())
}

fn option_badges(
    painter: &egui::Painter,
    state: &Value,
    advice: &Advice,
    bounds: Rect,
    panel: Rect,
    font: f32,
    en: bool,
) -> Option<Vec<Badge>> {
    let screen = state["screen"].as_str().unwrap_or("");
    let mut badges: Vec<Badge> = Vec::new();
    for option in state["options"].as_array().into_iter().flatten() {
        if option["enabled"] == false || option["playable"] == false {
            continue;
        }
        let key = option_key(option);
        let selected = advice.choice.as_deref() == Some(key);
        let metrics = advice
            .insights
            .iter()
            .find(|i| i.key == key)
            .map(|i| choice_metrics(i, screen, en))
            .unwrap_or_default();
        let label = if screen == "combat" {
            if !selected {
                continue;
            }
            tr(en, "추천 플레이", "PLAY").to_owned()
        } else if selected {
            if metrics.is_empty() {
                tr(en, "★ AI 추천", "★ AI pick").to_owned()
            } else {
                format!("★ {metrics}")
            }
        } else if !metrics.is_empty() {
            metrics
        } else {
            continue;
        };
        let Some(hitbox) = option_rect(option, bounds) else {
            if screen == "combat" {
                continue;
            }
            return None;
        };
        let size = measure_plaque_badge(painter, &label, None, font);
        let raw_center = match screen {
            "event" | "ancient" => {
                // Place plaque near the top-right edge of the event option button so button text stays clear.
                pos2(
                    hitbox.right() - size.x * 0.5 - 6.0,
                    hitbox.top() - size.y * 0.35,
                )
            }
            "combat" => {
                // Lift above the card's numeric hotkey label ("1", "2", "3"...) so neither card nor hotkey is covered.
                pos2(hitbox.center().x, hitbox.top() - size.y * 0.5 - 28.0)
            }
            "shop" => pos2(hitbox.center().x, hitbox.top() - size.y * 0.5 - 12.0),
            _ => pos2(hitbox.center().x, hitbox.top() - size.y * 0.5 - 9.0),
        };
        let center = clamp_badge_center(raw_center, size, bounds);
        let rect = Rect::from_center_size(center, size);
        if screen != "combat"
            && (rect.intersects(panel)
                || !bounds.contains_rect(rect)
                || badges.iter().any(|b| b.rect.expand(3.0).intersects(rect)))
        {
            return None;
        }
        badges.push(Badge {
            rect,
            label,
            tone: if selected {
                FrameTone::Gold
            } else {
                FrameTone::Iron
            },
        });
    }
    Some(badges)
}

fn draw_combat_target(
    painter: &egui::Painter,
    state: &Value,
    advice: &Advice,
    rect: Rect,
    badge_font: f32,
    en: bool,
) {
    // In combat, highlight the exact target enemy with a forged-gold target plaque above its intent.
    if advice.choice.is_some() {
        if let Some(target_id) = advice.combat_target() {
            let actors = ["enemies", "allies"]
                .into_iter()
                .flat_map(|field| state[field].as_array().into_iter().flatten());
            if let Some(enemy) = actors
                .into_iter()
                .find(|e| e["id"].as_str() == Some(target_id))
            {
                if let Some(hitbox) = option_rect(enemy, rect) {
                    let hp_sub = enemy["hp"].as_i64().map(|hp| format!("HP {hp}"));
                    let label = tr(en, "목표", "TARGET");
                    let size = measure_plaque_badge(painter, label, hp_sub.as_deref(), badge_font);
                    // Sit cleanly above the enemy intent icon/value on the dark upper backdrop.
                    let raw = pos2(hitbox.center().x, hitbox.top() - size.y * 0.5 - 42.0);
                    let center = clamp_badge_center(raw, size, rect);
                    let badge_rect = paint_plaque_badge(
                        painter,
                        center,
                        label,
                        hp_sub.as_deref(),
                        FrameTone::Gold,
                        badge_font,
                    );
                    // Downward pointer chevron connecting plaque to the target enemy
                    let tip_y = (badge_rect.bottom() + 9.0).min(rect.bottom() - 4.0);
                    painter.add(egui::Shape::convex_polygon(
                        vec![
                            pos2(badge_rect.center().x - 6.0, badge_rect.bottom() + 1.0),
                            pos2(badge_rect.center().x + 6.0, badge_rect.bottom() + 1.0),
                            pos2(badge_rect.center().x, tip_y),
                        ],
                        GOLD,
                        Stroke::NONE,
                    ));
                }
            }
        }
    }
}

struct MetricChip {
    label: String,
    value: String,
    color: Color32,
}

struct BarNote {
    color: Color32,
    text: String,
    text_color: Color32,
}

struct CandidateLine {
    selected: bool,
    name: String,
    metrics: String,
    facts: String,
    reason: String,
}

struct LedgerEntry {
    label: &'static str,
    value: String,
    color: Color32,
}

struct OverlayModel {
    tone: FrameTone,
    corner_tab: String,
    header: String,
    hero_title: String,
    metrics: Vec<MetricChip>,
    bars: Vec<BarNote>,
    candidates: Vec<CandidateLine>,
    ledger: Vec<LedgerEntry>,
    footer: String,
}

#[derive(Clone, Copy)]
pub enum OverlayContent<'a> {
    Recommendation(&'a Advice),
    Status {
        title: &'static str,
        shortcut: Option<&'static str>,
    },
}

impl<'a> OverlayContent<'a> {
    pub fn for_scene(
        state: &Value,
        live: &LiveState,
        advice: Option<&'a Advice>,
        en: bool,
    ) -> Option<Self> {
        if state["connected"] == false {
            return None;
        }
        let title = match live {
            LiveState::Idle => match advice {
                Some(advice) => return Some(Self::Recommendation(advice)),
                None if state["screen"] == "combat" => tr(en, "전투 진행 중", "Combat in progress"),
                None => return None,
            },
            LiveState::CombatReady => tr(en, "연계 요청", "Request combat plan"),
            LiveState::Waiting => tr(en, "AI 생각 중…", "AI is thinking…"),
            LiveState::NeedsSetup => tr(en, "AI 연결 필요", "Connect an AI provider"),
            LiveState::Failed(_) => tr(en, "AI 추천 실패", "AI request failed"),
        };
        let shortcut =
            (*live == LiveState::CombatReady).then_some(super::controls::COMBAT_SHORTCUT);
        Some(Self::Status { title, shortcut })
    }

    pub fn advice(self) -> Option<&'a Advice> {
        match self {
            Self::Recommendation(advice) => Some(advice),
            Self::Status { .. } => None,
        }
    }
}

fn looks_like_internal_id(token: &str) -> bool {
    !token.is_empty()
        && token.contains('_')
        && token
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

fn humanize_id(id: &str) -> String {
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
                    first.to_ascii_uppercase().to_string() + &chars.as_str().to_ascii_lowercase()
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_encounter_risk(raw: &str, screen: &str, en: bool) -> String {
    if screen == "combat" {
        if let Some((head, rest)) = raw.split_once(" · ") {
            if looks_like_internal_id(head.trim()) {
                return format!("{} · {rest}", tr(en, "현재 전투 통계", "Fight stats"));
            }
        }
    }
    if let Some((head, rest)) = raw.split_once(" · ") {
        if let Some((tag, id)) = head.rsplit_once(' ') {
            if looks_like_internal_id(id) {
                return format!("{tag} {} · {rest}", humanize_id(id));
            }
        } else if looks_like_internal_id(head.trim()) {
            return format!("{} · {rest}", humanize_id(head.trim()));
        }
    }
    raw.to_owned()
}

fn live_metrics(state: &Value, en: bool) -> Vec<MetricChip> {
    let run = &state["run"];
    let mut metrics = Vec::new();
    let mut add = |label: &str, value: Option<i64>, color| {
        if let Some(value) = value {
            metrics.push(MetricChip {
                label: label.into(),
                value: value.to_string(),
                color,
            });
        }
    };
    match state["screen"].as_str() {
        Some("combat") => {
            let incoming = super::live::incoming_damage(state);
            let block = run["block"].as_i64();
            let damage_color = match (incoming, block) {
                (Some(d), Some(b)) if d > b => DANGER,
                (Some(_), Some(_)) => POSITIVE,
                _ => INK,
            };
            add(tr(en, "예고 피해", "INCOMING"), incoming, damage_color);
            add(tr(en, "방어도", "BLOCK"), block, INK);
            add(tr(en, "에너지", "ENERGY"), run["energy"].as_i64(), GOLD);
        }
        Some("shop") => add(tr(en, "골드", "GOLD"), run["gold"].as_i64(), GOLD),
        _ => {}
    }
    metrics
}

fn build_model(
    state: &Value,
    content: OverlayContent<'_>,
    detail: bool,
    comparison: bool,
    en: bool,
) -> OverlayModel {
    let screen = state["screen"].as_str().unwrap_or("");
    let screen_name = theme::screen_name(screen, en);
    let metrics = live_metrics(state, en);
    let mods = if cfg!(target_os = "macos") {
        "Opt+Shift+"
    } else {
        "Alt+Shift+"
    };
    let hide = tr(en, "숨기기", "Hide");
    let advice = match content {
        OverlayContent::Recommendation(advice) => advice,
        OverlayContent::Status { title, shortcut } => {
            return OverlayModel {
                tone: FrameTone::Iron,
                header: screen_name.into(),
                hero_title: title.into(),
                corner_tab: shortcut.unwrap_or_default().into(),
                metrics,
                bars: Vec::new(),
                candidates: Vec::new(),
                ledger: Vec::new(),
                footer: format!("{mods}G {hide}"),
            }
        }
    };
    let selected = advice.choice.as_deref();
    let options = state["options"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let selected_option = selected.and_then(|key| options.iter().find(|o| option_key(o) == key));
    let selected_insight = selected.and_then(|key| advice.insights.iter().find(|i| i.key == key));
    let skip_selected = selected_option.is_some_and(is_skip_option);
    let tone = if selected.is_some() {
        FrameTone::Gold
    } else {
        FrameTone::Iron
    };

    let corner_tab = if skip_selected {
        tr(en, "★ 넘기기", "★ Skip").to_owned()
    } else if selected.is_some() {
        match screen {
            "combat" => tr(en, "추천 플레이", "PLAY").to_owned(),
            "map" => tr(en, "★ 추천 경로", "★ Route").to_owned(),
            _ => tr(en, "★ AI 추천", "★ AI pick").to_owned(),
        }
    } else {
        tr(en, "비교", "COMPARE").to_owned()
    };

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
        if screen == "map" { map_entry_label(opt, en) } else { option_name(opt).to_owned() }
    } else if selected.is_some() {
        advice.title.clone()
    } else {
        tr(en, "뚜렷한 우위 없음", "No clear favorite").to_owned()
    };

    // Vertical color-bar evidence notes
    let mut bars = Vec::new();
    if let Some(plan) = &advice.combat_plan {
        for (i, text) in plan.lines().enumerate() {
            let color = if i == plan.next { GOLD } else { MUTED };
            bars.push(BarNote {
                color,
                text,
                text_color: color,
            });
        }
    }

    if let Some(ins) = selected_insight.filter(|i| detail || i.better_when.is_none()) {
        if !ins.drivers.is_empty() {
            bars.push(BarNote {
                color: POSITIVE,
                text: format!(
                    "{}: {}",
                    tr(en, "시너지", "Synergy"),
                    ins.drivers.join(", ")
                ),
                text_color: INK,
            });
        }
    }
    if let Some(meta) = &advice.meta {
        if let Some(arch) = &meta.archetype {
            bars.push(BarNote {
                color: GOLD,
                text: format!("{}: {arch}", tr(en, "유사 아키타입", "Archetype")),
                text_color: INK,
            });
        }
        if !meta.encounter_risks.is_empty() {
            bars.push(BarNote {
                color: DANGER,
                text: format_encounter_risk(&meta.encounter_risks[0], screen, en),
                text_color: INK,
            });
        }
        if detail && !meta.deck_suggestions.is_empty() {
            bars.push(BarNote {
                color: POSITIVE,
                text: format!(
                    "{}: {}",
                    tr(en, "유사 승리 덱 핵심", "Winning deck staples"),
                    meta.deck_suggestions
                        .iter()
                        .take(4)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                text_color: MUTED,
            });
        }
    }

    if !advice.detail.is_empty() {
        bars.push(BarNote {
            color: if selected.is_some() { GOLD_DIM } else { MUTED },
            text: advice.detail.clone(),
            text_color: MUTED,
        });
    }
    if let Some(route) = advice.recommended_route().filter(|_| screen == "map") {
        bars.push(BarNote { color: GOLD_DIM, text: route.name.clone(), text_color: INK });
    }

    if let Some(meta) = &advice.meta {
        if meta.widened && !meta.requested_scope.is_empty() && !meta.applied_scope.is_empty() {
            bars.push(BarNote {
                color: CAUTION,
                text: if en {
                    format!(
                        "Scope widened: {} -> {}",
                        meta.requested_scope, meta.applied_scope
                    )
                } else {
                    format!(
                        "표본 부족으로 범위 확장: {} -> {}",
                        meta.requested_scope, meta.applied_scope
                    )
                },
                text_color: CAUTION,
            });
        } else if let Some(note) = &meta.status_note {
            bars.push(BarNote {
                color: CAUTION,
                text: note.clone(),
                text_color: CAUTION,
            });
        }
    }

    let mut candidates = Vec::new();
    if (detail || comparison) && screen != "combat" {
        for option in options {
            if option["enabled"] == false || option["playable"] == false {
                continue;
            }
            let key = option_key(option);
            let is_selected = selected == Some(key);
            let ins = advice.insights.iter().find(|i| i.key == key);
            let metrics = ins
                .map(|i| choice_metrics(i, screen, en))
                .unwrap_or_default();
            let direction = ins.and_then(|i| i.better_when.as_deref());
            if !is_selected && metrics.is_empty() && direction.is_none() && (!detail || ins.is_none()) {
                continue;
            }
            let mut facts = Vec::new();
            if let Some(ins) = ins.filter(|_| detail) {
                if let Some(wr) = ins.win_rate {
                    facts.push(format!("{} {wr:.1}%", super::style_kit::observed_win_label(ins, en)));
                }
                let counts = choice_sample(ins, screen, en);
                if !counts.is_empty() {
                    facts.push(counts);
                }
                if !ins.scope.is_empty() {
                    facts.push(ins.scope.clone());
                }
            }
            candidates.push(CandidateLine {
                selected: is_selected,
                name: if screen == "map" { map_entry_label(option, en) } else { option_name(option).to_owned() },
                metrics: if !detail && direction.is_some() { String::new() } else { metrics },
                facts: facts.join(" · "),
                reason: match (direction, ins) {
                    (Some(text), Some(i)) if detail => format!("{}\n{text}", i.summary),
                    (Some(text), _) => text.to_owned(),
                    (_, Some(i)) if detail => i.summary.clone(),
                    _ => String::new(),
                },
            });
        }
    }

    if detail && candidates.is_empty() {
        for (name, reason) in &advice.options {
            candidates.push(CandidateLine {
                selected: false,
                name: name.clone(),
                metrics: String::new(),
                facts: String::new(),
                reason: reason.clone(),
            });
        }
    }

    let mut ledger = Vec::new();
    if detail {
        if let Some(meta) = &advice.meta {
            ledger.push(LedgerEntry {
                label: "SOURCE",
                value: meta.source.clone(),
                color: INK,
            });
            if !meta.applied_scope.is_empty() {
                ledger.push(LedgerEntry {
                    label: "FILTER",
                    value: meta.applied_scope.clone(),
                    color: if meta.widened { CAUTION } else { INK },
                });
            }
        } else {
            ledger.push(LedgerEntry {
                label: "SOURCE",
                value: advice.source.clone(),
                color: INK,
            });
        }
    }

    if detail && advice.insights.iter().any(|i| i.lift.is_some()) {
        ledger.push(LedgerEntry {
            label: tr(en, "승률 차이", "Win Δ"),
            value: tr(
                en,
                "관측 승률 − 기대 승률",
                "Observed minus expected win rate",
            )
            .into(),
            color: MUTED,
        });
    }

    let footer = format!(
        "{mods}D {}  ·  {mods}G {hide}",
        if detail {
            tr(en, "간략히", "Compact")
        } else {
            tr(en, "상세", "Details")
        },
    );
    OverlayModel {
        tone,
        corner_tab,
        header,
        hero_title,
        metrics,
        bars,
        candidates,
        ledger,
        footer,
    }
}

/// Computes the panel rectangle anchored cleanly to the chosen corner.
/// Bottom-anchored panels grow upward from the bottom safe baseline so long lines never clip or jump.
pub fn compute_panel_rect(
    screen: Rect,
    panel_width: f32,
    measured_height: f32,
    position: &str,
    game_screen: &str,
) -> Rect {
    let top_hud = (screen.height() * 0.085).clamp(48.0, 96.0);
    // Keep combat panel cleanly above the bottom-left Draw Pile + Energy Orb HUD.
    let combat_bottom_clearance = (screen.height() * 0.255).clamp(150.0, 265.0);
    let bottom_inset =
        if game_screen == "combat" && matches!(position, "bottom-left" | "left" | "bottom") {
            combat_bottom_clearance
        } else {
            PANEL_MARGIN
        };

    let avail_w = (screen.width() - PANEL_MARGIN * 2.0).max(160.0);
    let width = panel_width.min(avail_w);
    let avail_h = (screen.height() - top_hud - bottom_inset).max(110.0);
    let height = measured_height.min(avail_h);

    let (x, y) = match position {
        "bottom-right" | "right" => (
            screen.right() - PANEL_MARGIN - width,
            screen.bottom() - bottom_inset - height,
        ),
        "top-left" => (screen.left() + PANEL_MARGIN, screen.top() + top_hud),
        "top-right" => (
            screen.right() - PANEL_MARGIN - width,
            screen.top() + top_hud,
        ),
        _ => (
            // Default: bottom-left, growing upward
            screen.left() + PANEL_MARGIN,
            screen.bottom() - bottom_inset - height,
        ),
    };

    Rect::from_min_size(pos2(x, y), vec2(width, height))
}

struct MeasuredPanel {
    width: f32,
    height: f32,
    header_galley: Arc<Galley>,
    title_galley: Arc<Galley>,
    bar_galleys: Vec<(Color32, Arc<Galley>, Color32)>,
    candidate_galleys: Vec<Arc<Galley>>,
    row_offsets: Vec<f32>,
    footer_galley: Arc<Galley>,
    art_side: f32,
}

fn measure_panel(
    painter: &egui::Painter,
    model: &OverlayModel,
    screen: Rect,
    font_size: f32,
    detail: bool,
    has_art: bool,
) -> MeasuredPanel {
    let effective_font = (font_size + 1.5).clamp(13.5, 25.0);
    let font_boost = ((effective_font - 15.0).max(0.0)) * 9.0;
    let wide = detail || !model.candidates.is_empty();
    let base_w = if wide {
        (screen.width() * 0.34).clamp(355.0, 455.0) + font_boost
    } else {
        (screen.width() * 0.28).clamp(305.0, 385.0) + font_boost * 0.75
    };
    let max_w = (screen.width() * if wide { 0.46 } else { 0.40 }).max(250.0);
    let width = base_w
        .min(max_w)
        .min((screen.width() - PANEL_MARGIN * 2.0).max(180.0));
    let inner_w = (width - PANEL_PAD_X * 2.0).max(120.0);

    let small_font = (effective_font - 2.0).clamp(12.0, 17.5);
    let body_font = effective_font.clamp(13.5, 23.0);
    let title_font = (effective_font + 3.5).clamp(17.0, 28.0);
    let footer_font = (effective_font - 2.5).clamp(11.5, 15.5);

    // Reserve room on the top-right for the angled corner tab
    let tab_reserve = (width * 0.34).clamp(90.0, 136.0);
    let header_galley = painter.layout(
        model.header.clone(),
        bold_font(small_font),
        GOLD,
        (inner_w - tab_reserve).max(70.0),
    );

    let art_side = if has_art {
        (effective_font * 2.6).clamp(38.0, 50.0)
    } else {
        0.0
    };
    let title_w = if has_art {
        (inner_w - art_side - 10.0).max(80.0)
    } else {
        inner_w
    };
    let title_galley = painter.layout(
        model.hero_title.clone(),
        bold_font(title_font),
        INK,
        title_w,
    );

    let bar_galleys: Vec<_> = model
        .bars
        .iter()
        .map(|b| {
            let g = measure_bar_note(painter, inner_w, &b.text, body_font);
            (b.color, g, b.text_color)
        })
        .collect();

    let candidate_galleys: Vec<_> = model
        .candidates
        .iter()
        .map(|cand| {
            let mut row = egui::text::LayoutJob::default();
            row.wrap.max_width = inner_w;
            let color = if cand.selected { GOLD } else { INK };
            let mut add = |text: &str, font_id, color| {
                row.append(
                    text,
                    0.0,
                    egui::TextFormat {
                        font_id,
                        color,
                        ..Default::default()
                    },
                )
            };
            if cand.selected {
                add("★ ", bold_font(body_font), color);
            }
            add(&cand.name, bold_font(body_font), color);
            if !cand.metrics.is_empty() {
                add("   ", bold_font(small_font), INK);
                add(&cand.metrics, bold_font(small_font), INK);
            }
            for note in [&cand.facts, &cand.reason] {
                if !note.is_empty() {
                    add("\n", FontId::proportional(small_font), MUTED);
                    add(note, FontId::proportional(small_font), MUTED);
                }
            }
            painter.layout_job(row)
        })
        .collect();

    let footer_galley = painter.layout(
        model.footer.clone(),
        FontId::proportional(footer_font),
        DIM,
        inner_w,
    );

    // Sum exact vertical height
    let mut h = PANEL_PAD_TOP;
    h += header_galley.size().y.max(16.0) + 6.0;
    h += title_galley.size().y.max(art_side) + 8.0;

    let body_start = h;
    let mut row_offsets = Vec::new();
    if !model.metrics.is_empty() {
        // Divider + metric row
        h += 7.0 + (small_font + 4.0) + 8.0;
    }
    if !bar_galleys.is_empty() {
        for (_, g, _) in &bar_galleys {
            row_offsets.push(h - body_start);
            h += g.size().y.max(14.0) + 5.0;
        }
    }
    if !candidate_galleys.is_empty() {
        h += 8.0; // divider
        for row in &candidate_galleys {
            row_offsets.push(h - body_start);
            h += row.size().y + 6.0;
        }
    }
    if !model.ledger.is_empty() {
        h += 6.0;
        for entry in &model.ledger {
            row_offsets.push(h - body_start);
            let font = FontId::proportional(small_font);
            let label = painter.layout_no_wrap(entry.label.to_owned(), font.clone(), DIM);
            let value = painter.layout(
                entry.value.clone(),
                font,
                entry.color,
                (inner_w - label.size().x - 16.0).max(40.0),
            );
            h += label.size().y.max(value.size().y) + 3.0;
        }
    }
    h += 6.0 + footer_galley.size().y + PANEL_PAD_BOTTOM;

    MeasuredPanel {
        width,
        height: h,
        header_galley,
        title_galley,
        bar_galleys,
        candidate_galleys,
        row_offsets,
        footer_galley,
        art_side,
    }
}

#[derive(Default)]
pub struct OverlayPages {
    index: usize,
    count: usize,
    detail: bool,
}

impl OverlayPages {
    pub fn advance(&mut self, detail: &mut bool) {
        if self.detail == *detail && self.index + 1 < self.count {
            self.index += 1;
        } else {
            self.index = 0;
            *detail = !*detail;
        }
    }
}

/// Draws the overlay and returns the rendered panel `Rect` (for tests and diagnostics).
pub fn draw(
    ctx: &egui::Context,
    state: &Value,
    settings: &Settings,
    content: OverlayContent<'_>,
    detail: bool,
    selected_art: Option<&egui::TextureHandle>,
    pages: &mut OverlayPages,
) -> Option<Rect> {
    let rect = ctx.screen_rect();
    if rect.width() < 120.0 || rect.height() < 120.0 {
        return None;
    }
    let anchor_painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        "game-anchors".into(),
    ));
    let en = settings.language == "en";
    let screen = state["screen"].as_str().unwrap_or("");
    let font = settings.font_size.clamp(12.0, 24.0);
    let fg_painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        "guide-panel".into(),
    ));
    let measure = |model: &OverlayModel| {
        let measured = measure_panel(
            &fg_painter,
            model,
            rect,
            font,
            detail,
            selected_art.is_some(),
        );
        let panel = compute_panel_rect(
            rect,
            measured.width,
            measured.height,
            settings.normalized_position(),
            screen,
        );
        (measured, panel)
    };
    let mut model = build_model(state, content, detail, false, en);
    let (mut measured, mut panel_rect) = measure(&model);
    let badge_font = (rect.height() * 0.0175).clamp(12.0, 14.5);
    if screen == "map" {
        if let Some(route) = content.advice().and_then(Advice::recommended_route) {
            draw_map_route(&anchor_painter, &state["map"], route, rect);
        }
    }
    if let Some(advice) = content.advice().filter(|_| screen == "combat" || !detail) {
        let anchored = if screen == "reward" && advice.insights.iter().any(|i| i.better_when.is_some()) {
            draw_reward_captions(&anchor_painter, state, advice, rect, panel_rect, font).is_some()
        } else if let Some(badges) = option_badges(
            &anchor_painter,
            state,
            advice,
            rect,
            panel_rect,
            badge_font,
            en,
        ) {
            for badge in badges {
                paint_plaque_badge(
                    &anchor_painter,
                    badge.rect.center(),
                    &badge.label,
                    None,
                    badge.tone,
                    badge_font,
                );
            }
            true
        } else {
            false
        };
        if !anchored {
            model = build_model(state, content, detail, true, en);
            (measured, panel_rect) = measure(&model);
        }
        if screen == "combat" {
            draw_combat_target(&anchor_painter, state, advice, rect, badge_font, en);
        }
    }

    // Paint forged double-bevel STS2 panel (opaque basalt slate so Windows LWA_COLORKEY stays crisp)
    let effective_font = (font + 1.5).clamp(13.5, 25.0);
    paint_bevel_panel(&fg_painter, panel_rect, model.tone, SURFACE_ALT, true);
    if !model.corner_tab.is_empty() {
        paint_corner_tab(
            &fg_painter,
            panel_rect,
            &model.corner_tab,
            model.tone,
            (effective_font - 2.0).clamp(12.0, 15.5),
        );
    }

    // Clip content strictly to interior only as a last-resort guard on ultra-small windows.
    let p = fg_painter.with_clip_rect(panel_rect.shrink(4.0));
    let left = panel_rect.left() + PANEL_PAD_X;
    let right = panel_rect.right() - PANEL_PAD_X;
    let small_font = (effective_font - 2.0).clamp(12.0, 17.5);
    let mut y = panel_rect.top() + PANEL_PAD_TOP;
    let header_h = measured.header_galley.size().y.max(16.0);
    p.galley(pos2(left, y), measured.header_galley, GOLD);
    y += header_h + 6.0;

    // Hero title + optional art thumbnail
    let mut title_x = left;
    if let Some(texture) = selected_art {
        let side = measured.art_side;
        let art_rect = Rect::from_min_size(pos2(left, y), vec2(side, side));
        p.image(
            texture.id(),
            art_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        p.rect_stroke(
            art_rect,
            2.0,
            Stroke::new(1.2_f32, model.tone.outer_stroke()),
            egui::StrokeKind::Outside,
        );
        title_x += side + 10.0;
    }
    let title_h = measured.title_galley.size().y;
    let title_y = if measured.art_side > title_h {
        y + (measured.art_side - title_h) * 0.5
    } else {
        y
    };
    p.galley(pos2(title_x, title_y), measured.title_galley, INK);
    y += title_h.max(measured.art_side) + 8.0;

    // Keep the title and shortcuts visible even when a shop has more rows than fit.
    let footer_y = panel_rect.bottom() - PANEL_PAD_BOTTOM - measured.footer_galley.size().y;
    let viewport = Rect::from_min_max(pos2(left, y), pos2(right, (footer_y - 6.0).max(y + 1.0)));
    let overflow = (measured.height - panel_rect.height()).max(0.0);
    let mut offsets = vec![0.0];
    let mut start = 0.0;
    while start + 0.5 < overflow {
        let end = start + viewport.height();
        start = measured
            .row_offsets
            .iter()
            .copied()
            .rev()
            .find(|&v| v > start + 1.0 && v <= end)
            .unwrap_or(end);
        offsets.push(start);
    }
    pages.count = offsets.len();
    if pages.detail != detail {
        pages.index = 0;
    }
    pages.detail = detail;
    pages.index = pages.index.min(pages.count - 1);
    let offset = offsets[pages.index];
    let mut clip = viewport;
    if let Some(next) = offsets.get(pages.index + 1) {
        clip.max.y = clip.min.y + next - offset;
    }
    let panel_painter = p;
    let p = panel_painter.with_clip_rect(clip);
    y -= offset;

    // Typographic metrics row above thin divider (no pills)
    if !model.metrics.is_empty() {
        paint_divider(&p, left, right, y, model.tone);
        y += 7.0;
        let mut mx = left;
        let metric_lbl_font = FontId::proportional(small_font);
        let metric_val_font = bold_font(small_font + 0.5);
        for (idx, chip) in model.metrics.iter().enumerate() {
            if idx > 0 {
                let div_x = mx + 5.0;
                p.line_segment(
                    [pos2(div_x, y + 1.5), pos2(div_x, y + small_font + 1.0)],
                    Stroke::new(1.0_f32, DIM),
                );
                mx += 11.0;
            }
            let lbl_g = p.layout_no_wrap(chip.label.clone(), metric_lbl_font.clone(), MUTED);
            let lbl_w = lbl_g.size().x;
            p.galley(pos2(mx, y), lbl_g, MUTED);
            mx += lbl_w + 5.0;

            let val_g = p.layout_no_wrap(chip.value.clone(), metric_val_font.clone(), chip.color);
            let val_w = val_g.size().x;
            p.galley(pos2(mx, y - 0.5), val_g, chip.color);
            mx += val_w + 4.0;
        }
        y += (small_font + 4.0) + 8.0;
    }

    // Vertical color-bar evidence/synergy notes
    for (bar_color, galley, text_color) in measured.bar_galleys {
        let used = paint_bar_note(&p, left, y, bar_color, galley, text_color);
        y += used + 5.0;
    }

    // Keep the comparison in game order.
    if !measured.candidate_galleys.is_empty() {
        y += 2.0;
        paint_divider(&p, left, right, y, FrameTone::Iron);
        y += 6.0;
        for row in measured.candidate_galleys {
            let height = row.size().y;
            p.galley(pos2(left, y), row, INK);
            y += height + 6.0;
        }
    }

    // Detail mode: leader-line ledger table
    if !model.ledger.is_empty() {
        paint_divider(&p, left, right, y, FrameTone::Iron);
        y += 6.0;
        for entry in &model.ledger {
            let row_h = paint_ledger_row(
                &p,
                left,
                right,
                y,
                entry.label,
                &entry.value,
                entry.color,
                small_font,
            );
            y += row_h + 3.0;
        }
    }

    let footer = if pages.count > 1 {
        let next = if pages.index + 1 < pages.count {
            tr(en, "다음", "Next")
        } else if detail {
            tr(en, "간략히", "Compact")
        } else {
            tr(en, "상세", "Details")
        };
        let mods = if cfg!(target_os = "macos") {
            "Opt+Shift+"
        } else {
            "Alt+Shift+"
        };
        panel_painter.layout(
            format!(
                "{}/{}  ·  {mods}D {next}  ·  {mods}G {}",
                pages.index + 1,
                pages.count,
                tr(en, "숨기기", "Hide")
            ),
            FontId::proportional((effective_font - 2.5).clamp(11.5, 15.5)),
            DIM,
            right - left,
        )
    } else {
        measured.footer_galley
    };
    panel_painter.galley(pos2(left, footer_y), footer, DIM);

    Some(panel_rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coach::CodexMeta;
    use egui::epaint::Shape;
    use serde_json::json;

    #[test]
    fn map_overlay_tracks_the_full_chosen_route_across_scroll_and_detail_modes() {
        let mut state = json!({"screen":"map","options":[
            {"key":"1,2","mapKind":"Monster","col":1,"row":2,"x":0.5,"y":0.6}
        ],"map":{"current":{"col":1,"row":1},"nodes":[
            {"col":1,"row":1,"x":0.5,"y":0.8}, {"col":1,"row":2,"x":0.5,"y":0.6},
            {"col":1,"row":3,"x":0.5,"y":0.4}, {"col":1,"row":4,"x":0.5,"y":0.2},
            {"col":2,"row":3,"x":0.7,"y":0.4}]}});
        let mut advice = Advice {
            choice: Some("1,2".into()),
            detail: "Recover before the boss.".into(),
            routes: vec![Route {
                option_key: "1,2".into(),
                name: "Fight → Rest → Boss".into(),
                nodes: vec![(1, 2), (1, 3), (1, 4)],
            }],
            ..Default::default()
        };
        let render = |state: &Value, advice: &Advice, detail| {
            let ctx = egui::Context::default();
            super::super::theme::setup(&ctx);
            let bounds = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
            let input = egui::RawInput {
                screen_rect: Some(bounds),
                ..Default::default()
            };
            let mut settings = Settings::default();
            settings.language = "en".into();
            let out = ctx.run(input, |ctx| {
                draw(
                    ctx,
                    state,
                    &settings,
                    OverlayContent::Recommendation(advice),
                    detail,
                    None,
                    &mut OverlayPages::default(),
                );
            });
            let mut edges = Vec::new();
            let mut rings = Vec::new();
            let mut texts = Vec::new();
            for shape in out.shapes {
                match shape.shape {
                    Shape::LineSegment { points, stroke }
                        if stroke.color == GOLD && points[0].x == 500.0 && points[1].x == 500.0 =>
                    {
                        edges.push(points)
                    }
                    Shape::Circle(c) if c.stroke.color == GOLD && c.center.x == 500.0 => {
                        rings.push(c.center)
                    }
                    Shape::Text(t) => texts.push(t.galley.job.text.clone()),
                    _ => {}
                }
            }
            (edges, rings, texts)
        };
        let (edges, rings, texts) = render(&state, &advice, false);
        assert_eq!(edges.len(), 3);
        assert_eq!(rings.len(), 1);
        assert!((rings[0].y - 480.0).abs() < 0.001);
        assert!(texts.iter().any(|s| s == "Fight → Rest → Boss"));
        for node in state["map"]["nodes"].as_array_mut().unwrap() {
            node["y"] = json!(node["y"].as_f64().unwrap() + 0.1);
        }
        let (shifted, rings, _) = render(&state, &advice, true);
        assert_eq!(shifted.len(), edges.len());
        for (after, before) in shifted.iter().zip(edges) {
            assert!((after[0].y - before[0].y - 80.0).abs() < 0.001);
        }
        assert!((rings[0].y - 560.0).abs() < 0.001);
        state["map"]["nodes"][2]["x"] = Value::Null;
        assert_eq!(render(&state, &advice, true).0.len(), 1);
        advice.choice = None;
        assert!(render(&state, &advice, false).0.is_empty());
    }

    fn reward_state() -> Value {
        serde_json::json!({
            "screen": "reward",
            "run": {"character": "IRONCLAD", "act": 1, "floor": 4, "hp": 75, "gold": 134},
            "options": [
                {"id": "BODY_SLAM", "kind": "card", "name": "몸통 박치기", "enabled": true, "x": 0.33, "y": 0.57, "width": 0.12, "height": 0.31, "key": "reward:0:BODY_SLAM"},
                {"id": "SPITE", "kind": "card", "name": "악의", "enabled": true, "x": 0.50, "y": 0.57, "width": 0.12, "height": 0.31, "key": "reward:1:SPITE"},
                {"id": "IRON_WAVE", "kind": "card", "name": "철의 파동", "enabled": true, "x": 0.67, "y": 0.57, "width": 0.12, "height": 0.31, "key": "reward:2:IRON_WAVE"},
                {"id": "SKIP", "kind": "skip", "name": "넘기기", "enabled": true, "x": 0.50, "y": 0.85, "width": 0.14, "height": 0.07, "key": "reward:3:SKIP"},
            ]
        })
    }

    fn rich_advice(detail_text: &str) -> Advice {
        Advice {
            id: "test-reward".into(),
            combat_plan: None,
            title: "카드 보상".into(),
            detail: detail_text.into(),
            source: "Spire Codex · Pick Coach".into(),
            options: vec![
                ("철의 파동".into(), "방어와 공격을 함께 보강합니다.".into()),
                (
                    "몸통 박치기".into(),
                    "방어도 시너지가 있을 때 강합니다.".into(),
                ),
            ],
            choice: Some("reward:2:IRON_WAVE".into()),
            routes: vec![],
            insights: vec![
                OptionInsight {
                    key: "reward:2:IRON_WAVE".into(),
                    id: "IRON_WAVE".into(),
                    name: "철의 파동".into(),
                    rank: Some(1),
                    win_rate: Some(58.4),
                    pick_or_buy_rate: Some(62.0),
                    coach_score: Some(81.5),
                    sample: Some(1840),
                    drivers: vec!["금강저".into(), "발화".into()],
                    summary: "1막 초반 공수 균형을 가장 안정적으로 보강합니다.".into(),
                    ..Default::default()
                },
                OptionInsight {
                    key: "reward:0:BODY_SLAM".into(),
                    id: "BODY_SLAM".into(),
                    name: "몸통 박치기".into(),
                    rank: Some(2),
                    win_rate: Some(51.2),
                    pick_or_buy_rate: Some(38.0),
                    sample: Some(1840),
                    summary: "방어도 카드가 더 모여야 효율이 올라갑니다.".into(),
                    ..Default::default()
                },
                OptionInsight {
                    key: "reward:3:SKIP".into(),
                    id: "SKIP".into(),
                    name: "넘기기".into(),
                    rank: Some(3),
                    win_rate: Some(49.0),
                    pick_or_buy_rate: Some(12.0),
                    sample: Some(1840),
                    ..Default::default()
                },
            ],
            meta: Some(CodexMeta {
                source: "Spire Codex · Pick Coach".into(),
                requested_scope: "solo:v0.111.1".into(),
                applied_scope: "solo".into(),
                widened: true,
                sample_note: "n=1840".into(),
                archetype: Some("Strength".into()),
                ..Default::default()
            }),
        }
    }

    fn run_overlay(
        screen_size: Vec2,
        state: &Value,
        settings: &Settings,
        advice: &Advice,
        detail: bool,
    ) -> (Option<Rect>, Vec<(String, Rect)>) {
        render_page(
            screen_size,
            state,
            settings,
            advice,
            detail,
            &mut OverlayPages::default(),
        )
    }

    fn render_page(
        screen_size: Vec2,
        state: &Value,
        settings: &Settings,
        advice: &Advice,
        detail: bool,
        pages: &mut OverlayPages,
    ) -> (Option<Rect>, Vec<(String, Rect)>) {
        render_live_page(
            screen_size,
            state,
            settings,
            Some(advice),
            &LiveState::Idle,
            detail,
            pages,
        )
    }

    fn render_live_page(
        screen_size: Vec2,
        state: &Value,
        settings: &Settings,
        advice: Option<&Advice>,
        live: &LiveState,
        detail: bool,
        pages: &mut OverlayPages,
    ) -> (Option<Rect>, Vec<(String, Rect)>) {
        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen_size)),
            ..Default::default()
        };
        let mut panel = None;
        let out = ctx.run(input, |ctx| {
            assert!(ctx.fonts(|f| f.has_glyphs(
                &FontId::proportional(14.0),
                "경기천년바탕 추천 승률 58.4% #1 PICK ·"
            )));
            panel = OverlayContent::for_scene(state, live, advice, settings.language == "en")
                .and_then(|content| draw(ctx, state, settings, content, detail, None, pages));
        });
        let texts = out
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => {
                    let rect = Rect::from_min_size(t.pos, t.galley.size());
                    s.clip_rect
                        .intersects(rect)
                        .then(|| (t.galley.job.text.clone(), rect))
                }
                _ => None,
            })
            .collect();
        (panel, texts)
    }

    #[test]
    fn combat_overlay_shows_live_facts_before_and_during_the_request() {
        let mut state = json!({
            "screen":"combat", "run":{"energy":3,"block":5},
            "enemies":[{"id":"slug","damage":6,"hits":2,"hp":10,"x":0.65,"y":0.45}],
            "options":[{"key":"hit","name":"타격","x":0.5,"y":0.8}]
        });
        let settings = Settings::default();
        let mut pages = OverlayPages::default();
        let mut render = |state: &Value, live: &LiveState, advice: Option<&Advice>| {
            let (panel, texts) = render_live_page(
                vec2(1280., 720.),
                state,
                &settings,
                advice,
                live,
                false,
                &mut pages,
            );
            (
                panel.expect("live combat panel"),
                texts.into_iter().map(|(s, _)| s).collect::<Vec<_>>(),
            )
        };
        let (ready_panel, ready) = render(&state, &LiveState::CombatReady, None);
        let shortcut = if cfg!(target_os = "macos") {
            "Opt+Shift+R"
        } else {
            "Alt+Shift+R"
        };
        for label in [
            "연계 요청",
            shortcut,
            "예고 피해",
            "12",
            "방어도",
            "5",
            "에너지",
            "3",
        ] {
            assert!(ready.iter().any(|s| s == label), "{label}");
        }
        state["run"]["energy"] = json!(2);
        state["run"]["block"] = json!(8);
        let (waiting_panel, waiting) = render(&state, &LiveState::Waiting, None);
        assert_eq!(ready_panel, waiting_panel);
        for label in ["AI 생각 중…", "12", "8", "2"] {
            assert!(waiting.iter().any(|s| s == label), "{label}");
        }
        for label in [
            "뚜렷한 우위 없음",
            "추천 플레이",
            "목표",
            shortcut,
            "5",
            "3",
        ] {
            assert!(!waiting.iter().any(|s| s == label), "{label}");
        }
        let advice = Advice {
            choice: Some("hit".into()),
            insights: vec![OptionInsight {
                key: "hit".into(),
                target_id: Some("slug".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let (panel, done) = render(&state, &LiveState::Idle, Some(&advice));
        assert_eq!(panel.left_bottom(), waiting_panel.left_bottom());
        for label in ["타격", "추천 플레이", "목표", "12", "8", "2"] {
            assert!(done.iter().any(|s| s == label), "{label}");
        }
        assert!(!done.iter().any(|s| s == "AI 생각 중…"));
    }

    #[test]
    fn automatic_reward_overlay_distinguishes_waiting_from_an_idle_screen() {
        let settings = Settings {
            language: "en".into(),
            ..Default::default()
        };
        let state = reward_state();
        let render = |live: &LiveState| {
            render_live_page(
                vec2(960., 540.),
                &state,
                &settings,
                None,
                live,
                true,
                &mut OverlayPages::default(),
            )
        };
        assert!(render(&LiveState::Idle).0.is_none());
        let (panel, texts) = render(&LiveState::Waiting);
        assert!(panel.is_some());
        assert!(texts.iter().any(|(s, _)| s == "AI is thinking…"));
        assert!(!texts
            .iter()
            .any(|(s, _)| s.contains("AI pick") || s == "No clear favorite"));
        let (_, failed) = render(&LiveState::Failed("HTTP 429".into()));
        assert!(failed.iter().any(|(s, _)| s == "AI request failed"));
        assert!(!failed.iter().any(|(s, _)| s == "AI is thinking…"));
    }

    #[test]
    fn bottom_left_panel_grows_upward_without_clipping_long_text() {
        let state = reward_state();
        let settings = Settings::default();
        assert_eq!(settings.normalized_position(), "bottom-left");

        let short_advice = rich_advice("추천 · 철의 파동 · 짧은 요약");
        let long_detail = "추천 · 철의 파동 · ".to_owned()
            + &"아주 긴 한국어 추천 근거 문장이 여러 줄로 자연스럽게 줄바꿈되어도 패널 높이가 위로 늘어나야 하며 한 글자도 잘리지 않아야 합니다. ".repeat(5);
        let long_advice = rich_advice(&long_detail);

        let screen = vec2(1280.0, 720.0);
        let (compact_rect, _) = run_overlay(screen, &state, &settings, &short_advice, false);
        let (detail_rect, texts) = run_overlay(screen, &state, &settings, &long_advice, true);

        let compact = compact_rect.expect("compact panel rendered");
        let detail = detail_rect.expect("detail panel rendered");

        // Anchored at bottom-left: bottom baseline stays pinned while top rises upward!
        assert!((compact.left() - PANEL_MARGIN).abs() < 1.0);
        assert!((detail.left() - PANEL_MARGIN).abs() < 1.0);
        assert!((compact.bottom() - (screen.y - PANEL_MARGIN)).abs() < 1.0);
        assert!((detail.bottom() - (screen.y - PANEL_MARGIN)).abs() < 1.0);
        assert!(detail.height() > compact.height() + 80.0);
        assert!(detail.top() < compact.top());
        // Never overlaps the top HUD bar
        assert!(detail.top() >= 48.0);

        // Verify the footer and long text are both rendered completely inside the panel rect
        let footer = texts
            .iter()
            .find(|(t, _)| t.contains("간략히"))
            .expect("footer text rendered");
        assert!(footer.1.bottom() <= detail.bottom() - 4.0);
        assert!(texts.iter().any(|(t, _)| t.contains("58.4%")));
        assert!(texts.iter().any(|(t, _)| t.contains("SOURCE")));
    }

    #[test]
    fn ancient_relic_badge_identifies_offer_population_and_sample() {
        let state = json!({"screen":"ancient","options":[{"key":"pearl","x":0.8,"y":0.3,"name":"황금 진주"}]});
        let advice = Advice {
            insights: vec![OptionInsight {
                key: "pearl".into(),
                free_relic_offer: true,
                pick_or_buy_rate: Some(50.0),
                taken: Some(2),
                sample: Some(4),
                win_rate: Some(19.0),
                lift: Some(-4.7),
                ..Default::default()
            }],
            ..Default::default()
        };
        let settings = Settings::default();
        let (_, badges) = run_overlay(vec2(1280., 720.), &state, &settings, &advice, false);
        assert!(badges
            .iter()
            .any(|(s, _)| s.contains("무료 유물 선택률 50% (2/4)")));
        let (_, details) = run_overlay(vec2(1280., 720.), &state, &settings, &advice, true);
        assert!(details.iter().any(
            |(s, _)| s.contains("무료 유물 제시 4회") && s.contains("유물 획득 런 승률 19.0%")
        ));
    }

    #[test]
    fn event_shows_all_four_choices_when_model_abstains() {
        let mut state = json!({"screen":"event", "options":[]});
        let mut advice = Advice::default();
        for (i, (rate, lift)) in [
            (Some(0.), Some(0.)),
            (Some(37.), Some(-2.4)),
            (None, Some(1.5)),
            (Some(63.), None),
        ]
        .into_iter()
        .enumerate()
        {
            let key = format!("option-{i}");
            state["options"].as_array_mut().unwrap().push(json!({
                "key":key,"name":key,"x":0.77,"y":0.24 + i as f32 * 0.15,"width":0.3,"height":0.07
            }));
            advice.insights.push(OptionInsight {
                key: key.clone(),
                name: key,
                pick_or_buy_rate: rate,
                lift,
                ..Default::default()
            });
        }
        let (_, texts) = run_overlay(
            vec2(1280., 720.),
            &state,
            &Settings::default(),
            &advice,
            false,
        );
        for wanted in [
            "선택률 0%",
            "승률 차이 0.0%p",
            "선택률 37%",
            "승률 차이 -2.4%p",
            "승률 차이 +1.5%p",
            "선택률 63%",
        ] {
            assert!(texts.iter().any(|(t, _)| t.contains(wanted)), "{wanted}");
        }
        assert!(!texts.iter().any(|(t, _)| t.contains('★')));
    }

    #[test]
    fn crowded_shop_compares_in_game_order_and_details_page_through_every_item() {
        let mut state = json!({"screen":"shop", "options":[]});
        let mut advice = Advice {
            choice: Some("item-3".into()),
            source: "Test model".into(),
            detail: "Buy Lasting Shield to keep block.".into(),
            meta: Some(CodexMeta {
                source: "Spire Codex".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        for i in 0..14 {
            let key = format!("item-{i}");
            let name = format!("Shelf item {i:02}");
            state["options"].as_array_mut().unwrap().push(json!({
                "key":key, "name":name, "enabled":i != 13, "x":0.6 + i as f32 * 0.013, "y":0.45
            }));
            advice.insights.push(OptionInsight {
                key,
                name,
                pick_or_buy_rate: Some(7.2),
                lift: Some(-2.5),
                win_rate: Some(42.6),
                sample: Some(1200),
                taken: Some(86),
                scope: "solo".into(),
                summary: "Consider your budget before the next rest site.".into(),
                ..Default::default()
            });
        }
        advice.insights.reverse();
        for language in ["en", "ko"] {
            let en = language == "en";
            let settings = Settings {
                language: language.into(),
                ..Default::default()
            };
            let size = vec2(960., 540.);
            let mut pages = OverlayPages::default();
            let mut detail = false;
            let mut seen: Vec<String> = Vec::new();
            let mut detailed = Vec::new();
            for _ in 0..40 {
                let (panel, texts) =
                    render_page(size, &state, &settings, &advice, detail, &mut pages);
                let panel = panel.unwrap();
                let mut last_bottom = 0.0;
                for (text, bounds) in texts
                    .iter()
                    .filter(|(t, _)| t.contains("Shelf item") && t.contains('%'))
                {
                    assert!(bounds.left() >= panel.left() && bounds.right() <= panel.right());
                    assert!(bounds.top() >= last_bottom);
                    last_bottom = bounds.bottom();
                    assert!(
                        text.contains(tr(en, "구매율", "Buy rate"))
                            && text.contains(tr(en, "승률 차이", "Win Δ"))
                    );
                    let name = text
                        .split("   ")
                        .next()
                        .unwrap()
                        .trim_start_matches("★ ")
                        .to_owned();
                    assert_eq!(text.starts_with('★'), name == "Shelf item 03");
                    let list = if detail {
                        assert!(text.contains(tr(en, "진열 1200회", "Stocked 1200")));
                        assert!(text.contains(tr(en, "구매 86회", "Bought 86")));
                        assert!(text.contains("42.6%") && text.contains("solo"));
                        &mut detailed
                    } else {
                        &mut seen
                    };
                    if !list.contains(&name) {
                        list.push(name);
                    }
                }
                let was_detail = detail;
                pages.advance(&mut detail);
                if was_detail && !detail {
                    break;
                }
            }
            let expected: Vec<_> = (0..13).map(|i| format!("Shelf item {i:02}")).collect();
            assert_eq!(seen, expected);
            assert_eq!(detailed, expected);
        }
    }

    #[test]
    fn reward_overlay_renders_hexagonal_plaques_above_cards_and_skip() {
        let state = reward_state();
        let settings = Settings::default();
        let advice = rich_advice("추천 · 철의 파동");
        let (_, texts) = run_overlay(vec2(1280.0, 720.0), &state, &settings, &advice, false);

        for metric in ["★ 선택률 62%", "선택률 38%", "선택률 12%"] {
            assert!(texts.iter().any(|(t, _)| t == metric), "{metric}");
        }
        assert!(!texts.iter().any(|(t, _)| t == "58%" || t == "#2"));
    }

    #[test]
    fn reward_conditions_remain_visible_with_no_pick_or_missing_anchors() {
        let mut state = reward_state();
        let size = vec2(1600.0, 900.0);
        let bounds = Rect::from_min_size(Pos2::ZERO, size);
        let options = state["options"].as_array().unwrap();
        let mut advice = Advice {
            detail: "Different directions are open.".into(),
            ..Default::default()
        };
        for option in options {
            advice.insights.push(OptionInsight {
                key: option_key(option).into(),
                better_when: Some(format!("Good when playing {}", option_name(option))),
                summary: format!("Current value for {}", option_name(option)),
                ..Default::default()
            });
        }
        let settings = Settings::default();
        let (panel, captions) = run_overlay(size, &state, &settings, &advice, false);
        let panel = panel.unwrap();
        assert!(!captions.iter().any(|(s, _)| s.contains('★')));
        for (i, insight) in advice.insights.iter().enumerate() {
            let (_, caption) = captions
                .iter()
                .find(|(s, _)| Some(s) == insight.better_when.as_ref())
                .unwrap();
            assert!(!panel.intersects(*caption) && bounds.contains_rect(*caption));
            assert!(
                (caption.center().x - option_rect(&options[i], bounds).unwrap().center().x).abs()
                    < 2.0
            );
            assert!(options
                .iter()
                .all(|o| !option_rect(o, bounds).unwrap().intersects(*caption)));
        }
        advice.choice = Some(option_key(&options[3]).into());
        state["options"][0].as_object_mut().unwrap().remove("x");
        let (panel, fallback) = run_overlay(size, &state, &settings, &advice, false);
        for insight in &advice.insights {
            let condition = insight.better_when.as_ref().unwrap();
            let row = fallback
                .iter()
                .find(|(s, _)| s.contains(condition))
                .unwrap();
            assert!(panel.unwrap().contains_rect(row.1));
            assert_eq!(
                row.0.starts_with('★'),
                advice.choice.as_ref() == Some(&insight.key)
            );
        }
        let (_, details) = run_overlay(size, &state, &settings, &advice, true);
        assert!(details
            .iter()
            .any(|(text, _)| text.contains(&advice.insights[0].summary)
                && text.contains(advice.insights[0].better_when.as_ref().unwrap())));
    }

    #[test]
    fn combat_overlay_clears_bottom_left_hud_while_keeping_left_anchor() {
        let reward = reward_state();
        let combat = serde_json::json!({
            "screen": "combat",
            "run": {"character": "IRONCLAD", "energy": 3, "block": 5},
            "enemies": [{"name": "Jaw Worm", "damage": 12, "hits": 1}],
            "options": [
                {"id": "DEFEND", "kind": "card", "name": "수비", "enabled": true, "x": 0.45, "y": 0.88, "width": 0.10, "height": 0.20, "key": "hand:0:DEFEND"}
            ]
        });
        let settings = Settings::default();
        let mut advice = rich_advice("예고 피해 12 · 방어도 5 · 수비 추천");
        advice.choice = Some("hand:0:DEFEND".into());
        advice.insights.clear();

        let screen = vec2(1280.0, 720.0);
        let (r_rect, _) = run_overlay(screen, &reward, &settings, &advice, false);
        let (c_rect, texts) = run_overlay(screen, &combat, &settings, &advice, false);

        let r_rect = r_rect.unwrap();
        let c_rect = c_rect.unwrap();
        assert!((c_rect.left() - PANEL_MARGIN).abs() < 1.0);
        // Combat panel stays lifted above the bottom-left draw pile / energy orb zone
        assert!(c_rect.bottom() < r_rect.bottom() - 90.0);
        assert!(texts.iter().any(|(t, _)| t == "예고 피해"));
        assert!(texts.iter().any(|(t, _)| t == "12"));
    }

    #[test]
    fn combat_overlay_marks_selected_copy_and_displays_encounter_once() {
        let combat = serde_json::json!({
            "screen": "combat",
            "run": {"character": "IRONCLAD", "energy": 3, "block": 0},
            "enemies": [
                {"id": "SLUDGE:1", "name": "시체 민달팽이", "hp": 25, "hittable": true, "damage": 3, "hits": 2, "intent": "Attack"},
                {"id": "SLUDGE:2", "name": "시체 민달팽이", "hp": 27, "hittable": true, "damage": 8, "hits": 1, "intent": "Attack"}
            ],
            "options": [
                {"id": "DEFEND_IRONCLAD", "modelId": "DEFEND_IRONCLAD", "kind": "card", "name": "수비", "cost": 1, "block": 5, "enabled": true, "playable": true, "x": 0.31, "y": 0.88, "width": 0.10, "height": 0.20, "key": "hand:0:DEFEND_IRONCLAD"},
                {"id": "DEFEND_IRONCLAD", "modelId": "DEFEND_IRONCLAD", "kind": "card", "name": "수비", "cost": 1, "block": 5, "enabled": true, "playable": true, "x": 0.59, "y": 0.88, "width": 0.10, "height": 0.20, "key": "hand:3:DEFEND_IRONCLAD"},
                {"id": "STRIKE_IRONCLAD", "modelId": "STRIKE_IRONCLAD", "kind": "card", "name": "타격", "cost": 1, "damage": 6, "target": "AnyEnemy", "targets": ["SLUDGE:1"], "enabled": true, "playable": true, "x": 0.68, "y": 0.88, "width": 0.10, "height": 0.20, "key": "hand:4:STRIKE_IRONCLAD"}
            ]
        });
        let mut advice = Advice {
            choice: Some("hand:0:DEFEND_IRONCLAD".into()),
            detail: "수비를 사용하세요".into(),
            ..Default::default()
        };

        let risk = "CORPSE_SLUGS_WEAK · 평균 피해 8.9 · 사망률 0.0% · 평균 턴 4.0T · n=229";
        advice.meta = Some(CodexMeta {
            source: "로컬 비교".into(),
            encounter_risks: vec![risk.into()],
            ..Default::default()
        });

        let settings = Settings::default();
        let screen = vec2(1280.0, 720.0);
        let (rect, texts) = run_overlay(screen, &combat, &settings, &advice, false);
        let rect = rect.expect("combat panel rendered");

        // Cleared well above the Energy Orb
        assert!(screen.y - rect.bottom() >= 150.0);
        // Raw internal encounter ID never shown; localized header shown once
        assert!(!texts.iter().any(|(t, _)| t.contains("CORPSE_SLUGS_WEAK")));
        assert_eq!(
            texts
                .iter()
                .filter(|(t, _)| t.contains("평균 피해 8.9"))
                .count(),
            1
        );
        // Incoming damage metric is shown once in header strip, not repeated in body bar
        assert_eq!(
            texts.iter().filter(|(t, _)| t.contains("예고 피해")).count(),
            1
        );
        assert!(texts.iter().any(|(t, _)| t == "수비"));
        assert!(texts.iter().any(|(t, _)| t == "추천 플레이"));
    }

    #[test]
    fn combat_overlay_marks_model_target_and_off_edge_card() {
        // Exact Screenshot #2 scenario: 5 HP Vulnerable enemy attacking for 12, player has Frail 1, 2x Defend + Strike.
        let lethal_combat = serde_json::json!({
            "screen": "combat",
            "run": {
                "character": "IRONCLAD",
                "energy": 3,
                "block": 0,
                "powers": [{"id": "FRAIL_POWER", "amount": 1}]
            },
            "enemies": [
                {"id": "SLUDGE:1", "name": "시체 민달팽이", "hp": 5, "maxHp": 25, "hittable": true, "damage": 12, "hits": 1, "intent": "Attack", "powers": [{"id": "VULNERABLE_POWER", "amount": 1}], "x": 0.67, "y": 0.62, "width": 0.12, "height": 0.16}
            ],
            "options": [
                {"id": "DEFEND_IRONCLAD", "modelId": "DEFEND_IRONCLAD", "kind": "card", "name": "수비", "cost": 1, "block": 5, "enabled": true, "playable": true, "x": 0.31, "y": 1.03, "width": 0.11, "height": 0.24, "key": "hand:0:DEFEND_IRONCLAD"},
                {"id": "STRIKE_IRONCLAD", "modelId": "STRIKE_IRONCLAD", "kind": "card", "name": "타격", "cost": 1, "damage": 6, "target": "AnyEnemy", "targets": ["SLUDGE:1"], "enabled": true, "playable": true, "x": 0.50, "y": 1.02, "width": 0.11, "height": 0.24, "key": "hand:2:STRIKE_IRONCLAD"}
            ]
        });
        let advice = Advice {
            choice: Some("hand:2:STRIKE_IRONCLAD".into()),
            detail: "전투 종료".into(),
            insights: vec![OptionInsight {
                key: "hand:2:STRIKE_IRONCLAD".into(),
                target_id: Some("SLUDGE:1".into()),
                ..Default::default()
            }],
            ..Default::default()
        };

        let settings = Settings::default();
        let (_, texts) = run_overlay(vec2(1280.0, 720.0), &lethal_combat, &settings, &advice, false);
        // Target enemy plaque ("목표" | "HP 5") AND off-edge card plaque ("추천 플레이") both rendered!
        assert!(texts.iter().any(|(t, _)| t == "목표"));
        assert!(texts.iter().any(|(t, _)| t == "HP 5"));
        assert!(texts.iter().any(|(t, _)| t == "추천 플레이"));
        assert!(texts.iter().any(|(t, _)| t.contains("전투 종료")));
    }

    #[test]
    fn combat_disambiguates_duplicate_enemy_names_with_hp_and_target_plaque() {
        // Exact Screenshot #1 scenario: two identical 시체 민달팽이 (25/25 vs 17/27)
        let combat = serde_json::json!({
            "screen": "combat",
            "run": {"character": "IRONCLAD", "energy": 1, "block": 10},
            "enemies": [
                {"id": "SLUDGE:1", "name": "시체 민달팽이", "hp": 25, "maxHp": 25, "hittable": true, "damage": 8, "hits": 1, "intent": "Attack", "x": 0.66, "y": 0.62, "width": 0.11, "height": 0.15},
                {"id": "SLUDGE:2", "name": "시체 민달팽이", "hp": 17, "maxHp": 27, "hittable": true, "intent": "Debuff", "x": 0.81, "y": 0.62, "width": 0.11, "height": 0.15}
            ],
            "options": [
                {"id": "STRIKE_IRONCLAD", "modelId": "STRIKE_IRONCLAD", "kind": "card", "name": "타격", "cost": 1, "damage": 6, "target": "AnyEnemy", "targets": ["SLUDGE:1", "SLUDGE:2"], "enabled": true, "playable": true, "x": 0.41, "y": 0.90, "width": 0.11, "height": 0.24, "key": "hand:0:STRIKE_IRONCLAD"}
            ]
        });
        let advice = Advice {
            choice: Some("hand:0:STRIKE_IRONCLAD".into()),
            detail: "시체 민달팽이 (17/27)".into(),
            insights: vec![OptionInsight {
                key: "hand:0:STRIKE_IRONCLAD".into(),
                target_id: Some("SLUDGE:2".into()),
                ..Default::default()
            }],
            ..Default::default()
        };

        let settings = Settings::default();
        let (_, texts) = run_overlay(vec2(1280.0, 720.0), &combat, &settings, &advice, false);
        assert!(texts.iter().any(|(t, _)| t.contains("시체 민달팽이 (17/27)")));
        assert!(texts.iter().any(|(t, _)| t == "목표"));
        assert!(texts.iter().any(|(t, _)| t == "HP 17"));
    }

    #[test]
    fn combat_plan_shows_the_sequence_and_marks_only_the_current_action_and_target() {
        let state = serde_json::json!({
            "screen":"combat","run":{"energy":2},
            "options":[
                {"key":"a","name":"Guard","x":0.3,"y":0.8},
                {"key":"b","name":"Hit","x":0.5,"y":0.8},
                {"key":"c","name":"Hit","x":0.7,"y":0.8}
            ],
            "enemies":[{"id":"enemy:1","hp":9,"x":0.6,"y":0.4},{"id":"enemy:2","hp":7,"x":0.8,"y":0.4}]
        });
        let advice: Advice = serde_json::from_value(serde_json::json!({
            "id":"test", "title":"Combat","source":"test model","detail":"Build block first.",
            "options":[], "choice":"b","combat_plan":{"next":1,"steps":[
                {"key":"a","target":"","label":"Guard"},
                {"key":"b","target":"enemy:2","label":"Hit → Slug #2"},
                {"key":"c","target":"enemy:1","label":"Hit → Slug #1"}
            ]}
        })).unwrap();
        let settings = Settings { language: "en".into(), ..Settings::default() };
        let (_, text) = run_overlay(vec2(1280., 720.), &state, &settings, &advice, false);
        for line in ["Hit → Slug #2", "✓ 1. Guard", "▸ 2. Hit → Slug #2", "3. Hit → Slug #1", "Build block first."] {
            assert!(text.iter().any(|(t, _)| t == line), "{line}");
        }
        assert_eq!(text.iter().filter(|(t, _)| t == "TARGET").count(), 1);
        assert!(text.iter().any(|(t, _)| t == "HP 7"));
        assert!(!text.iter().any(|(t, _)| t == "HP 9"));
    }

    #[test]
    fn legacy_position_settings_map_cleanly_to_corners() {
        let mut s = Settings::default();
        for (raw, expected) in [
            ("left", "bottom-left"),
            ("bottom", "bottom-left"),
            ("right", "bottom-right"),
            ("top-left", "top-left"),
            ("top-right", "top-right"),
        ] {
            s.position = raw.into();
            assert!(s.validate().is_ok());
            assert_eq!(s.normalized_position(), expected);
        }
    }
}
