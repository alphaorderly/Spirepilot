use super::theme::{
    bold_font, tr, DANGER, DANGER_DARK, DIM, GOLD, GOLD_DARK, GOLD_DIM, INK, IRON_INNER, IRON_OUTER,
    MUTED, POSITIVE, SURFACE, SURFACE_ALT, SURFACE_ELEVATED,
};
use crate::coach::OptionInsight;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Frame, InnerResponse, Margin, Painter, Pos2, Rect,
    Response, Sense, Shape, Stroke, Ui, Vec2,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FrameTone {
    Gold,
    Iron,
    Crimson,
}

impl FrameTone {
    pub fn outer_stroke(self) -> Color32 {
        match self {
            Self::Gold => GOLD,
            Self::Iron => IRON_OUTER,
            Self::Crimson => Color32::from_rgb(176, 78, 78),
        }
    }

    pub fn inner_stroke(self) -> Color32 {
        match self {
            Self::Gold => GOLD_DIM,
            Self::Iron => IRON_INNER,
            Self::Crimson => Color32::from_rgb(108, 48, 52),
        }
    }

    pub fn rivet_color(self) -> Color32 {
        match self {
            Self::Gold => GOLD,
            Self::Iron => Color32::from_rgb(104, 112, 130),
            Self::Crimson => DANGER,
        }
    }

    pub fn plaque_fill(self) -> Color32 {
        match self {
            Self::Gold => Color32::from_rgb(38, 32, 22),
            Self::Iron => SURFACE_ALT,
            Self::Crimson => DANGER_DARK,
        }
    }

    pub fn accent_text(self) -> Color32 {
        match self {
            Self::Gold => GOLD,
            Self::Iron => INK,
            Self::Crimson => DANGER,
        }
    }
}

pub fn chamfered_rect_points(rect: Rect, cut: f32) -> Vec<Pos2> {
    let c = cut.min(rect.width() * 0.25).min(rect.height() * 0.25).max(0.0);
    vec![
        pos2(rect.left() + c, rect.top()),
        pos2(rect.right() - c, rect.top()),
        pos2(rect.right(), rect.top() + c),
        pos2(rect.right(), rect.bottom() - c),
        pos2(rect.right() - c, rect.bottom()),
        pos2(rect.left() + c, rect.bottom()),
        pos2(rect.left(), rect.bottom() - c),
        pos2(rect.left(), rect.top() + c),
    ]
}

pub fn bevel_panel_shapes(
    rect: Rect,
    tone: FrameTone,
    fill: Color32,
    rivets: bool,
) -> Vec<Shape> {
    let mut shapes = Vec::with_capacity(8);
    let outer_pts = chamfered_rect_points(rect, 5.0);
    shapes.push(Shape::convex_polygon(
        outer_pts,
        fill,
        Stroke::new(1.5_f32, tone.outer_stroke()),
    ));

    let inner = rect.shrink(3.0);
    if inner.width() > 10.0 && inner.height() > 10.0 {
        let inner_pts = chamfered_rect_points(inner, 3.0);
        shapes.push(Shape::convex_polygon(
            inner_pts,
            Color32::TRANSPARENT,
            Stroke::new(1.0_f32, tone.inner_stroke()),
        ));
    }

    // Subtle top-edge forged metallic highlight
    let highlight = match tone {
        FrameTone::Gold => Color32::from_rgb(247, 213, 146),
        FrameTone::Iron => Color32::from_rgb(108, 116, 136),
        FrameTone::Crimson => Color32::from_rgb(228, 122, 122),
    };
    shapes.push(Shape::line_segment(
        [
            pos2(rect.left() + 8.0, rect.top() + 1.0),
            pos2(rect.right() - 8.0, rect.top() + 1.0),
        ],
        Stroke::new(1.0_f32, highlight),
    ));

    if rivets && rect.width() > 36.0 && rect.height() > 36.0 {
        let inset = 7.0;
        let rivet = tone.rivet_color();
        for pt in [
            pos2(rect.left() + inset, rect.top() + inset),
            pos2(rect.right() - inset, rect.top() + inset),
            pos2(rect.left() + inset, rect.bottom() - inset),
            pos2(rect.right() - inset, rect.bottom() - inset),
        ] {
            shapes.push(Shape::circle_filled(pt, 1.8, rivet));
        }
    }
    shapes
}

