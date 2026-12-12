use super::theme::{
    bold_font, mono_font, smart_font, BG, DANGER, DANGER_DARK, DANGER_STROKE, DIM, GOLD, GOLD_DARK,
    GOLD_STROKE, GOLD_TINT, HAIRLINE, HAIRLINE_STRONG, HAIRLINE_SUBTLE, INK, IRON_INNER, MUTED,
    NAV_ACTIVE, POSITIVE, POSITIVE_STROKE, POSITIVE_TINT, SURFACE, SURFACE_ALT, SURFACE_ELEVATED,
};
use crate::coach::OptionInsight;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Frame, InnerResponse, Layout,
    Margin, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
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
            Self::Gold => GOLD_STROKE,
            Self::Iron => HAIRLINE,
            Self::Crimson => DANGER_STROKE,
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

#[allow(dead_code)]
pub fn chamfered_rect_points(rect: Rect, cut: f32) -> Vec<Pos2> {
    let c = cut
        .min(rect.width() * 0.25)
        .min(rect.height() * 0.25)
        .max(0.0);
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

/// Clean 12px-radius mockup card container with 1px translucent hairline (or gold/crimson accent stroke).
pub fn bevel_panel_shapes(rect: Rect, tone: FrameTone, fill: Color32, _rivets: bool) -> Vec<Shape> {
    let radius = CornerRadius::same(12);
    let stroke_color = match tone {
        FrameTone::Gold => GOLD_STROKE,
        FrameTone::Iron => HAIRLINE,
        FrameTone::Crimson => DANGER_STROKE,
    };
    vec![
        Shape::rect_filled(rect, radius, fill),
        Shape::rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, stroke_color),
            StrokeKind::Inside,
        ),
    ]
}

/// Nested item row card (8px radius, subtle hairline or gold/crimson highlight).
pub fn item_card<R>(
    ui: &mut Ui,
    tone: FrameTone,
    highlighted: bool,
    margin: Margin,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let bg_idx = ui.painter().add(Shape::Noop);
    let inner = Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add_contents(ui)
    });
    let rect = inner.response.rect;
    let fill = if highlighted {
        SURFACE_ELEVATED
    } else {
        SURFACE_ALT
    };
    let stroke = match tone {
        FrameTone::Gold => GOLD_STROKE,
        FrameTone::Crimson => DANGER_STROKE,
        FrameTone::Iron => {
            if highlighted {
                HAIRLINE
            } else {
                HAIRLINE_SUBTLE
            }
        }
    };
    let radius = CornerRadius::same(8);
    ui.painter().set(
        bg_idx,
        Shape::Vec(vec![
            Shape::rect_filled(rect, radius, fill),
            Shape::rect_stroke(
                rect,
                radius,
                Stroke::new(1.0_f32, stroke),
                StrokeKind::Inside,
            ),
        ]),
    );
    inner
}

