use super::super::{
    art_cache::option_key,
    icons::{self, UiIcon},
    style_kit::{bevel_box, format_encounter_risk, section_box, ui_bar_note, ui_tab_button, FrameTone},
    theme::{bold_font, tr, CAUTION, DANGER, DIM, GOLD, GOLD_DIM, INK, MUTED, POSITIVE, SURFACE},
};
use crate::coach::{map_entry_label_in_context, Advice, Route};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Margin, RichText, Sense, Stroke, Ui,
};
use serde_json::Value;

fn paint_minimap(
    ui: &mut Ui,
    state: &Value,
    active_route: Option<&Route>,
    recommended: bool,
    en: bool,
    selected_route: &mut Option<String>,
) {
    let nodes = match state["map"]["nodes"].as_array() {
        Some(n) if !n.is_empty() => n,
        _ => return,
    };
    let mut min_col = i32::MAX;
    let mut max_col = i32::MIN;
    let mut min_row = i32::MAX;
    let mut max_row = i32::MIN;
    let mut coords: std::collections::HashMap<(i32, i32), &Value> = std::collections::HashMap::new();
    for node in nodes {
        let (Some(c), Some(r)) = (node["col"].as_i64(), node["row"].as_i64()) else {
            continue;
        };
        let (c, r) = (c as i32, r as i32);
        min_col = min_col.min(c);
        max_col = max_col.max(c);
        min_row = min_row.min(r);
        max_row = max_row.max(r);
        coords.insert((c, r), node);
    }
    if coords.is_empty() {
        return;
    }

    let current = state["map"]["current"]["col"]
        .as_i64()
        .zip(state["map"]["current"]["row"].as_i64())
        .map(|(c, r)| (c as i32, r as i32));
    let route_nodes: &[(i32, i32)] = active_route.map(|r| r.nodes.as_slice()).unwrap_or(&[]);
    let route_set: std::collections::HashSet<(i32, i32)> = route_nodes.iter().copied().collect();
    let uses_boots = active_route.is_some_and(|r| r.stats.uses_boots);
    let options = state["options"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let option_by_pos: std::collections::HashMap<(i32, i32), &str> = options
        .iter()
        .filter_map(|o| {
            let c = o["col"].as_i64()? as i32;
            let r = o["row"].as_i64()? as i32;
            Some(((c, r), option_key(o)))
        })
        .collect();

    let row_span = (max_row - min_row).max(1) as f32;
    let col_span = (max_col - min_col).max(1) as f32;
    let canvas_w = ui.available_width().clamp(260.0, 560.0);
    let canvas_h = (row_span * 22.0 + 44.0).clamp(160.0, 340.0);

    bevel_box(
        ui,
        FrameTone::Iron,
        Color32::from_rgb(16, 19, 25),
        false,
        Margin::symmetric(10, 10),
        None,
        |ui| {
            let (rect, resp) = ui.allocate_exact_size(vec2(canvas_w - 20.0, canvas_h), Sense::click());
            let pad_x = 26.0;
            let pad_y = 20.0;
            let inner = rect.shrink2(vec2(pad_x, pad_y));
            let to_pos = |c: i32, r: i32| -> egui::Pos2 {
                let nx = if max_col == min_col {
                    0.5
                } else {
                    (c - min_col) as f32 / col_span
                };
                // Higher rows (Boss) at the top, row 0 at the bottom.
                let ny = if max_row == min_row {
                    0.5
                } else {
                    1.0 - ((r - min_row) as f32 / row_span)
                };
                pos2(inner.left() + nx * inner.width(), inner.top() + ny * inner.height())
            };

            let p = ui.painter();
            // 1. Draw subtle background edges
            for (&(c, r), node) in &coords {
                let from = to_pos(c, r);
                if let Some(children) = node["children"].as_array() {
                    for ch in children {
                        if let Some(arr) = ch.as_array() {
                            if let (Some(cc), Some(cr)) = (
                                arr.first().and_then(Value::as_i64),
                                arr.get(1).and_then(Value::as_i64),
                            ) {
                                let target = (cc as i32, cr as i32);
                                if coords.contains_key(&target) {
                                    p.line_segment(
                                        [from, to_pos(target.0, target.1)],
                                        Stroke::new(1.0_f32, Color32::from_rgb(56, 63, 78)),
                                    );
                                }
                            }
                        }
                    }
                }
            }

            // 2. Draw highlighted active route edges
            let route_col = if recommended {
                GOLD
            } else {
                Color32::from_rgb(112, 196, 232)
            };
            if let (Some(cur), Some(&first)) = (current, route_nodes.first()) {
                if coords.contains_key(&cur) {
                    let a = to_pos(cur.0, cur.1);
                    let b = to_pos(first.0, first.1);
                    if uses_boots {
                        // Dashed line for Winged Boots jump
                        let steps = 8;
                        for s in (0..steps).step_by(2) {
                            let t0 = s as f32 / steps as f32;
                            let t1 = ((s + 1) as f32 / steps as f32).min(1.0);
                            p.line_segment([a.lerp(b, t0), a.lerp(b, t1)], Stroke::new(2.6_f32, route_col));
                        }
                    } else {
                        p.line_segment([a, b], Stroke::new(2.8_f32, route_col));
                    }
                }
            }
            for pair in route_nodes.windows(2) {
                p.line_segment(
                    [to_pos(pair[0].0, pair[0].1), to_pos(pair[1].0, pair[1].1)],
                    Stroke::new(2.4_f32, route_col),
                );
            }

            // 3. Draw nodes + click hit-test on travelable starts
            let click_pos = resp.clicked().then(|| resp.interact_pointer_pos()).flatten();
            for (&(c, r), node) in &coords {
                let center = to_pos(c, r);
                let kind = node["kind"].as_str().unwrap_or("");
                let in_route = route_set.contains(&(c, r));
                let is_start = route_nodes.first() == Some(&(c, r));
                let is_current = current == Some((c, r));
                let has_quest = node["quests"].as_array().is_some_and(|q| !q.is_empty());
                let (fill, glyph) = match kind.to_ascii_lowercase().as_str() {
                    "elite" => (DANGER, "E"),
                    "restsite" | "rest_site" | "rest" => (POSITIVE, "R"),
                    "shop" | "merchant" => (GOLD, "$"),
                    "treasure" => (CAUTION, "T"),
                    "boss" => (Color32::from_rgb(206, 98, 128), "B"),
                    "unknown" => (Color32::from_rgb(138, 152, 184), "?"),
                    "ancient" => (Color32::from_rgb(164, 138, 212), "A"),
                    _ => (Color32::from_rgb(112, 122, 140), "M"),
                };
                let radius = if kind.eq_ignore_ascii_case("boss") {
                    10.5
                } else if is_start || is_current {
                    8.5
                } else if in_route {
                    7.5
                } else {
                    5.5
                };
                let bg = if in_route || is_current {
                    fill
                } else {
                    fill.gamma_multiply(0.45)
                };
                p.circle_filled(center, radius, bg);
                if is_start {
                    p.circle_stroke(center, radius + 3.0, Stroke::new(2.0_f32, route_col));
                } else if in_route {
                    p.circle_stroke(center, radius + 1.5, Stroke::new(1.3_f32, route_col));
                } else if is_current {
                    p.circle_stroke(center, radius + 2.0, Stroke::new(1.6_f32, INK));
                } else if option_by_pos.contains_key(&(c, r)) {
                    p.circle_stroke(center, radius + 2.0, Stroke::new(1.2_f32, MUTED));
                }
                if has_quest {
                    p.circle_stroke(center, radius + 4.5, Stroke::new(1.2_f32, GOLD));
                }
                if in_route || radius >= 8.0 || option_by_pos.contains_key(&(c, r)) {
                    p.text(
                        center,
                        Align2::CENTER_CENTER,
                        glyph,
                        bold_font(if radius >= 9.0 { 11.0 } else { 9.5 }),
                        Color32::from_rgb(14, 16, 20),
                    );
                }
                if let (Some(cp), Some(&opt_key)) = (click_pos, option_by_pos.get(&(c, r))) {
                    if cp.distance(center) <= radius + 8.0 {
                        *selected_route = Some(opt_key.to_owned());
                    }
                }
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(tr(
                    en,
                    "M 전투 · E 엘리트 · R 휴식 · $ 상점 · ? 물음표 · T 보물 · B 보스 (출발 노드 클릭 시 경로 전환)",
                    "M Fight · E Elite · R Rest · $ Shop · ? Unknown · T Treasure · B Boss (click a start node to preview)",
                ))
                .size(11.0)
                .color(DIM),
            );
        },
    );
}

pub(super) fn show_map(
    ui: &mut Ui,
    state: &Value,
    advice: &Advice,
    en: bool,
    selected_route: &mut Option<String>,
) {
    let options = state["options"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if advice.routes.len() > 1 {
        let active_key = selected_route
            .as_deref()
            .filter(|k| advice.routes.iter().any(|r| r.option_key == *k))
            .or(advice.choice.as_deref())
            .or_else(|| advice.routes.first().map(|r| r.option_key.as_str()))
            .map(str::to_owned);
        ui.horizontal_wrapped(|ui| {
            for route in &advice.routes {
                let label = options
                    .iter()
                    .find(|o| option_key(o) == route.option_key)
                    .map(|o| map_entry_label_in_context(o, options, en))
                    .unwrap_or_else(|| route.option_key.clone());
                let is_pick = advice.choice.as_deref() == Some(&route.option_key);
                if is_pick {
                    icons::show(ui, UiIcon::PickStar, 14.0);
                }
                if ui_tab_button(ui, &label, active_key.as_deref() == Some(&route.option_key)).clicked() {
                    *selected_route = Some(route.option_key.clone());
                }
            }
        });
        ui.add_space(6.0);
    }
    let active = selected_route
        .as_deref()
        .filter(|k| advice.routes.iter().any(|r| r.option_key == *k))
        .or(advice.choice.as_deref())
        .or_else(|| advice.routes.first().map(|r| r.option_key.as_str()));
    let active_route = advice
        .routes
        .iter()
        .find(|r| Some(r.option_key.as_str()) == active);
    let recommended = active_route.is_some_and(|r| advice.choice.as_deref() == Some(&r.option_key));

    if let Some(route) = active_route {
        let (tone, tab) = if recommended {
            (FrameTone::Gold, tr(en, "추천 경로", "Recommended route"))
        } else if advice.choice.is_none() {
            (FrameTone::Iron, tr(en, "참고 경로", "Reference route"))
        } else {
            (FrameTone::Iron, tr(en, "대안 경로", "Alternative route"))
        };
        bevel_box(
            ui,
            tone,
            SURFACE,
            true,
            Margin::symmetric(16, 14),
            None,
            |ui| {
                let title = options
                    .iter()
                    .find(|o| option_key(o) == route.option_key)
                    .map(|o| format!("{tab} · {}", map_entry_label_in_context(o, options, en)))
                    .unwrap_or_else(|| tab.to_owned());
                ui.label(
                    RichText::new(title)
                        .font(bold_font(17.5))
                        .color(if recommended { GOLD } else { INK }),
                );
                let s = &route.stats;
                let has_stats = s.fights + s.elites + s.rests + s.shops + s.unknowns + s.quests > 0;
                if has_stats {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        let mut chips: Vec<(&str, String, Color32)> = vec![
                            (tr(en, "엘리트", "Elites"), format!("{}", s.elites), if s.elites > 0 { DANGER } else { MUTED }),
                            (tr(en, "휴식", "Rests"), format!("{}", s.rests), if s.rests > 0 { POSITIVE } else { MUTED }),
                            (tr(en, "상점", "Shops"), format!("{}", s.shops), if s.shops > 0 { GOLD } else { MUTED }),
                            (tr(en, "전투", "Fights"), format!("{}", s.fights), INK),
                        ];
                        if s.unknowns > 0 {
                            chips.push((tr(en, "물음표", "?"), format!("{}", s.unknowns), MUTED));
                        }
                        if s.quests > 0 {
                            chips.push((tr(en, "퀘스트", "Quests"), format!("{}", s.quests), GOLD));
                        }
                        if s.max_no_rest_combats > 0 {
                            let stretch = match s.max_no_rest_est_damage {
                                Some(dmg) => format!("{} (~{dmg:.0})", s.max_no_rest_combats),
                                None => format!("{}", s.max_no_rest_combats),
                            };
                            chips.push((
                                tr(en, "무휴식 최대", "Max stretch"),
                                stretch,
                                if s.max_no_rest_combats >= 4 { CAUTION } else { INK },
                            ));
                        }
                        for (idx, (lbl, val, col)) in chips.into_iter().enumerate() {
                            if idx > 0 {
                                ui.label(RichText::new("|").color(DIM));
                            }
                            ui.label(RichText::new(lbl).size(12.0).color(MUTED));
                            ui.label(RichText::new(val).font(bold_font(13.5)).color(col));
                        }
                    });
                }
                let reason = if recommended {
                    &advice.detail
                } else {
                    advice
                        .insights
                        .iter()
                        .find(|i| i.key == route.option_key)
                        .map(|i| i.summary.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(if advice.choice.is_none() { &advice.detail } else { "" })
                };
                if !reason.is_empty() {
                    ui.add_space(6.0);
                    ui_bar_note(ui, GOLD_DIM, reason, INK);
                }
                ui.add_space(4.0);
                ui.label(RichText::new(&route.name).size(14.0).color(INK));
            },
        );
    }

    if state["map"]["nodes"].as_array().is_some_and(|n| !n.is_empty()) {
        ui.add_space(8.0);
        paint_minimap(ui, state, active_route, recommended, en, selected_route);
    }

    if let Some(meta) = &advice.meta {
        if !meta.encounter_risks.is_empty() {
            ui.add_space(10.0);
            section_box(
                ui,
                tr(en, "이번 막 주요 위험 전투", "Act Encounter Risks"),
                FrameTone::Iron,
                |ui| {
                    for risk in &meta.encounter_risks {
                        ui_bar_note(ui, DANGER, &format_encounter_risk(risk, "map", en), INK);
                        ui.add_space(4.0);
                    }
                },
            );
        }
    }
}
