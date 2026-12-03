use super::{
    art_cache::{option_key, ArtCache},
    live, reward,
    style_kit::{
        bevel_box, format_pct, section_box, ui_bar_note, ui_button, ui_divider, ui_ledger_row,
        FrameTone,
    },
    theme::{
        bold_font, tr, CAUTION, DIM, GOLD, GOLD_DIM, INK, IRON_INNER, MUTED, POSITIVE, SURFACE,
        SURFACE_ALT, SURFACE_ELEVATED,
    },
};
use crate::coach::{Coach, EntityHistoryStat, HistoryRow, ReviewStats};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Margin, Rect, RichText, Sense, Stroke, Ui,
};

fn recommended_name(row: &HistoryRow) -> Option<String> {
    let choice = row.advice.as_ref()?.choice.as_deref()?;
    if let Some(opt) = row.input["options"]
        .as_array()
        .and_then(|opts| opts.iter().find(|o| option_key(o) == choice))
    {
        if let Some(name) = opt["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| opt["id"].as_str())
        {
            return Some(name.to_owned());
        }
    }
    row.advice.as_ref()?
        .routes
        .iter()
        .find(|r| r.option_key == choice)
        .map(|r| r.name.clone())
        .or_else(|| Some(choice.to_owned()))
}

fn choice_matched(row: &HistoryRow) -> Option<bool> {
    let actual = row.actual.as_deref()?;
    let choice = row.advice.as_ref()?.choice.as_deref()?;
    if let Some(opt) = row.input["options"]
        .as_array()
        .and_then(|opts| opts.iter().find(|o| option_key(o) == choice))
    {
        let matched = opt["name"].as_str() == Some(actual)
            || option_key(opt) == actual
            || opt["id"].as_str() == Some(actual)
            || opt["modelId"].as_str() == Some(actual)
            || (opt["kind"] == "skip" && actual.eq_ignore_ascii_case("skip"));
        return Some(matched);
    }
    Some(actual.eq_ignore_ascii_case(choice))
}

fn paint_sparkline(ui: &mut Ui, trend: &[(String, f64)]) {
    if trend.len() < 2 {
        return;
    }
    let width = ui.available_width().max(120.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 46.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, Color32::from_rgb(16, 17, 22));
    p.rect_stroke(
        rect,
        3.0,
        Stroke::new(1.0_f32, IRON_INNER),
        egui::StrokeKind::Inside,
    );

    let mut min_v = f64::MAX;
    let mut max_v = f64::MIN;
    for (_, v) in trend {
        min_v = min_v.min(*v);
        max_v = max_v.max(*v);
    }
    let span = (max_v - min_v).max(1.0);
    let plot = rect.shrink2(vec2(8.0, 10.0));
    let mid_y = plot.center().y;
    p.line_segment(
        [pos2(plot.left(), mid_y), pos2(plot.right(), mid_y)],
        Stroke::new(1.0_f32, Color32::from_rgb(32, 35, 44)),
    );

    let n = (trend.len() - 1) as f32;
    let pts: Vec<egui::Pos2> = trend
        .iter()
        .enumerate()
        .map(|(i, (_, v))| {
            let t = i as f32 / n;
            let norm = ((*v - min_v) / span) as f32;
            pos2(
                plot.left() + t * plot.width(),
                plot.bottom() - norm * plot.height(),
            )
        })
        .collect();
    for seg in pts.windows(2) {
        p.line_segment([seg[0], seg[1]], Stroke::new(2.0_f32, GOLD));
    }
    if let Some(&last) = pts.last() {
        p.circle_filled(last, 3.0, GOLD);
    }

    if let (Some((first_lbl, first_v)), Some((last_lbl, last_v))) = (trend.first(), trend.last()) {
        let start_text = if first_lbl.is_empty() {
            format!("{first_v:.0}")
        } else {
            format!("{first_lbl} ({first_v:.0})")
        };
        let end_text = if last_lbl.is_empty() {
            format!("{last_v:.0}")
        } else {
            format!("{last_lbl} ({last_v:.0})")
        };
        p.text(
            pos2(rect.left() + 6.0, rect.top() + 2.0),
            Align2::LEFT_TOP,
            start_text,
            FontId::proportional(10.0),
            DIM,
        );
        p.text(
            pos2(rect.right() - 6.0, rect.top() + 2.0),
            Align2::RIGHT_TOP,
            end_text,
            FontId::proportional(10.0),
            GOLD,
        );
    }
}

fn show_community_stats(ui: &mut Ui, stats: &ReviewStats, en: bool) {
    section_box(
        ui,
        tr(
            en,
            "Spire Codex 커뮤니티 통계 이력",
            "Spire Codex Community History",
        ),
        FrameTone::Iron,
        |ui| {
            if !stats.note.is_empty() {
                ui.label(RichText::new(&stats.note).size(12.5).color(MUTED));
                ui.add_space(4.0);
            }
            for entry in &stats.entries {
                show_entity_stat(ui, entry, en);
                ui.add_space(6.0);
            }
            if !stats.similar_runs.is_empty() {
                if !stats.entries.is_empty() {
                    ui_divider(ui, FrameTone::Iron);
                    ui.add_space(4.0);
                }
                ui.label(
                    RichText::new(tr(en, "유사 조건 커뮤니티 승리 런", "Community Winning Runs"))
                        .font(bold_font(13.5))
                        .color(GOLD),
                );
                ui.add_space(3.0);
                for run in &stats.similar_runs {
                    ui_bar_note(
                        ui,
                        POSITIVE,
                        &format!("{}  ·  {}", run.label, run.summary),
                        INK,
                    );
                    ui.add_space(3.0);
                }
            }
        },
    );
}

fn show_entity_stat(ui: &mut Ui, entry: &EntityHistoryStat, en: bool) {
    bevel_box(
        ui,
        FrameTone::Iron,
        SURFACE_ALT,
        false,
        Margin::symmetric(12, 10),
        None,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&entry.name)
                        .font(bold_font(15.0))
                        .color(INK),
                );
                if let Some(wr) = entry.win_rate {
                    ui.label(RichText::new("|").color(DIM));
                    ui.label(RichText::new(tr(en, "승률", "WR")).size(12.0).color(MUTED));
                    ui.label(
                        RichText::new(format!("{wr:.1}%"))
                            .font(bold_font(13.0))
                            .color(POSITIVE),
                    );
                }
                if let Some(pr) = entry.pick_rate {
                    ui.label(RichText::new("|").color(DIM));
                    ui.label(
                        RichText::new(tr(en, "선택률", "PICK"))
                            .size(12.0)
                            .color(MUTED),
                    );
                    ui.label(
                        RichText::new(format_pct(pr))
                            .font(bold_font(13.0))
                            .color(INK),
                    );
                }
                if let Some(elo) = entry.elo {
                    ui.label(RichText::new("|").color(DIM));
                    ui.label(RichText::new("ELO").size(12.0).color(MUTED));
                    ui.label(
                        RichText::new(format!("{elo:.0}"))
                            .font(bold_font(13.0))
                            .color(GOLD),
                    );
                }
                if let Some(n) = entry.sample {
                    ui.label(RichText::new("|").color(DIM));
                    ui.label(RichText::new(format!("n={n}")).size(12.0).color(DIM));
                }
            });
            if entry.trend.len() >= 2 {
                ui.add_space(4.0);
                paint_sparkline(ui, &entry.trend);
            }
        },
    );
}

