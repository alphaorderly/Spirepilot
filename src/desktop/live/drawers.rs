use super::super::{
    art_cache::{art_key, ArtCache},
    style_kit::{bevel_box, section_box_with_meta, ui_divider, ui_ledger_row, FrameTone},
    theme::{
        body_text, bold_font, mono_font, tr, BLOCK_COLOR, CAUTION, DANGER, DIM, GOLD,
        HAIRLINE_SUBTLE, INK, MUTED, POSITIVE, SURFACE,
    },
};
use crate::coach::{plain, Advice};
use eframe::egui::{self, pos2, vec2, Align, Color32, CornerRadius, Layout, Margin, Rect, RichText, Sense, Ui};
use serde_json::Value;

/// Clean thin 6px mockup HP bar (with optional subtle block underline).
pub fn paint_slim_hp_bar(ui: &mut Ui, hp: i64, max_hp: i64, block: i64, muted_fill: bool) {
    let width = ui.available_width().max(80.0);
    let safe_max = max_hp.max(1);
    let safe_hp = hp.clamp(0, safe_max);
    let ratio = (safe_hp as f32 / safe_max as f32).clamp(0.0, 1.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(3), Color32::from_rgb(35, 45, 53));
    if ratio > 0.0 {
        let fill_w = (rect.width() * ratio).max(4.0);
        let fill_col = if muted_fill {
            Color32::from_rgb(125, 74, 77)
        } else {
            DANGER
        };
        p.rect_filled(
            Rect::from_min_size(rect.min, vec2(fill_w, rect.height())),
            CornerRadius::same(3),
            fill_col,
        );
    }
    if block > 0 {
        let shield_w = (rect.width() * (block as f32 / safe_max as f32).clamp(0.14, 1.0))
            .min(rect.width());
        let shield_rect = Rect::from_min_size(
            pos2(rect.left(), rect.bottom() - 2.0),
            vec2(shield_w, 2.0),
        );
        p.rect_filled(shield_rect, CornerRadius::same(1), BLOCK_COLOR);
    }
}

/// Renders the manual AI Explanation card (or compact standby note when in reward/event right column).
pub fn show_ai_explanation_card(ui: &mut Ui, advice: Option<&Advice>, en: bool) -> bool {
    let Some(exp) = advice.and_then(|a| a.explanation.as_ref()) else {
        return false;
    };
    let model_tag = if !exp.model.is_empty() {
        exp.model.as_str()
    } else {
        tr(en, "수동 AI", "Manual AI")
    };
    section_box_with_meta(
        ui,
        tr(en, "AI 설명", "AI explanation"),
        Some((model_tag, DIM)),
        FrameTone::Gold,
        |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            if !exp.headline.is_empty() {
                ui.label(
                    RichText::new(&exp.headline)
                        .font(bold_font(13.5))
                        .color(INK),
                );
            }
            if !exp.summary.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(&exp.summary)
                            .size(12.5)
                            .color(MUTED)
                            .line_height(Some(18.0)),
                    )
                    .wrap(),
                );
            }
            if !exp.alternative_note.is_empty() {
                ui_divider(ui, FrameTone::Iron);
                ui.label(
                    RichText::new(tr(en, "차선책 비교", "Alternative"))
                        .font(bold_font(11.5))
                        .color(MUTED),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(&exp.alternative_note)
                            .size(12.0)
                            .color(DIM)
                            .line_height(Some(17.0)),
                    )
                    .wrap(),
                );
            }
            if !exp.caveat.is_empty() {
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "{}: {}",
                            tr(en, "주의", "Caveat"),
                            exp.caveat
                        ))
                        .size(11.5)
                        .color(GOLD),
                    )
                    .wrap(),
                );
            }
        },
    );
    true
}

