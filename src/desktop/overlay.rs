use super::{
    art_cache::option_key,
    theme::{self, GOLD, INK, MUTED},
};
use crate::coach::{Advice, Settings};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, RichText, Stroke};
use serde_json::Value;
use std::collections::HashMap;

fn anchor(value: &Value, rect: Rect) -> Option<Pos2> {
    let x = value["x"].as_f64()? as f32;
    let y = value["y"].as_f64()? as f32;
    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return None;
    }
    Some(pos2(
        rect.min.x + x * rect.width(),
        rect.min.y + y * rect.height(),
    ))
}

fn option_rect(value: &Value, screen: Rect) -> Option<Rect> {
    let point = anchor(value, screen)?;
    let w = value["width"]
        .as_f64()
        .or_else(|| value["w"].as_f64())
        .unwrap_or(0.10) as f32;
    let h = value["height"]
        .as_f64()
        .or_else(|| value["h"].as_f64())
        .unwrap_or(0.15) as f32;
    Some(Rect::from_center_size(
        point,
        vec2(
            screen.width() * w.clamp(0.01, 1.),
            screen.height() * h.clamp(0.01, 1.),
        ),
    ))
}

fn map_lines(p: &egui::Painter, state: &Value, advice: &Advice, chosen: Option<&str>, rect: Rect) {
    let Some(nodes) = state["map"]["nodes"].as_array() else {
        return;
    };
    let anchors: HashMap<_, _> = nodes
        .iter()
        .filter_map(|node| {
            let id = (node["col"].as_i64()? as i32, node["row"].as_i64()? as i32);
            Some((id, anchor(node, rect)?))
        })
        .collect();
    // Draw more opaque paths last so a shared first edge retains its selected state.
    for highlight in [false, true] {
        for route in &advice.routes {
            if (Some(route.option_key.as_str()) == chosen) != highlight {
                continue;
            }
            let color = if highlight {
                GOLD
            } else {
                Color32::from_rgba_unmultiplied(169, 203, 211, 135)
            };
            let width: f32 = if highlight { 3.5 } else { 1.7 };
            for edge in route.nodes.windows(2) {
                if let (Some(&from), Some(&to)) = (anchors.get(&edge[0]), anchors.get(&edge[1])) {
                    p.line_segment(
                        [from, to],
                        Stroke::new(width + 2., Color32::from_black_alpha(170)),
                    );
                    p.line_segment([from, to], Stroke::new(width, color));
                }
            }
            if highlight {
                for node in route.nodes.iter().take(2) {
                    if let Some(&point) = anchors.get(node) {
                        p.circle_stroke(point, 13., Stroke::new(2.5_f32, GOLD));
                    }
                }
            }
        }
    }
}

fn place_panel(
    screen: Rect,
    width: f32,
    height: f32,
    blocked: &[Rect],
    preferred: &str,
) -> Option<Pos2> {
    let safe = screen.shrink(12.);
    if height > safe.height() || width > safe.width() {
        return None;
    }
    let left = safe.left();
    let right = safe.right() - width;
    let top = (safe.top() + screen.height() * 0.095).min(safe.bottom() - height);
    let bottom = safe.bottom() - height;
    let center = (left + right) / 2.;
    let target = match preferred {
        "right" => pos2(right, top),
        "bottom" => pos2(center, bottom),
        _ => pos2(left, top),
    };
    let mut xs = vec![left, right, center];
    let mut ys = vec![top, bottom];
    for area in blocked {
        xs.extend([area.left() - width, area.right()]);
        ys.extend([area.top() - height, area.bottom()]);
    }
    let mut best = None;
    let mut best_cost = f32::MAX;
    for &x in &xs {
        for &y in &ys {
            if x < left || x > right || y < safe.top() || y > bottom {
                continue;
            }
            let pt = pos2(x, y);
            let panel = Rect::from_min_size(pt, vec2(width, height));
            if blocked.iter().any(|b| b.intersects(panel)) {
                continue;
            }
            let cost = pt.distance_sq(target);
            if cost < best_cost {
                best_cost = cost;
                best = Some(pt);
            }
        }
    }
    best
}

