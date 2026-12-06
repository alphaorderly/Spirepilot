mod combat;
mod drawers;
mod map;

use super::{
    art_cache::{art_key, option_key, ArtCache},
    metrics::{card_cost, details_toggle_button, option_thumbnail, scope_widened_banner},
    style_kit::{
        bevel_box, choice_rate_label, format_pct, observed_win_label,
        paint_brand_emblem, ui_bar_note, ui_button, ui_cost_emblem, ui_divider,
        ui_stat_bar, wr_color, FrameTone,
    },
    theme::{
        bold_font, tr, DANGER, DIM, GOLD, GOLD_DIM, INK, MUTED, POSITIVE, SURFACE,
        SURFACE_ALT,
    },
};
use crate::coach::{map_entry_label_in_context, plain, Advice, OptionInsight};
use eframe::egui::{self, vec2, Align, FontId, Layout, Margin, RichText, Sense, TextureHandle, Ui};
use serde_json::Value;

use combat::show_combat;
pub use drawers::show_inventory_drawers;
use map::show_map;


pub(super) fn option_name(option: &Value) -> &str {
    option["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| option["id"].as_str())
        .unwrap_or("—")
}

pub(super) fn item_art(ui: &mut Ui, texture: Option<&TextureHandle>, tone: FrameTone, size: egui::Vec2) {
    option_thumbnail(ui, texture, tone, size, 18.0, 1.1);
}

/// Waiting / disconnected hero screen when no game session is active.
pub fn show_waiting(ui: &mut Ui, en: bool) -> bool {
    let mut open_settings = false;
    ui.add_space(16.0);
    bevel_box(
        ui,
        FrameTone::Iron,
        SURFACE,
        true,
        Margin::symmetric(24, 24),
        None,
        |ui| {
            ui.horizontal(|ui| {
                let (emblem, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                paint_brand_emblem(ui.painter(), emblem);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(tr(en, "게임 연결 대기 중", "Waiting for Slay the Spire 2"))
                            .font(bold_font(21.0))
                            .color(GOLD),
                    );
                    ui.label(
                        RichText::new(tr(
                            en,
                            "Spirepilot 브리지를 설치하고 게임을 실행하면 현재 게임 상태를 볼 수 있습니다.",
                            "Install the Spirepilot bridge and start the game to view its current state.",
                        ))
                        .size(13.5)
                        .color(MUTED),
                    );
                });
            });
            ui.add_space(12.0);
            ui_divider(ui, FrameTone::Iron);
            ui.add_space(8.0);
            ui_bar_note(
                ui,
                GOLD_DIM,
                tr(
                    en,
                    "카드 보상 · 상점 · 전투 · 지도 · 이벤트 · 휴식 화면을 실시간으로 분석합니다.",
                    "Analyzes card rewards, merchant shops, combat, map routes, events, and rest sites live.",
                ),
                INK,
            );
            ui.add_space(10.0);
            if ui_button(
                ui,
                tr(en, "게임 연결 설정 열기", "Open connection settings"),
                FrameTone::Gold,
                true,
            )
            .clicked()
            {
                open_settings = true;
            }
        },
    );
    open_settings
}

/// Renders all non-reward live decision screens (`combat`, `shop`, `map`, `event`, `ancient`, `rest`, `upgrade`, `selection`).
#[allow(clippy::too_many_arguments)]
pub fn show_screen(
    ui: &mut Ui,
    state: &Value,
    advice: Option<&Advice>,
    art: &mut ArtCache,
    en: bool,
    detail: &mut bool,
    selected_route: &mut Option<String>,
    expanded_offer: &mut Option<String>,
) {
    let screen = state["screen"].as_str().unwrap_or("");
    if let Some(advice) = advice.filter(|a| screen == "map" && !a.routes.is_empty()) {
        show_map(ui, state, advice, en, selected_route);
        return;
    }
    match screen {
        "combat" => show_combat(ui, state, advice, art, en, *detail, expanded_offer),
        "shop" => show_shop(ui, state, advice, art, en, *detail, expanded_offer),
        _ => show_generic_options(ui, state, advice, art, en, *detail, expanded_offer),
    }

    if let Some(advice) = advice {
        if advice.combat_plan.is_none() && !advice.detail.is_empty() {
            ui_bar_note(ui, GOLD_DIM, &advice.detail, INK);
        }
        ui.add_space(4.0);
        ui.checkbox(
            detail,
            tr(en, "모든 후보 상세 펼치기", "Expand all candidate details"),
        );
    }
}


