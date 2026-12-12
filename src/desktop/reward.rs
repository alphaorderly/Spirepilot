use super::{
    art_cache::{art_key, option_key, ArtCache},
    live::drawers::{show_ai_explanation_card, show_ai_standby_card, show_inventory_drawers},
    metrics::{card_cost, details_toggle_button, option_thumbnail, scope_widened_banner},
    style_kit::{
        bevel_box, format_pct, item_card, three_column_strip, two_column_split_with, ui_bar_note,
        ui_cost_emblem, ui_divider, ui_kpi_card, ui_pill_badge, ui_stat_bar, wr_color, FrameTone,
    },
    theme::{
        bold_font, mono_font, tr, BG, DANGER, DIM, GOLD, GOLD_DIM, GOLD_STROKE, GOLD_TINT,
        HAIRLINE_STRONG, INK, MUTED, POSITIVE, SURFACE,
    },
};
use crate::coach::{plain, Advice, OptionInsight};
use eframe::egui::{self, vec2, Align, Color32, Layout, Margin, RichText, TextureHandle, Ui};
use serde_json::Value;

fn name(option: &Value) -> &str {
    option["name"]
        .as_str()
        .filter(|name| !name.is_empty())
        .or_else(|| option["id"].as_str())
        .unwrap_or("—")
}

pub(super) fn is_skip(option: &Value) -> bool {
    option["kind"]
        .as_str()
        .is_some_and(|k| k.eq_ignore_ascii_case("skip"))
        || option["id"]
            .as_str()
            .is_some_and(|id| id.eq_ignore_ascii_case("skip"))
}

fn portrait(ui: &mut Ui, texture: Option<&TextureHandle>, tone: FrameTone, size: egui::Vec2) {
    option_thumbnail(ui, texture, tone, size, 18.0, 1.0);
}