/// Top-right quiet corner tag nested inside a card.
pub fn paint_corner_tab(
    painter: &Painter,
    panel_rect: Rect,
    text: &str,
    tone: FrameTone,
    font_size: f32,
) -> Rect {
    let galley = painter.layout_no_wrap(text.to_owned(), bold_font(font_size), tone.accent_text());
    let pad_x = 8.0;
    let height = (galley.size().y + 5.0).max(20.0);
    let width = (galley.size().x + pad_x * 2.0).min(panel_rect.width() * 0.48);
    let inset = 10.0;
    let tab_rect = Rect::from_min_max(
        pos2(panel_rect.right() - width - inset, panel_rect.top() + inset),
        pos2(
            panel_rect.right() - inset,
            panel_rect.top() + inset + height,
        ),
    );
    let (fill, stroke) = match tone {
        FrameTone::Gold => (GOLD_TINT, GOLD_STROKE),
        FrameTone::Iron => (BG, HAIRLINE_STRONG),
        FrameTone::Crimson => (DANGER_DARK, DANGER_STROKE),
    };
    let radius = CornerRadius::same(5);
    painter.rect_filled(tab_rect, radius, fill);
    painter.rect_stroke(
        tab_rect,
        radius,
        Stroke::new(1.0_f32, stroke),
        StrokeKind::Inside,
    );
    let text_pos = pos2(
        tab_rect.center().x - galley.size().x * 0.5,
        tab_rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(text_pos, galley, tone.accent_text());
    tab_rect
}

/// Clean circular energy cost badge matching the mockup.
pub fn paint_cost_emblem(painter: &Painter, center: Pos2, radius: f32, text: &str) {
    painter.circle_filled(center, radius, BG);
    painter.circle_stroke(center, radius, Stroke::new(1.4_f32, GOLD));
    painter.text(
        center,
        Align2::CENTER_CENTER,
        text,
        mono_font((radius * 1.1).clamp(10.5, 14.0)),
        GOLD,
    );
}

/// Circular step number badge (1, 2, 3) used in Turn sequence cards.
pub fn ui_step_badge(ui: &mut Ui, step: usize, active: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
    let p = ui.painter();
    let center = rect.center();
    if active {
        p.circle_filled(center, 11.0, GOLD);
        p.text(
            center,
            Align2::CENTER_CENTER,
            format!("{step}"),
            mono_font(12.0),
            Color32::from_rgb(15, 20, 24),
        );
    } else {
        p.circle_filled(center, 11.0, SURFACE_ELEVATED);
        p.circle_stroke(center, 11.0, Stroke::new(1.0_f32, HAIRLINE_STRONG));
        p.text(
            center,
            Align2::CENTER_CENTER,
            format!("{step}"),
            mono_font(12.0),
            INK,
        );
    }
}

/// Vector Spire Visor emblem matching the mockup (28px or 44px rounded dark tile + gold frame + teal crystal).
pub fn ui_visor_emblem(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let p = ui.painter();
    let r = (size * 0.22).round().clamp(5.0, 12.0) as u8;
    p.rect_filled(rect, CornerRadius::same(r), Color32::from_rgb(20, 31, 37));
    p.rect_stroke(
        rect,
        CornerRadius::same(r),
        Stroke::new(1.0_f32, GOLD_STROKE),
        StrokeKind::Inside,
    );
    let s = size / 28.0;
    let ox = rect.left();
    let oy = rect.top();
    let outer = vec![
        pos2(ox + 6.0 * s, oy + 11.0 * s),
        pos2(ox + 14.0 * s, oy + 7.5 * s),
        pos2(ox + 22.0 * s, oy + 11.0 * s),
        pos2(ox + 20.0 * s, oy + 17.5 * s),
        pos2(ox + 14.0 * s, oy + 21.5 * s),
        pos2(ox + 8.0 * s, oy + 17.5 * s),
    ];
    p.add(Shape::closed_line(
        outer,
        Stroke::new((1.5 * s).clamp(1.3, 2.2), GOLD),
    ));
    let inner = vec![
        pos2(ox + 10.0 * s, oy + 13.0 * s),
        pos2(ox + 14.0 * s, oy + 11.0 * s),
        pos2(ox + 18.0 * s, oy + 13.0 * s),
        pos2(ox + 14.0 * s, oy + 18.2 * s),
    ];
    p.add(Shape::convex_polygon(
        inner,
        Color32::from_rgba_unmultiplied(71, 184, 154, 215),
        Stroke::NONE,
    ));
}

pub fn paint_divider(painter: &Painter, left: f32, right: f32, y: f32, tone: FrameTone) {
    let color = match tone {
        FrameTone::Gold => Color32::from_rgba_unmultiplied(212, 168, 87, 52),
        FrameTone::Iron => HAIRLINE,
        FrameTone::Crimson => Color32::from_rgba_unmultiplied(201, 89, 93, 52),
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
        section.format.line_height = Some((font_size * 1.44).round());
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

/// Interactive `egui::Ui` container painted with the clean 12px-radius mockup card frame.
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
    ui.painter().set(
        bg_idx,
        Shape::Vec(bevel_panel_shapes(rect, tone, fill, rivets)),
    );
    if let Some(tab) = corner_tab {
        paint_corner_tab(ui.painter(), rect, tab, tone, 11.5);
    }
    inner
}

/// Mockup top stat KPI card (`Run win rate`, `Incoming threat`, `Recommended line`).
pub fn ui_kpi_card(
    ui: &mut Ui,
    label: &str,
    top_right: Option<(&str, Color32)>,
    primary: &str,
    primary_color: Color32,
    sub: Option<(&str, Color32)>,
    accent_gold: bool,
) {
    let tone = if accent_gold {
        FrameTone::Gold
    } else {
        FrameTone::Iron
    };
    bevel_box(
        ui,
        tone,
        SURFACE,
        false,
        Margin::symmetric(16, 12),
        None,
        |ui| {
            ui.set_min_height(56.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(label).size(12.0).color(if accent_gold {
                    GOLD
                } else {
                    MUTED
                }));
                if let Some((tr_text, tr_col)) = top_right {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(tr_text)
                                .font(smart_font(tr_text, 11.5))
                                .color(tr_col),
                        );
                    });
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(
                    egui::RichText::new(primary)
                        .font(bold_font(22.0))
                        .color(primary_color),
                );
                if let Some((sub_text, sub_col)) = sub {
                    if !sub_text.is_empty() {
                        ui.label(
                            egui::RichText::new(sub_text)
                                .font(smart_font(sub_text, 12.0))
                                .color(sub_col),
                        );
                    }
                }
            });
        },
    );
}