/// Renders the Multiplayer Party Roster card in the mockup's clean right-column style.
pub fn show_party_roster_card(ui: &mut Ui, state: &Value, en: bool) -> bool {
    let Some(allies) = state["allies"].as_array() else {
        return false;
    };
    let others: Vec<&Value> = allies.iter().filter(|a| a["isSelf"] != true).collect();
    if others.is_empty() {
        return false;
    }
    let ready_count = others.iter().filter(|a| a["ready"] == true).count();
    let meta = if en {
        format!("{ready_count}/{} ready", others.len())
    } else {
        format!("{ready_count}/{} 준비", others.len())
    };
    section_box_with_meta(
        ui,
        tr(en, "파티 현황", "Party roster"),
        Some((&meta, POSITIVE)),
        FrameTone::Iron,
        |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for (idx, ally) in others.iter().enumerate() {
                if idx > 0 {
                    let w = ui.available_width();
                    let (r, _) = ui.allocate_exact_size(vec2(w, 6.0), Sense::hover());
                    ui.painter().line_segment(
                        [pos2(r.left(), r.center().y), pos2(r.right(), r.center().y)],
                        egui::Stroke::new(1.0_f32, HAIRLINE_SUBTLE),
                    );
                }
                let name = ally["name"].as_str().unwrap_or("—");
                let ready = ally["ready"] == true;
                let ch = ally["character"]
                    .as_str()
                    .map(|c| c.trim_start_matches("CHARACTER."))
                    .unwrap_or("");
                let right_meta = match (ally["energy"].as_i64(), ally["maxEnergy"].as_i64()) {
                    (Some(e), Some(me)) if !ch.is_empty() => format!("{ch} · {e}/{me} E"),
                    (Some(e), None) if !ch.is_empty() => format!("{ch} · {e} E"),
                    _ => ch.to_owned(),
                };
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
                    ui.painter()
                        .circle_filled(dot.center(), 3.2, if ready { POSITIVE } else { DIM });
                    ui.label(RichText::new(name).font(bold_font(13.0)).color(INK));
                    if !right_meta.is_empty() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(right_meta).font(mono_font(11.5)).color(GOLD));
                        });
                    }
                });
                if let (Some(hp), Some(max_hp)) = (ally["hp"].as_i64(), ally["maxHp"].as_i64()) {
                    let blk = ally["block"].as_i64().unwrap_or(0);
                    paint_slim_hp_bar(ui, hp, max_hp, blk, false);
                    let hp_lbl = if blk > 0 {
                        format!("{hp}/{max_hp} HP (+{blk})")
                    } else {
                        format!("{hp}/{max_hp} HP")
                    };
                    let extra = match (
                        ally["deckCount"].as_i64(),
                        ally["relics"].as_array().map(|a| a.len()),
                    ) {
                        (Some(dc), Some(rc)) => format!("{dc} cards · {rc} relics"),
                        _ => {
                            if let Some(stars) = ally["stars"].as_i64().filter(|&s| s > 0) {
                                format!("{stars} ★")
                            } else {
                                String::new()
                            }
                        }
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(hp_lbl).font(mono_font(11.0)).color(MUTED));
                        if !extra.is_empty() {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(extra).font(mono_font(11.0)).color(DIM));
                            });
                        }
                    });
                }
                if let Some(powers) = ally["powers"].as_array().filter(|p| !p.is_empty()) {
                    let summary: Vec<String> = powers
                        .iter()
                        .take(4)
                        .filter_map(|pw| {
                            let pn = pw["name"].as_str().or(pw["id"].as_str())?;
                            let amt = pw["amount"].as_i64().unwrap_or(0);
                            Some(if amt != 0 {
                                format!("{pn} {amt}")
                            } else {
                                pn.to_owned()
                            })
                        })
                        .collect();
                    if !summary.is_empty() {
                        ui.label(
                            RichText::new(summary.join(" · "))
                                .size(11.0)
                                .color(DIM),
                        );
                    }
                }
            }
            ui_divider(ui, FrameTone::Iron);
            let hint_key = if cfg!(target_os = "macos") {
                "Opt+Shift+V"
            } else {
                "Alt+Shift+V"
            };
            ui.label(
                RichText::new(if en {
                    format!("Press {hint_key} to inspect all decks")
                } else {
                    format!("{hint_key}로 아군 포함 통합 덱 보기")
                })
                .size(11.5)
                .color(MUTED),
            );
        },
    );
    true
}

