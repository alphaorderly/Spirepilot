use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiIcon {
    // High-res image-cli hand-painted STS2 emblems
    AiStrategist,
    AiRealtime,
    CoopCrest,
    LethalEmblem,
    SafetyWarning,
    // Crisp SVG-derived UI control & status icons
    PickStar,
    AutoSync,
    ManualHand,
    CloseX,
    InfoBadge,
    CheckMark,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    StatusDiamond,
    FocusTarget,
    QuillPen,
    ViewGrid,
    ViewList,
}

impl UiIcon {
    fn png_bytes(self) -> &'static [u8] {
        match self {
            Self::AiStrategist => include_bytes!("../../assets/icons/emblems/ai_strategist.png"),
            Self::AiRealtime => include_bytes!("../../assets/icons/emblems/ai_realtime.png"),
            Self::CoopCrest => include_bytes!("../../assets/icons/emblems/coop_crest.png"),
            Self::LethalEmblem => include_bytes!("../../assets/icons/emblems/lethal_emblem.png"),
            Self::SafetyWarning => include_bytes!("../../assets/icons/emblems/safety_warning.png"),
            Self::PickStar => include_bytes!("../../assets/icons/raster/pick_star.png"),
            Self::AutoSync => include_bytes!("../../assets/icons/raster/auto_sync.png"),
            Self::ManualHand => include_bytes!("../../assets/icons/raster/manual_hand.png"),
            Self::CloseX => include_bytes!("../../assets/icons/raster/close_x.png"),
            Self::InfoBadge => include_bytes!("../../assets/icons/raster/info_badge.png"),
            Self::CheckMark => include_bytes!("../../assets/icons/raster/check_mark.png"),
            Self::ChevronRight => include_bytes!("../../assets/icons/raster/chevron_right.png"),
            Self::ChevronDown => include_bytes!("../../assets/icons/raster/chevron_down.png"),
            Self::ChevronUp => include_bytes!("../../assets/icons/raster/chevron_up.png"),
            Self::StatusDiamond => include_bytes!("../../assets/icons/raster/status_diamond.png"),
            Self::FocusTarget => include_bytes!("../../assets/icons/raster/focus_target.png"),
            Self::QuillPen => include_bytes!("../../assets/icons/raster/quill_pen.png"),
            Self::ViewGrid => include_bytes!("../../assets/icons/raster/view_grid.png"),
            Self::ViewList => include_bytes!("../../assets/icons/raster/view_list.png"),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::AiStrategist => "ui_icon:ai_strategist",
            Self::AiRealtime => "ui_icon:ai_realtime",
            Self::CoopCrest => "ui_icon:coop_crest",
            Self::LethalEmblem => "ui_icon:lethal_emblem",
            Self::SafetyWarning => "ui_icon:safety_warning",
            Self::PickStar => "ui_icon:pick_star",
            Self::AutoSync => "ui_icon:auto_sync",
            Self::ManualHand => "ui_icon:manual_hand",
            Self::CloseX => "ui_icon:close_x",
            Self::InfoBadge => "ui_icon:info_badge",
            Self::CheckMark => "ui_icon:check_mark",
            Self::ChevronRight => "ui_icon:chevron_right",
            Self::ChevronDown => "ui_icon:chevron_down",
            Self::ChevronUp => "ui_icon:chevron_up",
            Self::StatusDiamond => "ui_icon:status_diamond",
            Self::FocusTarget => "ui_icon:focus_target",
            Self::QuillPen => "ui_icon:quill_pen",
            Self::ViewGrid => "ui_icon:view_grid",
            Self::ViewList => "ui_icon:view_list",
        }
    }
}

/// Lazily uploads bundled Spirepilot icons into egui textures (cached on the egui Context).
pub fn texture(ctx: &egui::Context, icon: UiIcon) -> Option<TextureHandle> {
    let id = egui::Id::new("spirepilot_ui_icons");
    let existing = ctx.data(|d| {
        d.get_temp::<HashMap<UiIcon, TextureHandle>>(id)
            .and_then(|m| m.get(&icon).cloned())
    });
    if existing.is_some() {
        return existing;
    }
    let decoded = image::load_from_memory(icon.png_bytes()).ok()?.to_rgba8();
    let img = ColorImage::from_rgba_unmultiplied(
        [decoded.width() as usize, decoded.height() as usize],
        &decoded,
    );
    let handle = ctx.load_texture(icon.key(), img, TextureOptions::LINEAR);
    ctx.data_mut(|d| {
        let map = d.get_temp_mut_or_default::<HashMap<UiIcon, TextureHandle>>(id);
        map.insert(icon, handle.clone());
    });
    Some(handle)
}

pub fn show(ui: &mut egui::Ui, icon: UiIcon, size: f32) -> egui::Response {
    if let Some(tex) = texture(ui.ctx(), icon) {
        ui.add(egui::Image::new((tex.id(), egui::vec2(size, size))).maintain_aspect_ratio(true))
    } else {
        ui.allocate_response(egui::vec2(size, size), egui::Sense::hover())
    }
}

pub fn show_tinted(
    ui: &mut egui::Ui,
    icon: UiIcon,
    size: f32,
    tint: egui::Color32,
) -> egui::Response {
    if let Some(tex) = texture(ui.ctx(), icon) {
        ui.add(
            egui::Image::new((tex.id(), egui::vec2(size, size)))
                .maintain_aspect_ratio(true)
                .tint(tint),
        )
    } else {
        ui.allocate_response(egui::vec2(size, size), egui::Sense::hover())
    }
}
