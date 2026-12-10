mod combat;
pub mod drawers;
mod map;

use super::{
    art_cache::{art_key, option_key, ArtCache},
    metrics::{card_cost, details_toggle_button, option_thumbnail, scope_widened_banner},
    style_kit::{
        bevel_box, choice_rate_label, format_pct, item_card, observed_win_label,
        section_box_with_meta, three_column_strip, two_column_split, two_column_split_with,
        ui_bar_note, ui_button, ui_cost_emblem, ui_divider, ui_kpi_card, ui_pill_badge,
        ui_shortcut_chip, ui_stat_bar, ui_visor_emblem, wr_color, FrameTone,
    },
    theme::{
        bold_font, mono_font, tr, BG, DANGER, DIM, GOLD, GOLD_STROKE, GOLD_TINT, HAIRLINE,
        HAIRLINE_STRONG, INK, MUTED, POSITIVE, POSITIVE_STROKE, POSITIVE_TINT, SURFACE,
    },
};
use crate::coach::{map_entry_label_in_context, plain, Advice, Coach, OptionInsight};
use eframe::egui::{
    self, pos2, vec2, Align, Color32, CornerRadius, FontId, Layout, Margin, RichText, Sense,
    Stroke, StrokeKind, TextureHandle, Ui,
};
use serde_json::Value;

use combat::show_combat;
pub use drawers::show_inventory_drawers;
use drawers::{show_ai_explanation_card, show_ai_standby_card, show_party_roster_card};
use map::show_map;