/// Mockup right-column `Deck & inventory` / `Run inventory` card with live pile counts & collapsible drawers.
pub fn show_inventory_drawers(ui: &mut Ui, state: &Value, art: &mut ArtCache, en: bool) {
    let run = &state["run"];
    let is_combat = state["screen"].as_str() == Some("combat");
    let draw_n = run["drawPileCount"]
        .as_i64()
        .or_else(|| run["drawPile"].as_array().map(|a| a.len() as i64));
    let discard_n = run["discardPileCount"]
        .as_i64()
        .or_else(|| run["discardPile"].as_array().map(|a| a.len() as i64));
    let exhaust_n = run["exhaustPileCount"]
        .as_i64()
        .or_else(|| run["exhaustPile"].as_array().map(|a| a.len() as i64));

    let any_inventory = ["deck", "relics", "potions"]
        .iter()
        .any(|g| run[g].as_array().is_some_and(|a| !a.is_empty()));
    let has_piles = is_combat && (draw_n.is_some() || discard_n.is_some() || exhaust_n.is_some());
    if !any_inventory && !has_piles && state["capabilities"].as_array().is_none() {
        return;
    }

    let title = if is_combat {
        tr(en, "덱 · 인벤토리", "Deck & inventory")
    } else {
        tr(en, "보유 인벤토리", "Run inventory")
    };
    let meta = is_combat.then(|| (tr(en, "공정 모드", "No-peek fair"), DIM));

    section_box_with_meta(ui, title, meta, FrameTone::Iron, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        if has_piles {
            let piles_val = format!(
                "{} · {} · {}",
                draw_n.unwrap_or(0),
                discard_n.unwrap_or(0),
                exhaust_n.unwrap_or(0)
            );
            ui_ledger_row(
                ui,
                tr(en, "뽑을 · 버린 · 소멸", "Draw / Discard / Exhaust"),
                &piles_val,
                INK,
            );
        }

        for (group, ko, eng, unit_ko, unit_en, val_col) in [
            ("deck", "현재 덱", "Current deck", "장", "cards", INK),
            ("relics", "보유 유물", "Relics", "개", "relics", INK),
            ("potions", "보유 포션", "Potions", "개", "potions", GOLD),
        ] {
            if let Some(items) = run[group].as_array().filter(|v| !v.is_empty()) {
                let count_label = if group == "potions" {
                    if let Some(slots) = run["potionSlots"].as_i64().filter(|&s| s > 0) {
                        format!("{} / {slots}", items.len())
                    } else if en {
                        format!("{} {unit_en}", items.len())
                    } else {
                        format!("{}{unit_ko}", items.len())
                    }
                } else if en {
                    format!("{} {unit_en}", items.len())
                } else {
                    format!("{}{unit_ko}", items.len())
                };
                let header = format!("{}  ({})", tr(en, ko, eng), count_label);
                ui.collapsing(
                    RichText::new(header).size(12.5).color(val_col),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        for item in items.iter().filter(|v| !v.is_null()) {
                            ui.horizontal(|ui| {
                                if let Some(t) =
                                    art_key(run, item).and_then(|key| art.get(&key))
                                {
                                    ui.image((t.id(), vec2(22.0, 22.0)));
                                }
                                let name = item["name"]
                                    .as_str()
                                    .or_else(|| item["id"].as_str())
                                    .unwrap_or("—");
                                let label = ui.label(RichText::new(name).size(12.0).color(INK));
                                if let Some(d) = item["description"].as_str() {
                                    label.on_hover_text(plain(d));
                                }
                                if let Some(enchantment) = item["enchantment"].as_str() {
                                    if let Some(icon) =
                                        art.get(&format!("enchant:{enchantment}"))
                                    {
                                        ui.image((icon.id(), vec2(15.0, 15.0)))
                                            .on_hover_text(enchantment);
                                    } else {
                                        ui.colored_label(MUTED, enchantment);
                                    }
                                }
                            });
                        }
                    },
                );
            }
        }

        if let Some(caps) = state["capabilities"].as_array().filter(|c| !c.is_empty()) {
            ui.collapsing(
                RichText::new(tr(en, "브리지 진단", "Bridge diagnostics"))
                    .size(11.5)
                    .color(DIM),
                |ui| {
                    ui.label(
                        RichText::new(
                            caps.iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join(" · "),
                        )
                        .font(mono_font(11.0))
                        .color(MUTED),
                    );
                    if let Some(errors) = state["diagnostics"].as_object() {
                        for (key, e) in errors {
                            ui.label(RichText::new(format!("{key} · {e}")).size(11.5).color(CAUTION));
                        }
                    }
                },
            );
        }
    });
}

/// Optional quiet prompt card shown in right column when no AI explanation has been requested yet.
pub fn show_ai_standby_card(ui: &mut Ui, has_explainer: bool, en: bool) {
    let shortcut = if cfg!(target_os = "macos") {
        "Opt+Shift+R"
    } else {
        "Alt+Shift+R"
    };
    bevel_box(
        ui,
        FrameTone::Iron,
        SURFACE,
        false,
        Margin::symmetric(16, 12),
        None,
        |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(en, "수동 AI 설명", "Manual AI explanation"))
                        .font(bold_font(13.5))
                        .color(INK),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(shortcut).font(mono_font(11.0)).color(DIM));
                });
            });
            ui.add_space(4.0);
            let msg = if has_explainer {
                tr(
                    en,
                    "솔로 플레이에서는 자동 호출되지 않습니다. 상단 'AI 설명' 버튼이나 단축키로 자연어 근거를 요청하세요.",
                    "Solo runs never auto-call an LLM. Click 'AI explain' or press the shortcut for a natural-language breakdown.",
                )
            } else {
                tr(
                    en,
                    "설정 → AI 탭에서 API 키를 등록하면 로컬 RL 추천의 자연어 설명을 요청할 수 있습니다.",
                    "Add an API key in Settings → AI to request natural-language explanations of RL picks.",
                )
            };
            ui.add(egui::Label::new(body_text(msg, 12.0, MUTED)).wrap());
        },
    );
}
