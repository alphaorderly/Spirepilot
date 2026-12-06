use eframe::egui::{
    self,
    epaint::text::{FontInsert, FontPriority, InsertFontFamily},
    Color32, FontData, FontFamily,
};

pub const INK: Color32 = Color32::from_rgb(242, 238, 229);
pub const MUTED: Color32 = Color32::from_rgb(168, 178, 186);
pub const DIM: Color32 = Color32::from_rgb(120, 132, 142);
pub const GOLD: Color32 = Color32::from_rgb(230, 180, 96);
pub const GOLD_DIM: Color32 = Color32::from_rgb(142, 110, 58);
pub const GOLD_DARK: Color32 = Color32::from_rgb(44, 36, 24);
// Calm deep slate-ink neutral ramp tinted softly toward the Spirepilot world
pub const BG: Color32 = Color32::from_rgb(16, 21, 26);
pub const SIDEBAR: Color32 = Color32::from_rgb(12, 16, 20);
pub const SURFACE: Color32 = Color32::from_rgb(22, 29, 35);
pub const SURFACE_ALT: Color32 = Color32::from_rgb(18, 24, 30);
pub const SURFACE_ELEVATED: Color32 = Color32::from_rgb(30, 39, 47);
pub const OUTLINE: Color32 = Color32::from_rgb(42, 54, 64);
pub const IRON_OUTER: Color32 = Color32::from_rgb(44, 56, 67);
pub const IRON_INNER: Color32 = Color32::from_rgb(33, 43, 52);
pub const POSITIVE: Color32 = Color32::from_rgb(92, 204, 148);
pub const CAUTION: Color32 = Color32::from_rgb(228, 162, 82);
pub const DANGER: Color32 = Color32::from_rgb(230, 108, 108);
pub const DANGER_DARK: Color32 = Color32::from_rgb(44, 24, 28);
pub const BLOCK_COLOR: Color32 = Color32::from_rgb(104, 186, 228);

pub(crate) use crate::coach::tr;

pub fn bold_font(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn setup(ctx: &egui::Context) {
    ctx.set_visuals(egui::Visuals::dark());
    ctx.add_font(FontInsert::new(
        "GyeonggiBatang",
        FontData::from_static(include_bytes!(
            "../../assets/fonts/GyeonggiBatang-Regular.otf"
        )),
        vec![
            InsertFontFamily {
                family: FontFamily::Proportional,
                priority: FontPriority::Highest,
            },
            InsertFontFamily {
                family: FontFamily::Monospace,
                priority: FontPriority::Lowest,
            },
            InsertFontFamily {
                family: FontFamily::Name("bold".into()),
                priority: FontPriority::Lowest,
            },
        ],
    ));
    ctx.add_font(FontInsert::new(
        "GyeonggiBatangBold",
        FontData::from_static(include_bytes!(
            "../../assets/fonts/GyeonggiBatang-Bold.otf"
        )),
        vec![InsertFontFamily {
            family: FontFamily::Name("bold".into()),
            priority: FontPriority::Highest,
        }],
    ));
    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8., 8.);
        style.spacing.button_padding = egui::vec2(12., 6.);
        style.spacing.interact_size.y = 28.;
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(12.5));
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(14.));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(13.5));
        let v = &mut style.visuals;
        v.override_text_color = Some(INK);
        v.panel_fill = BG;
        v.window_fill = BG;
        v.extreme_bg_color = SIDEBAR;
        v.widgets.noninteractive.bg_fill = SURFACE;
        v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, OUTLINE);
        v.widgets.noninteractive.fg_stroke.color = INK;
        v.widgets.noninteractive.corner_radius = egui::CornerRadius::same(6);
        v.widgets.inactive.bg_fill = SURFACE;
        v.widgets.inactive.weak_bg_fill = SURFACE;
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, OUTLINE);
        v.widgets.inactive.fg_stroke.color = INK;
        v.widgets.inactive.corner_radius = egui::CornerRadius::same(6);
        v.widgets.hovered.bg_fill = SURFACE_ELEVATED;
        v.widgets.hovered.weak_bg_fill = SURFACE_ELEVATED;
        v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, Color32::from_rgb(66, 82, 96));
        v.widgets.hovered.fg_stroke.color = INK;
        v.widgets.hovered.corner_radius = egui::CornerRadius::same(6);
        v.widgets.active.bg_fill = GOLD_DARK;
        v.widgets.active.weak_bg_fill = GOLD_DARK;
        v.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, GOLD_DIM);
        v.widgets.active.fg_stroke.color = GOLD;
        v.widgets.active.corner_radius = egui::CornerRadius::same(6);
        v.selection.bg_fill = GOLD_DARK;
        v.selection.stroke = egui::Stroke::new(1.0_f32, GOLD_DIM);
        v.hyperlink_color = GOLD;
    });
}

pub fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../packaging/icon.png"))
        .expect("bundled Spirepilot icon must be a valid PNG")
}

pub(crate) use crate::coach::screen_name;
