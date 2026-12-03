use super::{
    art_cache::{art_key, option_key, ArtCache},
    style_kit::{
        bevel_box, format_pct, ui_bar_note, ui_cost_emblem, ui_divider, ui_stat_bar, wr_color,
        FrameTone,
    },
    theme::{
        bold_font, tr, CAUTION, DANGER, DIM, GOLD, GOLD_DIM, INK, MUTED, POSITIVE, SURFACE,
        SURFACE_ALT,
    },
};
use crate::coach::{plain, Advice, OptionInsight};
#[cfg(test)]
use crate::coach::HistoryRow;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, Layout, Margin, Rect, RichText, Sense,
    Stroke, TextureHandle, Ui,
};
use serde_json::Value;

fn name(option: &Value) -> &str {
    option["name"]
        .as_str()
        .filter(|name| !name.is_empty())
        .or_else(|| option["id"].as_str())
        .unwrap_or("—")
}

fn is_skip(option: &Value) -> bool {
    option["kind"]
        .as_str()
        .is_some_and(|k| k.eq_ignore_ascii_case("skip"))
        || option["id"]
            .as_str()
            .is_some_and(|id| id.eq_ignore_ascii_case("skip"))
}

fn card_cost(option: &Value) -> Option<String> {
    if option["costX"] == true || option["costsX"] == true {
        Some("X".to_owned())
    } else {
        option["cost"]
            .as_i64()
            .filter(|&n| n >= 0)
            .map(|n| n.to_string())
    }
}

fn actual_index(options: &[Value], actual: &str) -> Option<usize> {
    let mut matches = options.iter().enumerate().filter(|(_, o)| {
        name(o) == actual
            || option_key(o) == actual
            || o["id"] == actual
            || o["modelId"] == actual
            || (o["kind"] == "skip" && actual.eq_ignore_ascii_case("skip"))
    });
    let (index, _) = matches.next()?;
    matches.next().is_none().then_some(index)
}

fn portrait(ui: &mut Ui, texture: Option<&TextureHandle>, tone: FrameTone, size: egui::Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, Color32::from_rgb(16, 17, 22));
    if let Some(texture) = texture {
        let source = texture.size_vec2();
        let scale = (size.x / source.x).max(size.y / source.y);
        let uv = Rect::from_center_size(pos2(0.5, 0.5), size / (source * scale));
        p.image(texture.id(), rect.shrink(1.5), uv, Color32::WHITE);
    } else {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "◆",
            bold_font(18.0),
            DIM,
        );
    }
    p.rect_stroke(
        rect,
        3.0,
        Stroke::new(1.2_f32, tone.inner_stroke()),
        egui::StrokeKind::Inside,
    );
}

struct Offer<'a> {
    key: String,
    option: &'a Value,
    reason: &'a str,
    insight: Option<&'a OptionInsight>,
    all_insights: &'a [OptionInsight],
    recommended: bool,
    actual: bool,
    texture: Option<TextureHandle>,
}

