use super::super::{
    art_cache::{option_key, ArtCache},
    style_kit::{
        bevel_box, format_encounter_risk, section_box_with_meta, three_column_strip,
        two_column_split_with, ui_bar_note, ui_divider, ui_kpi_card, ui_tab_button, FrameTone,
    },
    theme::{
        bold_font, mono_font, smart_font, tr, BG, CAUTION, DANGER, DIM, GOLD, HAIRLINE,
        HAIRLINE_SUBTLE, INK, MUTED, POSITIVE, SURFACE,
    },
};
use super::drawers::{show_ai_explanation_card, show_inventory_drawers};
use crate::coach::{map_entry_label_in_context, Advice, Route};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Margin, RichText, Sense,
    Stroke, StrokeKind, Ui,
};
use serde_json::Value;

fn paint_minimap_canvas(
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
    let mut coords: std::collections::HashMap<(i32, i32), &Value> =
        std::collections::HashMap::new();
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
    let options = state["options"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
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
    let canvas_w = ui.available_width().max(240.0);
    let canvas_h = (row_span * 24.0 + 52.0).clamp(220.0, 324.0);

    let (rect, resp) = ui.allocate_exact_size(vec2(canvas_w, canvas_h), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), BG);
    p.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, HAIRLINE_SUBTLE),
        StrokeKind::Inside,
    );

    let pad_x = 28.0;
    let pad_y = 22.0;
    let inner = rect.shrink2(vec2(pad_x, pad_y));
    let to_pos = |c: i32, r: i32| -> egui::Pos2 {
        let nx = if max_col == min_col {
            0.5
        } else {
            (c - min_col) as f32 / col_span
        };
        let ny = if max_row == min_row {
            0.5
        } else {
            1.0 - ((r - min_row) as f32 / row_span)
        };
        pos2(
            inner.left() + nx * inner.width(),
            inner.top() + ny * inner.height(),
        )
    };

    // 1. Subtle background edges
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
                                Stroke::new(1.2_f32, Color32::from_rgb(42, 54, 66)),
                            );
                        }
                    }
                }
            }
        }
    }

    // 2. Highlighted active route edges
    let route_col = if recommended {
        GOLD
    } else {
        Color32::from_rgb(104, 186, 228)
    };
    if let (Some(cur), Some(&first)) = (current, route_nodes.first()) {
        if coords.contains_key(&cur) {
            let a = to_pos(cur.0, cur.1);
            let b = to_pos(first.0, first.1);
            if uses_boots {
                let steps = 8;
                for s in (0..steps).step_by(2) {
                    let t0 = s as f32 / steps as f32;
                    let t1 = ((s + 1) as f32 / steps as f32).min(1.0);
                    p.line_segment(
                        [a.lerp(b, t0), a.lerp(b, t1)],
                        Stroke::new(2.6_f32, route_col),
                    );
                }
            } else {
                p.line_segment([a, b], Stroke::new(2.6_f32, route_col));
            }
        }
    }
    for pair in route_nodes.windows(2) {
        p.line_segment(
            [to_pos(pair[0].0, pair[0].1), to_pos(pair[1].0, pair[1].1)],
            Stroke::new(2.4_f32, route_col),
        );
    }

    // 3. Nodes + click hit-test
    let click_pos = resp
        .clicked()
        .then(|| resp.interact_pointer_pos())
        .flatten();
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
            11.0
        } else if is_start {
            9.5
        } else if is_current || in_route {
            8.5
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
            p.circle_stroke(center, radius + 3.5, Stroke::new(1.8_f32, route_col));
        } else if in_route {
            p.circle_stroke(center, radius + 1.5, Stroke::new(1.3_f32, route_col));
        } else if is_current {
            p.circle_stroke(center, radius + 2.0, Stroke::new(1.6_f32, INK));
        } else if option_by_pos.contains_key(&(c, r)) {
            p.circle_stroke(center, radius + 2.0, Stroke::new(1.2_f32, MUTED));
        }
        if has_quest {
            p.circle_stroke(center, radius + 5.0, Stroke::new(1.2_f32, GOLD));
        }
        if in_route || radius >= 8.0 || option_by_pos.contains_key(&(c, r)) {
            p.text(
                center,
                Align2::CENTER_CENTER,
                glyph,
                mono_font(if radius >= 9.5 { 10.5 } else { 9.5 }),
                Color32::from_rgb(15, 20, 24),
            );
        }
        if let (Some(cp), Some(&opt_key)) = (click_pos, option_by_pos.get(&(c, r))) {
            if cp.distance(center) <= radius + 8.0 {
                *selected_route = Some(opt_key.to_owned());
            }
        }
    }

    ui.add_space(6.0);
    let legend = tr(
        en,
        "M 전투 · E 엘리트 · R 휴식 · $ 상점 · ? 물음표 · T 보물 · B 보스",
        "M Fight · E Elite · R Rest · $ Shop · ? Unknown · T Treasure · B Boss",
    );
    ui.label(
        RichText::new(legend)
            .font(smart_font(legend, 11.0))
            .color(MUTED),
    );
    ui.label(
        RichText::new(tr(
            en,
            "지도에서 출발 노드를 클릭하면 대안 경로를 미리볼 수 있습니다.",
            "Click any travelable start node on the map to preview alternate routes.",
        ))
        .size(11.0)
        .color(DIM),
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show_map(
    ui: &mut Ui,
    state: &Value,
    advice: &Advice,
    art: &mut ArtCache,
    en: bool,
    selected_route: &mut Option<String>,
    show_inventory: bool,
) {
    let options = state["options"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let active: Option<String> = selected_route
        .as_deref()
        .filter(|k| advice.routes.iter().any(|r| r.option_key == *k))
        .or(advice.choice.as_deref())
        .or_else(|| advice.routes.first().map(|r| r.option_key.as_str()))
        .map(str::to_owned);
    let active_route = advice
        .routes
        .iter()
        .find(|r| active.as_deref() == Some(r.option_key.as_str()));
    let recommended = active_route.is_some_and(|r| advice.choice.as_deref() == Some(&r.option_key));
    let rl = advice.rl.as_ref().filter(|r| r.coverage.is_supported());

    // Top 3 KPI Strip matching `04-live-map.svg`
    let wr_primary = rl
        .and_then(|r| r.win_rate)
        .map(|w| format!("{w:.1}%"))
        .unwrap_or_else(|| "—".into());
    let rec_entry_label = advice
        .choice
        .as_deref()
        .and_then(|k| options.iter().find(|o| option_key(o) == k))
        .map(|o| map_entry_label_in_context(o, options, en))
        .or_else(|| {
            active_route.and_then(|r| {
                options
                    .iter()
                    .find(|o| option_key(o) == r.option_key)
                    .map(|o| map_entry_label_in_context(o, options, en))
            })
        })
        .unwrap_or_else(|| tr(en, "경로 비교", "Compare paths").to_owned());
    let rec_route = advice
        .choice
        .as_deref()
        .and_then(|k| advice.routes.iter().find(|r| r.option_key == k))
        .or(active_route);
    let rec_sub = rec_route.map(|r| {
        let prob = advice
            .insights
            .iter()
            .find(|i| i.key == r.option_key)
            .and_then(|i| i.rl_prob)
            .map(|p| format!("{p:.0}% · "))
            .unwrap_or_default();
        format!("{prob}{}E {}R", r.stats.elites, r.stats.rests)
    });
    let stretch_primary = active_route
        .map(|r| {
            if en {
                format!("{} fights", r.stats.max_no_rest_combats)
            } else {
                format!("전투 {}회", r.stats.max_no_rest_combats)
            }
        })
        .unwrap_or_else(|| "—".into());
    let stretch_sub = active_route
        .and_then(|r| r.stats.max_no_rest_est_damage)
        .map(|d| {
            if en {
                format!("~{d:.0} est. dmg")
            } else {
                format!("예상 피해 ~{d:.0}")
            }
        });

    three_column_strip(
        ui,
        14.0,
        |ui| {
            ui_kpi_card(
                ui,
                tr(en, "런 승률", "Run win rate"),
                None,
                &wr_primary,
                INK,
                Some((tr(en, "실시간 P(Win)", "P(Win) live"), POSITIVE)),
                false,
            );
        },
        |ui| {
            ui_kpi_card(
                ui,
                tr(en, "추천 진입 노드", "Recommended entry"),
                None,
                &rec_entry_label,
                INK,
                rec_sub.as_deref().map(|s| (s, POSITIVE)),
                true,
            );
        },
        |ui| {
            ui_kpi_card(
                ui,
                tr(en, "무휴식 최대 구간", "Max no-rest stretch"),
                None,
                &stretch_primary,
                INK,
                stretch_sub.as_deref().map(|s| (s, GOLD)),
                false,
            );
        },
    );

    ui.add_space(14.0);

    let act_num = state["run"]["act"].as_i64().unwrap_or(1);
    let minimap_title = if en {
        format!("Act {act_num} minimap")
    } else {
        format!("{act_num}막 미니맵")
    };
    let has_nodes = state["map"]["nodes"]
        .as_array()
        .is_some_and(|n| !n.is_empty());

    let render_route_details = |ui: &mut Ui,
                                selected_route: &mut Option<String>,
                                art: &mut ArtCache| {
        if let Some(route) = active_route {
            let (tone, tab) = if recommended {
                (FrameTone::Gold, tr(en, "추천 경로", "Recommended route"))
            } else if advice.choice.is_none() {
                (FrameTone::Iron, tr(en, "참고 경로", "Reference route"))
            } else {
                (FrameTone::Iron, tr(en, "대안 경로", "Alternative route"))
            };
            let pmod = if cfg!(target_os = "macos") {
                "Opt"
            } else {
                "Alt"
            };
            let meta_right = format!("{pmod}+Shift+T");
            section_box_with_meta(ui, tab, Some((&meta_right, POSITIVE)), tone, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label(
                    RichText::new(&route.name)
                        .font(smart_font(&route.name, 12.5))
                        .color(INK),
                );
                let s = &route.stats;
                let has_stats = s.fights + s.elites + s.rests + s.shops + s.unknowns + s.quests > 0;
                if has_stats {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let mut chips: Vec<(String, Color32)> = vec![
                            (
                                format!("{} {}", s.elites, tr(en, "엘리트", "Elites")),
                                if s.elites > 0 { DANGER } else { MUTED },
                            ),
                            (
                                format!("{} {}", s.rests, tr(en, "휴식", "Rests")),
                                if s.rests > 0 { POSITIVE } else { MUTED },
                            ),
                            (
                                format!("{} {}", s.shops, tr(en, "상점", "Shops")),
                                if s.shops > 0 { GOLD } else { MUTED },
                            ),
                            (format!("{} {}", s.fights, tr(en, "전투", "Fights")), INK),
                        ];
                        if s.unknowns > 0 {
                            chips.push((format!("{} ?", s.unknowns), MUTED));
                        }
                        if s.quests > 0 {
                            chips.push((
                                format!("{} {}", s.quests, tr(en, "퀘스트", "Quests")),
                                GOLD,
                            ));
                        }
                        for (txt, col) in chips {
                            let fnt = smart_font(&txt, 11.5);
                            let g = ui.painter().layout_no_wrap(txt, fnt, col);
                            let (r, _) = ui
                                .allocate_exact_size(vec2(g.size().x + 14.0, 24.0), Sense::hover());
                            ui.painter().rect_filled(r, CornerRadius::same(6), BG);
                            ui.painter().rect_stroke(
                                r,
                                CornerRadius::same(6),
                                Stroke::new(1.0_f32, HAIRLINE),
                                StrokeKind::Inside,
                            );
                            ui.painter().galley(
                                pos2(
                                    r.center().x - g.size().x * 0.5,
                                    r.center().y - g.size().y * 0.5,
                                ),
                                g,
                                col,
                            );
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
                        .unwrap_or(if advice.choice.is_none() {
                            &advice.detail
                        } else {
                            ""
                        })
                };
                if !reason.is_empty() {
                    ui.label(RichText::new(reason).size(12.5).color(MUTED));
                }

                // Alternative routes compact selector list
                if advice.routes.len() > 1 {
                    ui_divider(ui, FrameTone::Iron);
                    for alt in advice
                        .routes
                        .iter()
                        .filter(|r| r.option_key != route.option_key)
                    {
                        let lbl = options
                            .iter()
                            .find(|o| option_key(o) == alt.option_key)
                            .map(|o| map_entry_label_in_context(o, options, en))
                            .unwrap_or_else(|| alt.option_key.clone());
                        let ins = advice.insights.iter().find(|i| i.key == alt.option_key);
                        let stat_txt = format!(
                            "({}E · {}R · {}$)",
                            alt.stats.elites, alt.stats.rests, alt.stats.shops
                        );
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!("{lbl} {stat_txt}"))
                                            .size(12.0)
                                            .color(MUTED),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                *selected_route = Some(alt.option_key.clone());
                            }
                            if let Some(i) = ins {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let mut parts = Vec::new();
                                    if let Some(p) = i.rl_prob {
                                        parts.push(format!("{p:.0}%"));
                                    }
                                    if let Some(d) = i.rl_delta_wr {
                                        parts.push(format!("{d:+.1}%p"));
                                    }
                                    if !parts.is_empty() {
                                        ui.label(
                                            RichText::new(parts.join(" · "))
                                                .font(mono_font(11.5))
                                                .color(DIM),
                                        );
                                    }
                                });
                            }
                        });
                    }
                }
            });
        }

        if let Some(meta) = &advice.meta {
            if !meta.encounter_risks.is_empty() {
                ui.add_space(12.0);
                section_box_with_meta(
                    ui,
                    tr(en, "이번 막 주요 위험 전투", "Act encounter risks"),
                    Some((tr(en, "Codex 통계", "Codex A10"), DANGER)),
                    FrameTone::Iron,
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for (idx, risk) in meta.encounter_risks.iter().enumerate() {
                            let bar_col = match idx {
                                0 => DANGER,
                                1 => GOLD,
                                _ => DIM,
                            };
                            ui_bar_note(ui, bar_col, &format_encounter_risk(risk, "map", en), INK);
                        }
                    },
                );
            }
        }

        if show_ai_explanation_card(ui, Some(advice), en) {
            ui.add_space(12.0);
        }
        if show_inventory {
            ui.add_space(12.0);
            show_inventory_drawers(ui, state, art, en);
        }
    };

    if has_nodes {
        let mut shared = (selected_route, art);
        two_column_split_with(
            ui,
            660.0,
            0.56,
            14.0,
            &mut shared,
            |ui, (selected_route, _)| {
                bevel_box(
                    ui,
                    FrameTone::Iron,
                    SURFACE,
                    false,
                    Margin::symmetric(18, 14),
                    None,
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(&minimap_title)
                                    .font(bold_font(15.0))
                                    .color(INK),
                            );
                            if advice.routes.len() > 1 {
                                ui.add_space(6.0);
                                for route in &advice.routes {
                                    let base = options
                                        .iter()
                                        .find(|o| option_key(o) == route.option_key)
                                        .map(|o| map_entry_label_in_context(o, options, en))
                                        .unwrap_or_else(|| route.option_key.clone());
                                    let is_pick =
                                        advice.choice.as_deref() == Some(&route.option_key);
                                    let label = if is_pick { format!("• {base}") } else { base };
                                    if ui_tab_button(
                                        ui,
                                        &label,
                                        active.as_deref() == Some(route.option_key.as_str()),
                                    )
                                    .clicked()
                                    {
                                        **selected_route = Some(route.option_key.clone());
                                    }
                                }
                            }
                        });
                        ui_divider(ui, FrameTone::Iron);
                        ui.add_space(4.0);
                        paint_minimap_canvas(
                            ui,
                            state,
                            active_route,
                            recommended,
                            en,
                            selected_route,
                        );
                    },
                );
            },
            |ui, (selected_route, art)| render_route_details(ui, selected_route, art),
        );
    } else {
        // When map nodes are absent (e.g., unit tests or partial snapshot), show route tabs + details cleanly
        if advice.routes.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                for route in &advice.routes {
                    let label = options
                        .iter()
                        .find(|o| option_key(o) == route.option_key)
                        .map(|o| map_entry_label_in_context(o, options, en))
                        .unwrap_or_else(|| route.option_key.clone());
                    if ui_tab_button(
                        ui,
                        &label,
                        active.as_deref() == Some(route.option_key.as_str()),
                    )
                    .clicked()
                    {
                        *selected_route = Some(route.option_key.clone());
                    }
                }
            });
            ui.add_space(8.0);
        }
        render_route_details(ui, selected_route, art);
    }
}