pub(super) fn option_name(option: &Value) -> &str {
    option["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| option["id"].as_str())
        .unwrap_or("—")
}

pub(super) fn item_art(
    ui: &mut Ui,
    texture: Option<&TextureHandle>,
    tone: FrameTone,
    size: egui::Vec2,
) {
    option_thumbnail(ui, texture, tone, size, 16.0, 1.0);
}

/// Waiting / disconnected screen matching `01-live-waiting.svg`.
pub fn show_waiting(ui: &mut Ui, coach: &Coach, bridge_outdated: bool, en: bool) -> bool {
    let mut open_settings = false;

    // Hero Waiting Card
    bevel_box(
        ui,
        FrameTone::Iron,
        SURFACE,
        false,
        Margin::symmetric(24, 20),
        None,
        |ui| {
            ui.horizontal(|ui| {
                ui_visor_emblem(ui, 44.0);
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(tr(
                            en,
                            "Slay the Spire 2 연결 대기 중",
                            "Waiting for Slay the Spire 2",
                        ))
                        .font(bold_font(18.5))
                        .color(INK),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(tr(
                            en,
                            "SpireVisorBridge를 활성화한 상태로 게임을 실행하면 실시간 런 코칭과 인게임 HUD 오버레이가 시작됩니다.",
                            "Launch the game with SpireVisorBridge enabled to start live run coaching and in-game HUD overlays.",
                        ))
                        .size(13.0)
                        .color(MUTED),
                    );
                });
            });

            ui.add_space(10.0);
            ui_divider(ui, FrameTone::Iron);
            ui.add_space(8.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    RichText::new(tr(en, "실시간 분석:", "Analyzed live:"))
                        .size(12.0)
                        .color(DIM),
                );
                for (ko, eng) in [
                    ("전투", "Combat"),
                    ("보상", "Rewards"),
                    ("지도", "Map"),
                    ("상점", "Shop"),
                    ("이벤트", "Events"),
                    ("휴식·강화", "Rest & Smith"),
                ] {
                    let g = ui.painter().layout_no_wrap(
                        tr(en, ko, eng).to_owned(),
                        FontId::proportional(11.5),
                        INK,
                    );
                    let (r, _) =
                        ui.allocate_exact_size(vec2(g.size().x + 16.0, 24.0), Sense::hover());
                    ui.painter().rect_filled(r, CornerRadius::same(6), BG);
                    ui.painter().rect_stroke(
                        r,
                        CornerRadius::same(6),
                        Stroke::new(1.0_f32, HAIRLINE),
                        StrokeKind::Inside,
                    );
                    ui.painter().galley(
                        pos2(r.center().x - g.size().x * 0.5, r.center().y - g.size().y * 0.5),
                        g,
                        INK,
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
                });
            });
        },
    );

    ui.add_space(14.0);

    // Bottom 2-Column Split: System Readiness (Left) + In-Game Shortcuts (Right)
    two_column_split(
        ui,
        660.0,
        0.65,
        14.0,
        |ui| {
            let all_ok = !bridge_outdated && coach.settings.rl_enabled;
            let meta = if all_ok {
                (tr(en, "로컬 준비 완료", "All local components ready"), POSITIVE)
            } else {
                (tr(en, "설정 확인 필요", "Check setup"), GOLD)
            };
            section_box_with_meta(
                ui,
                tr(en, "시스템 준비 상태", "System readiness"),
                Some(meta),
                FrameTone::Iron,
                |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let bridge_row = |ui: &mut Ui,
                                      dot: Color32,
                                      title: &str,
                                      sub: &str,
                                      status: &str,
                                      status_col: Color32| {
                        item_card(ui, FrameTone::Iron, false, Margin::symmetric(14, 10), |ui| {
                            ui.horizontal(|ui| {
                                let (d, _) = ui.allocate_exact_size(vec2(10.0, 20.0), Sense::hover());
                                ui.painter().circle_filled(d.center(), 3.8, dot);
                                ui.add_space(4.0);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(title)
                                                .font(bold_font(13.0))
                                                .color(INK),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(status)
                                                        .font(super::theme::smart_font(status, 11.5))
                                                        .color(status_col),
                                                );
                                            },
                                        );
                                    });
                                    ui.label(
                                        RichText::new(sub)
                                            .font(super::theme::smart_font(sub, 11.0))
                                            .color(DIM),
                                    );
                                });
                            });
                        });
                    };

                    // Row 1: Bridge
                    bridge_row(
                        ui,
                        if bridge_outdated { GOLD } else { POSITIVE },
                        "SpireVisorBridge.dll",
                        tr(
                            en,
                            "affects_gameplay: false · 읽기 전용 인게임 HUD 모드",
                            "affects_gameplay: false · read-only HUD mod",
                        ),
                        if bridge_outdated {
                            tr(en, "갱신 필요", "Update needed")
                        } else {
                            tr(en, "최신 상태", "Up to date")
                        },
                        if bridge_outdated { GOLD } else { POSITIVE },
                    );

                    // Row 2: Local RL Engine
                    let rl_title = coach.settings.rl_engine.label(en);
                    let rl_sub = match coach.settings.rl_engine {
                        crate::rl::RlEngineKind::SpireMentor => tr(
                            en,
                            "순수 Rust 내장 · GPU 0% · 공정 모드 (No-peek)",
                            "Pure Rust embedded · 0% GPU · no-peek fair",
                        ),
                        crate::rl::RlEngineKind::SpireNet => tr(
                            en,
                            "로컬 Python 사이드카 · V / 전투 후 HP / 엔트로피",
                            "Local Python sidecar · V / Post-HP / entropy",
                        ),
                    };
                    bridge_row(
                        ui,
                        if coach.settings.rl_enabled {
                            POSITIVE
                        } else {
                            DIM
                        },
                        rl_title,
                        rl_sub,
                        if coach.settings.rl_enabled {
                            tr(en, "준비됨", "Ready")
                        } else {
                            tr(en, "꺼짐", "Disabled")
                        },
                        if coach.settings.rl_enabled { GOLD } else { DIM },
                    );

                    // Row 3: Spire Codex & Custom Tier Packs
                    let pack_count = coach.tier_packs().len();
                    let codex_sub = format!(
                        "{}: {} · {} {}",
                        tr(en, "기준", "Bracket"),
                        coach.settings.codex_bracket.label(en),
                        pack_count,
                        tr(en, "개 티어 팩", "tier pack(s)")
                    );
                    let has_codex_key = matches!(coach.codex_has_key(), Ok(true));
                    bridge_row(
                        ui,
                        POSITIVE,
                        tr(en, "Spire Codex · 커스텀 티어 팩", "Spire Codex & Custom Tier Packs"),
                        &codex_sub,
                        if has_codex_key {
                            tr(en, "키 인증됨", "API key")
                        } else {
                            tr(en, "공개 API", "Public API")
                        },
                        MUTED,
                    );

                    // Row 4: Manual LLM Explainer
                    let has_ai = coach.has_ai_explainer();
                    let pmod = if cfg!(target_os = "macos") { "Opt" } else { "Alt" };
                    let llm_sub = if has_ai {
                        let pname = coach
                            .settings
                            .profile(&coach.settings.ai_profile)
                            .map(|p| p.name.as_str())
                            .unwrap_or("Profile");
                        format!("{pname} · {} ({pmod}+Shift+R)", tr(en, "수동 전용", "manual-only"))
                    } else {
                        tr(
                            en,
                            "선택 사항 · 설정 → AI에서 API 키 등록 가능",
                            "Optional · add an API key under Settings → AI",
                        )
                        .to_owned()
                    };
                    bridge_row(
                        ui,
                        if has_ai { GOLD } else { DIM },
                        tr(en, "수동 LLM 설명", "Manual LLM Explainer"),
                        &llm_sub,
                        if has_ai {
                            tr(en, "대기 중", "Standby")
                        } else {
                            tr(en, "미설정", "Not set")
                        },
                        MUTED,
                    );
                },
            );
        },
        |ui| {
            let pmod = if cfg!(target_os = "macos") {
                "Opt+Shift"
            } else {
                "Alt+Shift"
            };
            section_box_with_meta(
                ui,
                tr(en, "인게임 단축키", "In-game shortcuts"),
                Some((pmod, DIM)),
                FrameTone::Iron,
                |ui| {
                    ui.spacing_mut().item_spacing.y = 9.0;
                    for (idx, (key, ko, eng)) in [
                        ("R", "AI 설명·추천 요청 / 취소", "Request / cancel AI explain"),
                        ("T", "전투 대안 플랜 / 지도 경로 전환", "Swap combat line / route"),
                        ("D", "상세 근거 드로어 전환", "Toggle details drawer"),
                        ("V", "통합 덱 인스펙터 열기", "Unified Deck Inspector"),
                        ("G", "인게임 가이드 표시 전환", "Show / hide guide overlay"),
                        ("M", "협동 파티 바 미리보기", "Preview co-op party bar"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        ui_shortcut_chip(ui, key, tr(en, ko, eng), idx == 0);
                    }
                    ui.add_space(4.0);
                    ui_divider(ui, FrameTone::Iron);
                    ui.label(
                        RichText::new(tr(
                            en,
                            "Slay the Spire 2 창이 활성화된 동안 동작합니다.",
                            "Active while Slay the Spire 2 is focused",
                        ))
                        .size(11.0)
                        .color(DIM),
                    );
                },
            );
        },
    );

    open_settings
}