impl Offer<'_> {
    fn tone(&self) -> FrameTone {
        if self.recommended {
            if is_skip(self.option) {
                FrameTone::Crimson
            } else {
                FrameTone::Gold
            }
        } else if is_skip(self.option) && self.insight.is_some() {
            FrameTone::Crimson
        } else {
            FrameTone::Iron
        }
    }

    fn short_reason(&self, en: bool) -> String {
        if let Some(ins) = self.insight {
            if let Some(condition) = &ins.better_when {
                return condition.clone();
            }
            if !ins.drivers.is_empty() {
                return format!(
                    "{}: {}",
                    tr(en, "시너지", "Synergy"),
                    ins.drivers.join(", ")
                );
            }
        }
        let description = plain(self.option["description"].as_str().unwrap_or(""));
        let evidence = self
            .reason
            .strip_suffix(&description)
            .and_then(|prefix| {
                prefix
                    .strip_suffix(" · ")
                    .or_else(|| prefix.is_empty().then_some(""))
            })
            .unwrap_or(self.reason)
            .trim();
        if !evidence.is_empty() {
            return evidence.to_owned();
        }
        if !description.is_empty() && description != name(self.option) {
            return description;
        }
        String::new()
    }

    fn show_metrics_row(
        &self,
        ui: &mut Ui,
        en: bool,
        expanded: bool,
    ) -> bool {
        let mut toggled = false;
        ui.horizontal(|ui| {
            let mut items: Vec<(String, String, Color32)> = Vec::new();
            if let Some(ins) = self.insight.filter(|i| i.better_when.is_none()) {
                if let Some(wr) = ins.win_rate {
                    items.push((
                        tr(en, "관측 승률", "PICK WR").to_owned(),
                        format!("{wr:.1}%"),
                        wr_color(ins, self.all_insights, self.recommended),
                    ));
                }
                if let Some(cs) = ins.coach_score {
                    items.push((
                        tr(en, "추천 점수", "SCORE").to_owned(),
                        format!("{cs:.1}"),
                        GOLD,
                    ));
                } else if let Some(ds) = ins.draft_score {
                    items.push((
                        tr(en, "덱 추천도", "DRAFT").to_owned(),
                        format!("{ds:.1}%"),
                        GOLD,
                    ));
                } else if let Some(sc) = ins.codex_score {
                    items.push((
                        tr(en, "점수", "SCORE").to_owned(),
                        format!("{sc:.0}"),
                        GOLD,
                    ));
                }
                if let Some(rate) = ins.pick_or_buy_rate {
                    items.push((
                        tr(en, "선택률", "PICK").to_owned(),
                        format_pct(rate),
                        INK,
                    ));
                }
            }
            if items.is_empty() {
                if let Some(card_type) = self.option["cardType"].as_str().filter(|s| !s.is_empty())
                {
                    let rarity = self.option["rarity"].as_str().unwrap_or("");
                    let meta = if rarity.is_empty() {
                        card_type.to_owned()
                    } else {
                        format!("{card_type} · {rarity}")
                    };
                    ui.label(RichText::new(meta).size(12.5).color(MUTED));
                }
            } else {
                for (idx, (lbl, val, color)) in items.iter().enumerate() {
                    if idx > 0 {
                        ui.label(RichText::new("|").size(12.0).color(DIM));
                    }
                    ui.label(RichText::new(lbl).size(12.0).color(MUTED));
                    ui.label(RichText::new(val).font(bold_font(13.0)).color(*color));
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let toggle_label = if expanded {
                    tr(en, "접기 ▲", "Hide ▲")
                } else {
                    tr(en, "상세 ▼", "Details ▼")
                };
                let color = if self.recommended || expanded {
                    GOLD
                } else {
                    MUTED
                };
                let resp = ui.add(
                    egui::Button::new(RichText::new(toggle_label).font(bold_font(12.5)).color(color))
                        .frame(false),
                );
                if resp.clicked() {
                    toggled = true;
                }
            });
        });
        toggled
    }

    fn show_drawer(&self, ui: &mut Ui, en: bool) {
        bevel_box(
            ui,
            FrameTone::Iron,
            SURFACE_ALT,
            true,
            Margin::symmetric(14, 12),
            None,
            |ui| {
                let wide = ui.available_width() >= 480.0;
                let has_bars = self.insight.is_some_and(|ins| {
                    ins.win_rate.is_some()
                        || ins.pick_or_buy_rate.is_some()
                        || ins.draft_score.is_some()
                        || ins.codex_score.is_some()
                        || ins.lift.is_some()
                });

                let draw_bars = |ui: &mut Ui| {
                    if let Some(ins) = self.insight {
                        if let Some(wr) = ins.win_rate {
                            ui_stat_bar(
                                ui,
                                tr(en, "관측 승률", "OBSERVED WIN RATE"),
                                (wr / 100.0) as f32,
                                &format!("{wr:.2}%"),
                                wr_color(ins, self.all_insights, self.recommended),
                            );
                        }
                        if let Some(rate) = ins.pick_or_buy_rate {
                            ui_stat_bar(
                                ui,
                                tr(en, "커뮤니티 선택률", "PICK RATE"),
                                (rate / 100.0) as f32,
                                &format!("{rate:.2}%"),
                                GOLD,
                            );
                        }
                        if let Some(ds) = ins.draft_score {
                            ui_stat_bar(
                                ui,
                                tr(en, "덱 맞춤 추천도", "DRAFT ADVICE"),
                                (ds / 100.0) as f32,
                                &format!("{ds:.1}%"),
                                POSITIVE,
                            );
                        } else if let Some(cs) = ins.codex_score {
                            ui_stat_bar(
                                ui,
                                tr(en, "Codex 점수", "CODEX SCORE"),
                                (cs / 100.0).clamp(0.0, 1.0) as f32,
                                &format!("{cs:.0}"),
                                GOLD,
                            );
                        }
                        if let Some(lift) = ins.lift {
                            ui_stat_bar(
                                ui,
                                tr(en, "기대 승률 대비 차이", "Difference from expected win rate"),
                                ((lift + 15.0) / 30.0).clamp(0.0, 1.0) as f32,
                                &super::style_kit::win_delta(lift, en),
                                if lift >= 0.0 { POSITIVE } else { DANGER },
                            );
                        }
                    }
                };

                let draw_notes = |ui: &mut Ui| {
                    if let Some(ins) = self.insight {
                        if !ins.drivers.is_empty() {
                            ui_bar_note(
                                ui,
                                POSITIVE,
                                &format!(
                                    "+ {}: {}",
                                    tr(en, "시너지 항목", "Synergy"),
                                    ins.drivers.join(", ")
                                ),
                                INK,
                            );
                        }
                        let mut meta_parts = Vec::new();
                        let counts = super::style_kit::choice_sample(ins, "reward", en);
                        if !counts.is_empty() {
                            meta_parts.push(counts);
                        }
                        if let Some(tier) = &ins.tier {
                            meta_parts.push(format!("{} {tier}", tr(en, "등급", "Tier")));
                        }
                        if !ins.scope.is_empty() {
                            meta_parts.push(ins.scope.clone());
                        }
                        if !meta_parts.is_empty() {
                            ui_bar_note(ui, GOLD, &meta_parts.join("  ·  "), MUTED);
                        }
                    }
                    let description = plain(self.option["description"].as_str().unwrap_or(""));
                    if !description.is_empty() && description != name(self.option) {
                        ui_bar_note(ui, DIM, &description, INK);
                    }
                    let evidence = self
                        .reason
                        .strip_suffix(&description)
                        .and_then(|prefix| {
                            prefix
                                .strip_suffix(" · ")
                                .or_else(|| prefix.is_empty().then_some(""))
                        })
                        .unwrap_or(self.reason)
                        .trim();
                    if !evidence.is_empty() {
                        ui_bar_note(ui, GOLD_DIM, evidence, MUTED);
                    }
                };

                if wide && has_bars {
                    ui.columns(2, |cols| {
                        cols[0].spacing_mut().item_spacing.y = 6.0;
                        draw_bars(&mut cols[0]);
                        cols[1].spacing_mut().item_spacing.y = 7.0;
                        draw_notes(&mut cols[1]);
                    });
                } else {
                    if has_bars {
                        draw_bars(ui);
                        ui_divider(ui, FrameTone::Iron);
                    }
                    draw_notes(ui);
                }
            },
        );
    }

    fn show(&self, ui: &mut Ui, en: bool, expanded: bool) -> bool {
        let tone = self.tone();
        let skip = is_skip(self.option);
        let corner_tab = if self.recommended {
            Some(if skip {
                tr(en, "★ 넘기기", "★ Skip")
            } else {
                tr(en, "★ 추천", "★ Suggested")
            })
        } else {
            None
        };

        let mut toggled = false;
        let pad_v = if skip && !self.recommended { 10 } else { 13 };
        let resp = bevel_box(
            ui,
            tone,
            SURFACE,
            true,
            Margin::symmetric(15, pad_v),
            corner_tab,
            |ui| {
                ui.add_enabled_ui(self.option["enabled"] != false, |ui| {
                    ui.horizontal_top(|ui| {
                        if !skip {
                            let art_size = if ui.available_width() >= 420.0 {
                                vec2(92.0, 78.0)
                            } else {
                                vec2(74.0, 64.0)
                            };
                            portrait(ui, self.texture.as_ref(), tone, art_size);
                            ui.add_space(6.0);
                        }

                        ui.vertical(|ui| {
                            ui.set_min_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 5.0;

                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(name(self.option))
                                        .font(bold_font(if skip { 16.5 } else { 19.0 }))
                                        .color(if self.recommended { INK } else { INK }),
                                );
                                if let Some(cost) = card_cost(self.option) {
                                    ui_cost_emblem(ui, &cost);
                                }
                                if self.actual {
                                    ui.label(
                                        RichText::new(format!(
                                            "◆ {}",
                                            tr(en, "실제 선택", "Actual choice")
                                        ))
                                        .font(bold_font(12.5))
                                        .color(POSITIVE),
                                    );
                                }
                                if self.option["enabled"] == false {
                                    ui.label(
                                        RichText::new(tr(en, "선택 불가", "Unavailable"))
                                            .size(12.0)
                                            .color(DANGER),
                                    );
                                }
                            });

                            let reason = self.short_reason(en);
                            if !reason.is_empty() {
                                ui.add(egui::Label::new(RichText::new(reason).size(13.5).color(INK)).wrap());
                            }

                            ui_divider(ui, tone);
                            if self.show_metrics_row(ui, en, expanded) {
                                toggled = true;
                            }
                        });
                    });
                });
            },
        );
        // Reserve clean vertical spacing between offer cards
        let _ = resp;
        if expanded {
            ui.add_space(2.0);
            self.show_drawer(ui, en);
        }
        toggled
    }
}

