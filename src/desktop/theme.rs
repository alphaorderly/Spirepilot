use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily};
use std::{path::Path, sync::Arc};

pub const INK: Color32 = Color32::from_rgb(237, 231, 223);
pub const MUTED: Color32 = Color32::from_rgb(170, 166, 162);
pub const GOLD: Color32 = Color32::from_rgb(242, 185, 104);
pub const BG: Color32 = Color32::from_rgb(29, 28, 31);
pub const SIDEBAR: Color32 = Color32::from_rgb(23, 22, 25);
pub const SURFACE: Color32 = Color32::from_rgb(43, 40, 43);

pub fn tr(en: bool, korean: &'static str, english: &'static str) -> &'static str {
    if en {
        english
    } else {
        korean
    }
}

pub fn setup(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for path in [
        r"C:\Windows\Fonts\malgun.ttf",
        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
        "/System/Library/Fonts/Supplemental/AppleGothic.ttf",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    ] {
        if !Path::new(path).is_file() {
            continue;
        }
        if let Ok(bytes) = std::fs::read(path) {
            let name = "system-korean".to_owned();
            fonts
                .font_data
                .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts.families.entry(family).or_default().push(name.clone());
            }
            break;
        }
    }
    ctx.set_fonts(fonts);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8., 9.);
        style.spacing.button_padding = egui::vec2(10., 5.);
        let v = &mut style.visuals;
        *v = egui::Visuals::dark();
        v.override_text_color = Some(INK);
        v.panel_fill = BG;
        v.window_fill = BG;
        v.extreme_bg_color = SIDEBAR;
        v.widgets.inactive.bg_fill = SURFACE;
        v.widgets.hovered.bg_fill = Color32::from_rgb(75, 64, 58);
        v.widgets.active.bg_fill = Color32::from_rgb(101, 76, 56);
        v.selection.bg_fill = Color32::from_rgb(99, 70, 45);
        v.hyperlink_color = GOLD;
    });
}

pub fn icon() -> egui::IconData {
    const S: usize = 48;
    let mut rgba = Vec::with_capacity(S * S * 4);
    for y in 0..S {
        for x in 0..S {
            let edge = (x as i32 - 24).abs();
            let spire = y >= 6 && y <= 28 && edge <= (y as i32 - 6) / 4;
            let anvil = (28..32).contains(&y) && x >= 5 + y - 28 && x < 41
                || (32..35).contains(&y) && x >= 13 && x < 36
                || (35..40).contains(&y) && edge <= 5
                || (40..43).contains(&y) && edge <= 12;
            let c = if spire || anvil { GOLD } else { SIDEBAR };
            rgba.extend_from_slice(&c.to_array());
        }
    }
    egui::IconData {
        rgba,
        width: S as u32,
        height: S as u32,
    }
}

pub fn screen_name(key: &str, en: bool) -> &str {
    match key {
        "combat" => tr(en, "전투", "Combat"),
        "reward" => tr(en, "카드 보상", "Card reward"),
        "shop" => tr(en, "상점", "Shop"),
        "map" => tr(en, "지도", "Map"),
        "event" => tr(en, "이벤트", "Event"),
        "rest" => tr(en, "휴식", "Rest site"),
        "ancient" => tr(en, "고대인", "Ancient"),
        "idle" | "" => tr(en, "대기", "Idle"),
        other => other,
    }
}
