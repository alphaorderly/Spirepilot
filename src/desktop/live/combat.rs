use super::super::{
    art_cache::ArtCache,
    style_kit::{
        bevel_box, format_encounter_risk, item_card, section_box_with_meta, three_column_strip,
        two_column_split_with, ui_bar_note, ui_divider, ui_kpi_card, ui_pill_badge,
        ui_shortcut_chip, ui_step_badge, ui_tab_button, FrameTone,
    },
    theme::{
        bold_font, mono_font, smart_font, tr, BG, BLOCK_COLOR, CAUTION, DANGER, DIM, GOLD,
        GOLD_STROKE, GOLD_TINT, HAIRLINE, HAIRLINE_SUBTLE, INK, MUTED, POSITIVE, SURFACE,
    },
};
use super::drawers::{
    paint_slim_hp_bar, show_ai_explanation_card, show_inventory_drawers, show_party_roster_card,
};
use super::show_option_cards;
use crate::coach::Advice;
use eframe::egui::{
    self, pos2, vec2, Align, CornerRadius, Layout, Margin, RichText, Sense, Stroke, Ui,
};
use serde_json::Value;

pub(crate) fn incoming_damage(state: &Value) -> Option<i64> {
    let enemies = state["enemies"].as_array()?;
    enemies
        .iter()
        .filter_map(|enemy| {
            let damage = enemy["damage"].as_i64()?.max(0);
            let hits = enemy["hits"].as_i64().unwrap_or(1).max(1);
            Some(damage.saturating_mul(hits))
        })
        .reduce(i64::saturating_add)
}