fn show_list_item(ui: &mut Ui, row: &HistoryRow, selected: bool, en: bool) -> egui::Response {
    let width = ui.available_width().max(140.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 46.0), Sense::click());
    let p = ui.painter();

    if selected {
        p.rect_filled(rect, 3.0, SURFACE_ELEVATED);
        p.rect_filled(
            Rect::from_min_size(rect.min, vec2(3.5, rect.height())),
            1.0,
            GOLD,
        );
    } else if resp.hovered() {
        p.rect_filled(rect, 3.0, Color32::from_rgb(31, 34, 44));
    }

    p.text(
        pos2(rect.left() + 12.0, rect.top() + 8.0),
        Align2::LEFT_TOP,
        &row.title,
        if selected {
            bold_font(13.5)
        } else {
            FontId::proportional(13.5)
        },
        if selected { GOLD } else { INK },
    );

    let (sub_text, sub_color) = if row.review.is_some() {
        (tr(en, "★ 복기 완료", "★ Reviewed").to_owned(), GOLD)
    } else {
        match choice_matched(row) {
            Some(true) => (
                format!(
                    "● {} · {}",
                    tr(en, "추천 일치", "Matched"),
                    row.actual.as_deref().unwrap_or("")
                ),
                POSITIVE,
            ),
            Some(false) => (
                format!(
                    "◆ {} · {}",
                    tr(en, "다른 선택", "Different"),
                    row.actual.as_deref().unwrap_or("")
                ),
                CAUTION,
            ),
            None => (
                row.advice
                    .as_ref()
                    .map(|a| a.source.clone())
                    .unwrap_or_else(|| tr(en, "추천 없음", "No recommendation").into()),
                DIM,
            ),
        }
    };
    p.text(
        pos2(rect.left() + 12.0, rect.top() + 27.0),
        Align2::LEFT_TOP,
        sub_text,
        FontId::proportional(11.5),
        sub_color,
    );

    resp
}