pub fn show(
    ui: &mut Ui,
    state: &Value,
    advice: Option<&Advice>,
    actual: Option<&str>,
    art: &mut ArtCache,
    en: bool,
    force_all_details: bool,
    expanded_offer: &mut Option<String>,
) -> usize {
    let options = state["options"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let choice = advice.and_then(|a| a.choice.as_deref());
    let pick = choice.and_then(|key| options.iter().find(|o| option_key(o) == key));

    if let Some(advice) = advice {
        let title = match pick {
            Some(option) => format!("{} · {}", tr(en, "추천", "Suggested"), name(option)),
            None if choice.is_some() => advice.title.clone(),
            None => tr(en, "뚜렷한 우위가 없습니다", "No clear favorite").to_owned(),
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(title).font(bold_font(22.0)).color(if pick.is_some() {
                GOLD
            } else {
                INK
            }));
            if let Some(meta) = &advice.meta {
                if let Some(arch) = &meta.archetype {
                    ui.label(RichText::new("|").color(DIM));
                    ui.label(
                        RichText::new(format!("{}: {arch}", tr(en, "아키타입", "Archetype")))
                            .size(13.0)
                            .color(MUTED),
                    );
                }
            }
        });
        if let Some(meta) = &advice.meta {
            if meta.widened && !meta.requested_scope.is_empty() && !meta.applied_scope.is_empty() {
                ui_bar_note(
                    ui,
                    CAUTION,
                    &if en {
                        format!(
                            "Patch sample insufficient ({}) -> widened to {}",
                            meta.requested_scope, meta.applied_scope
                        )
                    } else {
                        format!(
                            "패치 표본 부족({})으로 {} 전체 기준 적용",
                            meta.requested_scope, meta.applied_scope
                        )
                    },
                    CAUTION,
                );
            }
        }
        if !advice.detail.is_empty()
        {
            ui.label(RichText::new(&advice.detail).size(13.0).color(MUTED));
        }
    } else if options.is_empty() {
        ui.label(tr(
            en,
            "선택할 수 있는 화면을 기다리는 중입니다.",
            "Waiting for a decision screen.",
        ));
    }

    let actual_pick = actual.and_then(|value| actual_index(options, value));
    if let Some(value) = actual.filter(|_| actual_pick.is_none()) {
        ui.label(
            RichText::new(format!(
                "◆ {} · {value}",
                tr(en, "실제 선택", "Actual choice")
            ))
            .font(bold_font(13.5))
            .color(POSITIVE),
        );
    }
    ui.add_space(6.0);

    let empty_insights: &[OptionInsight] = &[];
    let all_insights = advice.map(|a| a.insights.as_slice()).unwrap_or(empty_insights);

    for (index, option) in options.iter().enumerate() {
        let key = option_key(option).to_owned();
        let insight = all_insights.iter().find(|i| i.key == key);
        let reason = advice
            .map(|a| a.option_reason(&key, name(option)))
            .unwrap_or("");
        let offer = Offer {
            key: key.clone(),
            option,
            reason,
            insight,
            all_insights,
            recommended: choice == Some(key.as_str()),
            actual: actual_pick == Some(index),
            texture: art_key(&state["run"], option).and_then(|k| art.get(&k)),
        };
        let is_expanded = force_all_details || expanded_offer.as_deref() == Some(offer.key.as_str());
        if offer.show(ui, en, is_expanded) {
            if expanded_offer.as_deref() == Some(offer.key.as_str()) {
                *expanded_offer = None;
            } else {
                *expanded_offer = Some(offer.key);
            }
        }
        ui.add_space(6.0);
    }

    if force_all_details {
        if let Some(advice) = advice {
            for (label, reason) in &advice.options {
                let matches = advice.options.iter().filter(|(n, _)| n == label).count();
                if matches > 1 || !options.iter().any(|o| name(o) == label) {
                    ui_bar_note(ui, DIM, &format!("{label} · {reason}"), MUTED);
                }
            }
        }
    }
    options.len()
}

