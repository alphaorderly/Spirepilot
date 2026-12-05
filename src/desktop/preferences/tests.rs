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
        let path = dir.path().join("spirepilot-keys/spire-codex.txt");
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