struct Offer<'a> {
    key: String,
    option: &'a Value,
    reason: &'a str,
    insight: Option<&'a OptionInsight>,
    all_insights: &'a [OptionInsight],
    recommended: bool,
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
        } else if is_skip(self.option) {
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

    fn show_metrics_row(&self, ui: &mut Ui, en: bool, expanded: bool) -> bool {
        let mut toggled = false;
        ui.horizontal(|ui| {
            let mut items: Vec<(String, String, Color32)> = Vec::new();
            if let Some(ins) = self.insight.filter(|i| i.better_when.is_none()) {
                if let Some(wr) = ins.win_rate {
                    items.push((
                        tr(en, "관측 승률", "Pick WR").to_owned(),
                        format!("{wr:.1}%"),
                        wr_color(ins, self.all_insights, self.recommended),
                    ));
                }
                if let Some(rate) = ins.pick_or_buy_rate {
                    items.push((
                        tr(en, "선택률", "Pick rate").to_owned(),
                        format_pct(rate),
                        INK,
                    ));
                }
                if let Some(cs) = ins.coach_score {
                    items.push((
                        tr(en, "추천 점수", "Score").to_owned(),
                        format!("{cs:.1}"),
                        GOLD,
                    ));
                } else if let Some(ds) = ins.draft_score {
                    items.push((
                        tr(en, "덱 추천도", "Draft").to_owned(),
                        format!("{ds:.1}%"),
                        GOLD,
                    ));
                } else if let Some(sc) = ins.codex_score {
                    items.push((tr(en, "점수", "Score").to_owned(), format!("{sc:.0}"), GOLD));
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
                    ui.label(RichText::new(meta).size(11.5).color(MUTED));
                }
            } else {
                for (idx, (lbl, val, color)) in items.iter().enumerate() {
                    if idx > 0 {
                        ui.label(RichText::new("·").size(11.5).color(DIM));
                    }
                    ui.label(RichText::new(lbl).size(11.5).color(MUTED));
                    ui.label(RichText::new(val).font(mono_font(12.0)).color(*color));
                }
            }

            if details_toggle_button(ui, expanded, self.recommended, 11.5, en) {
                toggled = true;
            }
        });
        toggled
    }

    fn show_drawer(&self, ui: &mut Ui, en: bool) {
        bevel_box(
            ui,
            FrameTone::Iron,
            BG,
            false,
            Margin::symmetric(14, 10),
            None,
            |ui| {
                let wide = ui.available_width() >= 420.0;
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
                                tr(en, "관측 승률", "Observed WR"),
                                (wr / 100.0) as f32,
                                &format!("{wr:.2}%"),
                                wr_color(ins, self.all_insights, self.recommended),
                            );
                        }
                        if let Some(rate) = ins.pick_or_buy_rate {
                            ui_stat_bar(
                                ui,
                                tr(en, "커뮤니티 선택률", "Pick rate"),
                                (rate / 100.0) as f32,
                                &format!("{rate:.2}%"),
                                GOLD,
                            );
                        }
                        if let Some(ds) = ins.draft_score {
                            ui_stat_bar(
                                ui,
                                tr(en, "덱 맞춤 추천도", "Draft score"),
                                (ds / 100.0) as f32,
                                &format!("{ds:.1}%"),
                                POSITIVE,
                            );
                        } else if let Some(cs) = ins.codex_score {
                            ui_stat_bar(
                                ui,
                                tr(en, "Codex 점수", "Codex score"),
                                (cs / 100.0).clamp(0.0, 1.0) as f32,
                                &format!("{cs:.0}"),
                                GOLD,
                            );
                        }
                        if let Some(lift) = ins.lift {
                            ui_stat_bar(
                                ui,
                                tr(en, "기대 승률 대비 차이", "Win Δ vs expected"),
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
                        for tier in &ins.card_tiers {
                            ui_bar_note(ui, GOLD, &tier.detail(en), MUTED);
                        }
                        if !ins.scope.is_empty() {
                            meta_parts.push(ins.scope.clone());
                        }
                        if !meta_parts.is_empty() {
                            ui_bar_note(ui, GOLD, &meta_parts.join(" · "), MUTED);
                        }
                    }
                    let description = plain(self.option["description"].as_str().unwrap_or(""));
                    if !description.is_empty() && description != name(self.option) {
                        ui_bar_note(ui, DIM, &description, INK);
                    }
                    if let Some(up) = self.option["upgradedDescription"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                    {
                        ui_bar_note(
                            ui,
                            POSITIVE,
                            &format!("{}: {}", tr(en, "강화 후", "Upgraded"), plain(up)),
                            POSITIVE,
                        );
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
                        cols[0].spacing_mut().item_spacing.y = 5.0;
                        draw_bars(&mut cols[0]);
                        cols[1].spacing_mut().item_spacing.y = 5.0;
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
        let mut toggled = false;
        let pad_v = if skip && !self.recommended { 10 } else { 12 };

        item_card(
            ui,
            tone,
            self.recommended,
            Margin::symmetric(14, pad_v),
            |ui| {
                ui.add_enabled_ui(self.option["enabled"] != false, |ui| {
                    ui.horizontal_top(|ui| {
                        if !skip {
                            if self.texture.is_some() {
                                portrait(ui, self.texture.as_ref(), tone, vec2(56.0, 48.0));
                                ui.add_space(6.0);
                            } else if let Some(cost) = card_cost(self.option) {
                                ui_cost_emblem(ui, &cost);
                                ui.add_space(4.0);
                            }
                        }

                        ui.vertical(|ui| {
                            ui.set_min_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 4.0;

                            // Top row: Name + cost (if portrait shown) + Top pick + Tier badge + Right-aligned RL % · ΔWR
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(name(self.option))
                                        .font(bold_font(if skip { 14.0 } else { 15.0 }))
                                        .color(if skip && !self.recommended {
                                            MUTED
                                        } else {
                                            INK
                                        }),
                                );
                                if !skip && self.texture.is_some() {
                                    if let Some(cost) = card_cost(self.option) {
                                        ui_cost_emblem(ui, &cost);
                                    }
                                }
                                if self.recommended {
                                    let tag = if skip {
                                        tr(en, "넘기기 추천", "Top skip")
                                    } else {
                                        tr(en, "1순위 추천", "Top pick")
                                    };
                                    ui_pill_badge(ui, tag, GOLD, GOLD_TINT, GOLD_STROKE);
                                }
                                if let Some(label) = self.insight.and_then(|i| i.tier_label(en)) {
                                    ui_pill_badge(ui, &label, INK, BG, HAIRLINE_STRONG);
                                }
                                if self.option["enabled"] == false {
                                    ui.label(
                                        RichText::new(tr(en, "선택 불가", "Unavailable"))
                                            .size(11.5)
                                            .color(DANGER),
                                    );
                                }

                                // Right-aligned RL prob & ΔWR
                                if let Some(ins) = self.insight {
                                    let mut rl_parts = Vec::new();
                                    if let Some(p) = ins.rl_prob {
                                        rl_parts.push(format!("RL {p:.0}%"));
                                    }
                                    if let Some(d) = ins.rl_delta_wr {
                                        rl_parts.push(super::style_kit::win_delta(d, en));
                                    }
                                    if !rl_parts.is_empty() {
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(rl_parts.join(" · "))
                                                        .font(mono_font(12.0))
                                                        .color(if self.recommended {
                                                            GOLD
                                                        } else {
                                                            MUTED
                                                        }),
                                                );
                                            },
                                        );
                                    }
                                }
                            });

                            let reason = self.short_reason(en);
                            if !reason.is_empty() {
                                ui.add(
                                    egui::Label::new(RichText::new(reason).size(12.0).color(MUTED))
                                        .wrap(),
                                );
                            }

                            if !skip || self.insight.is_some() {
                                ui_divider(ui, FrameTone::Iron);
                                if self.show_metrics_row(ui, en, expanded) {
                                    toggled = true;
                                }
                            }

                            if expanded {
                                ui.add_space(4.0);
                                self.show_drawer(ui, en);
                            }
                        });
                    });
                });
            },
        );
        toggled
    }
}

