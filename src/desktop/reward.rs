use super::{
    art_cache::{art_key, option_key, ArtCache},
    theme::{tr, GOLD, INK, MUTED, OUTLINE, SURFACE},
};
use crate::coach::{plain, Advice, HistoryRow};
use eframe::egui::{self, vec2, FontId, Frame, Rect, RichText, Stroke, TextureHandle, Ui};
use serde_json::Value;

fn name(option: &Value) -> &str {
    option["name"]
        .as_str()
        .filter(|name| !name.is_empty())
        .or_else(|| option["id"].as_str())
        .unwrap_or("—")
}

fn actual_index(options: &[Value], actual: &str) -> Option<usize> {
    let mut matches = options.iter().enumerate().filter(|(_, o)| {
        name(o) == actual
            || option_key(o) == actual
            || o["id"] == actual
            || o["modelId"] == actual
            || (o["kind"] == "skip" && actual.eq_ignore_ascii_case("skip"))
    });
    let (index, _) = matches.next()?;
    matches.next().is_none().then_some(index)
}

fn portrait(ui: &mut Ui, texture: &TextureHandle, size: egui::Vec2) {
    let source = texture.size_vec2();
    let scale = (size.x / source.x).max(size.y / source.y);
    let uv = Rect::from_center_size(egui::pos2(0.5, 0.5), size / (source * scale));
    ui.add(
        egui::Image::new((texture.id(), size))
            .uv(uv)
            .corner_radius(5),
    );
}

struct Offer<'a> {
    option: &'a Value,
    reason: &'a str,
    recommended: bool,
    actual: bool,
    texture: Option<TextureHandle>,
}

impl Offer<'_> {
    fn text(&self, ui: &mut Ui, en: bool, details: bool) {
        let option = self.option;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(name(option)).size(19.).strong().color(INK));
            let cost = if option["costX"] == true {
                Some("X".to_owned())
            } else {
                option["cost"]
                    .as_i64()
                    .filter(|&n| n >= 0)
                    .map(|n| n.to_string())
            };
            if let Some(cost) = cost {
                ui.label(
                    RichText::new(format!("{} {cost}", tr(en, "비용", "Cost")))
                        .color(MUTED)
                        .small(),
                );
            }
        });
        if self.recommended || self.actual || option["enabled"] == false {
            ui.horizontal_wrapped(|ui| {
                if self.recommended {
                    ui.colored_label(GOLD, tr(en, "추천", "Suggested"));
                }
                if self.actual {
                    ui.strong(tr(en, "실제 선택", "Actual choice"));
                }
                if option["enabled"] == false {
                    ui.label(tr(en, "선택 불가", "Unavailable"));
                }
            });
        }
        let description = plain(option["description"].as_str().unwrap_or(""));
        if !description.is_empty() && description != name(option) {
            ui.label(&description);
        }
        // Local comparisons append the card description to the deck evidence.
        let evidence = self
            .reason
            .strip_suffix(&description)
            .and_then(|prefix| {
                prefix
                    .strip_suffix(" · ")
                    .or_else(|| prefix.is_empty().then_some(""))
            })
            .unwrap_or(self.reason);
        if !evidence.is_empty() {
            let mut job = egui::text::LayoutJob::simple(
                evidence.to_owned(),
                FontId::proportional(13.),
                MUTED,
                ui.available_width(),
            );
            if !details {
                job.wrap.max_rows = 2;
            }
            ui.add(egui::Label::new(job).wrap()).on_hover_text(evidence);
        }
    }

    fn show(&self, ui: &mut Ui, wide: bool, en: bool, details: bool) {
        let edge = if self.recommended { GOLD } else { OUTLINE };
        Frame::new()
            .fill(SURFACE)
            .stroke(Stroke::new(1.0_f32, edge))
            .inner_margin(12)
            .corner_radius(8)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.;
                ui.add_enabled_ui(self.option["enabled"] != false, |ui| {
                    if wide {
                        if let Some(texture) = &self.texture {
                            let w = ui.available_width();
                            portrait(ui, texture, vec2(w, (w * 0.55).clamp(90., 152.)));
                        }
                        self.text(ui, en, details);
                    } else {
                        ui.horizontal_top(|ui| {
                            if let Some(texture) = &self.texture {
                                portrait(ui, texture, vec2(78., 66.));
                            }
                            ui.vertical(|ui| self.text(ui, en, details));
                        });
                    }
                });
            });
    }
}

