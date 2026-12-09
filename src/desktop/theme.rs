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
// Calm deep slate-ink neutral ramp tinted softly toward the Spire Visor world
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

pub fn body_text(text: impl Into<String>, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(text)
        .size(size)
        .color(color)
        .line_height(Some((size * 1.48).round()))
}

fn apply_dark_style(style: &mut egui::Style) {
    style.spacing.item_spacing = egui::vec2(8., 8.);
    style.spacing.button_padding = egui::vec2(12., 6.);
    style.spacing.interact_size.y = 28.;
    style.spacing.scroll = egui::style::ScrollStyle {
        floating: false,
        bar_width: 6.0,
        handle_min_length: 28.0,
        bar_inner_margin: 8.0,
        bar_outer_margin: 2.0,
        ..egui::style::ScrollStyle::solid()
    };
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(12.5));
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(14.));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(13.5));

    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(INK);
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.window_stroke = egui::Stroke::new(1.0_f32, OUTLINE);
    v.extreme_bg_color = SIDEBAR;
    v.faint_bg_color = SURFACE_ALT;
    v.code_bg_color = SURFACE_ELEVATED;

    v.widgets.noninteractive.bg_fill = SURFACE;
    v.widgets.noninteractive.weak_bg_fill = SURFACE;
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, OUTLINE);
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, INK);
    v.widgets.noninteractive.corner_radius = egui::CornerRadius::same(6);

    v.widgets.inactive.bg_fill = SURFACE_ELEVATED;
    v.widgets.inactive.weak_bg_fill = SURFACE;
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, OUTLINE);
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.5_f32, INK);
    v.widgets.inactive.corner_radius = egui::CornerRadius::same(6);

    v.widgets.hovered.bg_fill = Color32::from_rgb(38, 49, 60);
    v.widgets.hovered.weak_bg_fill = SURFACE_ELEVATED;
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, GOLD_DIM);
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.5_f32, INK);
    v.widgets.hovered.corner_radius = egui::CornerRadius::same(6);

    v.widgets.active.bg_fill = GOLD_DARK;
    v.widgets.active.weak_bg_fill = GOLD_DARK;
    v.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, GOLD);
    v.widgets.active.fg_stroke = egui::Stroke::new(1.5_f32, GOLD);
    v.widgets.active.corner_radius = egui::CornerRadius::same(6);

    v.widgets.open.bg_fill = SURFACE_ELEVATED;
    v.widgets.open.weak_bg_fill = SURFACE_ELEVATED;
    v.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, GOLD_DIM);
    v.widgets.open.fg_stroke = egui::Stroke::new(1.5_f32, INK);
    v.widgets.open.corner_radius = egui::CornerRadius::same(6);

    v.selection.bg_fill = GOLD_DARK;
    v.selection.stroke = egui::Stroke::new(1.0_f32, GOLD);
    v.hyperlink_color = GOLD;
    v.text_cursor.stroke = egui::Stroke::new(1.5_f32, GOLD);
    style.visuals = v;
}

pub fn setup(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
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
    ctx.all_styles_mut(apply_dark_style);
}

pub fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../packaging/icon.png"))
        .expect("bundled Spire Visor icon must be a valid PNG")
}

pub(crate) use crate::coach::screen_name;