/// Compact inline pill tag (e.g., `Top pick`, `Tier S`, `SALE`, `Active`).
pub fn ui_pill_badge(ui: &mut Ui, text: &str, text_color: Color32, fill: Color32, stroke: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), bold_font(11.0), text_color);
    let size = vec2(galley.size().x + 12.0, 20.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    let r = CornerRadius::same(5);
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, Stroke::new(1.0_f32, stroke), StrokeKind::Inside);
    p.galley(
        pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        text_color,
    );
}

/// Quiet header action button (`AI explain`, `SpireNet Logs`, `Settings`).
pub fn ui_header_button(ui: &mut Ui, label: &str, gold: bool) -> Response {
    let text_color = if gold { GOLD } else { INK };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), bold_font(12.5), text_color);
    let size = vec2((galley.size().x + 24.0).max(84.0), 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if resp.hovered() || gold {
        SURFACE_ELEVATED
    } else {
        SURFACE
    };
    let stroke = if gold || resp.hovered() {
        GOLD_STROKE
    } else {
        HAIRLINE_STRONG
    };
    let p = ui.painter();
    let r = CornerRadius::same(8);
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, Stroke::new(1.0_f32, stroke), StrokeKind::Inside);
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

/// Quiet status toggle pill with leading indicator dot (`● Combat AI on`, `● AI Recs on`).
pub fn ui_status_toggle(ui: &mut Ui, label: &str, active: bool) -> Response {
    let text_color = if active { INK } else { MUTED };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), bold_font(12.5), text_color);
    let size = vec2(galley.size().x + 34.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if resp.hovered() {
        SURFACE_ELEVATED
    } else {
        SURFACE
    };
    let stroke = if active {
        POSITIVE_STROKE
    } else {
        HAIRLINE_STRONG
    };
    let p = ui.painter();
    let r = CornerRadius::same(8);
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, Stroke::new(1.0_f32, stroke), StrokeKind::Inside);
    p.circle_filled(
        pos2(rect.left() + 14.0, rect.center().y),
        3.2,
        if active { POSITIVE } else { DIM },
    );
    p.galley(
        pos2(rect.left() + 24.0, rect.center().y - galley.size().y * 0.5),
        galley,
        text_color,
    );
    resp
}

/// Smooth macOS-style pill toggle switch row matching the Settings mockups.
pub fn ui_toggle_row(ui: &mut Ui, checked: &mut bool, label: &str, enabled: bool) -> Response {
    let width = ui.available_width().max(160.0);
    let (rect, mut resp) = ui.allocate_exact_size(
        vec2(width, 28.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled && resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }
    let p = ui.painter();
    let text_col = if !enabled {
        DIM
    } else if *checked || resp.hovered() {
        INK
    } else {
        MUTED
    };
    let galley = p.layout(
        label.to_owned(),
        FontId::proportional(13.0),
        text_col,
        (width - 48.0).max(80.0),
    );
    p.galley(
        pos2(rect.left(), rect.center().y - galley.size().y * 0.5),
        galley,
        text_col,
    );

    let sw_w = 36.0;
    let sw_h = 19.0;
    let sw_rect = Rect::from_min_size(
        pos2(rect.right() - sw_w, rect.center().y - sw_h * 0.5),
        vec2(sw_w, sw_h),
    );
    let sw_r = CornerRadius::same(10);
    let (track_fill, track_stroke, knob_x, knob_col) = if *checked && enabled {
        (
            POSITIVE_TINT,
            POSITIVE_STROKE,
            sw_rect.right() - 9.5,
            POSITIVE,
        )
    } else if *checked {
        (SURFACE_ELEVATED, HAIRLINE, sw_rect.right() - 9.5, DIM)
    } else {
        (BG, HAIRLINE_STRONG, sw_rect.left() + 9.5, DIM)
    };
    p.rect_filled(sw_rect, sw_r, track_fill);
    p.rect_stroke(
        sw_rect,
        sw_r,
        Stroke::new(1.0_f32, track_stroke),
        StrokeKind::Inside,
    );
    p.circle_filled(pos2(knob_x, sw_rect.center().y), 6.5, knob_col);
    resp
}

pub fn ui_divider(ui: &mut Ui, tone: FrameTone) {
    let width = ui.available_width().max(20.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 8.0), Sense::hover());
    paint_divider(
        ui.painter(),
        rect.left(),
        rect.right(),
        rect.center().y,
        tone,
    );
}

