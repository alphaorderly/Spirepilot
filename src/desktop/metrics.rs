use super::icons::{self, UiIcon};
use super::style_kit::{ui_bar_note, FrameTone};
use super::theme::{bold_font, tr, CAUTION, GOLD, MUTED};
use crate::coach::CodexMeta;
use eframe::egui::{
    self, pos2, vec2, Align, Color32, Layout, Rect, RichText, Sense, Stroke, TextureHandle, Ui,
};
use serde_json::Value;

/// Unified card energy cost formatter supporting both `costX` and `costsX`.
pub(super) fn card_cost(option: &Value) -> Option<String> {
    if option["costX"] == true || option["costsX"] == true {
        Some("X".to_owned())
    } else {
        option["cost"]
            .as_i64()
            .filter(|&n| n >= 0)
            .map(|n| n.to_string())
    }
}

/// Shared card/item portrait thumbnail renderer used by reward and generic option screens.
pub(super) fn option_thumbnail(
    ui: &mut Ui,
    texture: Option<&TextureHandle>,
    tone: FrameTone,
    size: egui::Vec2,
    placeholder_size: f32,
    stroke_width: f32,
) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    let radius = egui::CornerRadius::same(6);
    p.rect_filled(rect, radius, super::theme::BG);
    if let Some(texture) = texture {
        let source = texture.size_vec2();
        if source.x > 0.0 && source.y > 0.0 {
            let scale = (size.x / source.x).max(size.y / source.y);
            let uv = Rect::from_center_size(pos2(0.5, 0.5), size / (source * scale));
            p.image(texture.id(), rect.shrink(1.5), uv, Color32::WHITE);
        }
    } else if let Some(diamond) = icons::texture(ui.ctx(), UiIcon::StatusDiamond) {
        let icon_rect =
            Rect::from_center_size(rect.center(), vec2(placeholder_size, placeholder_size));
        p.image(
            diamond.id(),
            icon_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::from_rgba_unmultiplied(168, 178, 186, 140),
        );
    }
    p.rect_stroke(
        rect,
        radius,
        Stroke::new(stroke_width, tone.inner_stroke()),
        egui::StrokeKind::Inside,
    );
}

/// Right-aligned Details / Hide chevron toggle shared between reward and live option cards.
pub(super) fn details_toggle_button(
    ui: &mut Ui,
    expanded: bool,
    highlighted: bool,
    font_size: f32,
    en: bool,
) -> bool {
    let mut toggled = false;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let chevron = if expanded {
            UiIcon::ChevronUp
        } else {
            UiIcon::ChevronDown
        };
        let label = if expanded {
            tr(en, "접기", "Hide")
        } else {
            tr(en, "상세", "Details")
        };
        let color = if highlighted || expanded { GOLD } else { MUTED };
        icons::show_tinted(ui, chevron, 12.0, color);
        if ui
            .add(
                egui::Button::new(RichText::new(label).font(bold_font(font_size)).color(color))
                    .frame(false),
            )
            .clicked()
        {
            toggled = true;
        }
    });
    toggled
}

/// Renders the yellow scope-widening notice banner when Spire Codex fell back to a wider sample scope.
pub(super) fn scope_widened_banner(
    ui: &mut Ui,
    meta: &CodexMeta,
    en: bool,
    patch_wording: bool,
) -> bool {
    if !meta.widened || meta.requested_scope.is_empty() || meta.applied_scope.is_empty() {
        return false;
    }
    let text = if patch_wording {
        if en {
            format!(
                "Patch sample insufficient ({}) -> widened to {}",
                meta.requested_scope, meta.applied_scope
            )
        } else {
            format!(
                "패치 표본 부족({})으로 {} 전체 기준 적용",
                meta.requested_scope, meta.applied_scope
            )
        }
    } else if en {
        format!(
            "Scope widened: {} -> {}",
            meta.requested_scope, meta.applied_scope
        )
    } else {
        format!(
            "표본 부족({})으로 {} 전체 기준 적용",
            meta.requested_scope, meta.applied_scope
        )
    };
    ui_bar_note(ui, CAUTION, &text, CAUTION);
    true
}