#[cfg(test)]
pub fn history(ui: &mut Ui, row: &HistoryRow, art: &mut ArtCache, en: bool) {
    ui.push_id(&row.id, |ui| {
        ui.label(
            RichText::new(tr(en, "당시 추천", "At the time"))
                .font(bold_font(15.0))
                .color(MUTED),
        );
        let mut ignored = None;
        show(
            ui,
            &row.input,
            row.advice.as_ref(),
            row.actual.as_deref(),
            art,
            en,
            true,
            &mut ignored,
        );
        if let Some(result) = &row.review {
            re_ui::SectionCollapsingHeader::new(tr(en, "복기 결과", "Review result")).show(
                ui,
                |ui| {
                    let mut ignored = None;
                    show(
                        ui,
                        &row.input,
                        Some(result),
                        row.actual.as_deref(),
                        art,
                        en,
                        true,
                        &mut ignored,
                    );
                },
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{epaint::Shape, Pos2};
    use std::collections::HashMap;

    fn replay() -> Value {
        serde_json::json!({
            "protocol": 1,
            "gameVersion": "v0.111.1",
            "session": "unit-test",
            "connected": true,
            "screen": "reward",
            "run": {
                "character": "SILENT",
                "players": 1,
                "floor": 3,
                "act": 1,
                "hp": 70,
                "maxHp": 70,
                "gold": 134,
                "deck": [],
                "relics": [],
                "potions": []
            },
            "options": [
                {"id": "TACTICIAN", "modelId": "TACTICIAN", "kind": "card", "name": "전략가", "description": "교활.", "enabled": true, "cost": 3, "key": "reward:0:TACTICIAN"},
                {"id": "BOUNCING_FLASK", "modelId": "BOUNCING_FLASK", "kind": "card", "name": "탄성 플라스크", "description": "무작위 적에게 중독을 3만큼 3번 부여합니다.", "enabled": true, "cost": 2, "key": "reward:1:BOUNCING_FLASK"},
                {"id": "DEADLY_POISON", "modelId": "DEADLY_POISON", "kind": "card", "name": "맹독", "description": "중독을 5 부여합니다.", "enabled": true, "cost": 1, "key": "reward:2:DEADLY_POISON"},
                {"id": "SKIP", "kind": "skip", "name": "넘기기", "description": "넘기기", "enabled": true, "key": "reward:3:SKIP"}
            ],
            "enemies": [],
            "map": {},
            "seq": 1
        })
    }

    fn advice() -> Advice {
        Advice {
            combat_plan: None,
            id: "reward".into(),
            title: "카드 보상".into(),
            source: "Spire Codex · Pick Coach".into(),
            detail: "비교 근거".into(),
            choice: None,
            routes: vec![],
            insights: vec![OptionInsight {
                key: "reward:2:DEADLY_POISON".into(),
                id: "DEADLY_POISON".into(),
                name: "맹독".into(),
                rank: Some(1),
                win_rate: Some(58.4),
                pick_or_buy_rate: Some(68.2),
                coach_score: Some(81.5),
                sample: Some(1840),
                drivers: vec!["촉매".into()],
                summary: "중독 덱 핵심".into(),
                ..Default::default()
            }],
            meta: None,
            options: vec![
                ("맹독".into(), "세 번째 카드의 근거".into()),
                ("전략가".into(), "첫 번째 카드의 근거".into()),
            ],
        }
    }

    fn render(width: f32, draw: impl Fn(&mut Ui, &mut ArtCache)) -> HashMap<String, Pos2> {
        use re_ui::UiExt as _;
        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx);
        let mut art = ArtCache::new(ctx.clone());
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 1600.))),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.list_item_scope("test", |ui| draw(ui, &mut art));
            });
        });
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn live_replay_keeps_game_order_and_expands_selected_stats_drawer() {
        let frame = replay();
        let mut advice = advice();
        advice.insights[0].better_when = Some("긴 전투에서 반복해서 쓸 때".into());
        for width in [960., 460.] {
            let text = render(width, |ui, art| {
                let mut expanded = Some("reward:2:DEADLY_POISON".to_owned());
                show(ui, &frame, Some(&advice), None, art, false, false, &mut expanded);
            });
            assert!(text.contains_key("뚜렷한 우위가 없습니다"));
            assert!(text.contains_key("긴 전투에서 반복해서 쓸 때"));
            assert!(text.keys().any(|k| k.contains("세 번째 카드의 근거")));
            let [a, b, c, skip] = ["전략가", "탄성 플라스크", "맹독", "넘기기"].map(|s| text[s]);
            // Stacked horizontal STS2 panels preserve game order top-to-bottom at all widths
            assert!(a.y < b.y && b.y < c.y && c.y < skip.y);
            // Expanded stats drawer renders metrics & synergy bar for the selected candidate
            assert!(text.contains_key("58.40%"));
            assert!(text.keys().any(|k| k.contains("촉매")));
        }
    }

    #[test]
    fn historical_reward_distinguishes_the_recommendation_and_the_actual_skip() {
        let frame = replay();
        let mut advice = advice();
        advice.choice = Some(option_key(&frame["options"][2]).to_owned());
        let row = HistoryRow {
            id: "old".into(),
            title: "3F".into(),
            advice: Some(advice),
            input: frame,
            actual: Some("Skip".into()),
            review: None,
        };
        let text = render(960., |ui, art| history(ui, &row, art, false));
        assert!(text.contains_key("당시 추천") && text.contains_key("추천 · 맹독"));
        assert!(text.contains_key("★ 추천"));
        assert!(text.keys().any(|k| k.contains("실제 선택")));
    }

    #[test]
    fn review_keeps_both_the_original_and_revised_explanations() {
        let mut review = advice();
        review.detail = "Revisited with a review profile".into();
        let row = HistoryRow {
            id: "reviewed".into(),
            title: "3F".into(),
            advice: Some(advice()),
            input: replay(),
            actual: None,
            review: Some(review),
        };
        let text = render(720., |ui, art| history(ui, &row, art, true));
        for label in [
            "At the time",
            "비교 근거",
            "Review result",
            "Revisited with a review profile",
        ] {
            assert!(text.contains_key(label), "missing {label}");
        }
    }
}