pub fn ui_cost_emblem(ui: &mut Ui, cost: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
    paint_cost_emblem(ui.painter(), rect.center(), 11.0, cost);
}

pub fn ui_ledger_row(ui: &mut Ui, label: &str, value: &str, value_color: Color32) {
    let width = ui.available_width().max(80.0);
    let font_size = 12.0;
    let label_g =
        ui.painter()
            .layout_no_wrap(label.to_owned(), FontId::proportional(font_size), DIM);
    let max_val_w = (width - label_g.size().x - 14.0).max(40.0);
    let val_g = ui.painter().layout(
        value.to_owned(),
        smart_font(value, font_size),
        value_color,
        max_val_w,
    );
    let label_w = label_g.size().x;
    let val_w = val_g.size().x;
    let h = label_g.size().y.max(val_g.size().y).max(19.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let p = ui.painter();
    p.galley(pos2(rect.left(), rect.top() + 1.0), label_g, DIM);
    let val_x = (rect.right() - val_w).max(rect.left() + label_w + 10.0);
    p.galley(pos2(val_x, rect.top() + 1.0), val_g, value_color);
}

/// Compact keycap + label chip (used in Waiting/Combat/Settings shortcut grids).
pub fn ui_shortcut_chip(ui: &mut Ui, key: &str, description: &str, highlight: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let key_col = if highlight { GOLD } else { INK };
        let g = ui
            .painter()
            .layout_no_wrap(key.to_owned(), mono_font(11.0), key_col);
        let w = (g.size().x + 14.0).max(28.0);
        let (rect, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
        let p = ui.painter();
        let r = CornerRadius::same(4);
        p.rect_filled(rect, r, BG);
        p.rect_stroke(
            rect,
            r,
            Stroke::new(1.0_f32, HAIRLINE_STRONG),
            StrokeKind::Inside,
        );
        p.galley(
            pos2(
                rect.center().x - g.size().x * 0.5,
                rect.center().y - g.size().y * 0.5,
            ),
            g,
            key_col,
        );
        ui.label(egui::RichText::new(description).size(12.0).color(INK));
    });
}

/// Tactile keyboard shortcut row: aligned keycaps on the left, description on the right.
#[allow(dead_code)]
pub fn ui_shortcut_row(ui: &mut Ui, keys: &[&str], description: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let keycap_col = 166.0;
        ui.allocate_ui_with_layout(
            vec2(keycap_col, 24.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (i, k) in keys.iter().enumerate() {
                    if i > 0 {
                        ui.label(egui::RichText::new("+").size(11.0).color(DIM));
                    }
                    let g = ui
                        .painter()
                        .layout_no_wrap((*k).to_owned(), mono_font(11.0), INK);
                    let w = (g.size().x + 10.0).max(22.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(w, 21.0), Sense::hover());
                    let p = ui.painter();
                    let r = CornerRadius::same(4);
                    p.rect_filled(rect, r, BG);
                    p.rect_stroke(
                        rect,
                        r,
                        Stroke::new(1.0_f32, HAIRLINE_STRONG),
                        StrokeKind::Inside,
                    );
                    p.galley(
                        pos2(
                            rect.center().x - g.size().x * 0.5,
                            rect.center().y - g.size().y * 0.5,
                        ),
                        g,
                        INK,
                    );
                }
            },
        );
        ui.label(egui::RichText::new(description).size(12.5).color(INK));
    });
}

