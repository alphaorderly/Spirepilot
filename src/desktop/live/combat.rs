use super::super::{
    art_cache::ArtCache,
    icons::{self, UiIcon},
    style_kit::{bevel_box, format_encounter_risk, ui_bar_note, ui_divider, FrameTone},
    theme::{
        bold_font, tr, BLOCK_COLOR, CAUTION, DANGER, DIM, GOLD, GOLD_DIM, INK, MUTED, POSITIVE,
        SURFACE, SURFACE_ALT,
    },
};
use super::show_option_cards;
use crate::coach::Advice;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Margin, Rect, RichText, Sense,
    Stroke, Ui,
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

pub(super) fn show_combat(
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