/// Renders all non-reward live decision screens (`combat`, `shop`, `map`, `event`, `ancient`, `rest`, `upgrade`, `selection`).
#[allow(clippy::too_many_arguments, dead_code)]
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
    let mut hand_tab = false;
    let mut metrics_detail = false;
    show_screen_full(
        ui,
        state,
        advice,
        art,
        en,
        detail,
        selected_route,
        expanded_offer,
        &mut hand_tab,
        &mut metrics_detail,
        false,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn show_screen_full(
    ui: &mut Ui,
    state: &Value,
    advice: Option<&Advice>,
    art: &mut ArtCache,
    en: bool,
    detail: &mut bool,
    selected_route: &mut Option<String>,
    expanded_offer: &mut Option<String>,
    combat_hand_tab: &mut bool,
    combat_metrics_detail: &mut bool,
    show_right_inventory: bool,
    has_ai_explainer: bool,
) {
    let screen = state["screen"].as_str().unwrap_or("");
    if let Some(advice) = advice.filter(|a| screen == "map" && !a.routes.is_empty()) {
        show_map(
            ui,
            state,
            advice,
            art,
            en,
            selected_route,
            show_right_inventory,
        );
        return;
    }
    match screen {
        "combat" => show_combat(
            ui,
            state,
            advice,
            art,
            en,
            *detail,
            expanded_offer,
            combat_hand_tab,
            combat_metrics_detail,
            show_right_inventory,
        ),
        "shop" => show_shop(
            ui,
            state,
            advice,
            art,
            en,
            detail,
            expanded_offer,
            show_right_inventory,
        ),
        _ => show_generic_options(
            ui,
            state,
            advice,
            art,
            en,
            detail,
            expanded_offer,
            show_right_inventory,
            has_ai_explainer,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn show_shop(
    ui: &mut Ui,
    state: &Value,
    advice: Option<&Advice>,
    art: &mut ArtCache,
    en: bool,
    force_details: &mut bool,
    expanded_offer: &mut Option<String>,
    show_right_inventory: bool,
) {
    let choice = advice.and_then(|a| a.choice.as_deref());
    let options = state["options"].as_array().map(Vec::as_slice).unwrap_or_default();
    let rl = advice
        .and_then(|a| a.rl.as_ref())
        .filter(|r| r.coverage.is_supported());

    // Top 3 KPI cards matching `05-live-shop.svg`
    let wr_primary = rl
        .and_then(|r| r.win_rate)
        .map(|w| format!("{w:.1}%"))
        .unwrap_or_else(|| "—".into());
    let gold = state["run"]["gold"].as_i64().unwrap_or(0);
    let gold_primary = format!("{gold}g");
    let remove_cost = options
        .iter()
        .find(|o| {
            o["kind"]
                .as_str()
                .is_some_and(|k| k.eq_ignore_ascii_case("service") || k.eq_ignore_ascii_case("purge"))
                || o["id"]
                    .as_str()
                    .is_some_and(|id| id.to_ascii_lowercase().contains("remov") || id.to_ascii_lowercase().contains("purge"))
        })
        .and_then(|o| o["cost"].as_i64())
        .map(|c| format!("{}: {c}g", tr(en, "제거", "Remove")));

    let top_buy_opt = choice.and_then(|k| options.iter().find(|o| option_key(o) == k));
    let top_is_leave = top_buy_opt.is_some_and(crate::protocol::format::is_leave);
    let top_buy_name = top_buy_opt
        .map(|opt| {
            if crate::protocol::format::is_leave(opt) {
                tr(en, "상점 나가기", "Leave shop")
            } else {
                option_name(opt)
            }
        })
        .unwrap_or_else(|| tr(en, "추천 대기", "Compare"));
    let top_buy_sub = choice
        .and_then(|k| {
            advice
                .map(|a| a.insights.as_slice())
                .unwrap_or(&[])
                .iter()
                .find(|i| i.key == k)
        })
        .and_then(|ins| {
            let mut parts = Vec::new();
            if let Some(p) = ins.rl_prob {
                parts.push(format!("{p:.0}%"));
            }
            if let Some(d) = ins.rl_delta_wr {
                parts.push(super::style_kit::win_delta(d, en));
            }
            (!parts.is_empty()).then(|| (parts.join(" · "), POSITIVE))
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
                Some((tr(en, "구매 전 기준", "before spend"), POSITIVE)),
                false,
            );
        },
        |ui| {
            ui_kpi_card(
                ui,
                tr(en, "보유 골드", "Available gold"),
                None,
                &gold_primary,
                GOLD,
                remove_cost.as_deref().map(|s| (s, MUTED)),
                false,
            );
        },
        |ui| {
            ui_kpi_card(
                ui,
                if top_is_leave {
                    tr(en, "추천 행동", "Recommended")
                } else {
                    tr(en, "1순위 추천 구매", "Top buy")
                },
                None,
                top_buy_name,
                INK,
                top_buy_sub.as_ref().map(|(s, c)| (s.as_str(), *c)),
                top_buy_opt.is_some(),
            );
        },
    );

    ui.add_space(14.0);

    two_column_split_with(
        ui,
        660.0,
        0.65,
        14.0,
        art,
        |ui, art| {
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
                            RichText::new(tr(en, "상점 상품", "Shop inventory"))
                                .font(bold_font(15.0))
                                .color(INK),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if advice.is_some() {
                                ui.checkbox(
                                    force_details,
                                    RichText::new(tr(en, "전체 상세", "Expand all"))
                                        .size(11.5)
                                        .color(DIM),
                                );
                            }
                        });
                    });
                    ui_divider(ui, FrameTone::Iron);
                    ui.add_space(4.0);

                    if let Some(meta) = advice.and_then(|a| a.meta.as_ref()) {
                        if scope_widened_banner(ui, meta, en, false) {
                            ui.add_space(4.0);
                        }
                    }

                    show_option_cards(
                        ui,
                        state,
                        advice,
                        art,
                        en,
                        *force_details,
                        expanded_offer,
                        if top_is_leave {
                            tr(en, "나가기", "Leave")
                        } else {
                            tr(en, "1순위 구매", "Top buy")
                        },
                        choice,
                    );
                },
            );
        },
        |ui, art| {
            if let Some(meta) = advice.and_then(|a| a.meta.as_ref()) {
                if !meta.deck_suggestions.is_empty() {
                    section_box_with_meta(
                        ui,
                        tr(en, "유사 승리 덱 핵심", "Winning deck staples"),
                        Some(("Codex", POSITIVE)),
                        FrameTone::Iron,
                        |ui| {
                            ui.label(
                                RichText::new(tr(
                                    en,
                                    "현재 덱과 유사한 고승률 덱의 핵심 카드:",
                                    "Common cards in high-WR runs matching your deck:",
                                ))
                                .size(11.5)
                                .color(MUTED),
                            );
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                for staple in meta.deck_suggestions.iter().take(8) {
                                    let in_shop = options.iter().any(|o| {
                                        option_name(o).eq_ignore_ascii_case(staple)
                                    });
                                    let (col, fill, stroke) = if in_shop {
                                        (POSITIVE, POSITIVE_TINT, POSITIVE_STROKE)
                                    } else {
                                        (INK, BG, HAIRLINE)
                                    };
                                    ui_pill_badge(ui, staple, col, fill, stroke);
                                }
                            });
                        },
                    );
                    ui.add_space(12.0);
                }
            }

            if show_party_roster_card(ui, state, en) {
                ui.add_space(12.0);
            }
            if show_ai_explanation_card(ui, advice, en) {
                ui.add_space(12.0);
            }
            if show_right_inventory {
                show_inventory_drawers(ui, state, art, en);
            }
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn show_generic_options(
    ui: &mut Ui,
    state: &Value,
    advice: Option<&Advice>,
    art: &mut ArtCache,
    en: bool,
    force_details: &mut bool,
    expanded_offer: &mut Option<String>,
    show_right_inventory: bool,
    has_ai_explainer: bool,
) {
    let choice = advice.and_then(|a| a.choice.as_deref());
    let prompt = state["prompt"].as_str().unwrap_or("");
    let is_coop = crate::coach::is_multiplayer(state);

    // Full-width Prompt Banner matching `06-live-event-coop.svg`
    if !prompt.is_empty() {
        bevel_box(
            ui,
            FrameTone::Gold,
            SURFACE,
            false,
            Margin::symmetric(16, 12),
            None,
            |ui| {
                ui_bar_note(ui, GOLD, &plain(prompt), INK);
                if is_coop {
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(tr(
                            en,
                            "협동전 비전투 화면: 아군 전원의 덱·유물·포션 상태를 함께 분석합니다.",
                            "Co-op non-combat screen: incorporates teammates' decks, relics, and potions.",
                        ))
                        .size(11.5)
                        .color(MUTED),
                    );
                }
            },
        );
        ui.add_space(12.0);
    }

    let mut render_candidates = |ui: &mut Ui, force_details: &mut bool, art: &mut ArtCache| {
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
                        RichText::new(tr(en, "선택 후보", "Candidates"))
                            .font(bold_font(15.0))
                            .color(INK),
                    );
                    if advice.is_some() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.checkbox(
                                force_details,
                                RichText::new(tr(en, "전체 상세", "Expand all"))
                                    .size(11.5)
                                    .color(DIM),
                            );
                        });
                    }
                });
                ui_divider(ui, FrameTone::Iron);
                ui.add_space(4.0);

                if let Some(meta) = advice.and_then(|a| a.meta.as_ref()) {
                    if scope_widened_banner(ui, meta, en, false) {
                        ui.add_space(4.0);
                    }
                }

                show_option_cards(
                    ui,
                    state,
                    advice,
                    art,
                    en,
                    *force_details,
                    expanded_offer,
                    tr(en, "1순위 추천", "Top pick"),
                    choice,
                );

                if let Some(a) = advice.filter(|a| a.combat_plan.is_none() && !a.detail.is_empty())
                {
                    ui.add_space(4.0);
                    ui_divider(ui, FrameTone::Iron);
                    ui_bar_note(ui, GOLD, &a.detail, MUTED);
                }
            },
        );
    };

    if show_right_inventory || is_coop || advice.is_some_and(|a| a.explanation.is_some()) {
        two_column_split_with(
            ui,
            660.0,
            0.65,
            14.0,
            art,
            |ui, art| render_candidates(ui, force_details, art),
            |ui, art| {
                let mut had_card = false;
                if show_party_roster_card(ui, state, en) {
                    had_card = true;
                }
                if show_ai_explanation_card(ui, advice, en) {
                    had_card = true;
                } else if !had_card && show_right_inventory {
                    show_ai_standby_card(ui, has_ai_explainer, en);
                    had_card = true;
                }
                if show_right_inventory {
                    if had_card {
                        ui.add_space(12.0);
                    }
                    show_inventory_drawers(ui, state, art, en);
                }
            },
        );
    } else {
        render_candidates(ui, force_details, art);
    }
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
            item_card(ui, FrameTone::Iron, false, Margin::symmetric(14, 12), |ui| {
                ui.label(
                    RichText::new(&advice.title)
                        .font(bold_font(17.0))
                        .color(GOLD),
                );
                if !advice.detail.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(&advice.detail).size(13.0).color(INK));
                }
            });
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

    for option in options {
        let key = option_key(option).to_owned();
        let pick_order = advice.and_then(|a| a.pick_order(&key));
        let is_recommended =
            advice.is_some_and(|a| a.is_chosen(&key)) || choice == Some(key.as_str());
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
        item_card(
            ui,
            tone,
            is_recommended,
            Margin::symmetric(14, 9),
            |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    ui.horizontal_top(|ui| {
                        if texture.is_some() {
                            item_art(ui, texture.as_ref(), tone, vec2(48.0, 42.0));
                            ui.add_space(6.0);
                        }
                        ui.vertical(|ui| {
                            ui.set_min_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 3.0;

                            ui.horizontal(|ui| {
                                if is_recommended {
                                    ui_pill_badge(ui, &tab_label, GOLD, GOLD_TINT, GOLD_STROKE);
                                } else if let Some(rank) = insight.and_then(|i| i.rank) {
                                    ui.label(
                                        RichText::new(format!("#{rank}"))
                                            .font(mono_font(12.0))
                                            .color(MUTED),
                                    );
                                }
                                let title = if screen == "map" && option["col"].is_number() {
                                    map_entry_label_in_context(option, options, en)
                                } else if crate::protocol::format::is_leave(option) {
                                    tr(en, "상점 나가기", "Leave shop").to_owned()
                                } else {
                                    option_name(option).to_owned()
                                };
                                ui.label(
                                    RichText::new(title)
                                        .font(bold_font(14.5))
                                        .color(if !enabled {
                                            DIM
                                        } else if is_recommended {
                                            INK
                                        } else {
                                            INK
                                        }),
                                );
                                if let Some(label) = insight.and_then(|i| i.tier_label(en)) {
                                    ui_pill_badge(ui, &label, INK, BG, HAIRLINE_STRONG);
                                }
                                if screen == "shop" && option["onSale"] == true {
                                    ui_pill_badge(
                                        ui,
                                        tr(en, "할인", "SALE"),
                                        POSITIVE,
                                        POSITIVE_TINT,
                                        POSITIVE_STROKE,
                                    );
                                }
                                if !enabled {
                                    ui.label(
                                        RichText::new(tr(en, "선택 불가", "Unavailable"))
                                            .size(11.5)
                                            .color(DANGER),
                                    );
                                }

                                // Right-aligned cost (gold for shop, energy for cards)
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if screen == "shop" {
                                        if let Some(cost) = option["cost"].as_i64() {
                                            let gold_col = if enabled { GOLD } else { DANGER };
                                            ui.label(
                                                RichText::new(format!("{cost}G"))
                                                    .font(mono_font(13.0))
                                                    .color(gold_col),
                                            );
                                        }
                                    } else if option["kind"] == "card" {
                                        if let Some(c) = card_cost(option) {
                                            ui_cost_emblem(ui, &c);
                                        }
                                    }
                                });
                            });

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
                            let has_metrics = insight.is_some_and(|i| {
                                i.rl_prob.is_some()
                                    || i.rl_delta_wr.is_some()
                                    || i.win_rate.is_some()
                                    || i.pick_or_buy_rate.is_some()
                                    || i.lift.is_some()
                            });
                            let has_drawer_content = has_metrics
                                || insight.is_some_and(|i| !i.card_tiers.is_empty())
                                || option["upgradedDescription"]
                                    .as_str()
                                    .is_some_and(|s| !s.is_empty());

                            if !summary.is_empty() && summary != option_name(option) {
                                if !has_metrics && has_drawer_content {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&summary).size(12.0).color(MUTED));
                                        if details_toggle_button(
                                            ui,
                                            is_expanded,
                                            is_recommended,
                                            11.5,
                                            en,
                                        ) {
                                            toggled = true;
                                        }
                                    });
                                } else {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&summary).size(12.0).color(MUTED),
                                        )
                                        .wrap(),
                                    );
                                }
                            }
                            if let Some(up) = option["upgradedDescription"]
                                .as_str()
                                .filter(|s| !s.is_empty() && is_recommended && !is_expanded)
                            {
                                ui.label(
                                    RichText::new(format!(
                                        "{}: {}",
                                        tr(en, "강화 후", "Upgraded"),
                                        plain(up)
                                    ))
                                    .size(11.5)
                                    .color(POSITIVE),
                                );
                            }

                            if has_metrics {
                                ui.horizontal(|ui| {
                                    if let Some(ins) = insight {
                                        let mut first = true;
                                        if let Some(prob) = ins.rl_prob {
                                            ui.label(
                                                RichText::new(format!("RL {prob:.0}%"))
                                                    .font(mono_font(11.5))
                                                    .color(if is_recommended { GOLD } else { INK }),
                                            );
                                            first = false;
                                        }
                                        if let Some(delta) = ins.rl_delta_wr {
                                            if !first {
                                                ui.label(RichText::new("·").color(DIM));
                                            }
                                            ui.label(
                                                RichText::new(format!(
                                                    "ΔWR {}",
                                                    super::style_kit::win_delta(delta, en)
                                                ))
                                                .font(mono_font(11.5))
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
                                                    ui.label(RichText::new("·").color(DIM));
                                                }
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} {wr:.1}%",
                                                        observed_win_label(ins, en)
                                                    ))
                                                    .font(mono_font(11.5))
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
                                                ui.label(RichText::new("·").color(DIM));
                                            }
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} {}",
                                                    choice_rate_label(ins, screen, en),
                                                    format_pct(rate)
                                                ))
                                                .font(mono_font(11.5))
                                                .color(MUTED),
                                            );
                                        }
                                    }
                                    if details_toggle_button(ui, is_expanded, is_recommended, 11.5, en)
                                    {
                                        toggled = true;
                                    }
                                });
                            }

                            if is_expanded {
                                ui.add_space(4.0);
                                bevel_box(
                                    ui,
                                    FrameTone::Iron,
                                    BG,
                                    false,
                                    Margin::symmetric(12, 8),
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
                                            let counts =
                                                super::style_kit::choice_sample(ins, screen, en);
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
                                                &format!(
                                                    "{}: {}",
                                                    tr(en, "강화 후", "Upgraded"),
                                                    plain(up)
                                                ),
                                                POSITIVE,
                                            );
                                        }
                                    },
                                );
                            }
                        });
                    });
                });
            },
        );

        if toggled {
            if expanded_offer.as_deref() == Some(key.as_str()) {
                *expanded_offer = None;
            } else {
                *expanded_offer = Some(key);
            }
        }
        ui.add_space(6.0);
    }
}

#[cfg(test)]
mod tests;