pub fn ui_bar_note(ui: &mut Ui, bar_color: Color32, text: &str, text_color: Color32) {
    let width = ui.available_width().max(60.0);
    let galley = measure_bar_note(ui.painter(), width, text, 13.0);
    let h = galley.size().y.max(17.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    paint_bar_note(
        ui.painter(),
        rect.left(),
        rect.top(),
        bar_color,
        galley,
        text_color,
    );
}

/// Horizontal stat bar with quiet track from the neutral ramp.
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
        mono_font(11.5),
        color,
    );

    let track = Rect::from_min_max(
        pos2(rect.left(), rect.top() + 18.0),
        pos2(rect.right(), rect.top() + 24.0),
    );
    let track_r = CornerRadius::same(3);
    p.rect_filled(track, track_r, Color32::from_rgb(35, 45, 53));
    let frac = fraction.clamp(0.0, 1.0);
    if frac > 0.01 {
        let fill_w = (track.width() * frac).max(6.0);
        let fill_rect = Rect::from_min_size(track.min, vec2(fill_w, track.height()));
        p.rect_filled(fill_rect, CornerRadius::same(3), color);
    }
}

#[derive(Clone, Copy)]
pub enum NavIcon {
    Live,
    Settings,
}

/// Sidebar navigation item with crisp 1.5px vector icon and signature gold left pill when selected.
pub fn ui_nav_item_icon(ui: &mut Ui, label: &str, icon: NavIcon, selected: bool) -> Response {
    let width = ui.available_width().max(100.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let p = ui.painter();
    let radius = CornerRadius::same(8);
    if selected {
        p.rect_filled(rect, radius, NAV_ACTIVE);
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, HAIRLINE),
            StrokeKind::Inside,
        );
        let bar = Rect::from_min_max(
            pos2(rect.left(), rect.top() + 8.0),
            pos2(rect.left() + 3.0, rect.bottom() - 8.0),
        );
        p.rect_filled(bar, CornerRadius::same(2), GOLD);
    } else if resp.hovered() {
        p.rect_filled(rect, radius, SURFACE);
    }
    let icon_col = if selected || resp.hovered() {
        INK
    } else {
        Color32::from_rgb(127, 140, 150)
    };
    let ic = pos2(rect.left() + 22.0, rect.center().y);
    let s = Stroke::new(1.5_f32, icon_col);
    match icon {
        NavIcon::Live => {
            p.circle_stroke(ic, 6.0, s);
            p.circle_stroke(ic, 2.0, s);
            p.line_segment([pos2(ic.x, ic.y - 7.5), pos2(ic.x, ic.y - 5.5)], s);
            p.line_segment([pos2(ic.x, ic.y + 5.5), pos2(ic.x, ic.y + 7.5)], s);
        }
        NavIcon::Settings => {
            let bg_c = if selected {
                NAV_ACTIVE
            } else {
                super::theme::SIDEBAR
            };
            p.line_segment(
                [pos2(ic.x - 6.0, ic.y - 3.0), pos2(ic.x + 6.0, ic.y - 3.0)],
                s,
            );
            p.circle_filled(pos2(ic.x - 2.0, ic.y - 3.0), 2.2, bg_c);
            p.circle_stroke(pos2(ic.x - 2.0, ic.y - 3.0), 2.0, s);
            p.line_segment(
                [pos2(ic.x - 6.0, ic.y + 3.0), pos2(ic.x + 6.0, ic.y + 3.0)],
                s,
            );
            p.circle_filled(pos2(ic.x + 2.0, ic.y + 3.0), 2.2, bg_c);
            p.circle_stroke(pos2(ic.x + 2.0, ic.y + 3.0), 2.0, s);
        }
    }
    let text_color = if selected || resp.hovered() {
        INK
    } else {
        MUTED
    };
    let font = if selected {
        bold_font(14.0)
    } else {
        FontId::proportional(14.0)
    };
    p.text(
        pos2(rect.left() + 40.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        text_color,
    );
    resp
}

pub use crate::protocol::format::{
    choice_rate_label, choice_sample, format_encounter_risk, format_pct, observed_win_label,
    win_delta,
};