/// Forged STS2 double-bevel panel with chamfered corners and optional corner rivets.
/// Avoids pure #000000 pixels so Windows LWA_COLORKEY transparency never punches holes.
pub fn paint_bevel_panel(
    painter: &Painter,
    rect: Rect,
    tone: FrameTone,
    fill: Color32,
    rivets: bool,
) {
    for shape in bevel_panel_shapes(rect, tone, fill, rivets) {
        painter.add(shape);
    }
}

/// Top-right angled ribbon tab matching the `#1 PICK` style kit treatment.
pub fn paint_corner_tab(
    painter: &Painter,
    panel_rect: Rect,
    text: &str,
    tone: FrameTone,
    font_size: f32,
) -> Rect {
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        bold_font(font_size),
        tone.accent_text(),
    );
    let slant = 12.0;
    let pad_x = 11.0;
    let height = (galley.size().y + 8.0).max(22.0);
    let width = (galley.size().x + pad_x * 2.0 + slant).min(panel_rect.width() * 0.55);
    let tab_rect = Rect::from_min_max(
        pos2(panel_rect.right() - width, panel_rect.top()),
        pos2(panel_rect.right(), panel_rect.top() + height),
    );
    let pts = vec![
        pos2(tab_rect.left(), tab_rect.top()),
        pos2(tab_rect.right() - 4.0, tab_rect.top()),
        pos2(tab_rect.right(), tab_rect.top() + 4.0),
        pos2(tab_rect.right(), tab_rect.bottom()),
        pos2(tab_rect.left() + slant, tab_rect.bottom()),
    ];
    let fill = match tone {
        FrameTone::Gold => GOLD_DARK,
        FrameTone::Iron => SURFACE,
        FrameTone::Crimson => DANGER_DARK,
    };
    painter.add(Shape::convex_polygon(
        pts,
        fill,
        Stroke::new(1.2_f32, tone.outer_stroke()),
    ));
    let text_pos = pos2(
        tab_rect.left() + slant + (tab_rect.width() - slant - galley.size().x) * 0.5,
        tab_rect.top() + (tab_rect.height() - galley.size().y) * 0.5,
    );
    painter.galley(text_pos, galley, tone.accent_text());
    tab_rect
}

/// Octagonal forged-gold cost emblem for card/item cost.
#[allow(dead_code)]
pub fn paint_cost_emblem(painter: &Painter, center: Pos2, radius: f32, text: &str) {
    let rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
    let pts = chamfered_rect_points(rect, radius * 0.58);
    painter.add(Shape::convex_polygon(
        pts,
        GOLD_DARK,
        Stroke::new(1.4_f32, GOLD),
    ));
    painter.text(
        center,
        Align2::CENTER_CENTER,
        text,
        bold_font((radius * 1.15).clamp(10.0, 16.0)),
        INK,
    );
}

/// Measures a hexagonal metal plaque badge without painting it.
pub fn measure_plaque_badge(
    painter: &Painter,
    left_text: &str,
    right_text: Option<&str>,
    font_size: f32,
) -> Vec2 {
    let font = bold_font(font_size);
    let left_g = painter.layout_no_wrap(left_text.to_owned(), font.clone(), INK);
    let right_w = right_text
        .map(|t| painter.layout_no_wrap(t.to_owned(), font, INK).size().x + 12.0)
        .unwrap_or(0.0);
    let h = (left_g.size().y + 8.0).max(22.0);
    let tip = (h * 0.42).clamp(6.0, 11.0);
    let w = tip * 2.0 + 14.0 + left_g.size().x + right_w;
    vec2(w, h)
}