pub fn show(
    ui: &mut Ui,
    state: &Value,
    advice: Option<&Advice>,
    actual: Option<&str>,
    art: &mut ArtCache,
    en: bool,
    details: bool,
) {
    let options = state["options"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let choice = advice.and_then(|a| a.choice.as_deref());
    let pick = choice.and_then(|key| options.iter().find(|o| option_key(o) == key));
    if let Some(advice) = advice {
        ui.label(RichText::new(&advice.source).size(12.).color(MUTED));
        let title = match pick {
            Some(option) => format!("{} · {}", tr(en, "추천", "Suggested"), name(option)),
            None if choice.is_some() => advice.title.clone(),
            None => tr(en, "뚜렷한 우위가 없습니다", "No clear favorite").to_owned(),
        };
        ui.label(RichText::new(title).size(26.).strong().color(INK));
        if (details || (choice.is_some() && pick.is_none())) && !advice.detail.is_empty() {
            ui.label(&advice.detail);
        }
    } else if options.is_empty() {
        ui.label(tr(
            en,
            "선택할 수 있는 화면을 기다리는 중입니다.",
            "Waiting for a decision screen.",
        ));
    }
    let actual_pick = actual.and_then(|value| actual_index(options, value));
    if let Some(value) = actual.filter(|_| actual_pick.is_none()) {
        ui.strong(format!(
            "{} · {value}",
            tr(en, "실제 선택", "Actual choice")
        ));
    }
    ui.add_space(4.);

    let mut offers = Vec::with_capacity(options.len());
    for (index, option) in options.iter().enumerate() {
        let reason = advice
            .and_then(|a| {
                let mut entries = a.options.iter().filter(|(label, _)| label == name(option));
                let entry = entries.next()?;
                // Older records store reasons by display name only. Avoid assigning an
                // ambiguous reason to a specific card when two offers share a name.
                entries.next().is_none().then_some(entry.1.as_str())
            })
            .unwrap_or("");
        offers.push(Offer {
            option,
            reason,
            recommended: choice == Some(option_key(option)),
            actual: actual_pick == Some(index),
            texture: art_key(&state["run"], option).and_then(|key| art.get(&key)),
        });
    }
    let cols = ((ui.available_width() + 8.) / 202.).floor().clamp(1., 3.) as usize;
    for group in
        offers.chunk_by(|a, b| (a.option["kind"] == "card") == (b.option["kind"] == "card"))
    {
        if group[0].option["kind"] == "card" && cols >= group.len().min(3) && cols > 1 {
            let slots = cols.min(group.len());
            for row in group.chunks(slots) {
                ui.columns(slots, |columns| {
                    for (col, offer) in columns.iter_mut().zip(row) {
                        offer.show(col, true, en, details);
                    }
                });
            }
        } else {
            for offer in group {
                offer.show(ui, false, en, details);
            }
        }
    }
    if details {
        if let Some(advice) = advice {
            for (label, reason) in &advice.options {
                let matches = advice.options.iter().filter(|(n, _)| n == label).count();
                if matches > 1 || !options.iter().any(|o| name(o) == label) {
                    ui.label(format!("{label} · {reason}"));
                }
            }
        }
    }
}

pub fn history(ui: &mut Ui, row: &HistoryRow, art: &mut ArtCache, en: bool) {
    ui.push_id(&row.id, |ui| {
        ui.strong(tr(en, "당시 추천", "At the time"));
        show(
            ui,
            &row.input,
            Some(&row.advice),
            row.actual.as_deref(),
            art,
            en,
            true,
        );
        if let Some(result) = &row.review {
            re_ui::SectionCollapsingHeader::new(tr(en, "복기 결과", "Review result")).show(
                ui,
                |ui| {
                    show(
                        ui,
                        &row.input,
                        Some(result),
                        row.actual.as_deref(),
                        art,
                        en,
                        true,
                    )
                },
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{epaint::Shape, Pos2};
    use std::collections::HashMap;

    fn replay() -> Value {
        serde_json::from_str(include_str!("../../tests/replays/reward.json")).unwrap()
    }

    fn advice() -> Advice {
        Advice {
            id: "reward".into(),
            title: "카드 보상".into(),
            source: "로컬 비교".into(),
            detail: "비교 근거".into(),
            choice: None,
            routes: vec![],
            options: vec![
                ("맹독".into(), "세 번째 카드의 근거".into()),
                ("전략가".into(), "첫 번째 카드의 근거".into()),
            ],
        }
    }

    fn render(width: f32, draw: impl Fn(&mut Ui, &mut ArtCache)) -> HashMap<String, Pos2> {
        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx);
        let mut art = ArtCache::new(ctx.clone());
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 1400.))),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| draw(ui, &mut art));
        });
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn live_replay_keeps_game_order_and_matches_reasons_by_name_at_both_widths() {
        let frame = replay();
        let advice = advice();
        for width in [960., 430.] {
            let text = render(width, |ui, art| {
                show(ui, &frame, Some(&advice), None, art, false, false)
            });
            assert!(text.contains_key("뚜렷한 우위가 없습니다"));
            let [a, b, c, skip] = ["전략가", "탄성 플라스크", "맹독", "넘기기"].map(|s| text[s]);
            if width > 600. {
                assert!(a.x < b.x && b.x < c.x && (a.y - c.y).abs() < 1.);
                assert!(
                    text["세 번째 카드의 근거"].x >= c.x && text["첫 번째 카드의 근거"].x < b.x
                );
            } else {
                assert!(a.y < b.y && b.y < c.y && (a.x - c.x).abs() < 1.);
            }
            assert!(skip.y > c.y);
        }
    }

    #[test]
    fn historical_reward_distinguishes_the_recommendation_and_the_actual_skip() {
        let frame = replay();
        let mut advice = advice();
        advice.choice = Some(option_key(&frame["options"][2]).to_owned());
        let row = HistoryRow {
            id: "old".into(),
            title: "3F".into(),
            advice,
            input: frame,
            actual: Some("Skip".into()),
            review: None,
        };
        let text = render(960., |ui, art| history(ui, &row, art, false));
        assert!(text.contains_key("당시 추천") && text.contains_key("추천 · 맹독"));
        assert!(text["추천"].x >= text["맹독"].x && text["실제 선택"].y > text["넘기기"].y);
    }

    #[test]
    fn review_keeps_both_the_original_and_revised_explanations() {
        let mut review = advice();
        review.detail = "Revisited with a review profile".into();
        let row = HistoryRow {
            id: "reviewed".into(),
            title: "3F".into(),
            advice: advice(),
            input: replay(),
            actual: None,
            review: Some(review),
        };
        let text = render(720., |ui, art| history(ui, &row, art, true));
        for label in [
            "At the time",
            "비교 근거",
            "Review result",
            "Revisited with a review profile",
        ] {
            assert!(text.contains_key(label), "missing {label}");
        }
    }
}