pub fn wr_color(
    insight: &OptionInsight,
    all_insights: &[OptionInsight],
    is_selected: bool,
) -> Color32 {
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

/// Quiet rounded button matching the mockup (Gold-tinted primary, dark slate secondary, crimson destructive).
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
    let font = bold_font(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_color);
    let size = vec2((galley.size().x + 28.0).max(84.0), 32.0);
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
            FrameTone::Gold => GOLD_DARK,
            FrameTone::Iron => SURFACE_ELEVATED,
            FrameTone::Crimson => DANGER_DARK,
        }
    } else if resp.hovered() {
        match tone {
            FrameTone::Gold => Color32::from_rgba_unmultiplied(212, 168, 87, 64),
            FrameTone::Iron => SURFACE_ELEVATED,
            FrameTone::Crimson => DANGER_DARK,
        }
    } else {
        match tone {
            FrameTone::Gold => GOLD_TINT,
            FrameTone::Iron => BG,
            FrameTone::Crimson => BG,
        }
    };
    let stroke_color = if !enabled {
        IRON_INNER
    } else if resp.hovered() {
        match tone {
            FrameTone::Gold => GOLD,
            FrameTone::Iron => HAIRLINE_STRONG,
            FrameTone::Crimson => DANGER,
        }
    } else {
        match tone {
            FrameTone::Gold => GOLD_STROKE,
            FrameTone::Iron => HAIRLINE_STRONG,
            FrameTone::Crimson => DANGER_STROKE,
        }
    };
    let radius = CornerRadius::same(7);
    let p = ui.painter();
    p.rect_filled(rect, radius, fill);
    p.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0_f32, stroke_color),
        StrokeKind::Inside,
    );
    let text_pos = pos2(
        rect.center().x - galley.size().x * 0.5,
        rect.center().y - galley.size().y * 0.5,
    );
    p.galley(text_pos, galley, text_color);
    resp
}

/// Horizontal sub-tab / segmented toggle pill matching the mockup (gold border + gold text when active).
pub fn ui_tab_button(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let font = if selected {
        bold_font(12.5)
    } else {
        FontId::proportional(12.5)
    };
    let measure = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), MUTED);
    let size = vec2(measure.size().x + 22.0, 29.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    let radius = CornerRadius::same(7);
    if selected {
        p.rect_filled(rect, radius, SURFACE_ELEVATED);
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, GOLD_STROKE),
            StrokeKind::Inside,
        );
    } else if resp.hovered() {
        p.rect_filled(rect, radius, SURFACE_ELEVATED);
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, HAIRLINE),
            StrokeKind::Inside,
        );
    } else {
        p.rect_filled(rect, radius, BG);
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, HAIRLINE),
            StrokeKind::Inside,
        );
    }
    let text_color = if selected {
        GOLD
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

/// Styled single-line input sized to align cleanly with `ui_button` (32px height).
pub fn singleline_input<'a>(text: &'a mut String, hint: &'a str, width: f32) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(text)
        .hint_text(egui::RichText::new(hint).color(DIM))
        .desired_width(width)
        .min_size(vec2(width.min(80.0), 32.0))
        .margin(Margin::symmetric(10, 6))
        .vertical_align(Align::Center)
}

/// Leading status indicator for `ui_sub_nav_item`.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub enum SubNavIndicator {
    Check(Color32),
    Dash(Color32),
}

