use eframe::egui::{
    self,
    epaint::text::{FontInsert, FontPriority, InsertFontFamily},
    Color32, FontData, FontFamily,
};

pub const INK: Color32 = Color32::from_rgb(237, 231, 223);
pub const MUTED: Color32 = Color32::from_rgb(158, 164, 179);
pub const DIM: Color32 = Color32::from_rgb(110, 116, 133);
pub const GOLD: Color32 = Color32::from_rgb(232, 178, 92);
pub const GOLD_DIM: Color32 = Color32::from_rgb(158, 118, 59);
pub const GOLD_DARK: Color32 = Color32::from_rgb(56, 44, 24);
pub const BG: Color32 = Color32::from_rgb(20, 21, 26);
pub const SIDEBAR: Color32 = Color32::from_rgb(16, 17, 22);
pub const SURFACE: Color32 = Color32::from_rgb(30, 32, 40);
pub const SURFACE_ALT: Color32 = Color32::from_rgb(25, 27, 34);
pub const SURFACE_ELEVATED: Color32 = Color32::from_rgb(39, 42, 53);
pub const OUTLINE: Color32 = Color32::from_rgb(66, 72, 87);
pub const IRON_OUTER: Color32 = Color32::from_rgb(80, 86, 102);
pub const IRON_INNER: Color32 = Color32::from_rgb(44, 48, 60);
pub const POSITIVE: Color32 = Color32::from_rgb(76, 195, 138);
pub const CAUTION: Color32 = Color32::from_rgb(227, 148, 72);
pub const DANGER: Color32 = Color32::from_rgb(217, 92, 92);
pub const DANGER_DARK: Color32 = Color32::from_rgb(46, 26, 30);

pub fn tr(en: bool, korean: &'static str, english: &'static str) -> &'static str {
    if en {
        english
    } else {
        korean
    }
}

pub fn bold_font(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn setup(ctx: &egui::Context) {
    re_ui::apply_style_and_install_loaders(ctx);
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
        style.spacing.item_spacing = egui::vec2(8., 9.);
        style.spacing.button_padding = egui::vec2(10., 5.);
        style.spacing.interact_size.y = 23.;
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(12.));
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(14.));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(14.));
        let v = &mut style.visuals;
        v.override_text_color = Some(INK);
        v.panel_fill = BG;
        v.window_fill = BG;
        v.extreme_bg_color = SIDEBAR;
        v.widgets.inactive.bg_fill = SURFACE;
        v.widgets.noninteractive.bg_stroke.color = OUTLINE;
        v.widgets.noninteractive.fg_stroke.color = INK;
        v.widgets.hovered.bg_fill = SURFACE_ELEVATED;
        v.widgets.active.bg_fill = GOLD_DARK;
        v.selection.bg_fill = Color32::from_rgb(42, 38, 34);
        v.hyperlink_color = GOLD;
    });
}

pub fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../packaging/icon.png"))
        .expect("bundled Spirepilot icon must be a valid PNG")
}

pub(crate) use crate::coach::screen_name;