/// Hexagonal metal plaque badge (`#1 PICK | 58%`, `#2 | 51%`, `SKIP | 49%`).
pub fn paint_plaque_badge(
    painter: &Painter,
    center: Pos2,
    left_text: &str,
    right_text: Option<&str>,
    tone: FrameTone,
    font_size: f32,
) -> Rect {
    let font = bold_font(font_size);
    let left_color = tone.accent_text();
    let right_color = match tone {
        FrameTone::Gold => INK,
        FrameTone::Iron => MUTED,
        FrameTone::Crimson => DANGER,
    };
    let left_g = painter.layout_no_wrap(left_text.to_owned(), font.clone(), left_color);
    let right_g = right_text.map(|t| painter.layout_no_wrap(t.to_owned(), font, right_color));

    let h = (left_g.size().y + 8.0).max(20.0);
    let tip = (h * 0.42).clamp(6.0, 11.0);
    let divider_gap = if right_g.is_some() { 12.0 } else { 0.0 };
    let content_w = left_g.size().x
        + divider_gap
        + right_g.as_ref().map(|g| g.size().x).unwrap_or(0.0);
    let w = tip * 2.0 + 14.0 + content_w;
    let rect = Rect::from_center_size(center, vec2(w, h));

    let pts = vec![
        pos2(rect.left(), rect.center().y),
        pos2(rect.left() + tip, rect.top()),
        pos2(rect.right() - tip, rect.top()),
        pos2(rect.right(), rect.center().y),
        pos2(rect.right() - tip, rect.bottom()),
        pos2(rect.left() + tip, rect.bottom()),
    ];
    painter.add(Shape::convex_polygon(
        pts,
        tone.plaque_fill(),
        Stroke::new(1.4_f32, tone.outer_stroke()),
    ));

    let mut x = rect.center().x - content_w * 0.5;
    let ly = rect.center().y - left_g.size().y * 0.5;
    let left_w = left_g.size().x;
    painter.galley(pos2(x, ly), left_g, left_color);
    x += left_w;

    if let Some(rg) = right_g {
        let div_x = x + 6.0;
        painter.line_segment(
            [pos2(div_x, rect.top() + 4.5), pos2(div_x, rect.bottom() - 4.5)],
            Stroke::new(1.0_f32, tone.inner_stroke()),
        );
        let ry = rect.center().y - rg.size().y * 0.5;
        painter.galley(pos2(x + 12.0, ry), rg, right_color);
    }

    rect
}

pub fn paint_divider(painter: &Painter, left: f32, right: f32, y: f32, tone: FrameTone) {
    let color = match tone {
        FrameTone::Gold => Color32::from_rgb(104, 82, 46),
        FrameTone::Iron => IRON_INNER,
        FrameTone::Crimson => Color32::from_rgb(98, 48, 52),
    };
    painter.line_segment([pos2(left, y), pos2(right, y)], Stroke::new(1.0_f32, color));
}

/// Leader-line ledger row (`SOURCE ──────── Spire Codex`). Returns row height.
pub fn paint_ledger_row(
    painter: &Painter,
    x_left: f32,
    x_right: f32,
    y: f32,
    label: &str,
    value: &str,
    value_color: Color32,
    font_size: f32,
) -> f32 {
    let label_g = painter.layout_no_wrap(label.to_owned(), FontId::proportional(font_size), DIM);
    let max_val_w = (x_right - x_left - label_g.size().x - 16.0).max(40.0);
    let val_g = painter.layout(
        value.to_owned(),
        FontId::proportional(font_size),
        value_color,
        max_val_w,
    );
    let h = label_g.size().y.max(val_g.size().y);
    let label_w = label_g.size().x;
    let val_w = val_g.size().x;
    painter.galley(pos2(x_left, y), label_g, DIM);
    let val_x = (x_right - val_w).max(x_left + label_w + 10.0);
    painter.galley(pos2(val_x, y), val_g, value_color);

    let line_start = x_left + label_w + 6.0;
    let line_end = val_x - 6.0;
    if line_end > line_start + 4.0 {
        let mid_y = y + (font_size * 0.62);
        painter.line_segment(
            [pos2(line_start, mid_y), pos2(line_end, mid_y)],
            Stroke::new(1.0_f32, IRON_INNER),
        );
    }
    h
}