/// Secondary sidebar row for nested settings (AI tab sub-rail) matching `09-settings-ai.svg`.
pub fn ui_sub_nav_item(
    ui: &mut Ui,
    label: &str,
    indicator: Option<SubNavIndicator>,
    trailing_badge: Option<&str>,
    selected: bool,
) -> Response {
    let width = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let p = ui.painter();
    let radius = CornerRadius::same(7);
    if selected {
        p.rect_filled(rect, radius, SURFACE_ELEVATED);
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, GOLD_STROKE),
            StrokeKind::Inside,
        );
    } else if resp.hovered() {
        p.rect_filled(rect, radius, SURFACE_ALT);
    }

    let mut x = rect.left() + 12.0;
    if let Some(ind) = indicator {
        let cy = rect.center().y;
        match ind {
            SubNavIndicator::Check(color) => {
                p.circle_filled(pos2(x + 3.5, cy), 3.5, color);
            }
            SubNavIndicator::Dash(_) => {
                p.circle_filled(pos2(x + 3.5, cy), 3.5, Color32::from_rgb(42, 52, 59));
            }
        }
        x += 15.0;
    }

    let mut right_limit = rect.right() - 8.0;
    if let Some(badge) = trailing_badge {
        let is_positive = badge == "Saved" || badge == "등록됨";
        let b_col = if is_positive { POSITIVE } else { GOLD };
        let bg = p.layout_no_wrap(badge.to_owned(), mono_font(10.5), b_col);
        let bw = bg.size().x + 8.0;
        let bh = 18.0;
        let badge_rect = Rect::from_min_size(
            pos2(rect.right() - bw - 6.0, rect.center().y - bh * 0.5),
            vec2(bw, bh),
        );
        p.galley(
            pos2(
                badge_rect.center().x - bg.size().x * 0.5,
                badge_rect.center().y - bg.size().y * 0.5,
            ),
            bg,
            b_col,
        );
        right_limit = badge_rect.left() - 6.0;
    }

    let text_color = if selected {
        GOLD
    } else if resp.hovered() {
        INK
    } else {
        MUTED
    };
    let font = if selected {
        bold_font(12.5)
    } else {
        FontId::proportional(12.5)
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

/// Labeled section card with optional right-aligned status text in the card header.
pub fn section_box<R>(
    ui: &mut Ui,
    title: &str,
    tone: FrameTone,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    section_box_with_meta(ui, title, None, tone, add_contents)
}

pub fn section_box_with_meta<R>(
    ui: &mut Ui,
    title: &str,
    meta: Option<(&str, Color32)>,
    tone: FrameTone,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    bevel_box(
        ui,
        tone,
        SURFACE,
        false,
        Margin::symmetric(18, 14),
        None,
        |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(title)
                        .font(bold_font(14.5))
                        .color(if tone == FrameTone::Gold { GOLD } else { INK }),
                );
                if let Some((m_text, m_col)) = meta {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(m_text)
                                .font(smart_font(m_text, 11.5))
                                .color(m_col),
                        );
                    });
                }
            });
            ui_divider(ui, tone);
            ui.add_space(4.0);
            add_contents(ui)
        },
    )
}

/// Responsive 2-column split helper passing shared mutable state to avoid dual-closure borrow conflicts.
pub fn two_column_split_with<S>(
    ui: &mut Ui,
    min_split_width: f32,
    left_ratio: f32,
    gap: f32,
    state: &mut S,
    left: impl FnOnce(&mut Ui, &mut S),
    right: impl FnOnce(&mut Ui, &mut S),
) {
    let avail = ui.available_width();
    if avail >= min_split_width {
        let left_w = ((avail - gap) * left_ratio).floor();
        let right_w = (avail - gap - left_w).max(200.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left_w);
                left(ui, state);
            });
            ui.allocate_ui_with_layout(vec2(right_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(right_w);
                right(ui, state);
            });
        });
    } else {
        left(ui, state);
        ui.add_space(12.0);
        right(ui, state);
    }
}

/// Responsive 2-column split helper for independent closures.
pub fn two_column_split(
    ui: &mut Ui,
    min_split_width: f32,
    left_ratio: f32,
    gap: f32,
    left: impl FnOnce(&mut Ui),
    right: impl FnOnce(&mut Ui),
) {
    let mut unit = ();
    two_column_split_with(
        ui,
        min_split_width,
        left_ratio,
        gap,
        &mut unit,
        |ui, _| left(ui),
        |ui, _| right(ui),
    );
}

/// Responsive 3-column KPI strip helper.
pub fn three_column_strip(
    ui: &mut Ui,
    gap: f32,
    c1: impl FnOnce(&mut Ui),
    c2: impl FnOnce(&mut Ui),
    c3: impl FnOnce(&mut Ui),
) {
    let avail = ui.available_width();
    if avail >= 580.0 {
        let w = ((avail - gap * 2.0) / 3.0).floor();
        let w3 = (avail - gap * 2.0 - w * 2.0).max(160.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(w);
                c1(ui);
            });
            ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(w);
                c2(ui);
            });
            ui.allocate_ui_with_layout(vec2(w3, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(w3);
                c3(ui);
            });
        });
    } else {
        c1(ui);
        ui.add_space(8.0);
        c2(ui);
        ui.add_space(8.0);
        c3(ui);
    }
}
