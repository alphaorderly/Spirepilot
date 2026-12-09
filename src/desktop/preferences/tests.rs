    use super::*;
    use egui::{epaint::Shape, Event, PointerButton, Pos2, Rect};
    use std::collections::HashMap;

    fn click(pos: Pos2) -> Vec<Event> {
        let mut events = vec![Event::PointerMoved(pos)];
        for pressed in [true, false] {
            events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
        events
    }

    #[test]
    fn pasted_codex_key_can_be_tested_before_saving() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().into());
        coach.settings.language = "en".into();
        coach.set_offline(true);
        let mut prefs = Preferences::new(&coach.settings);
        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx);
        let mut render = |events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(720., 520.))),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .show(ctx, |ui| prefs.settings_codex(ui, &mut coach, true));
            })
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5)),
                _ => None,
            })
            .collect::<HashMap<_, _>>()
        };
        let initial = render(vec![]);
        render(click(initial["Enter a key starting with sk-codex-"]));
        let draft = render(vec![Event::Paste("sk-codex-ui-test".into())]);
        let preview = render(click(draft["Test without saving"]));
        assert!(preview.contains_key("Connection testing is unavailable in offline mode."));
        let path = dir.path().join("spire-visor-keys/spire-codex.txt");
        assert!(!path.exists());
        render(click(preview["Save key and test"]));
        let saved = render(vec![]);
        assert!(saved.contains_key("Key saved on this device"));
        assert!(saved.contains_key("Test with saved key"));
        assert!(!saved.contains_key("Testing connection…"));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "sk-codex-ui-test");
    }

    #[test]
    fn card_tiers_tab_updates_bracket_and_imports_custom_pack() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().into());
        coach.settings.language = "en".into();
        coach.set_offline(true);
        let mut prefs = Preferences::new(&coach.settings);
        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx);
        let render = |prefs: &mut Preferences, coach: &mut Coach, events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(760., 980.))),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .show(ctx, |ui| prefs.settings_card_tiers(ui, coach, true));
            })
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5)),
                _ => None,
            })
            .collect::<HashMap<_, _>>()
        };

        let initial = render(&mut prefs, &mut coach, vec![]);
        render(&mut prefs, &mut coach, click(initial["A10 WR 50%+"]));
        assert_eq!(coach.settings.codex_bracket, CodexBracket::Wr50);

        let after_bracket = render(&mut prefs, &mut coach, vec![]);
        render(&mut prefs, &mut coach, click(after_bracket["Fill example"]));
        let filled = render(&mut prefs, &mut coach, vec![]);
        render(&mut prefs, &mut coach, click(filled["Save & Activate"]));
        assert_eq!(coach.tier_packs().len(), 1);
        assert_eq!(coach.settings.active_tier_pack, "my-reference-tiers");
        assert!(prefs.notice.contains("cards matched"));
    }

    #[test]
    fn bridge_notice_renders_directly_below_install_button() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().into());
        coach.settings.language = "en".into();
        coach.set_offline(true);
        let mut prefs = Preferences::new(&coach.settings);
        prefs.bridge_notice = Some(Ok("Installed — restart the game · /game/mods/SpireVisorBridge".into()));
        let ctx = egui::Context::default();
        let mut updater = AppUpdater::new(ctx.clone(), dir.path().to_path_buf(), true);
        let mut bridge_outdated = false;
        let mut request_exit = false;
        super::super::theme::setup(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(760., 1400.))),
            ..Default::default()
        };
        let shapes: HashMap<String, Pos2> = ctx
            .run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    prefs.settings_general(
                        ui,
                        &mut coach,
                        &mut updater,
                        &mut bridge_outdated,
                        &mut request_exit,
                        true,
                    );
                });
            })
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5)),
                _ => None,
            })
            .collect();

        let btn_y = shapes["Install / update bridge in Steam game"].y;
        let notice_y = shapes["Installed — restart the game · /game/mods/SpireVisorBridge"].y;
        let hint_y = shapes["Install while the game is closed, then enable mods in the game."].y;
        assert!(btn_y < notice_y && notice_y < hint_y);
        assert!(prefs.notice.is_empty());
    }

    #[test]
    fn theme_setup_locks_dark_visuals_for_both_themes() {
        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx);
        assert_eq!(ctx.theme(), egui::Theme::Dark);
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let style = ctx.style_of(theme);
            assert_eq!(style.visuals.extreme_bg_color, super::super::theme::SIDEBAR);
            assert_eq!(style.visuals.selection.bg_fill, super::super::theme::GOLD_DARK);
            assert_eq!(style.visuals.widgets.inactive.fg_stroke.color, INK);
            assert!(!style.spacing.scroll.floating);
        }
    }

    #[test]
    fn dirty_state_tracks_edits_and_discard_restores_saved_settings() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().into());
        coach.set_offline(true);
        let mut prefs = Preferences::new(&coach.settings);
        assert!(!prefs.has_unsaved_changes(&coach));

        prefs.draft.font_size = 18.0;
        assert!(prefs.has_unsaved_changes(&coach));

        prefs.discard_changes(&coach);
        assert!(!prefs.has_unsaved_changes(&coach));
        assert_eq!(prefs.draft.font_size, coach.settings.font_size);

        coach.save_codex_key_and_test("sk-codex-abcdef1234").unwrap();
        assert_eq!(
            coach.masked_codex_key().as_deref(),
            Some("sk-codex-••••1234")
        );
    }
