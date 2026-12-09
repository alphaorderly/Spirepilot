use super::theme::{
    bold_font, BG, DANGER, DANGER_DARK, DIM, GOLD, GOLD_DARK, GOLD_DIM, INK, IRON_INNER,
    IRON_OUTER, MUTED, OUTLINE, POSITIVE, SURFACE, SURFACE_ALT, SURFACE_ELEVATED,
};
use crate::coach::OptionInsight;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Frame, InnerResponse, Margin,
    Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FrameTone {
    Gold,
    Iron,
    Crimson,
}

impl FrameTone {
    pub fn inner_stroke(self) -> Color32 {
        match self {
            Self::Gold => GOLD_DIM,
            Self::Iron => IRON_INNER,
            Self::Crimson => Color32::from_rgb(108, 48, 52),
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
    _rivets: bool,
) -> Vec<Shape> {
    let mut shapes = Vec::with_capacity(4);
    let radius = CornerRadius::same(10);
    let (stroke_width, stroke_color) = match tone {
        FrameTone::Gold => (1.25_f32, GOLD_DIM),
        FrameTone::Iron => (1.0_f32, IRON_OUTER),
        FrameTone::Crimson => (1.25_f32, Color32::from_rgb(138, 66, 68)),
    };
    shapes.push(Shape::rect_filled(rect, radius, fill));
    shapes.push(Shape::rect_stroke(
        rect,
        radius,
        Stroke::new(stroke_width, stroke_color),
        StrokeKind::Inside,
    ));

    // Signature detail: subtle vertical accent rule on highlighted cards only (Gold / Crimson).
    if matches!(tone, FrameTone::Gold | FrameTone::Crimson) && rect.height() > 24.0 {
        let bar_color = match tone {
            FrameTone::Gold => GOLD,
            FrameTone::Crimson => DANGER,
            FrameTone::Iron => IRON_OUTER,
        };
        let bar = Rect::from_min_max(
            pos2(rect.left() + 1.0, rect.top() + 8.0),
            pos2(rect.left() + 4.0, rect.bottom() - 8.0),
        );
        shapes.push(Shape::rect_filled(bar, CornerRadius::same(2), bar_color));
    }

    // Quiet 1px top surface highlight on highlighted Gold cards for subtle depth without glow.
    if tone == FrameTone::Gold && rect.width() > 32.0 {
        shapes.push(Shape::line_segment(
            [
                pos2(rect.left() + 12.0, rect.top() + 1.0),
                pos2(rect.right() - 12.0, rect.top() + 1.0),
            ],
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(230, 180, 96, 64)),
        ));
    }
    shapes
}

/// Top-right quiet corner tag nested inside a card (`outer 10 - inset 4 = 6` radius).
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
    let pad_x = 8.0;
    let height = (galley.size().y + 6.0).max(22.0);
    let width = (galley.size().x + pad_x * 2.0).min(panel_rect.width() * 0.48);
    let inset = 8.0;
    let tab_rect = Rect::from_min_max(
        pos2(panel_rect.right() - width - inset, panel_rect.top() + inset),
        pos2(panel_rect.right() - inset, panel_rect.top() + inset + height),
    );
    let (fill, stroke) = match tone {
        FrameTone::Gold => (GOLD_DARK, GOLD_DIM),
        FrameTone::Iron => (SURFACE_ELEVATED, OUTLINE),
        FrameTone::Crimson => (DANGER_DARK, Color32::from_rgb(138, 66, 68)),
    };
    let radius = CornerRadius::same(6);
    painter.rect_filled(tab_rect, radius, fill);
    painter.rect_stroke(tab_rect, radius, Stroke::new(1.0_f32, stroke), StrokeKind::Inside);
    let text_pos = pos2(
        tab_rect.center().x - galley.size().x * 0.5,
        tab_rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(text_pos, galley, tone.accent_text());
    tab_rect
}

/// Octagonal forged-gold cost emblem for card/item cost.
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

pub fn paint_divider(painter: &Painter, left: f32, right: f32, y: f32, tone: FrameTone) {
    let color = match tone {
        FrameTone::Gold => Color32::from_rgb(104, 82, 46),
        FrameTone::Iron => IRON_INNER,
        FrameTone::Crimson => Color32::from_rgb(98, 48, 52),
    };
    painter.line_segment([pos2(left, y), pos2(right, y)], Stroke::new(1.0_f32, color));
}

/// Measures a wrapped vertical-bar note row with comfortable Korean line height.
pub fn measure_bar_note(
    painter: &Painter,
    max_width: f32,
    text: &str,
    font_size: f32,
) -> std::sync::Arc<egui::Galley> {
    let text_w = (max_width - 10.0).max(40.0);
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        FontId::proportional(font_size),
        INK,
        text_w,
    );
    for section in &mut job.sections {
        section.format.line_height = Some((font_size * 1.48).round());
    }
    painter.layout_job(job)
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
    let (rect, _) = ui.allocate_exact_size(vec2(width, 8.0), Sense::hover());
    paint_divider(ui.painter(), rect.left(), rect.right(), rect.center().y, tone);
}