/// Measures a wrapped vertical-bar note row.
pub fn measure_bar_note(
    painter: &Painter,
    max_width: f32,
    text: &str,
    font_size: f32,
) -> std::sync::Arc<egui::Galley> {
    let text_w = (max_width - 10.0).max(40.0);
    painter.layout(text.to_owned(), FontId::proportional(font_size), INK, text_w)
}

/// Paints a vertical color-bar note (`| + Synergy: Vajra`). Returns exact vertical height used.
pub fn paint_bar_note(
    painter: &Painter,
    x_left: f32,
    y: f32,
    bar_color: Color32,
    galley: std::sync::Arc<egui::Galley>,
    text_color: Color32,
) -> f32 {
    let h = galley.size().y.max(14.0);
    painter.line_segment(
        [pos2(x_left + 1.5, y + 1.5), pos2(x_left + 1.5, y + h - 1.5)],
        Stroke::new(2.5_f32, bar_color),
    );
    painter.galley(pos2(x_left + 9.0, y), galley, text_color);
    h
}

/// Interactive `egui::Ui` container painted with the forged STS2 double-bevel frame behind its widgets.
pub fn bevel_box<R>(
    ui: &mut Ui,
    tone: FrameTone,
    fill: Color32,
    rivets: bool,
    margin: Margin,
    corner_tab: Option<&str>,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let bg_idx = ui.painter().add(Shape::Noop);
    let inner = Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add_contents(ui)
    });
    let rect = inner.response.rect;
    ui.painter()
        .set(bg_idx, Shape::Vec(bevel_panel_shapes(rect, tone, fill, rivets)));
    if let Some(tab) = corner_tab {
        paint_corner_tab(ui.painter(), rect, tab, tone, 12.0);
    }
    inner
}

