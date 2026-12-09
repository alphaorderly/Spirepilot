use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiIcon {
    // App brand icon
    BrandMark,
    // High-res image-cli hand-painted STS2 emblems
    AiStrategist,
    CoopCrest,
    LethalEmblem,
    // Crisp SVG-derived UI control & status icons
    PickStar,
    CloseX,
    CheckMark,
    ChevronDown,
    ChevronUp,
    StatusDiamond,
    FocusTarget,
}

impl UiIcon {
    fn png_bytes(self) -> &'static [u8] {
        match self {
            Self::BrandMark => include_bytes!("../../packaging/icon.png"),
            Self::AiStrategist => include_bytes!("../../assets/icons/emblems/ai_strategist.png"),
            Self::CoopCrest => include_bytes!("../../assets/icons/emblems/coop_crest.png"),
            Self::LethalEmblem => include_bytes!("../../assets/icons/emblems/lethal_emblem.png"),
            Self::PickStar => include_bytes!("../../assets/icons/raster/pick_star.png"),
            Self::CloseX => include_bytes!("../../assets/icons/raster/close_x.png"),
            Self::CheckMark => include_bytes!("../../assets/icons/raster/check_mark.png"),
            Self::ChevronDown => include_bytes!("../../assets/icons/raster/chevron_down.png"),
            Self::ChevronUp => include_bytes!("../../assets/icons/raster/chevron_up.png"),
            Self::StatusDiamond => include_bytes!("../../assets/icons/raster/status_diamond.png"),
            Self::FocusTarget => include_bytes!("../../assets/icons/raster/focus_target.png"),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::BrandMark => "ui_icon:brand_mark",
            Self::AiStrategist => "ui_icon:ai_strategist",
            Self::CoopCrest => "ui_icon:coop_crest",
            Self::LethalEmblem => "ui_icon:lethal_emblem",
            Self::PickStar => "ui_icon:pick_star",
            Self::CloseX => "ui_icon:close_x",
            Self::CheckMark => "ui_icon:check_mark",
            Self::ChevronDown => "ui_icon:chevron_down",
            Self::ChevronUp => "ui_icon:chevron_up",
            Self::StatusDiamond => "ui_icon:status_diamond",
            Self::FocusTarget => "ui_icon:focus_target",
        }
    }
}

/// Lazily uploads bundled Spire Visor icons into egui textures (cached on the egui Context).
pub fn texture(ctx: &egui::Context, icon: UiIcon) -> Option<TextureHandle> {
    let id = egui::Id::new("spire_visor_ui_icons");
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