pub fn draw(
    ctx: &egui::Context,
    state: &Value,
    settings: &Settings,
    advice: Option<&Advice>,
    detail: bool,
    route: Option<&str>,
    selected_art: Option<&egui::TextureHandle>,
) {
    let Some(advice) = advice else {
        return;
    };
    let rect = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        "game-anchors".into(),
    ));
    let en = settings.language == "en";
    let screen = state["screen"].as_str().unwrap_or("");
    let selected = if screen == "map" {
        route.or(advice.choice.as_deref())
    } else {
        advice.choice.as_deref()
    };
    let options = state["options"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut blocked = Vec::new();
    if screen == "map" {
        map_lines(&painter, state, advice, selected, rect);
    }
    for option in options {
        let Some(hitbox) = option_rect(option, rect) else {
            continue;
        };
        if selected == Some(option_key(option)) {
            if screen != "map" {
                let point = pos2(hitbox.center().x, (hitbox.top() - 9.).max(rect.top() + 10.));
                painter.circle_filled(point, 8., Color32::from_black_alpha(225));
                painter.circle_stroke(point, 8., Stroke::new(1.6_f32, GOLD));
                painter.text(
                    point,
                    Align2::CENTER_CENTER,
                    "★",
                    FontId::proportional(10.),
                    GOLD,
                );
            }
        }
        blocked.push(hitbox.expand(7.));
    }
    let w: f32 = if detail { 335. } else { 285. };
    let w = w.min(rect.width() * 0.56);
    let font = settings.font_size.clamp(12., 24.);
    let desired_height = if detail {
        (font * 12.5 + 32.).min(rect.height() * 0.52)
    } else {
        font * 4.5 + 32.
    };
    let (position, height) =
        if let Some(pos) = place_panel(rect, w, desired_height, &blocked, &settings.position) {
            (pos, desired_height)
        } else if let Some(pos) = place_panel(rect, w, 54., &blocked, &settings.position) {
            (pos, 54.)
        } else {
            return;
        };
    let r = Rect::from_min_size(position, vec2(w, height));
    // A fixed painter layout clips long translations inside the reserved rectangle.
    // Nothing transparent becomes an input target; the native window is click-through.
    let p = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            "guide-panel".into(),
        ))
        .with_clip_rect(r);
    p.rect_filled(r, 8., Color32::from_rgba_unmultiplied(28, 25, 28, 235));
    p.line_segment(
        [r.left_top() + vec2(1., 7.), r.left_bottom() + vec2(1., -7.)],
        Stroke::new(3.0_f32, GOLD),
    );
    let mut left = r.left() + 12.;
    let mut y = r.top() + 9.;
    if let Some(texture) = selected_art {
        let side = if height > 70. { 40. } else { 30. };
        let target = Rect::from_min_size(pos2(left, y), vec2(side, side));
        p.image(
            texture.id(),
            target,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::WHITE,
        );
        left += side + 8.;
    }
    let header = format!("{}  ·  {}", theme::screen_name(screen, en), advice.source);
    p.text(
        pos2(left, y),
        Align2::LEFT_TOP,
        header,
        FontId::proportional(11.),
        GOLD,
    );
    y += 17.;
    let selected_route = if screen == "map" {
        advice
            .routes
            .iter()
            .find(|r| Some(r.option_key.as_str()) == selected)
    } else {
        None
    };
    let title_text = selected_route.map(|r| &r.name).unwrap_or(&advice.title);
    let title = p.layout(
        title_text.to_owned(),
        FontId::proportional(font + 1.),
        INK,
        r.right() - left - 10.,
    );
    y += title.size().y + 5.;
    p.galley(pos2(left, y - title.size().y - 5.), title, INK);
    if height <= 60. {
        return;
    }
    let mut message = advice.detail.clone();
    if detail {
        for (name, reason) in advice.options.iter().take(5) {
            message.push_str(&format!("\n{name}  ·  {reason}"));
        }
    }
    let detail_text = p.layout(message, FontId::proportional(font), MUTED, r.width() - 24.);
    p.galley(
        pos2(
            r.left() + 12.,
            y.max(r.top() + if selected_art.is_some() { 53. } else { 0. }),
        ),
        detail_text,
        MUTED,
    );
}

pub fn advice_content(ui: &mut egui::Ui, advice: &Advice, details: bool) {
    ui.label(RichText::new(&advice.source).color(GOLD).small());
    ui.label(RichText::new(&advice.title).color(INK).strong().size(22.));
    ui.label(&advice.detail);
    if details && !advice.options.is_empty() {
        ui.add_space(4.);
        for (name, reason) in &advice.options {
            ui.label(RichText::new(name).strong());
            ui.label(RichText::new(reason).color(MUTED));
        }
    }
}