pub fn ui_divider(ui: &mut Ui, tone: FrameTone) {
    let width = ui.available_width().max(20.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    paint_divider(ui.painter(), rect.left(), rect.right(), rect.center().y, tone);
}

pub fn ui_cost_emblem(ui: &mut Ui, cost: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
    paint_cost_emblem(ui.painter(), rect.center(), 11.0, cost);
}

pub fn ui_ledger_row(ui: &mut Ui, label: &str, value: &str, value_color: Color32) {
    let width = ui.available_width().max(80.0);
    let font_size = 11.5;
    let label_g = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(font_size), DIM);
    let max_val_w = (width - label_g.size().x - 16.0).max(40.0);
    let val_g = ui.painter().layout(
        value.to_owned(),
        FontId::proportional(font_size),
        value_color,
        max_val_w,
    );
    let h = label_g.size().y.max(val_g.size().y).max(16.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    paint_ledger_row(
        ui.painter(),
        rect.left(),
        rect.right(),
        rect.top(),
        label,
        value,
        value_color,
        font_size,
    );
}

pub fn ui_bar_note(ui: &mut Ui, bar_color: Color32, text: &str, text_color: Color32) {
    let width = ui.available_width().max(60.0);
    let galley = measure_bar_note(ui.painter(), width, text, 13.0);
    let h = galley.size().y.max(16.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    paint_bar_note(ui.painter(), rect.left(), rect.top(), bar_color, galley, text_color);
}

/// Horizontal forged stat bar matching the Expanded Stats Drawer in the style kit.
pub fn ui_stat_bar(ui: &mut Ui, label: &str, fraction: f32, value_text: &str, color: Color32) {
    let width = ui.available_width().max(100.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    let p = ui.painter();

    p.text(
        pos2(rect.left(), rect.top()),
        Align2::LEFT_TOP,
        label,
        FontId::proportional(11.5),
        MUTED,
    );
    p.text(
        pos2(rect.right(), rect.top()),
        Align2::RIGHT_TOP,
        value_text,
        bold_font(12.5),
        color,
    );

    let track = Rect::from_min_max(
        pos2(rect.left(), rect.top() + 17.0),
        pos2(rect.right(), rect.top() + 24.5),
    );
    p.rect_filled(track, 2.0, Color32::from_rgb(18, 20, 26));
    p.rect_stroke(
        track,
        2.0,
        Stroke::new(1.0_f32, IRON_INNER),
        egui::StrokeKind::Inside,
    );
    let frac = fraction.clamp(0.0, 1.0);
    if frac > 0.01 {
        let fill_w = (track.width() * frac).max(4.0);
        let fill_rect = Rect::from_min_size(track.min, vec2(fill_w, track.height()));
        p.rect_filled(fill_rect.shrink(1.0), 1.5, color);
    }
}

/// Sidebar navigation item with forged-gold left indicator bar when selected.
pub fn ui_nav_item(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let width = ui.available_width().max(100.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, 3.0, SURFACE_ELEVATED);
        p.rect_filled(
            Rect::from_min_size(rect.min, vec2(3.5, rect.height())),
            1.0,
            GOLD,
        );
    } else if resp.hovered() {
        p.rect_filled(rect, 3.0, Color32::from_rgb(31, 34, 44));
    }
    let text_color = if selected {
        GOLD
    } else if resp.hovered() {
        INK
    } else {
        MUTED
    };
    let font = if selected {
        bold_font(15.0)
    } else {
        FontId::proportional(15.0)
    };
    p.text(
        pos2(rect.left() + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        text_color,
    );
    resp
}

/// Minimal forged-gold Spire + Anvil emblem for the sidebar header.
pub fn paint_brand_emblem(painter: &Painter, rect: Rect) {
    let cx = rect.center().x;
    let w = rect.width();
    let h = rect.height();
    // Spire triangle above anvil
    let spire = vec![
        pos2(cx, rect.top() + h * 0.08),
        pos2(cx + w * 0.22, rect.top() + h * 0.52),
        pos2(cx - w * 0.22, rect.top() + h * 0.52),
    ];
    painter.add(Shape::convex_polygon(spire, GOLD, Stroke::NONE));
    // Anvil top bar
    let anvil_top = vec![
        pos2(rect.left() + w * 0.12, rect.top() + h * 0.56),
        pos2(rect.right() - w * 0.10, rect.top() + h * 0.56),
        pos2(rect.right() - w * 0.20, rect.top() + h * 0.72),
        pos2(rect.left() + w * 0.24, rect.top() + h * 0.72),
    ];
    painter.add(Shape::convex_polygon(anvil_top, GOLD, Stroke::NONE));
    // Anvil base
    let base = Rect::from_min_max(
        pos2(cx - w * 0.24, rect.top() + h * 0.78),
        pos2(cx + w * 0.24, rect.top() + h * 0.90),
    );
    painter.rect_filled(base, 1.5, GOLD_DIM);
}

pub fn format_pct(v: f64) -> String {
    if v > 0.0 && v < 0.05 {
        return "<0.1%".into();
    }
    if v > 99.95 && v < 100.0 {
        return ">99.9%".into();
    }
    let rounded = format!("{v:.1}");
    format!("{}%", rounded.strip_suffix(".0").unwrap_or(&rounded))
}

pub fn choice_rate_label(ins: &OptionInsight, screen: &str, en: bool) -> &'static str {
    if ins.free_relic_offer {
        tr(en, "무료 유물 선택률", "Free relic pick rate")
    } else if screen == "shop" {
        tr(en, "구매율", "Buy rate")
    } else {
        tr(en, "선택률", "Pick rate")
    }
}

pub fn observed_win_label(ins: &OptionInsight, en: bool) -> &'static str {
    if ins.free_relic_offer {
        tr(en, "유물 획득 런 승률", "Relic-run win rate")
    } else {
        tr(en, "관측 승률", "Observed wins")
    }
}

pub fn win_delta(value: f64, en: bool) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    let unit = tr(en, "%p", " pp");
    if rounded == 0.0 {
        format!("0.0{unit}")
    } else {
        format!("{rounded:+.1}{unit}")
    }
}

