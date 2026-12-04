use super::{
    art_cache::{art_key, option_key, ArtCache},
    icons::{self, UiIcon},
    style_kit::{
        bevel_box, choice_rate_label, observed_win_label, format_encounter_risk, format_pct, paint_brand_emblem, section_box, ui_bar_note,
        ui_button, ui_cost_emblem, ui_divider, ui_stat_bar, ui_tab_button, wr_color, FrameTone,
    },
    theme::{
        bold_font, tr, BLOCK_COLOR, CAUTION, DANGER, DIM, GOLD, GOLD_DIM, INK, MUTED, POSITIVE,
        SURFACE, SURFACE_ALT,
    },
};
use crate::coach::{map_entry_label_in_context, plain, Advice, OptionInsight, Route};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Margin, Rect, RichText, Sense,
    Stroke, TextureHandle, Ui,
};
use serde_json::Value;

pub(super) fn option_name(option: &Value) -> &str {
    option["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| option["id"].as_str())
        .unwrap_or("—")
}

fn item_art(ui: &mut Ui, texture: Option<&TextureHandle>, tone: FrameTone, size: egui::Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, Color32::from_rgb(16, 17, 22));
    if let Some(texture) = texture {
        let source = texture.size_vec2();
        let scale = (size.x / source.x).max(size.y / source.y);
        let uv = Rect::from_center_size(pos2(0.5, 0.5), size / (source * scale));
        p.image(texture.id(), rect.shrink(1.5), uv, Color32::WHITE);
    } else if let Some(diamond) = icons::texture(ui.ctx(), UiIcon::StatusDiamond) {
        let icon_rect = Rect::from_center_size(rect.center(), vec2(18.0, 18.0));
        p.image(
            diamond.id(),
            icon_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::from_rgba_unmultiplied(200, 210, 220, 160),
        );
    }
    p.rect_stroke(
        rect,
        3.0,
        Stroke::new(1.1_f32, tone.inner_stroke()),
        egui::StrokeKind::Inside,
    );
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

pub(super) fn incoming_damage(state: &Value) -> Option<i64> {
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

fn paint_hp_bar(ui: &mut Ui, hp: i64, max_hp: i64, block: i64, width: f32, height: f32) {
    let safe_max = max_hp.max(1);
    let safe_hp = hp.clamp(0, safe_max);
    let ratio = (safe_hp as f32 / safe_max as f32).clamp(0.0, 1.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, Color32::from_rgb(11, 19, 25));
    let inner = rect.shrink(1.5);
    if ratio > 0.0 {
        let fill_w = (inner.width() * ratio).max(3.0);
        let fill_rect = Rect::from_min_size(inner.min, vec2(fill_w, inner.height()));
        let fill_col = if block > 0 {
            Color32::from_rgb(56, 122, 163)
        } else if ratio < 0.35 {
            Color32::from_rgb(223, 54, 54)
        } else if ratio < 0.60 {
            Color32::from_rgb(204, 124, 39)
        } else {
            Color32::from_rgb(191, 53, 53)
        };
        p.rect_filled(fill_rect, 2.0, fill_col);
    }
    if block > 0 {
        let shield_w = (inner.width() * (block as f32 / safe_max as f32).clamp(0.15, 1.0)).min(inner.width());
        let shield_rect = Rect::from_min_size(pos2(inner.left(), inner.bottom() - 3.0), vec2(shield_w, 3.0));
        p.rect_filled(shield_rect, 1.0, BLOCK_COLOR);
    }
    let rim = if block > 0 {
        BLOCK_COLOR
    } else if ratio < 0.35 && safe_hp > 0 {
        DANGER
    } else {
        Color32::from_rgb(60, 91, 105)
    };
    p.rect_stroke(rect, 3.0, Stroke::new(1.3_f32, rim), egui::StrokeKind::Inside);
    let label = if block > 0 {
        format!("{safe_hp}/{safe_max} (+{block})")
    } else {
        format!("{safe_hp}/{safe_max}")
    };
    p.text(
        rect.center() + vec2(1.0, 1.0),
        Align2::CENTER_CENTER,
        &label,
        bold_font(11.5),
        Color32::from_rgba_unmultiplied(0, 0, 0, 210),
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        bold_font(11.5),
        INK,
    );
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

fn show_combat(
    ui: &mut Ui,
    state: &Value,
    advice: Option<&Advice>,
    art: &mut ArtCache,
    en: bool,
    force_details: bool,
    expanded_offer: &mut Option<String>,
) {
    let run = &state["run"];
    let block = run["block"].as_i64().unwrap_or(0);
    let tactics = crate::coach::analyze_combat(state, en);
    let first = tactics.lethal_plan.as_ref().and_then(|p| p.steps.first());
    let (choice, target_id) = match first {
        Some(step) => (Some(step.key.as_str()), (!step.target.is_empty()).then_some(step.target.as_str())),
        None => (advice.and_then(|a| a.choice.as_deref()), advice.and_then(Advice::combat_target)),
    };
    if let Some(lethal) = &tactics.lethal_plan {
        let steps_str: Vec<_> = lethal.steps.iter().map(|s| s.label.as_str()).collect();
        ui.horizontal_wrapped(|ui| {
            icons::show(ui, UiIcon::LethalEmblem, 18.0);
            ui.label(
                RichText::new(format!(
                    "{} · {} {} · {}",
                    tr(en, "확정 킬각", "Guaranteed lethal"),
                    tr(en, "HP 손실", "HP loss"),
                    lethal.outcome.as_ref().map_or(0, |o| o.expected_damage_taken),
                    steps_str.join(" → ")
                ))
                .font(bold_font(13.5))
                .color(GOLD),
            );
        });
        ui.add_space(4.0);
    } else if let Some(warn) = &tactics.safety_warning {
        ui.horizontal_wrapped(|ui| {
            icons::show(ui, UiIcon::SafetyWarning, 17.0);
            ui.label(RichText::new(warn).size(13.0).color(CAUTION));
        });
        ui.add_space(4.0);
    }
    if let Some(plan) = advice.and_then(|a| a.combat_plan.as_ref()) {
        if let Some(b) = &plan.briefing {
            bevel_box(
                ui,
                FrameTone::Gold,
                SURFACE,
                true,
                Margin::symmetric(14, 11),
                Some(tr(en, "턴 전략 브리핑", "TURN BRIEFING")),
                |ui| {
                    ui.label(RichText::new(&b.headline).font(bold_font(16.5)).color(GOLD));
                    if !b.summary.is_empty() {
                        ui.add_space(2.0);
                        ui.label(RichText::new(&b.summary).size(13.5).color(INK));
                    }
                    if !b.priority_target_name.is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            icons::show(ui, UiIcon::FocusTarget, 15.0);
                            ui.label(
                                RichText::new(format!(
                                    "{}: {}{}",
                                    tr(en, "우선 목표", "Priority Target"),
                                    b.priority_target_name,
                                    if b.target_reason.is_empty() {
                                        String::new()
                                    } else {
                                        format!(" — {}", b.target_reason)
                                    }
                                ))
                                .size(13.0)
                                .color(INK),
                            );
                        });
                    }
                    if !b.card_guides.is_empty() {
                        ui.add_space(4.0);
                        for g in &b.card_guides {
                            let role_lbl = match g.role.as_str() {
                                "opener" => tr(en, "선행", "OPENER"),
                                "core" => tr(en, "핵심", "CORE"),
                                "finisher" => tr(en, "마무리", "FINISH"),
                                "defend" => tr(en, "방어", "DEFEND"),
                                "hold" => tr(en, "보류", "HOLD"),
                                _ => tr(en, "선택", "OPT"),
                            };
                            let col = match g.role.as_str() {
                                "hold" => MUTED,
                                "opener" | "core" | "finisher" => GOLD,
                                "defend" => POSITIVE,
                                _ => INK,
                            };
                            let target_part = if g.target_label.is_empty() {
                                String::new()
                            } else {
                                format!(" → {}", g.target_label)
                            };
                            let line = if g.note.is_empty() {
                                format!("[{role_lbl}] {}{target_part}", g.label)
                            } else {
                                format!("[{role_lbl}] {}{target_part} · {}", g.label, g.note)
                            };
                            ui.label(
                                RichText::new(line)
                                    .size(13.0)
                                    .color(if g.playable { col } else { DIM }),
                            );
                        }
                    }
                    if !b.coop_note.is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            icons::show(ui, UiIcon::CoopCrest, 16.0);
                            ui.label(RichText::new(&b.coop_note).size(13.0).color(INK));
                        });
                    }
                    for tip in &b.contingencies {
                        ui.label(RichText::new(format!("• {tip}")).size(12.5).color(MUTED));
                    }
                    if let Some(hint) = &b.stale_hint {
                        ui.add_space(2.0);
                        ui.label(RichText::new(hint).size(12.0).color(CAUTION));
                    }
                },
            );
            ui.add_space(6.0);
        } else {
            for (i, line) in plan.lines().into_iter().enumerate() {
                ui.label(RichText::new(line).color(if i == plan.next { GOLD } else { MUTED }));
            }
            if let Some(a) = advice {
                ui_bar_note(ui, GOLD_DIM, &a.detail, INK);
            }
            ui.add_space(6.0);
        }
    }

    // Multiplayer Party Roster card (when co-op allies exist)
    if let Some(allies) = state["allies"].as_array() {
        let others: Vec<&Value> = allies.iter().filter(|a| a["isSelf"] != true).collect();
        if !others.is_empty() {
            bevel_box(
                ui,
                FrameTone::Iron,
                SURFACE,
                false,
                Margin::symmetric(14, 10),
                Some(tr(en, "파티 현황", "PARTY")),
                |ui| {
                    for ally in others {
                        ui.horizontal_wrapped(|ui| {
                            if let Some(ch) = ally["character"].as_str() {
                                let id = ch.trim_start_matches("CHARACTER.");
                                if let Some(tex) = art.get(&format!("emblem:{id}")) {
                                    ui.image((tex.id(), vec2(20.0, 20.0)));
                                }
                            }
                            if ally["ready"] == true {
                                icons::show(ui, UiIcon::CheckMark, 14.0);
                            }
                            ui.label(
                                RichText::new(ally["name"].as_str().unwrap_or("—"))
                                    .font(bold_font(13.5))
                                    .color(INK),
                            );
                            if let (Some(hp), Some(max_hp)) = (ally["hp"].as_i64(), ally["maxHp"].as_i64()) {
                                paint_hp_bar(ui, hp, max_hp, ally["block"].as_i64().unwrap_or(0), 132.0, 18.0);
                            }
                            if let Some(e) = ally["energy"].as_i64() {
                                let max_e = ally["maxEnergy"].as_i64().unwrap_or(3);
                                let ch = ally["character"].as_str().unwrap_or("colorless");
                                if let Some(tex) = art.get(&format!("energy:{ch}")).or_else(|| art.get("energy:colorless")) {
                                    ui.image((tex.id(), vec2(15.0, 15.0)));
                                }
                                ui.label(RichText::new(format!("{e}/{max_e}")).font(bold_font(12.5)).color(GOLD));
                            }
                            if let Some(s) = ally["stars"].as_i64().filter(|&s| s > 0) {
                                if let Some(tex) = art.get("energy:star") {
                                    ui.image((tex.id(), vec2(14.0, 14.0)));
                                }
                                ui.label(RichText::new(format!("{s}")).font(bold_font(12.5)).color(GOLD));
                            }
                            if let Some(powers) = ally["powers"].as_array() {
                                for pw in powers.iter().take(5) {
                                    if let Some(pid) = pw["id"].as_str() {
                                        if let Some(tex) = art.get(&format!("power:{pid}")) {
                                            ui.image((tex.id(), vec2(16.0, 16.0)));
                                        }
                                        let amt = pw["amount"].as_i64().unwrap_or(0);
                                        if amt != 0 {
                                            ui.label(RichText::new(format!("{amt}")).size(11.5).color(MUTED));
                                        }
                                    }
                                }
                            }
                        });
                        ui.add_space(3.0);
                    }
                },
            );
            ui.add_space(6.0);
        }
    }

    // Combat Status + Enemies overview box
    bevel_box(
        ui,
        FrameTone::Iron,
        SURFACE,
        true,
        Margin::symmetric(15, 12),
        None,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut chips = Vec::new();
                if let Some(turn) = run["turn"].as_i64() {
                    chips.push((tr(en, "턴", "TURN"), format!("{turn}"), INK));
                }
                if let Some(energy) = run["energy"].as_i64() {
                    chips.push((tr(en, "에너지", "ENERGY"), format!("{energy}"), GOLD));
                }
                chips.push((tr(en, "방어도", "BLOCK"), format!("{block}"), BLOCK_COLOR));
                if let Some(incoming) = incoming_damage(state) {
                    chips.push((
                        tr(en, "예고 피해", "INCOMING"),
                        format!("{incoming}"),
                        if incoming > block { DANGER } else { POSITIVE },
                    ));
                }
                for (idx, (lbl, val, col)) in chips.into_iter().enumerate() {
                    if idx > 0 {
                        ui.label(RichText::new("|").color(DIM));
                    }
                    ui.label(RichText::new(lbl).size(12.0).color(MUTED));
                    ui.label(RichText::new(val).font(bold_font(15.0)).color(col));
                }
            });

            if let Some(meta) = advice.and_then(|a| a.meta.as_ref()) {
                if !meta.encounter_risks.is_empty() {
                    ui.add_space(4.0);
                    ui_bar_note(
                        ui,
                        DANGER,
                        &format_encounter_risk(&meta.encounter_risks[0], "combat", en),
                        MUTED,
                    );
                }
            }

            if let Some(enemies) = state["enemies"].as_array().filter(|es| !es.is_empty()) {
                ui_divider(ui, FrameTone::Iron);
                ui.add_space(4.0);
                for enemy in enemies {
                    let is_target = target_id.is_some()
                        && enemy["id"].as_str() == target_id;
                    let tone = if is_target {
                        FrameTone::Gold
                    } else {
                        FrameTone::Iron
                    };
                    bevel_box(
                        ui,
                        tone,
                        SURFACE_ALT,
                        false,
                        Margin::symmetric(12, 8),
                        is_target.then(|| tr(en, "목표", "TARGET")),
                        |ui| {
                            ui.horizontal_wrapped(|ui| {
                                // Render official STS2 intent icons for ALL intents (attack, defend, buff, debuff, etc.)
                                if let Some(intents) = enemy["intents"].as_array().filter(|a| !a.is_empty()) {
                                    for it in intents {
                                        let kind = it["kind"].as_str().unwrap_or("Unknown");
                                        let dmg = it["damage"].as_i64();
                                        let hits = it["hits"].as_i64().unwrap_or(1);
                                        let key = intent_art_key(kind, dmg, hits);
                                        if let Some(texture) = art.get(&key) {
                                            ui.image((texture.id(), vec2(22.0, 22.0)));
                                        }
                                        if let Some(d) = dmg.filter(|&d| d > 0) {
                                            let txt = if hits > 1 { format!("{d}×{hits}") } else { format!("{d}") };
                                            ui.label(RichText::new(txt).font(bold_font(13.5)).color(DANGER));
                                        }
                                    }
                                } else if let Some(d) = enemy["damage"].as_i64().filter(|&d| d > 0) {
                                    let hits = enemy["hits"].as_i64().unwrap_or(1);
                                    let key = intent_art_key("Attack", Some(d), hits);
                                    if let Some(texture) = art.get(&key) {
                                        ui.image((texture.id(), vec2(22.0, 22.0)));
                                    }
                                    ui.label(RichText::new(format!("{d}×{hits}")).font(bold_font(13.5)).color(DANGER));
                                }

                                ui.label(
                                    RichText::new(
                                        enemy["name"]
                                            .as_str()
                                            .or(enemy["modelId"].as_str())
                                            .unwrap_or("—"),
                                    )
                                    .font(bold_font(15.0))
                                    .color(if is_target { GOLD } else { INK }),
                                );

                                if let (Some(hp), Some(max_hp)) = (enemy["hp"].as_i64(), enemy["maxHp"].as_i64()) {
                                    paint_hp_bar(ui, hp, max_hp, enemy["block"].as_i64().unwrap_or(0), 116.0, 17.0);
                                }

                                let intent = enemy["intent"].as_str().unwrap_or("");
                                if !intent.is_empty() {
                                    ui.label(RichText::new(intent).size(12.5).color(MUTED));
                                }
                            });

                            // Exact buff/debuff/status/block/heal effects for this enemy's current intent
                            if let Some(effects) = enemy["pattern"]["currentEffects"].as_array().filter(|a| !a.is_empty()) {
                                ui.add_space(3.0);
                                for eff in effects {
                                    let kind = eff["kind"].as_str().unwrap_or("");
                                    let name = if en {
                                        eff["nameEn"].as_str().or(eff["nameKo"].as_str()).unwrap_or("")
                                    } else {
                                        eff["nameKo"].as_str().or(eff["nameEn"].as_str()).unwrap_or("")
                                    };
                                    let target = if en {
                                        eff["targetEn"].as_str().unwrap_or("")
                                    } else {
                                        eff["targetKo"].as_str().unwrap_or("")
                                    };
                                    let desc = eff["description"].as_str().unwrap_or("");
                                    let amt = eff["amount"].as_i64();
                                    let col = match kind {
                                        "buff" | "heal" => POSITIVE,
                                        "debuff" => DANGER,
                                        "block" => BLOCK_COLOR,
                                        "card" => Color32::from_rgb(197, 150, 235),
                                        _ => GOLD,
                                    };
                                    ui.horizontal_wrapped(|ui| {
                                        let icon_key = match kind {
                                            "block" => Some("ui:block".to_owned()),
                                            "heal" => Some("intent:heal".to_owned()),
                                            "summon" => Some("intent:summon".to_owned()),
                                            "card" => Some("ui:card".to_owned()),
                                            _ => eff["modelId"].as_str().map(|id| format!("power:{id}")),
                                        };
                                        if let Some(tex) = icon_key.as_deref().and_then(|k| art.get(k)) {
                                            ui.image((tex.id(), vec2(16.0, 16.0)));
                                        }
                                        let title = match amt {
                                            Some(a) if a != 0 && kind == "card" => format!("{name} ×{a}"),
                                            Some(a) if a != 0 => format!("{name} {a}"),
                                            _ => name.to_owned(),
                                        };
                                        ui.label(RichText::new(title).font(bold_font(12.5)).color(col));
                                        if !target.is_empty() {
                                            ui.label(RichText::new(format!("[{target}]")).size(11.5).color(MUTED));
                                        }
                                        if !desc.is_empty() {
                                            ui.label(RichText::new(format!("— {desc}")).size(12.0).color(INK));
                                        }
                                    });
                                }
                            }

                            // Active powers currently on the enemy
                            if let Some(powers) = enemy["powers"].as_array().filter(|a| !a.is_empty()) {
                                ui.add_space(2.0);
                                ui.horizontal_wrapped(|ui| {
                                    for pw in powers.iter().take(6) {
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
                                        if let Some(tex) = art.get(&format!("power:{pid}")) {
                                            ui.image((tex.id(), vec2(15.0, 15.0)));
                                        }
                                        let txt = if amt != 0 { format!("{pname} {amt}") } else { pname.to_owned() };
                                        let lbl = ui.label(RichText::new(txt).size(11.5).color(pcol));
                                        if let Some(d) = pw["description"].as_str().filter(|s| !s.is_empty()) {
                                            lbl.on_hover_text(d);
                                        }
                                    }
                                });
                            }
                        },
                    );
                    ui.add_space(4.0);
                }
            }
        },
    );

    ui.add_space(8.0);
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
                    if meta.widened
                        && !meta.requested_scope.is_empty()
                        && !meta.applied_scope.is_empty()
                    {
                        ui_bar_note(
                            ui,
                            CAUTION,
                            &if en {
                                format!(
                                    "Scope widened: {} -> {}",
                                    meta.requested_scope, meta.applied_scope
                                )
                            } else {
                                format!(
                                    "표본 부족({})으로 {} 전체 기준 적용",
                                    meta.requested_scope, meta.applied_scope
                                )
                            },
                            CAUTION,
                        );
                    }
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
        tr(en, "#1 구매", "#1 BUY"),
        choice,
    );
}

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