#[allow(clippy::too_many_arguments, dead_code)]
pub fn show(
    ui: &mut Ui,
    state: &Value,
    advice: Option<&Advice>,
    art: &mut ArtCache,
    en: bool,
    force_all_details: bool,
    expanded_offer: &mut Option<String>,
) -> usize {
    let mut detail_copy = force_all_details;
    show_with_layout(
        ui,
        state,
        advice,
        art,
        en,
        &mut detail_copy,
        expanded_offer,
        false,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn show_with_layout(
    ui: &mut Ui,
    state: &Value,
    advice: Option<&Advice>,
    art: &mut ArtCache,
    en: bool,
    force_all_details: &mut bool,
    expanded_offer: &mut Option<String>,
    show_right_column: bool,
    has_ai_explainer: bool,
) -> usize {
    let options = state["options"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let choice = advice.and_then(|a| a.choice.as_deref());
    let pick = choice.and_then(|key| options.iter().find(|o| option_key(o) == key));
    let rl = advice
        .and_then(|a| a.rl.as_ref())
        .filter(|r| r.coverage.is_supported());

    // Top 3 KPI cards matching `03-live-reward.svg`
    let wr_primary = rl
        .and_then(|r| r.win_rate)
        .map(|w| format!("{w:.1}%"))
        .unwrap_or_else(|| "—".into());
    let wr_sub = rl
        .and_then(|r| r.win_rate_delta)
        .filter(|d| d.abs() >= 0.05)
        .map(|d| {
            (
                format!("{d:+.1}%"),
                if d >= 0.0 { POSITIVE } else { DANGER },
            )
        })
        .or_else(|| {
            rl.and_then(|r| r.win_rate)
                .map(|_| (tr(en, "실시간 P(Win)", "P(Win) live").to_owned(), POSITIVE))
        });

    let top_pick_title = match pick {
        Some(option) => name(option).to_owned(),
        None if choice.is_some() => advice.map(|a| a.title.clone()).unwrap_or_default(),
        None => tr(en, "뚜렷한 우위가 없습니다", "No clear favorite").to_owned(),
    };
    let top_pick_ins = choice.and_then(|k| {
        advice
            .map(|a| a.insights.as_slice())
            .unwrap_or(&[])
            .iter()
            .find(|i| i.key == k)
    });
    let top_pick_sub = top_pick_ins.and_then(|ins| {
        let mut parts = Vec::new();
        if let Some(p) = ins.rl_prob {
            parts.push(format!("{p:.0}%"));
        }
        if let Some(d) = ins.rl_delta_wr {
            parts.push(super::style_kit::win_delta(d, en));
        }
        (!parts.is_empty()).then(|| (parts.join(" · "), POSITIVE))
    });

    let scope_primary = advice
        .and_then(|a| a.meta.as_ref())
        .map(|m| m.applied_scope.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("—");
    let scope_sub = advice.and_then(|a| a.meta.as_ref()).and_then(|m| {
        if let Some(arch) = &m.archetype {
            Some(arch.clone())
        } else if !m.sample_note.is_empty() {
            Some(
                m.sample_note
                    .strip_prefix("n=")
                    .map(|n| format!("{n} runs"))
                    .unwrap_or_else(|| m.sample_note.clone()),
            )
        } else {
            None
        }
    });

    if advice.is_some() {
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
                    wr_sub.as_ref().map(|(s, c)| (s.as_str(), *c)),
                    false,
                );
            },
            |ui| {
                ui_kpi_card(
                    ui,
                    tr(en, "1순위 RL 추천", "Top RL pick"),
                    None,
                    &top_pick_title,
                    if pick.is_some() { INK } else { MUTED },
                    top_pick_sub.as_ref().map(|(s, c)| (s.as_str(), *c)),
                    pick.is_some(),
                );
            },
            |ui| {
                ui_kpi_card(
                    ui,
                    tr(en, "Codex 통계 기준", "Codex stats scope"),
                    None,
                    scope_primary,
                    INK,
                    scope_sub.as_deref().map(|s| (s, DIM)),
                    false,
                );
            },
        );
        ui.add_space(14.0);
    }

    let empty_insights: &[OptionInsight] = &[];
    let all_insights = advice
        .map(|a| a.insights.as_slice())
        .unwrap_or(empty_insights);

    let mut render_offers = |ui: &mut Ui, force_details: &mut bool, art: &mut ArtCache| {
        bevel_box(
            ui,
            FrameTone::Iron,
            SURFACE,
            false,
            Margin::symmetric(18, 14),
            None,
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr(en, "제시된 카드", "Offered cards"))
                            .font(bold_font(15.0))
                            .color(INK),
                    );
                    if advice.is_some() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.checkbox(
                                force_details,
                                RichText::new(tr(
                                    en,
                                    "모든 후보 상세 펼치기",
                                    "Expand all candidate details",
                                ))
                                .size(11.5)
                                .color(DIM),
                            );
                        });
                    }
                });
                ui_divider(ui, FrameTone::Iron);
                ui.add_space(4.0);

                if let Some(meta) = advice.and_then(|a| a.meta.as_ref()) {
                    if scope_widened_banner(ui, meta, en, true) {
                        ui.add_space(4.0);
                    }
                }
                if let Some(a) = advice.filter(|a| !a.detail.is_empty()) {
                    ui.label(RichText::new(&a.detail).size(12.0).color(MUTED));
                    ui.add_space(6.0);
                }

                if options.is_empty() {
                    ui.label(tr(
                        en,
                        "선택할 수 있는 화면을 기다리는 중입니다.",
                        "Waiting for a decision screen.",
                    ));
                }

                for option in options {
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
                        texture: art_key(&state["run"], option).and_then(|k| art.get(&k)),
                    };
                    let is_expanded =
                        *force_details || expanded_offer.as_deref() == Some(offer.key.as_str());
                    if offer.show(ui, en, is_expanded) {
                        if expanded_offer.as_deref() == Some(offer.key.as_str()) {
                            *expanded_offer = None;
                        } else {
                            *expanded_offer = Some(offer.key);
                        }
                    }
                    ui.add_space(6.0);
                }

                if *force_details {
                    if let Some(advice) = advice {
                        for (label, reason) in &advice.options {
                            let matches = advice.options.iter().filter(|(n, _)| n == label).count();
                            if matches > 1 || !options.iter().any(|o| name(o) == label) {
                                ui_bar_note(ui, DIM, &format!("{label} · {reason}"), MUTED);
                            }
                        }
                    }
                }
            },
        );
    };

    if show_right_column {
        two_column_split_with(
            ui,
            660.0,
            0.65,
            14.0,
            art,
            |ui, art| render_offers(ui, force_all_details, art),
            |ui, art| {
                if !show_ai_explanation_card(ui, advice, en) {
                    show_ai_standby_card(ui, has_ai_explainer, en);
                }
                ui.add_space(12.0);
                show_inventory_drawers(ui, state, art, en);
            },
        );
    } else {
        render_offers(ui, force_all_details, art);
    }
    options.len()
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
            purchases: vec![],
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
            ..Default::default()
        }
    }

    fn render(width: f32, draw: impl Fn(&mut Ui, &mut ArtCache)) -> HashMap<String, Pos2> {
        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx);
        let mut art = ArtCache::new(ctx.clone());
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(width, 1600.))),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| draw(ui, &mut art));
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
        advice.insights[0].card_tiers = serde_json::from_value(serde_json::json!([{
            "id":"tier-card", "grade":"B", "basis":"acrossPatches", "scope":"solo", "offered":240, "baseCard":false
        }])).unwrap();
        for width in [960., 460.] {
            let text = render(width, |ui, art| {
                let mut expanded = Some("reward:2:DEADLY_POISON".to_owned());
                show(ui, &frame, Some(&advice), art, false, false, &mut expanded);
            });
            assert!(text.contains_key("뚜렷한 우위가 없습니다"));
            assert!(text.contains_key("긴 전투에서 반복해서 쓸 때"));
            assert!(text.contains_key("티어 B"));
            assert!(text
                .keys()
                .any(|t| t.contains("여러 패치 합산") && t.contains("제시 240회")));
            assert!(text.keys().any(|k| k.contains("세 번째 카드의 근거")));
            let [a, b, c, skip] = ["전략가", "탄성 플라스크", "맹독", "넘기기"].map(|s| text[s]);
            // Stacked horizontal STS2 panels preserve game order top-to-bottom at all widths
            assert!(a.y < b.y && b.y < c.y && c.y < skip.y);
            // Expanded stats drawer renders metrics & synergy bar for the selected candidate
            assert!(text.contains_key("58.40%"));
            assert!(text.keys().any(|k| k.contains("촉매")));
        }
    }
}