/// Each endpoint counts a different population. In card rewards an act-specific rate
/// can be accompanied by all-act counts, while SKIP has per-act counts of its own.
pub fn choice_sample(ins: &OptionInsight, screen: &str, en: bool) -> String {
    let mut parts = Vec::new();
    if let Some(act) = ins.rate_act {
        parts.push(if en {
            format!("Act {act} pick rate")
        } else {
            format!("{act}막 선택률")
        });
    }
    if let Some(n) = ins.sample {
        let label = match screen {
            "reward" if ins.rate_act.is_some() && !ins.id.eq_ignore_ascii_case("skip") => {
                tr(en, "전체 막 제시", "Offered across acts")
            }
            "ancient" if ins.free_relic_offer => tr(en, "무료 유물 제시", "Free offers"),
            "reward" => tr(en, "제시", "Offered"),
            "shop" => tr(en, "진열", "Stocked"),
            "event" | "ancient" | "rest" => tr(en, "선택", "Chosen"),
            _ => tr(en, "표본", "Sample"),
        };
        parts.push(format!("{label} {n}{}", tr(en, "회", "")));
    }
    if let Some(n) = ins.taken {
        let label = if screen == "shop" {
            tr(en, "구매", "Bought")
        } else {
            tr(en, "선택", "Chosen")
        };
        parts.push(format!("{label} {n}{}", tr(en, "회", "")));
    }
    if let Some(n) = ins.lift_sample.filter(|_| ins.lift.is_some()) {
        parts.push(format!(
            "{} {n}",
            tr(en, "승률 차이 표본", "Win difference sample")
        ));
    }
    parts.join(" · ")
}

pub fn wr_color(insight: &OptionInsight, all_insights: &[OptionInsight], is_selected: bool) -> Color32 {
    if let Some(lift) = insight.lift {
        if lift >= 1.0 {
            return POSITIVE;
        }
        if lift <= -1.5 {
            return DANGER;
        }
        return if is_selected { GOLD } else { INK };
    }
    let Some(wr) = insight.win_rate else {
        return INK;
    };
    let mut min_wr = f64::MAX;
    let mut max_wr = f64::MIN;
    let mut count = 0usize;
    for other in all_insights {
        if let Some(w) = other.win_rate {
            min_wr = min_wr.min(w);
            max_wr = max_wr.max(w);
            count += 1;
        }
    }
    if count >= 2 && (max_wr - min_wr) >= 1.5 {
        if (max_wr - wr) < 0.25 {
            return POSITIVE;
        }
        if (wr - min_wr) < 0.25 && !is_selected {
            return DANGER;
        }
    }
    if is_selected {
        GOLD
    } else {
        INK
    }
}

