    use super::*;
use eframe::egui::Rect;
    use crate::coach::CodexMeta;
    use egui::{epaint::Shape, Pos2};

    fn render_texts(mut draw: impl FnMut(&mut Ui, &mut ArtCache)) -> Vec<String> {
        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx);
        let mut art = ArtCache::new(ctx.clone());
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(840.0, 1400.0))),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| draw(ui, &mut art));
        });
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn map_without_ai_shows_available_nodes_without_a_recommendation() {
        let state = serde_json::json!({"screen":"map","options":[
            {"id":"2,1","name":"Merchant","enabled":true}, {"id":"3,1","name":"Rest","enabled":true}
        ]});
        let texts = render_texts(|ui, art| {
            show_screen(
                ui, &state, None, art, true, &mut false, &mut None, &mut None,
            );
        });
        assert!(texts.iter().any(|t| t == "Merchant"));
        assert!(texts.iter().any(|t| t == "Rest"));
        assert!(!texts
            .iter()
            .any(|t| t.contains("#1") || t.contains("Analyzing")));
    }

    #[test]
    fn map_preview_shows_the_selected_starts_own_path_and_reason() {
        use crate::coach::Route;
        let state = serde_json::json!({"screen":"map","options":[
            {"key":"0,1","name":"Monster","col":0},{"key":"2,1","name":"Monster","col":2}
        ]});
        let advice = Advice {
            choice: Some("2,1".into()),
            detail: "Keep gold for the shop.".into(),
            routes: vec![
                Route {
                    option_key: "0,1".into(),
                    name: "Fight → Rest".into(),
                    nodes: vec![(0, 1), (1, 2)],
                    stats: Default::default(),
                },
                Route {
                    option_key: "2,1".into(),
                    name: "Fight → Shop".into(),
                    nodes: vec![(2, 1), (2, 2)],
                    stats: Default::default(),
                },
            ],
            insights: vec![OptionInsight {
                key: "0,1".into(),
                summary: "Recover on this branch.".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        for (mut preview, path, reason, other) in [
            (
                None,
                "Fight → Shop",
                "Keep gold for the shop.",
                "Recover on this branch.",
            ),
            (
                Some("0,1".into()),
                "Fight → Rest",
                "Recover on this branch.",
                "Keep gold for the shop.",
            ),
        ] {
            let texts = render_texts(|ui, art| {
                show_screen(
                    ui,
                    &state,
                    Some(&advice),
                    art,
                    true,
                    &mut false,
                    &mut preview,
                    &mut None,
                );
            });
            assert!(texts.iter().any(|t| t == path));
            assert_eq!(texts.iter().filter(|t| t.as_str() == reason).count(), 1);
            assert!(!texts.iter().any(|t| t == other));
            assert!(texts.iter().any(|t| t.contains("Column 1")));
            assert!(texts.iter().any(|t| t.contains("Column 3")));
        }
    }

    #[test]
    fn shop_live_screen_renders_gold_buy_card_and_deck_suggestions() {
        let state = serde_json::json!({
            "screen": "shop",
            "run": {"character": "IRONCLAD", "gold": 133},
            "options": [
                {"id": "TRUE_GRIT", "kind": "card", "name": "진정한 끈기", "cost": 50, "enabled": true, "key": "shop:0:TRUE_GRIT", "description": "방어도를 7 얻습니다."},
                {"id": "ARMAMENTS", "kind": "card", "name": "전투장비", "cost": 49, "enabled": true, "key": "shop:1:ARMAMENTS", "description": "방어도를 5 얻습니다."}
            ]
        });
        let advice = Advice {
            title: "상점".into(),
            source: "Spire Codex · Deck Advisor".into(),
            choice: Some("shop:0:TRUE_GRIT".into()),
            insights: vec![OptionInsight {
                key: "shop:0:TRUE_GRIT".into(),
                id: "TRUE_GRIT".into(),
                name: "진정한 끈기".into(),
                tier: Some("B".into()),
                rank: Some(1),
                win_rate: Some(33.3),
                pick_or_buy_rate: Some(14.5),
                drivers: vec!["폼멜 타격".into()],
                ..Default::default()
            }],
            meta: Some(CodexMeta {
                source: "Spire Codex · Deck Advisor".into(),
                deck_suggestions: vec!["폼멜 타격".into(), "화염 장벽".into()],
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut detail = false;
        let mut route = None;
        let mut expanded = Some("shop:0:TRUE_GRIT".to_owned());
        let texts = render_texts(|ui, art| {
            show_screen(
                ui,
                &state,
                Some(&advice),
                art,
                false,
                &mut detail,
                &mut route,
                &mut expanded,
            );
        });
        assert!(texts.iter().any(|t| t == "1순위 구매"));
        assert!(texts.iter().any(|t| t == "진정한 끈기"));
        assert!(texts.iter().any(|t| t == "50G"));
        assert!(texts.iter().any(|t| t == "티어 B"));
        assert!(texts.iter().any(|t| t.contains("화염 장벽")));
    }

    #[test]
    fn combat_live_screen_marks_target_enemy_and_shows_humanized_stats() {
        let state = serde_json::json!({
            "screen": "combat",
            "run": {"character": "IRONCLAD", "turn": 2, "energy": 3, "block": 0},
            "enemies": [
                {"id": "SLUDGE:1", "name": "시체 민달팽이", "hp": 5, "maxHp": 25, "hittable": true, "damage": 12, "hits": 1, "intent": "Attack"}
            ],
            "options": [
                {"id": "STRIKE_IRONCLAD", "modelId": "STRIKE_IRONCLAD", "kind": "card", "name": "타격", "cost": 1, "damage": 6, "target": "AnyEnemy", "targets": ["SLUDGE:1"], "enabled": true, "playable": true, "key": "hand:0:STRIKE_IRONCLAD"}
            ]
        });
        let mut advice = Advice {
            choice: Some("hand:0:STRIKE_IRONCLAD".into()),
            insights: vec![OptionInsight {
                key: "hand:0:STRIKE_IRONCLAD".into(),
                target_id: Some("SLUDGE:1".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        advice.meta = Some(CodexMeta {
            source: "로컬 비교".into(),
            encounter_risks: vec!["CORPSE_SLUGS_WEAK · 평균 피해 8.9".into()],
            ..Default::default()
        });
        let mut detail = false;
        let mut route = None;
        let mut expanded = None;
        let texts = render_texts(|ui, art| {
            show_screen(
                ui,
                &state,
                Some(&advice),
                art,
                false,
                &mut detail,
                &mut route,
                &mut expanded,
            );
        });
        assert!(texts.iter().any(|t| t == "목표"));
        assert!(texts.iter().any(|t| t == "추천 플레이"));
        assert!(texts.iter().any(|t| t.contains("현재 전투 통계")));
        assert!(!texts.iter().any(|t| t.contains("CORPSE_SLUGS_WEAK")));
    }