pub fn ui_cost_emblem(ui: &mut Ui, cost: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
    paint_cost_emblem(ui.painter(), rect.center(), 11.0, cost);
}

pub fn ui_ledger_row(ui: &mut Ui, label: &str, value: &str, value_color: Color32) {
    let width = ui.available_width().max(80.0);
    let font_size = 12.5;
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
    let label_w = label_g.size().x;
    let val_w = val_g.size().x;
    let h = label_g.size().y.max(val_g.size().y).max(20.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let p = ui.painter();
    p.galley(pos2(rect.left(), rect.top() + 1.0), label_g, DIM);
    let val_x = (rect.right() - val_w).max(rect.left() + label_w + 12.0);
    p.galley(pos2(val_x, rect.top() + 1.0), val_g, value_color);
}

/// Tactile keyboard shortcut row: aligned keycaps on the left, description on the right.
pub fn ui_shortcut_row(ui: &mut Ui, keys: &[&str], description: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let keycap_col = 184.0;
        ui.allocate_ui_with_layout(
            vec2(keycap_col, 26.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (i, k) in keys.iter().enumerate() {
                    if i > 0 {
                        ui.label(egui::RichText::new("+").size(11.5).color(DIM));
                    }
                    let g = ui.painter().layout_no_wrap(
                        (*k).to_owned(),
                        bold_font(12.0),
                        INK,
                    );
                    let w = (g.size().x + 12.0).max(24.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
                    let p = ui.painter();
                    let r = CornerRadius::same(4);
                    p.rect_filled(rect, r, SURFACE_ELEVATED);
                    p.rect_stroke(rect, r, Stroke::new(1.0_f32, OUTLINE), StrokeKind::Inside);
                    p.galley(
                        pos2(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5),
                        g,
                        INK,
                    );
                }
            },
        );
        ui.label(egui::RichText::new(description).size(13.5).color(INK));
    });
}

