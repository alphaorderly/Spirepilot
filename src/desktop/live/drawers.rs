use super::super::{
    art_cache::{art_key, ArtCache},
    style_kit::{bevel_box, ui_divider, FrameTone},
    theme::{bold_font, tr, CAUTION, INK, MUTED, SURFACE_ALT},
};
use crate::coach::plain;
use eframe::egui::{vec2, Margin, RichText, Ui};
use serde_json::Value;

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