fn show_map(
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
        if meta.widened && !meta.requested_scope.is_empty() && !meta.applied_scope.is_empty() {
            ui_bar_note(
                ui,
                CAUTION,
                &if en {
                    format!(
                        "Scope widened: {} -> {}",
                        meta.requested_scope, meta.applied_scope
                    )
                } else {
                    format!(
                        "표본 부족({})으로 {} 전체 기준 적용",
                        meta.requested_scope, meta.applied_scope
                    )
                },
                CAUTION,
            );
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
        tr(en, "#1 추천", "#1 PICK"),
        choice,
    );
}

#[allow(clippy::too_many_arguments)]
fn show_option_cards(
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
        let is_recommended = choice == Some(key.as_str());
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
            is_recommended,
            Margin::symmetric(14, 11),
            is_recommended.then_some(top_tab),
            |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    ui.horizontal_top(|ui| {
                        if texture.is_some()
                            || matches!(
                                option["kind"].as_str().unwrap_or(""),
                                "card" | "relic" | "potion"
                            )
                        {
                            item_art(ui, texture.as_ref(), tone, vec2(62.0, 56.0));
                            ui.add_space(6.0);
                        }
                        ui.vertical(|ui| {
                            ui.set_min_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 4.0;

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
                                    let cost = if option["costX"] == true {
                                        Some("X".to_owned())
                                    } else {
                                        option["cost"]
                                            .as_i64()
                                            .filter(|&n| n >= 0)
                                            .map(|n| n.to_string())
                                    };
                                    if let Some(c) = cost {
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
                                i.win_rate.is_some()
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
                                        if screen != "shop" {
                                            if let Some(wr) = ins.win_rate {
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
                                    ui.with_layout(
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            let chevron = if is_expanded {
                                                UiIcon::ChevronUp
                                            } else {
                                                UiIcon::ChevronDown
                                            };
                                            let toggle = if is_expanded {
                                                tr(en, "접기", "Hide")
                                            } else {
                                                tr(en, "상세", "Details")
                                            };
                                            let color = if is_recommended || is_expanded {
                                                GOLD
                                            } else {
                                                MUTED
                                            };
                                            icons::show_tinted(ui, chevron, 12.0, color);
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(toggle)
                                                            .font(bold_font(12.0))
                                                            .color(color),
                                                    )
                                                    .frame(false),
                                                )
                                                .clicked()
                                            {
                                                toggled = true;
                                            }
                                        },
                                    );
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
pub fn show_inventory_drawers(ui: &mut Ui, state: &Value, art: &mut ArtCache, en: bool) {
    let run = &state["run"];
    let any_inventory = ["deck", "relics", "potions"]
        .iter()
        .any(|g| run[g].as_array().is_some_and(|a| !a.is_empty()));
    if !any_inventory && state["capabilities"].as_array().is_none() {
        return;
    }

    ui.add_space(8.0);
    ui_divider(ui, FrameTone::Iron);
    ui.add_space(6.0);

    for (group, ko, eng) in [
        ("deck", "현재 덱", "Current deck"),
        ("relics", "보유 유물", "Relics"),
        ("potions", "보유 포션", "Potions"),
    ] {
        if let Some(items) = run[group].as_array().filter(|v| !v.is_empty()) {
            bevel_box(
                ui,
                FrameTone::Iron,
                SURFACE_ALT,
                false,
                Margin::symmetric(12, 8),
                None,
                |ui| {
                    ui.collapsing(
                        RichText::new(format!("{} ({})", tr(en, ko, eng), items.len()))
                            .font(bold_font(14.0))
                            .color(INK),
                        |ui| {
                            ui.add_space(4.0);
                            for item in items.iter().filter(|v| !v.is_null()) {
                                ui.horizontal(|ui| {
                                    if let Some(t) =
                                        art_key(run, item).and_then(|key| art.get(&key))
                                    {
                                        ui.image((t.id(), vec2(26.0, 26.0)));
                                    }
                                    let name = item["name"]
                                        .as_str()
                                        .or_else(|| item["id"].as_str())
                                        .unwrap_or("—");
                                    let label = ui.label(RichText::new(name).color(INK));
                                    if let Some(d) = item["description"].as_str() {
                                        label.on_hover_text(plain(d));
                                    }
                                    if let Some(enchantment) = item["enchantment"].as_str() {
                                        if let Some(icon) =
                                            art.get(&format!("enchant:{enchantment}"))
                                        {
                                            ui.image((icon.id(), vec2(16.0, 16.0)))
                                                .on_hover_text(enchantment);
                                        } else {
                                            ui.colored_label(MUTED, enchantment);
                                        }
                                    }
                                });
                            }
                        },
                    );
                },
            );
            ui.add_space(5.0);
        }
    }

    if let Some(caps) = state["capabilities"].as_array() {
        ui.collapsing(
            RichText::new(tr(en, "브리지 지원 기능", "Bridge capabilities"))
                .size(12.5)
                .color(MUTED),
            |ui| {
                ui.label(
                    RichText::new(
                        caps.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(" · "),
                    )
                    .size(12.0)
                    .color(MUTED),
                );
                if let Some(errors) = state["diagnostics"].as_object() {
                    for (key, e) in errors {
                        ui.label(RichText::new(format!("{key} · {e}")).color(CAUTION));
                    }
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coach::CodexMeta;
    use egui::{epaint::Shape, Pos2};

    fn render_texts(mut draw: impl FnMut(&mut Ui, &mut ArtCache)) -> Vec<String> {
        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx);
        let mut art = ArtCache::new(ctx.clone());
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(840.0, 1400.0))),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| draw(ui, &mut art));
        });
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn map_without_ai_shows_available_nodes_without_a_recommendation() {
        let state = serde_json::json!({"screen":"map","options":[
            {"id":"2,1","name":"Merchant","enabled":true}, {"id":"3,1","name":"Rest","enabled":true}
        ]});
        let texts = render_texts(|ui, art| {
            show_screen(
                ui, &state, None, art, true, &mut false, &mut None, &mut None,
            );
        });
        assert!(texts.iter().any(|t| t == "Merchant"));
        assert!(texts.iter().any(|t| t == "Rest"));
        assert!(!texts
            .iter()
            .any(|t| t.contains("#1") || t.contains("Analyzing")));
    }

    #[test]
    fn map_preview_shows_the_selected_starts_own_path_and_reason() {
        use crate::coach::Route;
        let state = serde_json::json!({"screen":"map","options":[
            {"key":"0,1","name":"Monster","col":0},{"key":"2,1","name":"Monster","col":2}
        ]});
        let advice = Advice {
            choice: Some("2,1".into()),
            detail: "Keep gold for the shop.".into(),
            routes: vec![
                Route {
                    option_key: "0,1".into(),
                    name: "Fight → Rest".into(),
                    nodes: vec![(0, 1), (1, 2)],
                    stats: Default::default(),
                },
                Route {
                    option_key: "2,1".into(),
                    name: "Fight → Shop".into(),
                    nodes: vec![(2, 1), (2, 2)],
                    stats: Default::default(),
                },
            ],
            insights: vec![OptionInsight {
                key: "0,1".into(),
                summary: "Recover on this branch.".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        for (mut preview, path, reason, other) in [
            (
                None,
                "Fight → Shop",
                "Keep gold for the shop.",
                "Recover on this branch.",
            ),
            (
                Some("0,1".into()),
                "Fight → Rest",
                "Recover on this branch.",
                "Keep gold for the shop.",
            ),
        ] {
            let texts = render_texts(|ui, art| {
                show_screen(
                    ui,
                    &state,
                    Some(&advice),
                    art,
                    true,
                    &mut false,
                    &mut preview,
                    &mut None,
                );
            });
            assert!(texts.iter().any(|t| t == path));
            assert_eq!(texts.iter().filter(|t| t.as_str() == reason).count(), 1);
            assert!(!texts.iter().any(|t| t == other));
            assert!(texts.iter().any(|t| t.contains("Column 1")));
            assert!(texts.iter().any(|t| t.contains("Column 3")));
        }
    }

    #[test]
    fn shop_live_screen_renders_gold_buy_card_and_deck_suggestions() {
        let state = serde_json::json!({
            "screen": "shop",
            "run": {"character": "IRONCLAD", "gold": 133},
            "options": [
                {"id": "TRUE_GRIT", "kind": "card", "name": "진정한 끈기", "cost": 50, "enabled": true, "key": "shop:0:TRUE_GRIT", "description": "방어도를 7 얻습니다."},
                {"id": "ARMAMENTS", "kind": "card", "name": "전투장비", "cost": 49, "enabled": true, "key": "shop:1:ARMAMENTS", "description": "방어도를 5 얻습니다."}
            ]
        });
        let advice = Advice {
            title: "상점".into(),
            source: "Spire Codex · Deck Advisor".into(),
            choice: Some("shop:0:TRUE_GRIT".into()),
            insights: vec![OptionInsight {
                key: "shop:0:TRUE_GRIT".into(),
                id: "TRUE_GRIT".into(),
                name: "진정한 끈기".into(),
                tier: Some("B".into()),
                rank: Some(1),
                win_rate: Some(33.3),
                pick_or_buy_rate: Some(14.5),
                drivers: vec!["폼멜 타격".into()],
                ..Default::default()
            }],
            meta: Some(CodexMeta {
                source: "Spire Codex · Deck Advisor".into(),
                deck_suggestions: vec!["폼멜 타격".into(), "화염 장벽".into()],
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut detail = false;
        let mut route = None;
        let mut expanded = Some("shop:0:TRUE_GRIT".to_owned());
        let texts = render_texts(|ui, art| {
            show_screen(
                ui,
                &state,
                Some(&advice),
                art,
                false,
                &mut detail,
                &mut route,
                &mut expanded,
            );
        });
        assert!(texts.iter().any(|t| t == "#1 구매"));
        assert!(texts.iter().any(|t| t == "진정한 끈기"));
        assert!(texts.iter().any(|t| t == "50G"));
        assert!(texts.iter().any(|t| t == "티어 B"));
        assert!(texts.iter().any(|t| t.contains("화염 장벽")));
    }

    #[test]
    fn combat_live_screen_marks_target_enemy_and_shows_humanized_stats() {
        let state = serde_json::json!({
            "screen": "combat",
            "run": {"character": "IRONCLAD", "turn": 2, "energy": 3, "block": 0},
            "enemies": [
                {"id": "SLUDGE:1", "name": "시체 민달팽이", "hp": 5, "maxHp": 25, "hittable": true, "damage": 12, "hits": 1, "intent": "Attack"}
            ],
            "options": [
                {"id": "STRIKE_IRONCLAD", "modelId": "STRIKE_IRONCLAD", "kind": "card", "name": "타격", "cost": 1, "damage": 6, "target": "AnyEnemy", "targets": ["SLUDGE:1"], "enabled": true, "playable": true, "key": "hand:0:STRIKE_IRONCLAD"}
            ]
        });
        let mut advice = Advice {
            choice: Some("hand:0:STRIKE_IRONCLAD".into()),
            insights: vec![OptionInsight {
                key: "hand:0:STRIKE_IRONCLAD".into(),
                target_id: Some("SLUDGE:1".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        advice.meta = Some(CodexMeta {
            source: "로컬 비교".into(),
            encounter_risks: vec!["CORPSE_SLUGS_WEAK · 평균 피해 8.9".into()],
            ..Default::default()
        });
        let mut detail = false;
        let mut route = None;
        let mut expanded = None;
        let texts = render_texts(|ui, art| {
            show_screen(
                ui,
                &state,
                Some(&advice),
                art,
                false,
                &mut detail,
                &mut route,
                &mut expanded,
            );
        });
        assert!(texts.iter().any(|t| t == "목표"));
        assert!(texts.iter().any(|t| t == "추천 플레이"));
        assert!(texts.iter().any(|t| t.contains("현재 전투 통계")));
        assert!(!texts.iter().any(|t| t.contains("CORPSE_SLUGS_WEAK")));
    }
}