/// Forged dark-iron / gold / crimson chamfered button matching the Desktop UI Controls in the style kit.
pub fn ui_button(ui: &mut Ui, label: &str, tone: FrameTone, enabled: bool) -> Response {
    let text_color = if !enabled {
        DIM
    } else {
        match tone {
            FrameTone::Gold => GOLD,
            FrameTone::Iron => INK,
            FrameTone::Crimson => DANGER,
        }
    };
    let font = bold_font(13.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_color);
    let size = vec2((galley.size().x + 28.0).max(84.0), (galley.size().y + 14.0).max(32.0));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let fill = if !enabled {
        Color32::from_rgb(22, 24, 30)
    } else if resp.is_pointer_button_down_on() {
        match tone {
            FrameTone::Gold => GOLD_DARK,
            FrameTone::Iron => Color32::from_rgb(48, 52, 66),
            FrameTone::Crimson => Color32::from_rgb(64, 30, 34),
        }
    } else if resp.hovered() {
        match tone {
            FrameTone::Gold => Color32::from_rgb(46, 38, 24),
            FrameTone::Iron => SURFACE_ELEVATED,
            FrameTone::Crimson => DANGER_DARK,
        }
    } else {
        match tone {
            FrameTone::Gold => Color32::from_rgb(33, 29, 22),
            FrameTone::Iron => SURFACE,
            FrameTone::Crimson => Color32::from_rgb(38, 24, 27),
        }
    };
    let stroke_color = if !enabled {
        IRON_INNER
    } else if resp.hovered() {
        tone.outer_stroke()
    } else {
        match tone {
            FrameTone::Gold => GOLD_DIM,
            FrameTone::Iron => IRON_OUTER,
            FrameTone::Crimson => Color32::from_rgb(148, 66, 66),
        }
    };
    let pts = chamfered_rect_points(rect, 4.0);
    ui.painter().add(Shape::convex_polygon(
        pts,
        fill,
        Stroke::new(1.3_f32, stroke_color),
    ));
    let text_pos = pos2(
        rect.center().x - galley.size().x * 0.5,
        rect.center().y - galley.size().y * 0.5,
    );
    ui.painter().galley(text_pos, galley, text_color);
    resp
}

/// Horizontal forged sub-tab button with gold bottom accent bar when active.
pub fn ui_tab_button(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let color = if selected { GOLD } else { MUTED };
    let font = if selected {
        bold_font(14.0)
    } else {
        FontId::proportional(14.0)
    };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, color);
    let size = vec2(galley.size().x + 24.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, 2.0, SURFACE_ELEVATED);
        p.rect_filled(
            Rect::from_min_max(pos2(rect.left(), rect.bottom() - 2.5), rect.max),
            0.0,
            GOLD,
        );
    } else if resp.hovered() {
        p.rect_filled(rect, 2.0, Color32::from_rgb(30, 33, 42));
    }
    let text_color = if selected {
        GOLD
    } else if resp.hovered() {
        INK
    } else {
        MUTED
    };
    p.galley(
        pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        text_color,
    );
    resp
}

/// Labeled STS2 beveled section box for Settings and structured Live blocks.
pub fn section_box<R>(
    ui: &mut Ui,
    title: &str,
    tone: FrameTone,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    bevel_box(
        ui,
        tone,
        SURFACE,
        true,
        Margin::symmetric(16, 14),
        None,
        |ui| {
            ui.label(
                egui::RichText::new(title)
                    .font(bold_font(16.0))
                    .color(if tone == FrameTone::Gold { GOLD } else { INK }),
            );
            ui_divider(ui, tone);
            ui.add_space(4.0);
            add_contents(ui)
        },
    )
}

/// Humanizes internal encounter risk lines (`CORPSE_SLUGS_WEAK · ...` -> clean label).
pub fn format_encounter_risk(raw: &str, screen: &str, en: bool) -> String {
    fn is_internal(token: &str) -> bool {
        !token.is_empty()
            && token.contains('_')
            && token
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    }
    fn humanize(id: &str) -> String {
        let trimmed = id
            .trim_end_matches("_WEAK")
            .trim_end_matches("_NORMAL")
            .trim_end_matches("_ELITE")
            .trim_end_matches("_BOSS");
        trimmed
            .split('_')
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(first) => {
                        first.to_ascii_uppercase().to_string()
                            + &chars.as_str().to_ascii_lowercase()
                    }
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
    if screen == "combat" {
        if let Some((head, rest)) = raw.split_once(" · ") {
            if is_internal(head.trim()) {
                return format!(
                    "{} · {rest}",
                    super::theme::tr(en, "현재 전투 통계", "Fight stats")
                );
            }
        }
    }
    if let Some((head, rest)) = raw.split_once(" · ") {
        if let Some((tag, id)) = head.rsplit_once(' ') {
            if is_internal(id) {
                return format!("{tag} {} · {rest}", humanize(id));
            }
        } else if is_internal(head.trim()) {
            return format!("{} · {rest}", humanize(head.trim()));
        }
    }
    raw.to_owned()
}