fn show_shop(
    ui: &mut Ui,
    state: &Value,
    advice: Option<&Advice>,
    art: &mut ArtCache,
    en: bool,
    force_details: bool,
    expanded_offer: &mut Option<String>,
) {
    let choice = advice.and_then(|a| a.choice.as_deref());

    if let Some(meta) = advice.and_then(|a| a.meta.as_ref()) {
        if !meta.deck_suggestions.is_empty() || meta.widened {
            bevel_box(
                ui,
                FrameTone::Iron,
                SURFACE_ALT,
                false,
                Margin::symmetric(14, 10),
                None,
                |ui| {
                    if !meta.deck_suggestions.is_empty() {
                        ui_bar_note(
                            ui,
                            POSITIVE,
                            &format!(
                                "{}: {}",
                                tr(en, "유사 승리 덱 핵심", "Winning deck staples"),
                                meta.deck_suggestions
                                    .iter()
                                    .take(6)
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                            INK,
                        );
                    }
                    scope_widened_banner(ui, meta, en, false);
                },
            );
            ui.add_space(8.0);
        }
    }

    show_option_cards(
        ui,
        state,
        advice,
        art,
        en,
        force_details,
        expanded_offer,
        tr(en, "1순위 구매", "Top buy"),
        choice,
    );
}


fn show_generic_options(
    ui: &mut Ui,
    state: &Value,
    advice: Option<&Advice>,
    art: &mut ArtCache,
    en: bool,
    force_details: bool,
    expanded_offer: &mut Option<String>,
) {
    let choice = advice.and_then(|a| a.choice.as_deref());
    let prompt = state["prompt"].as_str().unwrap_or("");
    if !prompt.is_empty() {
        ui_bar_note(ui, GOLD, &plain(prompt), INK);
        ui.add_space(6.0);
    }

    if let Some(meta) = advice.and_then(|a| a.meta.as_ref()) {
        if scope_widened_banner(ui, meta, en, false) {
            ui.add_space(6.0);
        }
    }

    show_option_cards(
        ui,
        state,
        advice,
        art,
        en,
        force_details,
        expanded_offer,
        tr(en, "1순위 추천", "Top pick"),
        choice,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show_option_cards(
    ui: &mut Ui,
    state: &Value,
    advice: Option<&Advice>,
    art: &mut ArtCache,
    en: bool,
    force_details: bool,
    expanded_offer: &mut Option<String>,
    top_tab: &str,
    choice: Option<&str>,
) {
    let screen = state["screen"].as_str().unwrap_or("");
    let run = &state["run"];
    let options = state["options"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();

    if options.is_empty() {
        if let Some(advice) = advice {
            bevel_box(
                ui,
                FrameTone::Iron,
                SURFACE,
                true,
                Margin::symmetric(16, 14),
                None,
                |ui| {
                    ui.label(
                        RichText::new(&advice.title)
                            .font(bold_font(20.0))
                            .color(GOLD),
                    );
                    if !advice.detail.is_empty() {
                        ui.add_space(4.0);
                        ui.label(RichText::new(&advice.detail).color(INK));
                    }
                },
            );
        } else {
            ui.label(tr(
                en,
                "선택할 수 있는 화면을 기다리는 중입니다.",
                "Waiting for a decision screen.",
            ));
        }
        return;
    }

    let empty_insights: &[OptionInsight] = &[];
    let all_insights = advice
        .map(|a| a.insights.as_slice())
        .unwrap_or(empty_insights);

    // Put recommended option first visually on shop/combat if helpful, or keep natural order with #1 highlighted.
    // Preserving game order avoids disorienting the player while gold double-bevel makes #1 pop instantly.
    for option in options {
        let key = option_key(option).to_owned();
        let pick_order = advice.and_then(|a| a.pick_order(&key));
        let is_recommended = advice.is_some_and(|a| a.is_chosen(&key)) || choice == Some(key.as_str());
        let tab_label = pick_order
            .map(|order| format!("{} #{order}", tr(en, "추천", "Pick")))
            .unwrap_or_else(|| top_tab.to_owned());
        let enabled = option["enabled"] != false;
        let insight = all_insights.iter().find(|i| i.key == key);
        let reason = advice
            .map(|a| a.option_reason(&key, option_name(option)))
            .unwrap_or("");
        let tone = if is_recommended {
            FrameTone::Gold
        } else {
            FrameTone::Iron
        };
        let texture = art_key(run, option).and_then(|k| art.get(&k));
        let is_expanded = force_details || expanded_offer.as_deref() == Some(key.as_str());

        let mut toggled = false;
        bevel_box(
            ui,
            tone,
            SURFACE,
            false,
            Margin::symmetric(16, 12),
            is_recommended.then_some(tab_label.as_str()),
            |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    ui.horizontal_top(|ui| {
                        if texture.is_some()
                            || matches!(
                                option["kind"].as_str().unwrap_or(""),
                                "card" | "relic" | "potion"
                            )
                        {
                            item_art(ui, texture.as_ref(), tone, vec2(64.0, 56.0));
                            ui.add_space(8.0);
                        }
                        ui.vertical(|ui| {
                            ui.set_min_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 6.0;

                            ui.horizontal_wrapped(|ui| {
                                let title = if screen == "map" && option["col"].is_number() {
                                    map_entry_label_in_context(option, options, en)
                                } else {
                                    option_name(option).to_owned()
                                };
                                ui.label(
                                    RichText::new(title)
                                        .font(bold_font(17.5))
                                        .color(if is_recommended { GOLD } else { INK }),
                                );
                                // Energy cost emblem (combat/upgrade/selection) vs Gold cost (shop)
                                if let Some(label) = insight.and_then(|i| i.tier_label(en)) {
                                    ui.label(RichText::new(label).font(bold_font(13.0)).color(INK));
                                }
                                if screen == "shop" {
                                    if let Some(cost) = option["cost"].as_i64() {
                                        let gold_col = if enabled { GOLD } else { DANGER };
                                        ui.label(
                                            RichText::new(format!("{cost}G"))
                                                .font(bold_font(14.0))
                                                .color(gold_col),
                                        );
                                    }
                                    if option["onSale"] == true {
                                        ui.label(
                                            RichText::new(tr(en, "할인", "SALE"))
                                                .font(bold_font(12.0))
                                                .color(POSITIVE),
                                        );
                                    }
                                } else if option["kind"] == "card" {
                                    if let Some(c) = card_cost(option) {
                                        ui_cost_emblem(ui, &c);
                                    }
                                }
                                if !enabled {
                                    ui.label(
                                        RichText::new(tr(en, "선택 불가", "Unavailable"))
                                            .size(12.0)
                                            .color(DANGER),
                                    );
                                }
                                if !is_recommended {
                                    if let Some(rank) = insight.and_then(|i| i.rank) {
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format!("#{rank}"))
                                                        .font(bold_font(13.5))
                                                        .color(MUTED),
                                                );
                                            },
                                        );
                                    }
                                }
                            });

                            // Concise line
                            let summary = insight
                                .map(|i| {
                                    if !i.drivers.is_empty() {
                                        format!(
                                            "{}: {}",
                                            tr(en, "시너지", "Synergy"),
                                            i.drivers.join(", ")
                                        )
                                    } else if !i.summary.is_empty() {
                                        i.summary.clone()
                                    } else {
                                        plain(option["description"].as_str().unwrap_or(""))
                                    }
                                })
                                .unwrap_or_else(|| {
                                    if !reason.is_empty() {
                                        reason.to_owned()
                                    } else {
                                        plain(option["description"].as_str().unwrap_or(""))
                                    }
                                });
                            if !summary.is_empty() && summary != option_name(option) {
                                let mut job = egui::text::LayoutJob::simple(
                                    summary.clone(),
                                    FontId::proportional(13.0),
                                    MUTED,
                                    ui.available_width(),
                                );
                                job.wrap.max_rows = 2;
                                ui.add(egui::Label::new(job).wrap())
                                    .on_hover_text(summary);
                            }

                            // Metrics + Details toggle strip
                            let has_metrics = insight.is_some_and(|i| {
                                i.rl_prob.is_some()
                                    || i.rl_delta_wr.is_some()
                                    || i.win_rate.is_some()
                                    || i.pick_or_buy_rate.is_some()
                                    || i.lift.is_some()
                            });
                            let has_drawer_content = has_metrics
                                || insight.is_some_and(|i| !i.card_tiers.is_empty())
                                || !plain(option["description"].as_str().unwrap_or("")).is_empty()
                                || option["upgradedDescription"]
                                    .as_str()
                                    .is_some_and(|s| !s.is_empty());

                            if has_drawer_content {
                                ui_divider(ui, tone);
                                ui.horizontal(|ui| {
                                    if let Some(ins) = insight {
                                        let mut first = true;
                                        if let Some(prob) = ins.rl_prob {
                                            ui.label(RichText::new("RL").size(12.0).color(MUTED));
                                            ui.label(
                                                RichText::new(format!("{prob:.0}%"))
                                                    .font(bold_font(13.0))
                                                    .color(if is_recommended { GOLD } else { INK }),
                                            );
                                            first = false;
                                        }
                                        if let Some(delta) = ins.rl_delta_wr {
                                            if !first {
                                                ui.label(RichText::new("|").color(DIM));
                                            }
                                            ui.label(RichText::new("ΔWR").size(12.0).color(MUTED));
                                            ui.label(
                                                RichText::new(super::style_kit::win_delta(delta, en))
                                                    .font(bold_font(13.0))
                                                    .color(if delta >= 0.0 {
                                                        POSITIVE
                                                    } else {
                                                        DANGER
                                                    }),
                                            );
                                            first = false;
                                        }
                                        if screen != "shop" {
                                            if let Some(wr) = ins.win_rate {
                                                if !first {
                                                    ui.label(RichText::new("|").color(DIM));
                                                }
                                                ui.label(
                                                    RichText::new(observed_win_label(ins, en))
                                                        .size(12.0)
                                                        .color(MUTED),
                                                );
                                                ui.label(
                                                    RichText::new(format!("{wr:.1}%"))
                                                        .font(bold_font(13.0))
                                                        .color(wr_color(
                                                            ins,
                                                            all_insights,
                                                            is_recommended,
                                                        )),
                                                );
                                                first = false;
                                            }
                                        }
                                        if let Some(rate) = ins.pick_or_buy_rate {
                                            if !first {
                                                ui.label(RichText::new("|").color(DIM));
                                            }
                                            let lbl = choice_rate_label(ins, screen, en);
                                            ui.label(RichText::new(lbl).size(12.0).color(MUTED));
                                            ui.label(
                                                RichText::new(format_pct(rate))
                                                    .font(bold_font(13.0))
                                                    .color(INK),
                                            );
                                            first = false;
                                        }
                                        if screen != "shop" {
                                            if let Some(lift) = ins.lift {
                                                if !first {
                                                    ui.label(RichText::new("|").color(DIM));
                                                }
                                                ui.label(RichText::new(tr(en, "승률 차이", "Win Δ")).size(12.0).color(MUTED));
                                                ui.label(
                                                    RichText::new(super::style_kit::win_delta(lift, en))
                                                        .font(bold_font(13.0))
                                                        .color(if lift >= 0.0 {
                                                            POSITIVE
                                                        } else {
                                                            DANGER
                                                        }),
                                                );
                                            }
                                        }
                                    }
                                    if details_toggle_button(ui, is_expanded, is_recommended, 12.0, en) {
                                        toggled = true;
                                    }
                                });
                            }
                        });
                    });
                });
            },
        );

        if is_expanded {
            ui.add_space(2.0);
            bevel_box(
                ui,
                FrameTone::Iron,
                SURFACE_ALT,
                false,
                Margin::symmetric(14, 10),
                None,
                |ui| {
                    if let Some(ins) = insight {
                        if let Some(wr) = ins.win_rate {
                            ui_stat_bar(
                                ui,
                                observed_win_label(ins, en),
                                (wr / 100.0) as f32,
                                &format!("{wr:.2}%"),
                                wr_color(ins, all_insights, is_recommended),
                            );
                        }
                        if let Some(rate) = ins.pick_or_buy_rate {
                            ui_stat_bar(
                                ui,
                                choice_rate_label(ins, screen, en),
                                (rate / 100.0) as f32,
                                &format!("{rate:.2}%"),
                                GOLD,
                            );
                        }
                        if !ins.drivers.is_empty() {
                            ui_bar_note(
                                ui,
                                POSITIVE,
                                &format!(
                                    "+ {}: {}",
                                    tr(en, "시너지", "Synergy"),
                                    ins.drivers.join(", ")
                                ),
                                INK,
                            );
                        }
                        let counts = super::style_kit::choice_sample(ins, screen, en);
                        for tier in &ins.card_tiers {
                            ui_bar_note(ui, GOLD, &tier.detail(en), MUTED);
                        }
                        let evidence = [counts.as_str(), ins.scope.as_str()]
                            .into_iter()
                            .filter(|part| !part.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ");
                        if !evidence.is_empty() {
                            ui_bar_note(ui, GOLD, &evidence, MUTED);
                        }
                    }
                    let desc = plain(option["description"].as_str().unwrap_or(""));
                    if !desc.is_empty() && desc != option_name(option) {
                        ui_bar_note(ui, DIM, &desc, INK);
                    }
                    if let Some(up) = option["upgradedDescription"]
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
                },
            );
        }

        if toggled {
            if expanded_offer.as_deref() == Some(key.as_str()) {
                *expanded_offer = None;
            } else {
                *expanded_offer = Some(key);
            }
        }
        ui.add_space(5.0);
    }
}

/// Renders collapsible STS2-framed inventory drawers (Deck, Relics, Potions, Bridge diagnostics).

#[cfg(test)]
mod tests;