pub fn ui_bar_note(ui: &mut Ui, bar_color: Color32, text: &str, text_color: Color32) {
    let width = ui.available_width().max(60.0);
    let galley = measure_bar_note(ui.painter(), width, text, 13.5);
    let h = galley.size().y.max(18.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    paint_bar_note(ui.painter(), rect.left(), rect.top(), bar_color, galley, text_color);
}

/// Horizontal stat bar with quiet track from the neutral ramp.
pub fn ui_stat_bar(ui: &mut Ui, label: &str, fraction: f32, value_text: &str, color: Color32) {
    let width = ui.available_width().max(100.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    let p = ui.painter();

    p.text(
        pos2(rect.left(), rect.top()),
        Align2::LEFT_TOP,
        label,
        FontId::proportional(12.5),
        MUTED,
    );
    p.text(
        pos2(rect.right(), rect.top()),
        Align2::RIGHT_TOP,
        value_text,
        bold_font(13.0),
        color,
    );

    let track = Rect::from_min_max(
        pos2(rect.left(), rect.top() + 20.0),
        pos2(rect.right(), rect.top() + 26.0),
    );
    let track_r = CornerRadius::same(3);
    p.rect_filled(track, track_r, BG);
    p.rect_stroke(track, track_r, Stroke::new(1.0_f32, IRON_INNER), StrokeKind::Inside);
    let frac = fraction.clamp(0.0, 1.0);
    if frac > 0.01 {
        let fill_w = (track.width() * frac).max(6.0);
        let fill_rect = Rect::from_min_size(track.min, vec2(fill_w, track.height()));
        p.rect_filled(fill_rect.shrink(1.0), CornerRadius::same(2), color);
    }
}

/// Sidebar navigation item with signature tarnished-gold left indicator bar when selected.
pub fn ui_nav_item(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let width = ui.available_width().max(100.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let p = ui.painter();
    let radius = CornerRadius::same(8);
    if selected {
        p.rect_filled(rect, radius, SURFACE_ELEVATED);
        p.rect_stroke(rect, radius, Stroke::new(1.0_f32, OUTLINE), StrokeKind::Inside);
        let bar = Rect::from_min_max(
            pos2(rect.left() + 1.0, rect.top() + 8.0),
            pos2(rect.left() + 4.0, rect.bottom() - 8.0),
        );
        p.rect_filled(bar, CornerRadius::same(2), GOLD);
    } else if resp.hovered() {
        p.rect_filled(rect, radius, SURFACE);
    }
    let text_color = if selected {
        INK
    } else if resp.hovered() {
        INK
    } else {
        MUTED
    };
    let font = if selected {
        bold_font(14.5)
    } else {
        FontId::proportional(14.5)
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

/// Guiding Card brand emblem matching the Spirepilot app icon (tilted cards + 4-point star).
pub fn paint_brand_emblem(painter: &Painter, rect: Rect) {
    let w = rect.width();
    let h = rect.height();
    let center = rect.center();
    let bg_teal = Color32::from_rgb(5, 41, 39);
    let card_teal = Color32::from_rgb(13, 94, 85);
    let card_mint = Color32::from_rgb(122, 210, 176);
    let card_cream = Color32::from_rgb(252, 224, 166);
    let rim_teal = Color32::from_rgb(38, 108, 96);

    // Rounded deep-teal squircle container
    painter.rect(
        rect,
        egui::CornerRadius::same((w * 0.22).round() as u8),
        bg_teal,
        Stroke::new(1.0_f32, rim_teal),
        egui::StrokeKind::Inside,
    );

    let rot = |origin: Pos2, dx: f32, dy: f32, angle: f32| -> Pos2 {
        let (s, c) = angle.sin_cos();
        pos2(origin.x + dx * c - dy * s, origin.y + dx * s + dy * c)
    };
    let card_poly = |origin: Pos2, hw: f32, hh: f32, ch: f32, angle: f32| -> Vec<Pos2> {
        let pts = [
            (-hw + ch, -hh),
            (hw - ch, -hh),
            (hw, -hh + ch),
            (hw, hh - ch),
            (hw - ch, hh),
            (-hw + ch, hh),
            (-hw, hh - ch),
            (-hw, -hh + ch),
        ];
        pts.into_iter().map(|(x, y)| rot(origin, x, y, angle)).collect()
    };

    // Back card (tilted counter-clockwise, teal fill + mint border)
    let back_angle = -0.25_f32;
    let back_center = pos2(center.x - w * 0.10, center.y - h * 0.03);
    let back_pts = card_poly(back_center, w * 0.20, h * 0.27, w * 0.035, back_angle);
    painter.add(Shape::convex_polygon(
        back_pts,
        card_teal,
        Stroke::new((w * 0.055).max(1.2), card_mint),
    ));

    // Subtle dark-teal separator shadow behind front card
    let front_angle = 0.21_f32;
    let front_center = pos2(center.x + w * 0.08, center.y + h * 0.04);
    let shadow_pts = card_poly(
        pos2(front_center.x - w * 0.045, front_center.y - h * 0.01),
        w * 0.22,
        h * 0.295,
        w * 0.04,
        front_angle,
    );
    painter.add(Shape::convex_polygon(shadow_pts, bg_teal, Stroke::NONE));

    // Front card (tilted clockwise, warm parchment cream)
    let front_pts = card_poly(front_center, w * 0.22, h * 0.295, w * 0.04, front_angle);
    painter.add(Shape::convex_polygon(front_pts, card_cream, Stroke::NONE));

    // 4-point guiding star (two overlapping convex diamonds aligned with front card)
    let v_star = vec![
        rot(front_center, 0.0, -h * 0.20, front_angle),
        rot(front_center, w * 0.05, 0.0, front_angle),
        rot(front_center, 0.0, h * 0.20, front_angle),
        rot(front_center, -w * 0.05, 0.0, front_angle),
    ];
    let h_star = vec![
        rot(front_center, 0.0, -h * 0.045, front_angle),
        rot(front_center, w * 0.145, 0.0, front_angle),
        rot(front_center, 0.0, h * 0.045, front_angle),
        rot(front_center, -w * 0.145, 0.0, front_angle),
    ];
    painter.add(Shape::convex_polygon(v_star, bg_teal, Stroke::NONE));
    painter.add(Shape::convex_polygon(h_star, bg_teal, Stroke::NONE));
}

pub use crate::protocol::format::{
    choice_rate_label, choice_sample, format_encounter_risk, format_pct, observed_win_label,
    win_delta,
};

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

/// Quiet rounded button built from the slate-ink neutral ramp and tarnished-gold primary accent.
pub fn ui_button(ui: &mut Ui, label: &str, tone: FrameTone, enabled: bool) -> Response {
    let text_color = if !enabled {
        DIM
    } else {
        match tone {
            FrameTone::Gold => Color32::from_rgb(20, 18, 14),
            FrameTone::Iron => INK,
            FrameTone::Crimson => DANGER,
        }
    };
    let font = bold_font(13.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_color);
    let size = vec2((galley.size().x + 32.0).max(88.0), 34.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let fill = if !enabled {
        SURFACE_ALT
    } else if resp.is_pointer_button_down_on() {
        match tone {
            FrameTone::Gold => Color32::from_rgb(198, 152, 76),
            FrameTone::Iron => Color32::from_rgb(36, 46, 56),
            FrameTone::Crimson => Color32::from_rgb(60, 28, 32),
        }
    } else if resp.hovered() {
        match tone {
            FrameTone::Gold => Color32::from_rgb(240, 192, 110),
            FrameTone::Iron => SURFACE_ELEVATED,
            FrameTone::Crimson => DANGER_DARK,
        }
    } else {
        match tone {
            FrameTone::Gold => GOLD,
            FrameTone::Iron => SURFACE,
            FrameTone::Crimson => Color32::from_rgb(34, 22, 26),
        }
    };
    let stroke_color = if !enabled {
        IRON_INNER
    } else if resp.hovered() {
        match tone {
            FrameTone::Gold => Color32::from_rgb(248, 210, 138),
            FrameTone::Iron => Color32::from_rgb(72, 88, 102),
            FrameTone::Crimson => DANGER,
        }
    } else {
        match tone {
            FrameTone::Gold => GOLD_DIM,
            FrameTone::Iron => OUTLINE,
            FrameTone::Crimson => Color32::from_rgb(130, 62, 66),
        }
    };
    let radius = CornerRadius::same(8);
    let p = ui.painter();
    p.rect_filled(rect, radius, fill);
    p.rect_stroke(rect, radius, Stroke::new(1.0_f32, stroke_color), StrokeKind::Inside);
    let text_pos = pos2(
        rect.center().x - galley.size().x * 0.5,
        rect.center().y - galley.size().y * 0.5,
    );
    p.galley(text_pos, galley, text_color);
    resp
}

/// Horizontal sub-tab / segmented toggle button with clean neutral step and subtle gold underline.
pub fn ui_tab_button(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let font = if selected {
        bold_font(13.5)
    } else {
        FontId::proportional(13.5)
    };
    let measure = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), MUTED);
    let size = vec2(measure.size().x + 24.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    let radius = CornerRadius::same(6);
    if selected {
        p.rect_filled(rect, radius, SURFACE_ELEVATED);
        p.rect_stroke(rect, radius, Stroke::new(1.0_f32, OUTLINE), StrokeKind::Inside);
        p.rect_filled(
            Rect::from_min_max(
                pos2(rect.left() + 8.0, rect.bottom() - 2.5),
                pos2(rect.right() - 8.0, rect.bottom() - 0.5),
            ),
            CornerRadius::same(1),
            GOLD,
        );
    } else if resp.hovered() {
        p.rect_filled(rect, radius, SURFACE);
    }
    let text_color = if selected {
        INK
    } else if resp.hovered() {
        INK
    } else {
        MUTED
    };
    let galley = p.layout_no_wrap(label.to_owned(), font, text_color);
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

/// Styled single-line input sized to align cleanly with `ui_button` (34px height).
pub fn singleline_input<'a>(
    text: &'a mut String,
    hint: &'a str,
    width: f32,
) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(text)
        .hint_text(egui::RichText::new(hint).color(DIM))
        .desired_width(width)
        .min_size(vec2(width.min(80.0), 34.0))
        .margin(Margin::symmetric(10, 7))
        .vertical_align(egui::Align::Center)
}

/// Leading status indicator for `ui_sub_nav_item` (vector-drawn so it never depends on font glyphs).
#[derive(Clone, Copy)]
pub enum SubNavIndicator {
    Check(Color32),
    Dash(Color32),
}

/// Secondary sidebar row for nested settings (e.g. AI tab) with cohesive slate + gold styling.
pub fn ui_sub_nav_item(
    ui: &mut Ui,
    label: &str,
    indicator: Option<SubNavIndicator>,
    trailing_badge: Option<&str>,
    selected: bool,
) -> Response {
    let width = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    let p = ui.painter();
    let radius = CornerRadius::same(6);
    if selected {
        p.rect_filled(rect, radius, SURFACE_ELEVATED);
        p.rect_stroke(rect, radius, Stroke::new(1.0_f32, OUTLINE), StrokeKind::Inside);
        let bar = Rect::from_min_max(
            pos2(rect.left() + 1.0, rect.top() + 6.0),
            pos2(rect.left() + 3.5, rect.bottom() - 6.0),
        );
        p.rect_filled(bar, CornerRadius::same(2), GOLD);
    } else if resp.hovered() {
        p.rect_filled(rect, radius, SURFACE);
    }

    let mut x = rect.left() + 12.0;
    if let Some(ind) = indicator {
        let cy = rect.center().y;
        match ind {
            SubNavIndicator::Check(color) => {
                let s = Stroke::new(1.6_f32, color);
                p.line_segment([pos2(x + 1.0, cy + 0.5), pos2(x + 4.0, cy + 3.5)], s);
                p.line_segment([pos2(x + 4.0, cy + 3.5), pos2(x + 9.5, cy - 3.5)], s);
            }
            SubNavIndicator::Dash(color) => {
                p.line_segment(
                    [pos2(x + 1.5, cy), pos2(x + 8.0, cy)],
                    Stroke::new(1.4_f32, color),
                );
            }
        }
        x += 16.0;
    }

    let mut right_limit = rect.right() - 8.0;
    if let Some(badge) = trailing_badge {
        let bg = p.layout_no_wrap(badge.to_owned(), bold_font(10.5), GOLD);
        let bw = bg.size().x + 10.0;
        let bh = 18.0;
        let badge_rect = Rect::from_min_size(
            pos2(rect.right() - bw - 6.0, rect.center().y - bh * 0.5),
            vec2(bw, bh),
        );
        p.rect_filled(badge_rect, CornerRadius::same(4), GOLD_DARK);
        p.rect_stroke(
            badge_rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, GOLD_DIM),
            StrokeKind::Inside,
        );
        p.galley(
            pos2(
                badge_rect.center().x - bg.size().x * 0.5,
                badge_rect.center().y - bg.size().y * 0.5,
            ),
            bg,
            GOLD,
        );
        right_limit = badge_rect.left() - 6.0;
    }

    let text_color = if selected || resp.hovered() {
        INK
    } else {
        MUTED
    };
    let font = if selected {
        bold_font(13.0)
    } else {
        FontId::proportional(13.0)
    };
    let avail = (right_limit - x).max(20.0);
    let galley = p.layout(label.to_owned(), font, text_color, avail);
    p.galley(
        pos2(x, rect.center().y - galley.size().y * 0.5),
        galley,
        text_color,
    );
    resp
}

/// Labeled section container on the 4px spacing grid.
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
        false,
        Margin::symmetric(20, 16),
        None,
        |ui| {
            ui.label(
                egui::RichText::new(title)
                    .font(bold_font(15.5))
                    .color(if tone == FrameTone::Gold { GOLD } else { INK }),
            );
            ui_divider(ui, tone);
            ui.add_space(4.0);
            add_contents(ui)
        },
    )
}