pub enum HistoryAction {
    RequestReview(String),
    RequestStats(String),
}

pub fn show(
    ui: &mut Ui,
    coach: &Coach,
    selected_id: &mut String,
    expanded_offer: &mut Option<String>,
    art: &mut ArtCache,
    en: bool,
) -> Option<HistoryAction> {
    ui.label(
        RichText::new(tr(en, "런 복기 및 선택 기록", "Run Review & Decision History"))
            .font(bold_font(24.0))
            .color(INK),
    );
    ui_divider(ui, FrameTone::Iron);
    ui.add_space(8.0);

    if coach.history.is_empty() {
        bevel_box(
            ui,
            FrameTone::Iron,
            SURFACE,
            true,
            Margin::symmetric(20, 18),
            None,
            |ui| {
                ui.label(
                    RichText::new(tr(en, "저장된 선택 기록이 없습니다", "No recorded decisions yet"))
                        .font(bold_font(17.0))
                        .color(GOLD),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tr(
                        en,
                        "게임에서 보상·상점·이벤트·전투 화면을 만나면 당시 추천과 실제 선택이 이곳에 자동으로 기록됩니다.",
                        "Decisions encountered during runs are automatically recorded here for post-run review.",
                    ))
                    .color(MUTED),
                );
            },
        );
        return None;
    }

    if !coach.history.iter().any(|r| r.id == *selected_id) {
        *selected_id = coach.history[0].id.clone();
    }

    let mut action = None;
    let two_pane = ui.available_width() >= 680.0;

    if two_pane {
        let total_w = ui.available_width();
        let list_w = (total_w * 0.30).clamp(210.0, 265.0);
        ui.horizontal_top(|ui| {
            // Left pane: chronological decision timeline
            ui.allocate_ui(vec2(list_w, ui.available_height().max(420.0)), |ui| {
                bevel_box(
                    ui,
                    FrameTone::Iron,
                    SURFACE_ALT,
                    false,
                    Margin::symmetric(8, 10),
                    None,
                    |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} ({})",
                                tr(en, "최근 선택", "Recent"),
                                coach.history.len()
                            ))
                            .font(bold_font(13.0))
                            .color(MUTED),
                        );
                        ui_divider(ui, FrameTone::Iron);
                        egui::ScrollArea::vertical()
                            .id_salt("history-timeline")
                            .max_height(560.0)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                for row in &coach.history {
                                    let is_sel = row.id == *selected_id;
                                    if show_list_item(ui, row, is_sel, en).clicked() {
                                        *selected_id = row.id.clone();
                                        *expanded_offer = None;
                                    }
                                }
                            });
                    },
                );
            });
            ui.add_space(10.0);

            // Right pane: selected decision comparison + stats + review
            ui.vertical(|ui| {
                ui.set_min_width(ui.available_width());
                if let Some(row) = coach.history.iter().find(|r| r.id == *selected_id) {
                    action = show_detail(ui, coach, row, expanded_offer, art, en);
                }
            });
        });
    } else {
        // Narrow stacked layout
        bevel_box(
            ui,
            FrameTone::Iron,
            SURFACE_ALT,
            false,
            Margin::symmetric(8, 8),
            None,
            |ui| {
                for row in &coach.history {
                    let is_sel = row.id == *selected_id;
                    if show_list_item(ui, row, is_sel, en).clicked() {
                        *selected_id = row.id.clone();
                        *expanded_offer = None;
                    }
                }
            },
        );
        ui.add_space(10.0);
        if let Some(row) = coach.history.iter().find(|r| r.id == *selected_id) {
            action = show_detail(ui, coach, row, expanded_offer, art, en);
        }
    }

    action
}

