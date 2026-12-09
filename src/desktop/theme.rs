use eframe::egui::{
    self,
    epaint::text::{FontInsert, FontPriority, InsertFontFamily},
    Color32, FontData, FontFamily,
};

// Mockup-matched obsidian-slate + tarnished-gold + muted-teal palette
pub const INK: Color32 = Color32::from_rgb(236, 239, 241); // #ECEFF1
pub const MUTED: Color32 = Color32::from_rgb(155, 166, 174); // #9BA6AE
pub const DIM: Color32 = Color32::from_rgb(108, 120, 130); // #6C7882
pub const GOLD: Color32 = Color32::from_rgb(212, 168, 87); // #D4A857
pub const GOLD_DIM: Color32 = Color32::from_rgba_premultiplied(96, 76, 39, 115);
pub const GOLD_DARK: Color32 = Color32::from_rgb(41, 37, 29);
pub const GOLD_TINT: Color32 = Color32::from_rgba_premultiplied(35, 28, 14, 42);
pub const GOLD_STROKE: Color32 = Color32::from_rgba_premultiplied(96, 76, 39, 115);

pub const BG: Color32 = Color32::from_rgb(19, 25, 30); // #13191E
pub const SIDEBAR: Color32 = Color32::from_rgb(15, 20, 24); // #0F1418
pub const NAV_ACTIVE: Color32 = Color32::from_rgb(27, 35, 41); // #1B2329
pub const SURFACE: Color32 = Color32::from_rgb(24, 31, 37); // #181F25
pub const SURFACE_ALT: Color32 = Color32::from_rgb(21, 27, 32); // #151B20
pub const SURFACE_ELEVATED: Color32 = Color32::from_rgb(32, 41, 48); // #202930

pub const HAIRLINE: Color32 = Color32::from_rgba_premultiplied(20, 21, 21, 22);
pub const HAIRLINE_SUBTLE: Color32 = Color32::from_rgba_premultiplied(14, 14, 14, 15);
pub const HAIRLINE_STRONG: Color32 = Color32::from_rgba_premultiplied(31, 32, 32, 34);
pub const OUTLINE: Color32 = Color32::from_rgb(39, 49, 57);
#[allow(dead_code)]
pub const IRON_OUTER: Color32 = Color32::from_rgb(36, 46, 54);
pub const IRON_INNER: Color32 = Color32::from_rgb(29, 38, 45);

pub const POSITIVE: Color32 = Color32::from_rgb(71, 184, 154); // #47B89A
pub const POSITIVE_TINT: Color32 = Color32::from_rgba_premultiplied(11, 29, 24, 40);
pub const POSITIVE_STROKE: Color32 = Color32::from_rgba_premultiplied(28, 74, 62, 102);
pub const CAUTION: Color32 = Color32::from_rgb(212, 168, 87); // #D4A857
pub const DANGER: Color32 = Color32::from_rgb(201, 89, 93); // #C9595D
#[allow(dead_code)]
pub const DANGER_MUTED: Color32 = Color32::from_rgb(125, 74, 77); // #7D4A4D
pub const DANGER_DARK: Color32 = Color32::from_rgb(40, 25, 29);
pub const DANGER_STROKE: Color32 = Color32::from_rgba_premultiplied(76, 34, 35, 96);
pub const BLOCK_COLOR: Color32 = Color32::from_rgb(104, 186, 228); // #68BAE4

pub(crate) use crate::coach::tr;

pub fn bold_font(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn mono_font(size: f32) -> egui::FontId {
    egui::FontId::monospace(size)
}

/// Uses monospace for pure-ASCII metrics/codes and proportional for localized Korean text so syllables never spread awkwardly.
pub fn smart_font(text: &str, size: f32) -> egui::FontId {
    if text.is_ascii() {
        egui::FontId::monospace(size)
    } else {
        egui::FontId::proportional(size)
    }
}

pub fn body_text(text: impl Into<String>, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(text)
        .size(size)
        .color(color)
        .line_height(Some((size * 1.45).round()))
}

fn apply_dark_style(style: &mut egui::Style) {
    style.spacing.item_spacing = egui::vec2(8., 8.);
    style.spacing.button_padding = egui::vec2(12., 6.);
    style.spacing.interact_size.y = 28.;
    style.spacing.slider_width = 210.0;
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
        .insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(13.5));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));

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
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, HAIRLINE);
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, INK);
    v.widgets.noninteractive.corner_radius = egui::CornerRadius::same(8);

    v.widgets.inactive.bg_fill = BG;
    v.widgets.inactive.weak_bg_fill = SURFACE;
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, HAIRLINE_STRONG);
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.4_f32, INK);
    v.widgets.inactive.corner_radius = egui::CornerRadius::same(7);

    v.widgets.hovered.bg_fill = SURFACE_ELEVATED;
    v.widgets.hovered.weak_bg_fill = SURFACE_ELEVATED;
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, GOLD_STROKE);
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.5_f32, INK);
    v.widgets.hovered.corner_radius = egui::CornerRadius::same(7);

    v.widgets.active.bg_fill = GOLD_DARK;
    v.widgets.active.weak_bg_fill = GOLD_DARK;
    v.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, GOLD);
    v.widgets.active.fg_stroke = egui::Stroke::new(1.5_f32, GOLD);
    v.widgets.active.corner_radius = egui::CornerRadius::same(7);

    v.widgets.open.bg_fill = SURFACE_ELEVATED;
    v.widgets.open.weak_bg_fill = SURFACE_ELEVATED;
    v.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, GOLD_STROKE);
    v.widgets.open.fg_stroke = egui::Stroke::new(1.5_f32, INK);
    v.widgets.open.corner_radius = egui::CornerRadius::same(7);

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