fn intent_art_key(kind: &str, damage: Option<i64>, hits: i64) -> String {
    let lower = kind.to_ascii_lowercase();
    if lower == "attack" {
        let total = damage.unwrap_or(0).saturating_mul(hits.max(1));
        let level = match total {
            0..=4 => 1,
            5..=9 => 2,
            10..=19 => 3,
            20..=34 => 4,
            _ => 5,
        };
        return format!("intent:{level}");
    }
    format!("intent:{lower}")
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show_combat(
    ui: &mut Ui,
    state: &Value,
    advice: Option<&Advice>,
    art: &mut ArtCache,
    en: bool,
    force_details: bool,
    expanded_offer: &mut Option<String>,
    show_hand_tab: &mut bool,
    show_metrics_detail: &mut bool,
    show_inventory: bool,
) {
    let run = &state["run"];
    let block = run["block"].as_i64().unwrap_or(0);
    let choice = advice.and_then(|a| a.choice.as_deref());
    let target_id = advice.and_then(Advice::combat_target);
    let rl = advice
        .and_then(|a| a.rl.as_ref())
        .filter(|r| r.coverage.is_supported());
    let plan = advice.and_then(|a| a.combat_plan.as_ref());
    let options = state["options"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();

    // Top 3 KPI Stat Cards matching `02-live-combat.svg`
    let wr_primary = rl
        .and_then(|r| r.win_rate)
        .map(|w| format!("{w:.1}%"))
        .unwrap_or_else(|| "—".into());
    let wr_delta = rl
        .and_then(|r| r.win_rate_delta)
        .filter(|d| d.abs() >= 0.05)
        .map(|d| {
            (
                format!("{d:+.1}%"),
                if d >= 0.0 { POSITIVE } else { DANGER },
            )
        });
    let v_tag = rl.and_then(|r| r.state_value).map(|v| format!("V {v:+.2}"));

    let incoming = incoming_damage(state).unwrap_or(0);
    let incoming_primary = if en {
        format!("{incoming} dmg")
    } else {
        format!("{incoming} 피해")
    };
    let incoming_col = if incoming > block { INK } else { POSITIVE };
    let block_tag = if en {
        format!("Block {block}")
    } else {
        format!("방어도 {block}")
    };
    let post_hp_sub = if let Some(hp) = rl.and_then(|r| r.expected_hp) {
        Some((
            if en {
                format!("Post-HP {hp:.0}")
            } else {
                format!("전투 후 {hp:.0}")
            },
            MUTED,
        ))
    } else {
        let hp_loss = (incoming - block).max(0);
        Some((
            if en {
                format!("{hp_loss} HP lost")
            } else {
                format!("예상 피해 {hp_loss}")
            },
            if hp_loss == 0 { POSITIVE } else { DANGER },
        ))
    };

    let (rec_primary, rec_sub) = if let Some(p) = plan.filter(|p| p.is_local_lethal) {
        let prob = rl
            .and_then(|r| r.candidates.first())
            .map(|c| format!("{:.0}% prob", c.prob * 100.0))
            .unwrap_or_else(|| {
                if en {
                    format!("{} steps", p.steps.len())
                } else {
                    format!("{}단계", p.steps.len())
                }
            });
        (
            tr(en, "RL 킬각", "RL Lethal").to_owned(),
            Some((prob, POSITIVE)),
        )
    } else if let Some(top) = rl.and_then(|r| r.candidates.first()) {
        let short = top.label.chars().take(16).collect::<String>();
        (
            short,
            Some((format!("{:.0}% prob", top.prob * 100.0), POSITIVE)),
        )
    } else if let Some(p) = plan.and_then(|p| p.steps.get(p.next).or_else(|| p.steps.first())) {
        (p.label.chars().take(18).collect::<String>(), None)
    } else if let Some(a) = advice.filter(|a| !a.title.is_empty()) {
        (a.title.chars().take(18).collect::<String>(), None)
    } else {
        (tr(en, "대기 중", "Ready").to_owned(), None)
    };
    let ent_tag = rl
        .and_then(|r| r.entropy_norm)
        .map(|e| format!("{} {:.0}%", tr(en, "엔트로피", "Entropy"), e * 100.0));

    three_column_strip(
        ui,
        14.0,
        |ui| {
            ui_kpi_card(
                ui,
                tr(en, "런 승률 · P(Win)", "Run win rate · P(Win)"),
                v_tag.as_deref().map(|s| (s, DIM)),
                &wr_primary,
                INK,
                wr_delta.as_ref().map(|(s, c)| (s.as_str(), *c)),
                false,
            );
        },
        |ui| {
            ui_kpi_card(
                ui,
                tr(en, "예고 피해", "Incoming threat"),
                Some((&block_tag, BLOCK_COLOR)),
                &incoming_primary,
                incoming_col,
                post_hp_sub.as_ref().map(|(s, c)| (s.as_str(), *c)),
                false,
            );
        },
        |ui| {
            ui_kpi_card(
                ui,
                tr(en, "RL 추천", "RL recommendation"),
                ent_tag.as_deref().map(|s| (s, DIM)),
                &rec_primary,
                INK,
                rec_sub.as_ref().map(|(s, c)| (s.as_str(), *c)),
                true,
            );
        },
    );

    ui.add_space(14.0);

    let has_plan_view = plan.is_some_and(|p| p.briefing.is_some() || !p.steps.is_empty());

    two_column_split_with(
        ui,
        660.0,
        0.65,
        14.0,
        art,
        |ui, art| {
            // Left Column: Turn Sequence / Hand Card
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
                            RichText::new(tr(en, "턴 시퀀스", "Turn sequence"))
                                .font(bold_font(15.0))
                                .color(INK),
                        );
                        if has_plan_view {
                            ui.add_space(6.0);
                            let step_n = plan.map(|p| p.steps.len()).unwrap_or(0);
                            let plan_lbl = if en {
                                format!("Plan · {step_n} steps")
                            } else {
                                format!("플랜 · {step_n}단계")
                            };
                            if ui_tab_button(ui, &plan_lbl, !*show_hand_tab).clicked() {
                                *show_hand_tab = false;
                            }
                            let hand_lbl = if en {
                                format!("Hand ({})", options.len())
                            } else {
                                format!("손패 ({})", options.len())
                            };
                            if ui_tab_button(ui, &hand_lbl, *show_hand_tab).clicked() {
                                *show_hand_tab = true;
                            }
                        }
                        if let Some(r) = rl {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let tag = if !r.model_label.is_empty() {
                                    format!("{} · {}ms", r.model_label, r.latency_ms)
                                } else {
                                    format!("{}ms", r.latency_ms)
                                };
                                ui.label(RichText::new(tag).font(mono_font(11.5)).color(DIM));
                            });
                        }
                    });
                    ui_divider(ui, FrameTone::Iron);
                    ui.add_space(4.0);

                    if let Some(meta) = advice.and_then(|a| a.meta.as_ref()) {
                        if !meta.encounter_risks.is_empty() {
                            ui_bar_note(
                                ui,
                                DANGER,
                                &format_encounter_risk(&meta.encounter_risks[0], "combat", en),
                                MUTED,
                            );
                            ui.add_space(6.0);
                        }
                    }

                    if has_plan_view && !*show_hand_tab {
                        if let Some(p) = plan {
                            if let Some(b) = &p.briefing {
                                // Briefing Mode
                                ui.label(
                                    RichText::new(&b.headline).font(bold_font(15.5)).color(GOLD),
                                );
                                if !b.summary.is_empty() {
                                    ui.add_space(2.0);
                                    ui.label(RichText::new(&b.summary).size(13.0).color(INK));
                                }
                                if !b.priority_target_name.is_empty() {
                                    ui.add_space(4.0);
                                    ui_bar_note(
                                        ui,
                                        GOLD,
                                        &format!(
                                            "{}: {}{}",
                                            tr(en, "우선 목표", "Priority target"),
                                            b.priority_target_name,
                                            if b.target_reason.is_empty() {
                                                String::new()
                                            } else {
                                                format!(" — {}", b.target_reason)
                                            }
                                        ),
                                        INK,
                                    );
                                }
                                if !b.card_guides.is_empty() {
                                    ui.add_space(6.0);
                                    for (idx, g) in b.card_guides.iter().enumerate() {
                                        let active = idx == 0 && g.playable;
                                        item_card(
                                            ui,
                                            if active {
                                                FrameTone::Gold
                                            } else {
                                                FrameTone::Iron
                                            },
                                            active,
                                            Margin::symmetric(12, 10),
                                            |ui| {
                                                ui.horizontal(|ui| {
                                                    ui_step_badge(ui, idx + 1, active);
                                                    ui.add_space(4.0);
                                                    ui.vertical(|ui| {
                                                        ui.horizontal_wrapped(|ui| {
                                                            ui.label(
                                                                RichText::new(&g.label)
                                                                    .font(bold_font(13.5))
                                                                    .color(if g.playable {
                                                                        INK
                                                                    } else {
                                                                        DIM
                                                                    }),
                                                            );
                                                            if !g.target_label.is_empty() {
                                                                ui.label(
                                                                    RichText::new(format!(
                                                                        "→ {}",
                                                                        g.target_label
                                                                    ))
                                                                    .font(mono_font(11.5))
                                                                    .color(POSITIVE),
                                                                );
                                                            }
                                                        });
                                                        if !g.note.is_empty() {
                                                            ui.label(
                                                                RichText::new(&g.note)
                                                                    .size(12.0)
                                                                    .color(MUTED),
                                                            );
                                                        }
                                                    });
                                                });
                                            },
                                        );
                                        ui.add_space(6.0);
                                    }
                                }
                                if !b.contingencies.is_empty() {
                                    for tip in &b.contingencies {
                                        ui.label(
                                            RichText::new(format!("• {tip}"))
                                                .size(12.0)
                                                .color(MUTED),
                                        );
                                    }
                                }
                                if let Some(hint) = &b.stale_hint {
                                    ui.label(RichText::new(hint).size(11.5).color(CAUTION));
                                }
                            } else {
                                // Sequenced Steps matching `02-live-combat.svg`
                                for (idx, step) in p.steps.iter().enumerate() {
                                    let is_next = idx == p.next;
                                    let tone = if is_next {
                                        FrameTone::Gold
                                    } else {
                                        FrameTone::Iron
                                    };
                                    let matched_opt = options.iter().find(|o| {
                                        o["key"].as_str() == Some(step.key.as_str())
                                            || o["name"].as_str() == Some(step.label.as_str())
                                    });
                                    let cost_txt = matched_opt
                                        .and_then(|o| o["cost"].as_i64())
                                        .map(|c| {
                                            if en {
                                                format!("{c} Energy")
                                            } else {
                                                format!("에너지 {c}")
                                            }
                                        })
                                        .unwrap_or_default();
                                    let desc_txt = if !step.why.is_empty() {
                                        step.why.clone()
                                    } else {
                                        matched_opt
                                            .and_then(|o| o["description"].as_str())
                                            .map(crate::coach::plain)
                                            .unwrap_or_default()
                                    };
                                    let target_txt = if step.target.is_empty() {
                                        String::new()
                                    } else {
                                        let tid = step.target.as_str();
                                        let tname = state["enemies"]
                                            .as_array()
                                            .and_then(|es| {
                                                es.iter().find(|e| e["id"].as_str() == Some(tid))
                                            })
                                            .and_then(|e| e["name"].as_str())
                                            .unwrap_or(tid);
                                        format!("{} · {tname}", tr(en, "목표", "Target"))
                                    };

                                    item_card(ui, tone, is_next, Margin::symmetric(12, 10), |ui| {
                                        ui.horizontal(|ui| {
                                            ui_step_badge(ui, idx + 1, is_next);
                                            ui.add_space(6.0);
                                            ui.vertical(|ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new(&step.label)
                                                            .font(bold_font(14.0))
                                                            .color(INK),
                                                    );
                                                    if is_next {
                                                        let badge = rl
                                                            .and_then(|r| r.candidates.first())
                                                            .map(|c| {
                                                                format!(
                                                                    "{} · {:.0}%",
                                                                    tr(
                                                                        en,
                                                                        "추천 플레이",
                                                                        "PLAY #1"
                                                                    ),
                                                                    c.prob * 100.0
                                                                )
                                                            })
                                                            .unwrap_or_else(|| {
                                                                tr(en, "추천 플레이", "PLAY #1")
                                                                    .to_owned()
                                                            });
                                                        ui.label(
                                                            RichText::new(badge)
                                                                .font(mono_font(11.5))
                                                                .color(POSITIVE),
                                                        );
                                                    }
                                                    if !cost_txt.is_empty() {
                                                        ui.with_layout(
                                                            Layout::right_to_left(Align::Center),
                                                            |ui| {
                                                                ui.label(
                                                                    RichText::new(&cost_txt)
                                                                        .font(mono_font(11.5))
                                                                        .color(if is_next {
                                                                            GOLD
                                                                        } else {
                                                                            MUTED
                                                                        }),
                                                                );
                                                            },
                                                        );
                                                    }
                                                });
                                                ui.horizontal(|ui| {
                                                    if !desc_txt.is_empty() {
                                                        ui.label(
                                                            RichText::new(&desc_txt)
                                                                .size(12.0)
                                                                .color(MUTED),
                                                        );
                                                    }
                                                    if !target_txt.is_empty() {
                                                        ui.with_layout(
                                                            Layout::right_to_left(Align::Center),
                                                            |ui| {
                                                                ui.label(
                                                                    RichText::new(&target_txt)
                                                                        .font(mono_font(11.5))
                                                                        .color(POSITIVE),
                                                                );
                                                            },
                                                        );
                                                    }
                                                });
                                            });
                                        });
                                    });
                                    ui.add_space(6.0);
                                }
                                if let Some(a) = advice.filter(|a| !a.detail.is_empty()) {
                                    ui_bar_note(ui, GOLD, &a.detail, MUTED);
                                }
                            }
                        }
                    } else {
                        show_option_cards(
                            ui,
                            state,
                            advice,
                            art,
                            en,
                            force_details,
                            expanded_offer,
                            tr(en, "추천 플레이", "PLAY"),
                            choice,
                        );
                    }

                    // Detailed RL Candidates Strip matching `02-live-combat.svg`
                    if let Some(r) = rl.filter(|r| !r.candidates.is_empty()) {
                        ui.add_space(4.0);
                        ui_divider(ui, FrameTone::Iron);
                        ui.horizontal(|ui| {
                            let hdr = tr(
                                en,
                                "상위 RL 후보 (상세 메트릭)",
                                "Top RL candidates (Detailed metrics)",
                            );
                            ui.label(RichText::new(hdr).font(bold_font(12.5)).color(MUTED));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let toggle_lbl = if *show_metrics_detail {
                                    tr(en, "접기", "Hide")
                                } else {
                                    tr(en, "펼치기", "Show")
                                };
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(toggle_lbl).size(11.5).color(DIM),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    *show_metrics_detail = !*show_metrics_detail;
                                }
                            });
                        });
                        let limit = if *show_metrics_detail { 6 } else { 3 };
                        for (idx, c) in r.candidates.iter().take(limit).enumerate() {
                            ui.horizontal(|ui| {
                                let rank_col = if c.is_best { GOLD } else { DIM };
                                ui.label(
                                    RichText::new(format!("#{}", idx + 1))
                                        .font(mono_font(11.5))
                                        .color(rank_col),
                                );
                                ui.label(RichText::new(&c.label).size(12.0).color(if c.banned {
                                    DIM
                                } else if c.is_best {
                                    INK
                                } else {
                                    MUTED
                                }));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if c.banned {
                                        ui.colored_label(CAUTION, tr(en, "[차단]", "[Banned]"));
                                    }
                                    let mut parts = vec![format!("{:.1}%", c.prob * 100.0)];
                                    if let Some(dl) = c.delta_logit {
                                        parts.push(format!("Δlogit {dl:+.2}"));
                                    }
                                    if let Some(dwr) = c.delta_wr {
                                        parts.push(format!("{dwr:+.1}%p"));
                                    }
                                    ui.label(
                                        RichText::new(parts.join(" · "))
                                            .font(mono_font(11.5))
                                            .color(if c.is_best { POSITIVE } else { MUTED }),
                                    );
                                });
                            });
                        }
                    }

                    // Quiet shortcut hint bar
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let pmod = if cfg!(target_os = "macos") {
                            "Opt"
                        } else {
                            "Alt"
                        };
                        ui_shortcut_chip(
                            ui,
                            &format!("{pmod}+Shift+R"),
                            tr(en, "AI 설명", "AI explain"),
                            false,
                        );
                        ui_shortcut_chip(
                            ui,
                            &format!("{pmod}+Shift+T"),
                            tr(en, "대안 플랜", "Swap line"),
                            false,
                        );
                        ui_shortcut_chip(
                            ui,
                            &format!("{pmod}+Shift+V"),
                            tr(en, "덱 보기", "Inspector"),
                            false,
                        );
                    });
                },
            );
        },
        |ui, art| {
            // Right Column: Party Roster (co-op) + AI Explanation + Enemies + Deck & Inventory
            if show_party_roster_card(ui, state, en) {
                ui.add_space(12.0);
            }
            if show_ai_explanation_card(ui, advice, en) {
                ui.add_space(12.0);
            }

            if let Some(enemies) = state["enemies"].as_array().filter(|es| !es.is_empty()) {
                let focus_meta = target_id.map(|_| (tr(en, "우선 목표", "Focus target"), GOLD));
                section_box_with_meta(
                    ui,
                    tr(en, "적 현황", "Enemies"),
                    focus_meta,
                    FrameTone::Iron,
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for (idx, enemy) in enemies.iter().enumerate() {
                            if idx > 0 {
                                let w = ui.available_width();
                                let (r, _) = ui.allocate_exact_size(vec2(w, 8.0), Sense::hover());
                                ui.painter().line_segment(
                                    [pos2(r.left(), r.center().y), pos2(r.right(), r.center().y)],
                                    Stroke::new(1.0_f32, HAIRLINE_SUBTLE),
                                );
                            }
                            let is_target =
                                target_id.is_some() && enemy["id"].as_str() == target_id;
                            let ename = enemy["name"]
                                .as_str()
                                .or(enemy["modelId"].as_str())
                                .unwrap_or("—");

                            // Row 1: Name + Target badge + Intent/Damage right-aligned
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(ename)
                                        .font(bold_font(13.5))
                                        .color(if is_target { GOLD } else { INK }),
                                );
                                if is_target {
                                    ui_pill_badge(
                                        ui,
                                        tr(en, "목표", "Target"),
                                        GOLD,
                                        GOLD_TINT,
                                        GOLD_STROKE,
                                    );
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let dmg_opt = enemy["damage"].as_i64().filter(|&d| d > 0);
                                    let hits = enemy["hits"].as_i64().unwrap_or(1);
                                    if let Some(d) = dmg_opt {
                                        let txt = if hits > 1 {
                                            format!("{} {d}×{hits}", tr(en, "공격", "Attack"))
                                        } else {
                                            format!("{} {d}", tr(en, "공격", "Attack"))
                                        };
                                        ui.label(
                                            RichText::new(&txt)
                                                .font(smart_font(&txt, 12.0))
                                                .color(DANGER),
                                        );
                                        if let Some(tex) =
                                            art.get(&intent_art_key("Attack", Some(d), hits))
                                        {
                                            ui.image((tex.id(), vec2(16.0, 16.0)));
                                        }
                                    } else {
                                        let intent = enemy["intent"].as_str().unwrap_or("");
                                        if !intent.is_empty() {
                                            ui.label(
                                                RichText::new(intent)
                                                    .font(mono_font(11.5))
                                                    .color(MUTED),
                                            );
                                        }
                                    }
                                });
                            });

                            // Row 2: Slim HP bar + HP/Block text
                            if let (Some(hp), Some(max_hp)) =
                                (enemy["hp"].as_i64(), enemy["maxHp"].as_i64())
                            {
                                let blk = enemy["block"].as_i64().unwrap_or(0);
                                paint_slim_hp_bar(ui, hp, max_hp, blk, !is_target && idx > 0);
                                let hp_str = if blk > 0 {
                                    format!("{hp}/{max_hp} HP (+{blk})")
                                } else {
                                    format!("{hp}/{max_hp} HP")
                                };
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(hp_str).font(mono_font(11.5)).color(MUTED),
                                    );
                                    if is_target && plan.is_some_and(|p| p.is_local_lethal) {
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(tr(
                                                        en,
                                                        "이번 턴 처치",
                                                        "Lethal this turn",
                                                    ))
                                                    .font(mono_font(11.0))
                                                    .color(POSITIVE),
                                                );
                                            },
                                        );
                                    }
                                });
                            }

                            // Row 3: Exact intent effects
                            if let Some(effects) = enemy["pattern"]["currentEffects"]
                                .as_array()
                                .filter(|a| !a.is_empty())
                            {
                                for eff in effects {
                                    let kind = eff["kind"].as_str().unwrap_or("");
                                    let name = if en {
                                        eff["nameEn"]
                                            .as_str()
                                            .or(eff["nameKo"].as_str())
                                            .unwrap_or("")
                                    } else {
                                        eff["nameKo"]
                                            .as_str()
                                            .or(eff["nameEn"].as_str())
                                            .unwrap_or("")
                                    };
                                    let amt = eff["amount"].as_i64();
                                    let col = match kind {
                                        "buff" | "heal" => POSITIVE,
                                        "debuff" => DANGER,
                                        "block" => BLOCK_COLOR,
                                        _ => GOLD,
                                    };
                                    let title = match amt {
                                        Some(a) if a != 0 && kind == "card" => {
                                            format!("{name} ×{a}")
                                        }
                                        Some(a) if a != 0 => format!("{name} {a}"),
                                        _ => name.to_owned(),
                                    };
                                    ui.label(
                                        RichText::new(&title)
                                            .font(smart_font(&title, 11.5))
                                            .color(col),
                                    );
                                }
                            }

                            // Row 4: Active powers as quiet dark chips
                            if let Some(powers) =
                                enemy["powers"].as_array().filter(|a| !a.is_empty())
                            {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    for pw in powers.iter().take(5) {
                                        let pid = pw["id"].as_str().unwrap_or("");
                                        let pname = pw["name"].as_str().unwrap_or(pid);
                                        let amt = pw["amount"].as_i64().unwrap_or(0);
                                        let ptype = pw["type"].as_str().unwrap_or("");
                                        let pcol = if ptype.eq_ignore_ascii_case("Debuff") {
                                            DANGER
                                        } else if ptype.eq_ignore_ascii_case("Buff") {
                                            POSITIVE
                                        } else {
                                            MUTED
                                        };
                                        let txt = if amt != 0 {
                                            format!("{pname} {amt}")
                                        } else {
                                            pname.to_owned()
                                        };
                                        let g =
                                            ui.painter().layout_no_wrap(txt, mono_font(10.5), pcol);
                                        let (rect, resp) = ui.allocate_exact_size(
                                            vec2(g.size().x + 10.0, 18.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().rect_filled(rect, CornerRadius::same(4), BG);
                                        ui.painter().rect_stroke(
                                            rect,
                                            CornerRadius::same(4),
                                            Stroke::new(1.0_f32, HAIRLINE),
                                            egui::StrokeKind::Inside,
                                        );
                                        ui.painter().galley(
                                            pos2(
                                                rect.center().x - g.size().x * 0.5,
                                                rect.center().y - g.size().y * 0.5,
                                            ),
                                            g,
                                            pcol,
                                        );
                                        if let Some(d) =
                                            pw["description"].as_str().filter(|s| !s.is_empty())
                                        {
                                            resp.on_hover_text(d);
                                        }
                                    }
                                });
                            }
                        }
                    },
                );
                ui.add_space(12.0);
            }

            if show_inventory {
                show_inventory_drawers(ui, state, art, en);
            }
        },
    );
}