fn show_detail(
    ui: &mut Ui,
    coach: &Coach,
    row: &HistoryRow,
    expanded_offer: &mut Option<String>,
    art: &mut ArtCache,
    en: bool,
) -> Option<HistoryAction> {
    let mut action = None;
    let run = &row.input["run"];
    let matched = choice_matched(row);
    let rec_name = recommended_name(row).unwrap_or_else(|| tr(en, "추천 없음", "No recommendation").into());
    let actual_text = row
        .actual
        .as_deref()
        .unwrap_or_else(|| tr(en, "기록 없음", "Not recorded"));

    // Comparison Summary Card
    bevel_box(
        ui,
        if row.review.is_some() {
            FrameTone::Gold
        } else {
            FrameTone::Iron
        },
        SURFACE,
        true,
        Margin::symmetric(16, 14),
        row.review
            .is_some()
            .then(|| tr(en, "복기 완료", "REVIEWED")),
        |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&row.title)
                        .font(bold_font(20.0))
                        .color(GOLD),
                );
                if let Some(ch) = run["character"].as_str() {
                    ui.label(RichText::new("|").color(DIM));
                    ui.label(
                        RichText::new(ch.trim_start_matches("CHARACTER."))
                            .font(bold_font(13.0))
                            .color(INK),
                    );
                }
                if let (Some(hp), Some(max)) = (run["hp"].as_i64(), run["maxHp"].as_i64()) {
                    ui.label(RichText::new("|").color(DIM));
                    ui.label(RichText::new(format!("HP {hp}/{max}")).color(MUTED));
                }
                if let Some(gold) = run["gold"].as_i64() {
                    ui.label(RichText::new("|").color(DIM));
                    ui.label(RichText::new(format!("{gold}G")).color(MUTED));
                }
            });
            ui_divider(ui, FrameTone::Iron);
            ui.add_space(4.0);

            ui_ledger_row(ui, tr(en, "당시 추천", "SUGGESTED"), &rec_name, GOLD);
            let actual_color = match matched {
                Some(true) => POSITIVE,
                Some(false) => CAUTION,
                None => DIM,
            };
            ui_ledger_row(ui, tr(en, "실제 선택", "ACTUAL"), actual_text, actual_color);
            if let Some(advice) = &row.advice {
                ui_ledger_row(ui, "SOURCE", &advice.source, INK);
            }
            if let Some(meta) = row.advice.as_ref().and_then(|a| a.meta.as_ref()) {
                if !meta.applied_scope.is_empty() {
                    ui_ledger_row(
                        ui,
                        "FILTER",
                        &meta.applied_scope,
                        if meta.widened { CAUTION } else { MUTED },
                    );
                }
                if !meta.sample_note.is_empty() {
                    ui_ledger_row(ui, "SAMPLE", &meta.sample_note, MUTED);
                }
            }

            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui_button(
                    ui,
                    tr(en, "복기 프로필로 재분석", "Analyze with review profile"),
                    FrameTone::Gold,
                    coach.settings.ai_enabled,
                )
                .clicked()
                {
                    action = Some(HistoryAction::RequestReview(row.id.clone()));
                }
                let loading = coach.history_stats_loading(&row.id);
                let has_stats = coach.review_stats.contains_key(&row.id);
                let stats_label = if loading {
                    tr(en, "통계 이력 조회 중…", "Loading stats…")
                } else if has_stats {
                    tr(en, "커뮤니티 통계 새로고침", "Refresh community stats")
                } else {
                    tr(en, "커뮤니티 통계 이력 조회", "Load community stats")
                };
                if ui_button(ui, stats_label, FrameTone::Iron, !loading).clicked() {
                    action = Some(HistoryAction::RequestStats(row.id.clone()));
                }
            });
        },
    );

    if let Some(stats) = coach.review_stats.get(&row.id) {
        ui.add_space(10.0);
        show_community_stats(ui, stats, en);
    }

    ui.add_space(10.0);
    let is_reward = row.input["screen"] == "reward"
        && row.input["options"]
            .as_array()
            .is_some_and(|o| !o.is_empty());

    ui.label(
        RichText::new(tr(en, "당시 제시된 선택지", "Recorded Options & Reasoning"))
            .font(bold_font(15.5))
            .color(MUTED),
    );
    ui.add_space(4.0);
    if is_reward {
        reward::show(
            ui,
            &row.input,
            row.advice.as_ref(),
            row.actual.as_deref(),
            art,
            en,
            false,
            expanded_offer,
        );
    } else {
        let mut detail_flag = true;
        let mut route = None;
        live::show_screen(
            ui,
            &row.input,
            row.advice.as_ref(),
            art,
            en,
            &mut detail_flag,
            &mut route,
            expanded_offer,
        );
    }

    if let Some(result) = &row.review {
        ui.add_space(10.0);
        section_box(
            ui,
            tr(en, "복기 프로필 재분석 결과", "Review Profile Result"),
            FrameTone::Gold,
            |ui| {
                ui_bar_note(ui, GOLD_DIM, &result.source, GOLD);
                ui.add_space(4.0);
                if is_reward {
                    let mut review_exp = None;
                    reward::show(
                        ui,
                        &row.input,
                        Some(result),
                        row.actual.as_deref(),
                        art,
                        en,
                        true,
                        &mut review_exp,
                    );
                } else {
                    let mut detail_flag = true;
                    let mut route = None;
                    let mut review_exp = None;
                    live::show_screen(
                        ui,
                        &row.input,
                        Some(result),
                        art,
                        en,
                        &mut detail_flag,
                        &mut route,
                        &mut review_exp,
                    );
                }
            },
        );
    }

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coach::{Advice, OptionInsight, SimilarWinRun};
    use egui::{epaint::Shape, Pos2};

    #[test]
    fn two_pane_history_renders_match_status_and_community_stats_sparkline() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.set_offline(true);

        let frame = serde_json::json!({
            "screen": "reward",
            "run": {"character": "IRONCLAD", "act": 1, "floor": 4, "hp": 72, "maxHp": 80, "gold": 120},
            "options": [
                {"id": "ARMAMENTS", "modelId": "ARMAMENTS", "kind": "card", "name": "전투장비", "cost": 1, "description": "방어도를 5 얻습니다.", "enabled": true, "key": "reward:0:ARMAMENTS"},
                {"id": "SKIP", "kind": "skip", "name": "넘기기", "enabled": true, "key": "reward:1:SKIP"}
            ]
        });
        let advice = Advice {
            id: "row-1".into(),
            title: "카드 보상".into(),
            source: "Spire Codex · Pick Coach".into(),
            detail: "전투장비 추천".into(),
            choice: Some("reward:0:ARMAMENTS".into()),
            insights: vec![OptionInsight {
                key: "reward:0:ARMAMENTS".into(),
                id: "ARMAMENTS".into(),
                name: "전투장비".into(),
                rank: Some(1),
                win_rate: Some(28.4),
                pick_or_buy_rate: Some(41.0),
                ..Default::default()
            }],
            ..Default::default()
        };
        coach.history.push(HistoryRow {
            id: "row-1".into(),
            title: "4F · 카드 보상".into(),
            advice: Some(advice),
            review: None,
            actual: Some("전투장비".into()),
            input: frame,
        });
        coach.review_stats.insert(
            "row-1".into(),
            ReviewStats {
                entries: vec![EntityHistoryStat {
                    entity_type: "cards".into(),
                    entity_id: "ARMAMENTS".into(),
                    name: "전투장비".into(),
                    win_rate: Some(28.4),
                    pick_rate: Some(41.0),
                    elo: Some(1540.0),
                    sample: Some(1840),
                    trend: vec![
                        ("11-01".into(), 1490.0),
                        ("11-15".into(), 1520.0),
                        ("12-01".into(), 1540.0),
                    ],
                }],
                similar_runs: vec![SimilarWinRun {
                    id: "abc123".into(),
                    label: "A10 · Strength".into(),
                    summary: "전투장비, 폼멜 타격, 발화".into(),
                }],
                note: "Spire Codex 실시간 통계 이력 조회 완료".into(),
            },
        );

        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx);
        let mut art = ArtCache::new(ctx.clone());
        let mut selected = String::new();
        let mut expanded = None;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960.0, 900.0))),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = show(ui, &coach, &mut selected, &mut expanded, &mut art, false);
            });
        });
        let texts: Vec<String> = out
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect();

        assert_eq!(selected, "row-1");
        assert!(texts.iter().any(|t| t.contains("추천 일치")));
        assert!(texts.iter().any(|t| t.contains("1540")));
        assert!(texts.iter().any(|t| t.contains("A10 · Strength")));
    }
}
