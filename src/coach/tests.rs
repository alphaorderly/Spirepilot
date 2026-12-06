    use super::*;
use std::sync::Mutex;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn live_scene_with_ai_disabled_does_not_create_a_history_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.update(&reward_frame("v0.111.1"));
        coach.poll();
        assert_eq!(coach.live_state, LiveState::NeedsSetup);
        assert!(coach.advice.is_none());
        // Public statistics are still scheduled without an AI profile.
        assert!(coach.busy());
        drop(coach);
        assert!(!dir.path().join("native-history-v1.json").exists());
    }

    #[test]
    fn statistics_preview_shows_before_the_model_and_survives_its_failure() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        let input = json!({"screen":"ancient","options":[
            {"key":"boots","id":"boots","name":"Boots","kind":"event"},
            {"key":"oyster","id":"oyster","name":"Oyster","kind":"event"},
            {"key":"","name":"Unkeyed"}]});
        let stats = json!({"boots":{"rate":25.0,"winPct":18.2,"lift":-5.5,"count":4,"liftSample":7805},
            "_meta":{"appliedScope":"solo"}});
        let early = remote::preview(&input, &stats, false).unwrap();
        assert_eq!(early.choice, None);
        assert_eq!(early.insights.len(), 1);
        assert_eq!(early.insights[0].lift_sample, Some(7805));
        assert_eq!(early.meta.as_ref().unwrap().applied_scope, "solo");
        assert!(remote::preview(&input, &json!({}), false).is_none());

        let rev = coach.rev.load(Ordering::Acquire);
        coach.live_state = LiveState::Waiting;
        coach.live_pending = true;
        coach.handle(Event::Stats(rev + 1, Some(early.clone()), false));
        assert!(coach.advice.is_none(), "an obsolete scene's statistics are ignored");
        coach.handle(Event::Stats(rev, Some(early.clone()), false));
        assert_eq!(coach.advice.as_ref().unwrap().insights.len(), 1);
        assert!(coach.live_pending, "the model reply is still pending");
        assert_eq!(coach.live_state, LiveState::Waiting);

        coach.handle(Event::Live(rev, Err("timeout".into())));
        assert!(matches!(coach.live_state, LiveState::Failed(_)));
        assert_eq!(coach.advice.as_ref().unwrap().insights.len(), 1);

        let picked = Advice { choice: Some("oyster".into()), ..early.clone() };
        coach.advice = None;
        coach.handle(Event::Live(rev, Ok(picked)));
        coach.handle(Event::Stats(rev, Some(early), true));
        assert_eq!(coach.advice.as_ref().unwrap().choice.as_deref(), Some("oyster"));
        assert!(!coach.live_pending);
    }

    #[test]
    fn obsolete_review_data_does_not_block_existing_settings() {
        let dir = tempfile::tempdir().unwrap();
        let mut saved = serde_json::to_value(Settings::default()).unwrap();
        saved["language"] = json!("en");
        saved["review_profile"] = json!("retired");
        std::fs::write(dir.path().join(PREFS), saved.to_string()).unwrap();
        let archive = dir.path().join("native-history-v1.json");
        std::fs::write(&archive, b"old unreadable archive").unwrap();

        let mut coach = Coach::open(dir.path().to_owned());
        assert_eq!(coach.settings.language, "en");
        coach
            .apply_settings(coach.settings.clone(), "default", None)
            .unwrap();
        drop(coach);
        assert_eq!(std::fs::read(archive).unwrap(), b"old unreadable archive");
    }

    #[test]
    fn legacy_import_recovers_settings_independently_of_decision_records() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = tempfile::tempdir().unwrap();
        std::fs::write(
            legacy.path().join("config.json"),
            br#"{"sts2.coachLanguage":"en"}"#,
        )
        .unwrap();
        std::fs::write(legacy.path().join("spiresmith-rewards.json"), b"incomplete").unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.import_legacy(legacy.path()).unwrap();
        assert_eq!(coach.settings.language, "en");
        drop(coach);
        assert_eq!(Coach::open(dir.path().to_owned()).settings.language, "en");
        assert!(!dir.path().join("native-history-v1.json").exists());
    }

    #[test]
    fn legacy_import_migrates_native_spiresmith_settings_and_keys() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = tempfile::tempdir().unwrap();
        let mut old = Settings::default();
        old.language = "en".into();
        old.ai_enabled = true;
        std::fs::write(
            legacy.path().join(PREFS),
            serde_json::to_vec_pretty(&old).unwrap(),
        )
        .unwrap();
        let old_keys = legacy.path().join("spiresmith-keys");
        std::fs::create_dir_all(&old_keys).unwrap();
        let live_key_name = old.profile(&old.live_profile).unwrap().key_name().to_owned();
        std::fs::write(old_keys.join(format!("{live_key_name}.txt")), b"sk-old-profile-key").unwrap();
        std::fs::write(old_keys.join("spire-codex.txt"), b"sk-codex-old-key").unwrap();

        let mut coach = Coach::open(dir.path().to_owned());
        coach.import_legacy(legacy.path()).unwrap();

        assert_eq!(coach.settings.language, "en");
        assert!(coach.settings.ai_enabled);
        assert_eq!(
            settings::optional_key(dir.path(), coach.settings.profile(&coach.settings.live_profile).unwrap())
                .unwrap()
                .as_deref(),
            Some("sk-old-profile-key")
        );
        assert_eq!(
            settings::optional_codex_key(dir.path()).unwrap().as_deref(),
            Some("sk-codex-old-key")
        );
        assert!(dir.path().join("spirepilot-keys/spire-codex.txt").is_file());
    }

    fn spawn_mock(
        handler: impl Fn(&str, &str, &str, &str) -> (u16, &'static str, String) + Send + Sync + 'static,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handler = Arc::new(handler);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let h = handler.clone();
                thread::spawn(move || {
                    let mut stream = stream;
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut reader = BufReader::new(&stream);
                    let mut head = String::new();
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        if line.trim_end().is_empty() {
                            break;
                        }
                        head.push_str(&line);
                    }
                    let size = head
                        .lines()
                        .filter_map(|l| l.split_once(':'))
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                        .and_then(|(_, n)| n.trim().parse().ok())
                        .unwrap_or(0);
                    let mut bytes = vec![0; size];
                    if reader.read_exact(&mut bytes).is_err() {
                        return;
                    }
                    let body = String::from_utf8_lossy(&bytes);
                    let mut lines = head.lines();
                    let first = lines.next().unwrap_or("");
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let target = parts.next().unwrap_or("/");
                    let (status, extra_headers, resp_body) = h(method, target, &head, &body);
                    let reason = match status {
                        200 => "OK",
                        400 => "Bad Request",
                        401 => "Unauthorized",
                        429 => "Too Many Requests",
                        _ => "Error",
                    };
                    let reply = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra_headers}Connection: close\r\n\r\n{resp_body}",
                        resp_body.len()
                    );
                    let _ = stream.write_all(reply.as_bytes());
                });
            }
        });
        format!("http://127.0.0.1:{}/api", addr.port())
    }

    fn model_reply(pick: &str, target: &str, refs: &[&str]) -> Value {
        let ratings: Vec<_> = refs
            .iter()
            .map(|r| json!({"ref":r,"reason":"Comparison"}))
            .collect();
        json!({"pick":pick,"reason":"Model reasoning","target":target,"ratings":ratings,
            "bundle":[], "alternativeBundle":[]})
    }

    fn reward_reply(pick: &str, alternative: &str, refs: &[&str]) -> Value {
        let mut reply = model_reply(pick, "", refs);
        reply["alternative"] = json!(alternative);
        for rating in reply["ratings"].as_array_mut().unwrap() {
            rating["betterWhen"] = json!(format!("Condition for {}", s(rating, "ref")));
        }
        reply
    }

    #[test]
    fn reward_uses_the_current_deck_and_preserves_conditional_comparisons() {
        let options = json!([
            {"key":"offer","kind":"card","name":"Offer","description":"Draw when a trigger fires."},
            {"key":"pass","kind":"skip","name":"Skip"}
        ]);
        let base = spawn_mock(|_, _, _, raw| {
            let body: Value = serde_json::from_str(raw).unwrap();
            let input: Value = serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
            let game = &input["game"];
            let schema = &body["output_config"]["format"]["schema"];
            assert_eq!(
                schema["properties"]["alternative"]["enum"],
                json!(["offer", "pass", ""])
            );
            assert!(items(&schema["properties"]["ratings"]["items"], "required")
                .contains(&json!("betterWhen")));
            assert_eq!(
                items(game, "options")[0]["description"],
                "Draw when a trigger fires."
            );
            let has_trigger = !items(&game["run"], "deck").is_empty();
            let reply = if has_trigger {
                reward_reply("offer", "pass", &["pass", "offer"])
            } else {
                reward_reply("uncertain", "", &["pass", "offer"])
            };
            (200, "", anthropic_response(&reply))
        });
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((base, Duration::from_secs(2)));
        for (deck, expected) in [
            (json!([]), None),
            (
                json!([{"description":"Repeat the trigger."}]),
                Some("offer"),
            ),
        ] {
            let frame = decision::semantic(
                &json!({"screen":"reward","run":{"deck":deck},"options":options}),
            );
            let advice = remote::advise(
                &http,
                &Profile::default(),
                "mock",
                &frame,
                &Value::Null,
                true,
                &|| true,
            )
            .unwrap();
            assert_eq!(advice.choice.as_deref(), expected);
            let saved = serde_json::to_value(&advice).unwrap();
            assert_eq!(saved["insights"][0]["key"], "pass");
            assert_eq!(saved["insights"][0]["better_when"], "Condition for pass");
            assert_eq!(serde_json::from_value::<Advice>(saved).unwrap(), advice);
        }
    }

    #[test]
    fn map_advice_compares_full_routes_with_the_players_run() {
        let frame = json!({
            "screen":"map", "run":{"hp":32, "maxHp":70, "gold":115,
                "deck":[{"id":"DEFEND"}], "potions":[{"id":"BLOCK"}], "relics":[{"id":"ANCHOR"}]},
            "map":{"current":{"col":1,"row":2}, "nodes":[
                {"col":0,"row":3,"kind":"Monster","children":[[1,4]]},
                {"col":2,"row":3,"kind":"Monster","children":[[2,4]]},
                {"col":1,"row":4,"kind":"Shop","children":[[1,5]]},
                {"col":2,"row":4,"kind":"RestSite","children":[[1,5]]},
                {"col":1,"row":5,"kind":"Boss","children":[]}]},
            "options":[{"key":"0,3","col":0,"row":3,"name":"Monster"},
                       {"key":"2,3","col":2,"row":3,"name":"Monster"}]
        });
        let expected_run = frame["run"].clone();
        let base = spawn_mock(move |_, _, _, body| {
            let body: Value = serde_json::from_str(body).unwrap();
            let input: Value = serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
            assert_eq!(input["game"]["run"], expected_run);
            let nodes = &input["game"]["map"]["nodes"];
            assert_eq!(nodes["2,3"]["next"], json!(["2,4"]));
            assert_eq!(nodes["2,4"]["kind"], "RestSite");
            assert_eq!(nodes["1,5"]["next"], json!([]));
            let analysis = &input["game"]["map"]["analysis"];
            assert_eq!(analysis["2,3"]["beforeFirstRest"]["canReachRest"], true);
            assert_eq!(analysis["2,3"]["beforeFirstRest"]["minCombats"], 1);
            assert_eq!(analysis["0,3"]["beforeFirstRest"]["canReachRest"], false);
            assert_eq!(
                analysis["2,3"]["referencePaths"][0]["path"],
                json!(["2,3", "2,4", "1,5"])
            );
            let rating =
                &body["output_config"]["format"]["schema"]["properties"]["ratings"]["items"];
            assert!(rating["required"]
                .as_array()
                .unwrap()
                .contains(&json!("path")));
            let mut reply = model_reply("2,3", "", &["0,3", "2,3"]);
            reply["ratings"][0]["path"] = json!(["0,3", "1,4", "1,5"]);
            reply["ratings"][1]["path"] = json!(["2,3", "2,4", "1,5"]);
            (200, "", anthropic_response(&reply))
        });
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((base, Duration::from_secs(2)));
        let advice = remote::advise(
            &http,
            &Profile::default(),
            "mock",
            &decision::semantic(&frame),
            &Value::Null,
            false,
            &|| true,
        )
        .unwrap();
        assert_eq!(advice.choice.as_deref(), Some("2,3"));
        assert_eq!(advice.routes.len(), 2);
        let route = advice
            .routes
            .iter()
            .find(|r| r.option_key == "2,3")
            .unwrap();
        assert_eq!(route.nodes, [(2, 3), (2, 4), (1, 5)]);
        assert_eq!(route.name, "전투 → 휴식 → 보스");
    }

    #[test]
    fn combat_changes_never_schedule_automatic_inference() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.settings.ai_enabled = true;
        let mut frame = json!({"screen":"combat","run":{"turn":1,"energy":3},
            "options":[{"key":"a","kind":"card","enabled":true}]});
        for energy in [3, 2, 1] {
            frame["run"]["energy"] = json!(energy);
            coach.update(&frame);
            // Only encounter statistics are scheduled; the model waits for a request.
            assert!(coach.due.is_none() || coach.stats_only);
            assert!(!coach.live_pending);
        }
    }

    fn anthropic_response(reply: &Value) -> String {
        json!({"stop_reason":"end_turn","content":[{"type":"text","text":reply.to_string()}]})
            .to_string()
    }

    #[test]
    fn a_flagged_combat_prompt_is_retried_once_without_display_names() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = calls.clone();
        let base = spawn_mock(move |_, _, _, raw| {
            let body: Value = serde_json::from_str(raw).unwrap();
            let input: Value = serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
            if seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                assert_eq!(input["game"]["options"][0]["name"], "목 조르기");
                let flagged = json!({"error":{"message":"Invalid prompt: your prompt was flagged as potentially violating our usage policy."}});
                return (400, "", flagged.to_string());
            }
            let game = input["game"].to_string();
            assert!(!game.contains("목 조르기") && !game.contains("시체 민달팽이"));
            assert_eq!(input["game"]["options"][0]["ref"], "hand:1:STRANGLE");
            assert!(s(&body["system"][0], "text").contains("Display names were removed"));
            (200, "", anthropic_response(&json!({"line":"ok"})))
        });
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((base, Duration::from_secs(2)));
        let input = json!({"game":{"screen":"combat",
            "enemies":[{"id":"e:1","name":"시체 민달팽이","hp":20}],
            "options":[{"ref":"hand:1:STRANGLE","id":"STRANGLE","name":"목 조르기","description":"피해를 8 줍니다."}]}});
        let schema = json!({"type":"object","properties":{"line":{"type":"string"}},"required":["line"],"additionalProperties":false});
        let reply = remote::generate_combat(&http, &Profile::default(), "mock", "Coach.", &input, &schema, &|| true)
            .unwrap();
        assert_eq!(reply["line"], "ok");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    fn finish_live(coach: &mut Coach) {
        if let Some(due) = &mut coach.due {
            *due = Instant::now();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        coach.poll();
        while coach.live_pending {
            assert!(Instant::now() < deadline, "live worker did not finish");
            thread::sleep(Duration::from_millis(5));
            coach.poll();
        }
    }

    #[test]
    fn one_manual_request_covers_three_plays_and_no_passive_frame_calls_the_model() {
        use super::combat::tests::{frame, play, reply};
        let calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let base = spawn_mock(move |_, path, _, body| {
            assert_eq!(path, "/api/model");
            count.fetch_add(1, Ordering::SeqCst);
            let body: Value = serde_json::from_str(body).unwrap();
            let input: Value = serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
            assert_eq!(items(&input["game"], "options").len(), 4);
            assert!(input["game"]["combatTurn"].is_null());
            (200, "", anthropic_response(&reply()))
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.queue = worker(coach.rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
            (remote::Codex::with_base_url(base), Ok(http))
        });
        let profile = coach.settings.profile(&coach.settings.live_profile).unwrap().clone();
        settings::write_key(&coach.dir, &profile, "test-key").unwrap();
        coach.settings.ai_enabled = true;
        coach.settings.combat_auto_mode = AutoMode::Manual;
        let mut f = frame();
        f["combatTurn"]["playerTurn"] = json!(false);
        coach.update(&f);
        coach.request_combat();
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::Idle);
        f["combatTurn"]["playerTurn"] = json!(true);
        coach.update(&f);
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::CombatReady);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        coach.request_combat();
        coach.request_combat();
        finish_live(&mut coach);
        for (key, target) in [("hand:a", ""), ("hand:c", "slug:2"), ("hand:b", "slug:1")] {
            let advice = coach.advice.as_ref().expect("current plan");
            assert_eq!(advice.choice.as_deref(), Some(key));
            assert_eq!(advice.combat_target().unwrap_or(""), target);
            coach.request_combat();
            play(&mut f, key, target);
            coach.update(&f);
            finish_live(&mut coach);
        }
        assert!(coach.advice.is_none());
        f["inCombat"] = json!(true);
        f["screen"] = json!("selection");
        coach.update(&f);
        finish_live(&mut coach);
        assert!(coach.advice.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn only_current_model_replies_become_live_advice() {
        let calls = Arc::new(AtomicU64::new(0));
        let stats_calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let stats_count = stats_calls.clone();
        let base = spawn_mock(move |_, path, _, body| {
            if path != "/api/model" {
                stats_count.fetch_add(1, Ordering::SeqCst);
                return (429, "Retry-After: 60\r\n", "{}".into());
            }
            let body: Value = serde_json::from_str(body).unwrap();
            let data: Value = serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
            let legal = items(&data["game"], "options");
            assert_eq!(legal.len(), 1);
            assert_eq!(legal[0]["ref"], "strike");
            let call = count.fetch_add(1, Ordering::SeqCst);
            let reply = match call {
                0 => reward_reply("strike", "", &["strike"]),
                1 => reward_reply("uncertain", "", &["strike"]),
                _ => return (401, "", "{}".into()),
            };
            (200, "", anthropic_response(&reply))
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.queue = worker(coach.rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
            (remote::Codex::with_base_url(base), Ok(http))
        });
        let mut frame = json!({"screen":"reward", "run":{"character":"IRONCLAD","energy":1},
            "enemies":[{"id":"enemy:2","name":"Slug"}],
            "options":[{"id":"strike","kind":"card","cost":1,"target":"AnyEnemy","targets":["enemy:2"]},
                       {"id":"expensive","kind":"card","cost":3,"enabled":false}]});
        coach.update(&frame);
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::NeedsSetup);
        coach.settings.ai_enabled = true;
        coach.refresh();
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::NeedsSetup);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        // Without a usable AI profile the scene still fetches public statistics, never the model.
        let public_only = stats_calls.load(Ordering::SeqCst);
        assert!(public_only > 0);
        let profile = coach
            .settings
            .profile(&coach.settings.live_profile)
            .unwrap()
            .clone();
        settings::write_key(&coach.dir, &profile, "mock-key").unwrap();
        coach.set_offline(true);
        finish_live(&mut coach);
        assert!(coach.advice.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(stats_calls.load(Ordering::SeqCst), public_only);

        coach.set_offline(false);
        assert_eq!(coach.live_state, LiveState::Waiting);
        finish_live(&mut coach);
        let accepted = coach.advice.clone().unwrap();
        assert_eq!(accepted.choice.as_deref(), Some("strike"));
        let old_rev = coach.rev.load(Ordering::Acquire);
        frame["turn"] = json!(2);
        coach.update(&frame);
        coach.handle(Event::Live(old_rev, Ok(accepted.clone())));
        assert!(coach.advice.is_none());
        finish_live(&mut coach);
        let abstention = coach.advice.as_ref().unwrap();
        assert!(abstention.choice.is_none());
        assert_eq!(abstention.detail, "Model reasoning");
        frame["turn"] = json!(3);
        coach.update(&frame);
        finish_live(&mut coach);
        assert!(matches!(&coach.live_state, LiveState::Failed(e) if e == "HTTP 401"));
        // A failed model keeps only the statistics preview, never a stale pick.
        assert!(coach.advice.as_ref().is_none_or(|a| a.choice.is_none() && a.detail.is_empty()));
        let old_rev = coach.rev.load(Ordering::Acquire);
        let mut disabled = coach.settings.clone();
        disabled.ai_enabled = false;
        coach.apply_settings(disabled, &profile.id, None).unwrap();
        coach.handle(Event::Live(old_rev, Ok(accepted)));
        finish_live(&mut coach);
        assert!(coach.advice.as_ref().is_none_or(|a| a.choice.is_none() && a.detail.is_empty()));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn model_validation_rejects_invalid_targets_bundles_and_incomplete_replies() {
        let combat = json!({"screen":"combat","run":{"energy":2},"options":[
            {"id":"attack","target":"AnyEnemy","targets":["enemy:1"]}]});
        let shop = json!({"screen":"shop","run":{"gold":10},"options":[
            {"id":"a","kind":"card","cost":8},{"id":"b","kind":"card","cost":8}]});
        let mut over_budget = model_reply("a", "", &["a", "b"]);
        let reward = json!({"screen":"reward","options":[{"id":"a"},{"id":"b"}]});
        let mut missing_condition = reward_reply("a", "b", &["a", "b"]);
        missing_condition["ratings"][0]["betterWhen"] = json!("   ");
        over_budget["bundle"] = json!(["a", "b"]);
        let mut incomplete = model_reply("uncertain", "", &["attack"]);
        incomplete.as_object_mut().unwrap().remove("bundle");
        for (frame, reply, expected) in [
            (
                &combat,
                json!({"steps":[{"ref":"attack","target":"enemy:2"}],"reason":"attack"}),
                "Target no longer available",
            ),
            (&shop, incomplete, "Invalid model advice format"),
            (&shop, over_budget, "Invalid purchase budget"),
            (&reward, reward_reply("a", "a", &["a","b"]), "Invalid reward alternative"),
            (&reward, reward_reply("uncertain", "b", &["a","b"]), "Invalid reward alternative"),
            (&reward, reward_reply("a", "b", &["a"]), "Missing option comparison"),
            (&reward, missing_condition, "Invalid reward condition"),
        ] {
            let base = spawn_mock(move |_, _, _, _| (200, "", anthropic_response(&reply)));
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((base, Duration::from_secs(2)));
            let result = remote::advise(
                &http,
                &Profile::default(),
                "mock",
                frame,
                &Value::Null,
                true,
                &|| true,
            );
            assert_eq!(result.unwrap_err(), expected);
        }
        let base = spawn_mock(|_, _, _, _| {
            thread::sleep(Duration::from_millis(300));
            (200, "", "{}".into())
        });
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((base, Duration::from_millis(50)));
        assert_eq!(
            remote::advise(
                &http,
                &Profile::default(),
                "mock",
                &combat,
                &Value::Null,
                true,
                &|| true
            )
            .unwrap_err(),
            "Request timed out"
        );
    }

    fn reward_frame(version: &str) -> Value {
        json!({
            "protocol": 1,
            "gameVersion": version,
            "session": "live-test",
            "connected": true,
            "screen": "reward",
            "run": {
                "character": "IRONCLAD",
                "players": 1,
                "floor": 4,
                "act": 1,
                "hp": 75,
                "maxHp": 80,
                "gold": 134,
                "deck": [
                    {"id": "STRIKE_IRONCLAD", "modelId": "STRIKE_IRONCLAD", "kind": "card", "name": "타격", "rarity": "Basic"},
                    {"id": "DARK_EMBRACE", "modelId": "DARK_EMBRACE", "kind": "card", "name": "어둠의 포옹", "rarity": "Rare"}
                ],
                "relics": [
                    {"id": "BURNING_BLOOD", "modelId": "BURNING_BLOOD", "kind": "relic", "name": "불타는 혈액"}
                ],
                "potions": []
            },
            "options": [
                {"id": "BODY_SLAM", "modelId": "BODY_SLAM", "kind": "card", "name": "몸통 박치기", "enabled": true, "cost": 1, "key": "reward:0:BODY_SLAM"},
                {"id": "ASHEN_STRIKE", "modelId": "ASHEN_STRIKE", "kind": "card", "name": "잿빛 타격", "enabled": true, "cost": 1, "key": "reward:1:ASHEN_STRIKE"},
                {"id": "IRON_WAVE", "modelId": "IRON_WAVE", "kind": "card", "name": "철의 파동", "enabled": true, "cost": 1, "key": "reward:2:IRON_WAVE"},
                {"id": "SKIP", "kind": "skip", "name": "넘기기", "enabled": true, "key": "reward:3:SKIP"}
            ],
            "enemies": [],
            "map": {},
            "seq": 1
        })
    }

    #[test]
    fn reward_combines_pick_coach_draft_advice_and_metrics_with_key_header() {
        let saw_key = Arc::new(AtomicBool::new(false));
        let saw_deck_field = Arc::new(AtomicBool::new(false));
        let model_calls = Arc::new(AtomicU64::new(0));
        let calls = model_calls.clone();
        let sk = saw_key.clone();
        let sd = saw_deck_field.clone();
        let base = spawn_mock(move |method, target, head, body| {
            if target == "/api/model" {
                calls.fetch_add(1, Ordering::SeqCst);
                let refs = [
                    "reward:3:SKIP",
                    "reward:1:ASHEN_STRIKE",
                    "reward:0:BODY_SLAM",
                    "reward:2:IRON_WAVE",
                ];
                return (
                    200,
                    "",
                    anthropic_response(&reward_reply("uncertain", "", &refs)),
                );
            }
            if head
                .to_ascii_lowercase()
                .contains("x-api-key: scx_live_test_key")
            {
                sk.store(true, Ordering::SeqCst);
            }
            if target.starts_with("/api/guides?search=IRONCLAD") {
                return (200, "", json!([
                    {"slug":"deck-guide","title":"Guide","summary":"Deck interactions","updated":null,"date":"2026-04-02"},
                    {"slug":"unrelated","title":"Other","summary":"Unrelated guide"}
                ]).to_string());
            }
            if target.starts_with("/api/guides/deck-guide") {
                return (200, "", json!({"content":"Unrelated text.\nAn option is [[Ashen Strike]].\nPair [[Ashen Strike]] with [[Dark Embrace]]."}).to_string());
            }
            if target.starts_with("/api/guides/unrelated") {
                return (200, "", json!({"content":"Another deck altogether."}).to_string());
            }
            if target.starts_with("/api/runs/metrics/cards") {
                return (
                    200,
                    "",
                    json!({
                        "entity_type": "cards",
                        "bracket": "solo:v0.111.1",
                        "character": "IRONCLAD",
                        "data_through": "2026-12-02",
                        "rows": [
                            {"id":"BODY_SLAM","upgraded":false,"score":69,"tier":"B","elo":1417.9,"win_rate":29.5,"pick_rate":11.7,"pick_rate_by_act":[10.9,11.1,15.9],"lift":-5.4,"picks":928,"offered":8186},
                            {"id":"ASHEN_STRIKE","upgraded":false,"score":74,"tier":"A","elo":1510.0,"win_rate":36.2,"pick_rate":18.4,"pick_rate_by_act":[18.0,19.1,17.5],"lift":2.3,"lift_n":1100,"picks":1120,"offered":6200},
                            {"id":"IRON_WAVE","upgraded":false,"score":47,"tier":"D","elo":1433.2,"win_rate":22.4,"pick_rate":13.8,"pick_rate_by_act":[15.4,13.1,8.7],"lift":-8.5,"picks":1139,"offered":8577}
                        ]
                    })
                    .to_string(),
                );
            }
            if target.starts_with("/api/runs/scores/cards") {
                return (
                    200,
                    "",
                    json!({
                        "SKIP": {"elo": 1666.6, "pick_rate": 30.2, "offered": 10000, "off_act": [5000, 3000, 2000], "pick_act": [1100, 900, 700]}
                    })
                    .to_string(),
                );
            }
            if target.starts_with("/api/runs/pick-coach") {
                return (
                    200,
                    "",
                    json!({
                        "available": true,
                        "character": "IRONCLAD",
                        "target": {"name": "소멸 아이언클래드", "similarity": 86.0},
                        "offers": [
                            {"id":"ASHEN_STRIKE","coach_score":14.5,"winner_support":42.0,"commitment_delta":3.2,"take_score":0.42,"take_base":0.20},
                            {"id":"BODY_SLAM","coach_score":6.0,"winner_support":15.0,"commitment_delta":-1.0,"take_score":0.14,"take_base":0.14},
                            {"id":"IRON_WAVE","coach_score":2.1,"winner_support":5.0,"commitment_delta":-2.1,"take_score":0.13,"take_base":0.13}
                        ]
                    })
                    .to_string(),
                );
            }
            if method == "POST" && target == "/api/draft-advice" {
                let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
                if parsed["deck"].is_array() && parsed["offered"].is_array() {
                    sd.store(true, Ordering::SeqCst);
                }
                return (
                    200,
                    "",
                    json!({
                        "ranked": [
                            {"id":"ASHEN_STRIKE","score":0.8236,"base":0.2038,"reasons":[{"from":"cards:DARK_EMBRACE","lift":1.92,"winrate":0.4495}]},
                            {"id":"BODY_SLAM","score":0.138,"base":0.138,"reasons":[]},
                            {"id":"IRON_WAVE","score":0.136,"base":0.136,"reasons":[]}
                        ]
                    })
                    .to_string(),
                );
            }
            (404, "", "{}".into())
        });

        let mut http = remote::client().unwrap();
        http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
        let mut codex = remote::Codex::with_base_url(base);
        codex.set_api_key(Some("scx_live_test_key".into()));
        let frame = decision::semantic(&reward_frame("v0.111.1"));
        let stats = codex.data(&http, &frame, true, false, || true);
        assert!(saw_key.load(Ordering::SeqCst));
        assert!(saw_deck_field.load(Ordering::SeqCst));
        assert_eq!(items(&stats, "guideOpinions").len(), 1);
        let guide = &stats["guideOpinions"][0];
        assert_eq!(guide["date"], "2026-04-02");
        assert_eq!(guide["excerpts"][0], "Pair [[Ashen Strike]] with [[Dark Embrace]].");
        let card = &stats["reward:1:ASHEN_STRIKE"];
        assert_eq!(stats["cardTiers"]["reward:1:ASHEN_STRIKE"][0]["grade"], "A");
        assert_eq!(card["winPct"], 36.2);
        assert_eq!(card["coachScore"], 14.5);
        assert!(items(card, "drivers")
            .iter()
            .any(|d| d.as_str().is_some_and(|text| text.contains("어둠의 포옹"))));
        assert_eq!(stats["reward:3:SKIP"]["count"], 5000);
        let advice = remote::advise(
            &http,
            &Profile::default(),
            "mock",
            &frame,
            &stats,
            false,
            &|| true,
        )
        .unwrap();
        assert_eq!(model_calls.load(Ordering::SeqCst), 1);
        assert!(advice.choice.is_none());
        let ash = advice
            .insights
            .iter()
            .find(|i| i.key == "reward:1:ASHEN_STRIKE")
            .unwrap();
        assert_eq!((ash.lift, ash.pick_or_buy_rate), (Some(2.3), Some(18.0)));
        assert_eq!(ash.tier_label(false).as_deref(), Some("티어 A"));
        assert_eq!(
            (ash.sample, ash.taken, ash.rate_act, ash.lift_sample),
            (Some(6200), Some(1120), Some(1), Some(1100))
        );
        let skip = advice
            .insights
            .iter()
            .find(|i| i.key == "reward:3:SKIP")
            .unwrap();
        assert_eq!(
            (skip.sample, skip.taken, skip.rate_act, skip.lift),
            (Some(5000), Some(1100), Some(1), None)
        );
        assert!(skip.tier_label(false).is_none());
        assert_eq!(stats["_meta"]["widened"], false);
        assert_eq!(stats["_meta"]["appliedScope"], "solo:v0.111.1");
        assert!(s(&stats["_meta"], "archetype").contains("소멸 아이언클래드"));
    }

    #[test]
    fn card_tiers_follow_cards_across_screens_and_keep_purchase_and_patch_samples_separate() {
        let reads = Arc::new(AtomicU64::new(0));
        let patch_reads = reads.clone();
        let base = spawn_mock(move |_, path, _, body| {
            if path.starts_with("/api/runs/metrics/cards?") {
                assert!(path.contains("character=IRONCLAD"));
                let exact = path.contains("2p%3Av1.2.3");
                let scope = if exact { "2p:v1.2.3" } else { "2p" };
                return (200, "", json!({"character":"IRONCLAD","bracket":scope,"rows":[
                    {"id":"GOOD","offered":100,"tier":"A"},
                    {"id":"GOOD","upgraded":true,"offered":2,"tier":"F"},
                    {"id":"STABLE","offered":if exact {99} else {200},"tier":if exact {"F"} else {"B"}},
                    {"id":"CHANGED","offered":if exact {24} else {300},"tier":"S"}
                ]}).to_string());
            }
            if path.starts_with("/api/changelogs/1.2.3") {
                patch_reads.fetch_add(1, Ordering::SeqCst);
                return (200, "", json!({"game_version":"1.2.3","categories":[
                    {"id":"cards","added":[],"removed":[],"changed":[{"id":"CHANGED","changes":[{"field":"cost"}]}]}
                ]}).to_string());
            }
            if path.starts_with("/api/runs/metrics/shops") {
                return (200, "", json!({"rows":[{"entity_type":"cards","id":"STABLE","seen":416,"bought":48,"buy_rate":11.5}]}).to_string());
            }
            if path == "/api/model" {
                let request: Value = serde_json::from_str(body).unwrap();
                let data: Value =
                    serde_json::from_str(s(&request["messages"][0], "content")).unwrap();
                let refs: Vec<_> = items(&data["game"], "options")
                    .iter()
                    .map(decision::key)
                    .collect();
                assert!(data["publicData"]["cardTiers"].is_object());
                assert!(s(&request, "system").contains("lower-tier card"));
                let reply = if data["game"]["screen"] == "reward" {
                    reward_reply("uncertain", "", &refs)
                } else {
                    model_reply("uncertain", "", &refs)
                };
                return (200, "", anthropic_response(&reply));
            }
            (404, "", "{}".into())
        });
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
        let mut codex = remote::Codex::with_base_url(base);
        let cards = json!([{"id":"GOOD","kind":"card","upgrade":1,"name":"Good+"},
            {"id":"STABLE","kind":"card","name":"Stable"},{"id":"CHANGED","kind":"card","name":"Changed"}]);
        for screen in ["reward", "shop", "selection", "upgrade", "event", "ancient"] {
            let nested = matches!(screen, "event" | "ancient" | "reward");
            let mut options = if nested {
                json!([{"id":"offer","kind":if screen == "reward" {"bundle"} else {"event"},"cards":cards}])
            } else {
                cards.clone()
            };
            if screen == "shop" {
                options[0]["cost"] = json!(75);
                options[1]["cost"] = json!(30);
            }
            let frame = decision::semantic(&json!({"gameVersion":"v1.2.3","screen":screen,
                "run":{"character":"IRONCLAD","playerCount":2,"gold":50},"options":options}));
            let stats = codex.data(&http, &frame, false, true, || true);
            let advice = remote::advise(
                &http,
                &Profile::default(),
                "mock",
                &frame,
                &stats,
                true,
                &|| true,
            )
            .unwrap();
            assert!(advice.choice.is_none());
            let tiers: Vec<_> = advice.insights.iter().flat_map(|i| &i.card_tiers).collect();
            assert_eq!(tiers.len(), 3);
            let by_id = |id: &str| *tiers.iter().find(|t| t.id == id).unwrap();
            assert_eq!(by_id("GOOD").grade.as_deref(), Some("A"));
            assert!(by_id("GOOD").base_card);
            assert_eq!(by_id("STABLE").grade.as_deref(), Some("B"));
            assert_eq!(by_id("STABLE").name.is_some(), nested);
            assert!(by_id("STABLE")
                .detail(true)
                .contains("Across patches · 2p · 200 offers"));
            assert_eq!(by_id("CHANGED").grade, None);
            assert!(by_id("CHANGED")
                .detail(false)
                .contains("패치 변경 후 표본 부족"));
            if screen == "shop" {
                let shelf = advice.insights.iter().find(|i| i.id == "STABLE").unwrap();
                assert_eq!(
                    (shelf.pick_or_buy_rate, shelf.sample),
                    (Some(11.5), Some(416))
                );
                assert!(!advice.options.iter().any(|(n, _)| n == "Good+"));
            }
        }
        assert_eq!(reads.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn reward_widens_scope_and_reports_fallback_when_patch_sample_is_insufficient() {
        let base = spawn_mock(|_, target, _, _| {
            if target.contains("solo%3Av0.999.0") || target.contains("solo:v0.999.0") {
                return (400, "", "{\"detail\":\"unknown bracket\"}".into());
            }
            if target.starts_with("/api/runs/metrics/cards") {
                return (
                    200,
                    "",
                    json!({
                        "bracket": "solo",
                        "character": "IRONCLAD",
                        "data_through": "2026-12-02",
                        "rows": [
                            {"id":"BODY_SLAM","upgraded":false,"score":69,"tier":"B","win_rate":30.2,"pick_rate":10.9,"offered":50000,"picks":5000},
                            {"id":"ASHEN_STRIKE","upgraded":false,"score":85,"tier":"S","win_rate":41.0,"pick_rate":24.0,"offered":40000,"picks":8000},
                            {"id":"IRON_WAVE","upgraded":false,"score":33,"tier":"F","win_rate":22.0,"pick_rate":11.6,"offered":50000,"picks":6000}
                        ]
                    })
                    .to_string(),
                );
            }
            (404, "", "{}".into())
        });

        let http = remote::client().unwrap();
        let mut codex = remote::Codex::with_base_url(base);
        let frame = decision::semantic(&reward_frame("v0.999.0"));
        let stats = codex.data(&http, &frame, false, false, || true);
        assert_eq!(stats["_meta"]["widened"], true);
        assert_eq!(stats["_meta"]["requestedScope"], "solo:v0.999.0");
        assert_eq!(stats["_meta"]["appliedScope"], "solo");
        assert!(stats["cardTiers"]["reward:1:ASHEN_STRIKE"][0]["grade"].is_null());
        assert_eq!(stats["cardTiers"]["reward:1:ASHEN_STRIKE"][0]["basis"], "patchUnverified");
    }

    #[test]
    fn neow_relic_offers_use_relic_pick_samples_instead_of_event_shares() {
        let base = spawn_mock(|_, target, _, body| {
            if target == "/api/model" {
                let body: Value = serde_json::from_str(body).unwrap();
                let input: Value =
                    serde_json::from_str(s(&body["messages"][0], "content")).unwrap();
                let refs: Vec<_> = items(&input["game"], "options")
                    .iter()
                    .map(|o| s(o, "ref"))
                    .collect();
                return (
                    200,
                    "",
                    anthropic_response(&model_reply("uncertain", "", &refs)),
                );
            }
            if target.starts_with("/api/runs/metrics/relics")
                && target.contains("character=IRONCLAD")
            {
                let patch = target.contains("v0.111.1");
                let rows: Vec<_> = [("GOLDEN_PEARL", 4, 2, -4.7), ("WINGED_BOOTS", 4, 1, -5.6),
                    ("LARGE_CAPSULE", 6, 3, -1.5)].into_iter().map(|(id, offered, picked, lift)| {
                    json!({"id":id, "offered":if patch {0} else {offered}, "picked":if patch {0} else {picked},
                        "pick_rate":(!patch).then_some(100.0 * picked as f64 / offered as f64),
                        "picks":1200,"lift_n":1150,"win_rate":19.0,"lift":if patch {-11.2} else {lift}})
                }).collect();
                return (
                    200,
                    "",
                    json!({"bracket":if patch {"solo:v0.111.1"} else {"solo"},
                    "character":"IRONCLAD","entity_type":"relics","rows":rows})
                    .to_string(),
                );
            }
            (200, "", json!({"rows":[]}).to_string())
        });
        let options: Vec<_> = ["GOLDEN_PEARL","WINGED_BOOTS","LARGE_CAPSULE"].into_iter()
            .map(|id| json!({"id":format!("NEOW.pages.INITIAL.options.{id}"),"kind":"event","modelId":id}))
            .collect();
        let frame = decision::semantic(
            &json!({"screen":"ancient","eventId":"NEOW","gameVersion":"v0.111.1",
            "run":{"character":"IRONCLAD","players":1}, "options":options}),
        );
        let mut http = remote::client().unwrap();
        http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
        let mut codex = remote::Codex::with_base_url(base);
        let stats = codex.data(&http, &frame, false, false, || true);
        let advice = remote::advise(
            &http,
            &Profile::default(),
            "mock",
            &frame,
            &stats,
            false,
            &|| true,
        )
        .unwrap();
        for (id, rate, offered, taken, lift) in [
            ("GOLDEN_PEARL", 50.0, 4, 2, -4.7),
            ("WINGED_BOOTS", 25.0, 4, 1, -5.6),
            ("LARGE_CAPSULE", 50.0, 6, 3, -1.5),
        ] {
            let opt = &stats[format!("NEOW.pages.INITIAL.options.{id}")];
            assert_eq!(opt["rate"], rate, "{id}");
            assert_eq!(opt["count"], offered);
            assert_eq!(opt["picks"], taken);
            assert_eq!(opt["lift"], lift);
            assert_eq!(opt["liftSample"], 1150);
            assert_eq!(opt["freeRelicOffer"], true);
            assert_eq!(opt["scope"], "solo");
            let insight = advice.insights.iter().find(|i| i.id == id).unwrap();
            assert!(insight.free_relic_offer);
            assert_eq!(insight.pick_or_buy_rate, Some(rate));
            assert_eq!(
                (insight.taken, insight.sample),
                (Some(taken), Some(offered))
            );
        }
        assert_eq!(stats["_meta"]["widened"], true);
    }

    #[test]
    fn map_reward_and_deck_screens_carry_preview_statistics() {
        let base = spawn_mock(move |_, target, _, _| {
            let body = if target.starts_with("/api/runs/encounter-stats") {
                json!({"encounters":[
                    {"encounter_id":"E1","room_type":"elite","total":100,"fatal":10,"avg_damage":20.0},
                    {"encounter_id":"E2","room_type":"elite","total":300,"fatal":10,"avg_damage":10.0},
                    {"encounter_id":"M1","room_type":"monster","total":1000,"fatal":5,"avg_damage":6.0},
                    {"encounter_id":"OTHER_BOSS","room_type":"boss","total":500,"fatal":250,"avg_damage":40.0}]})
            } else if target.starts_with("/api/runs/metrics/relics") {
                json!({"rows":[{"id":"ANCHOR","win_rate":33.0,"lift":1.5,"lift_n":900}]})
            } else if target.starts_with("/api/runs/metrics/potions") {
                json!({"rows":[{"id":"FIRE_POTION","lift":2.0,"lift_n":900},{"id":"BLOCK_POTION","lift":-1.0,"lift_n":900},
                    {"id":"SWIFT_POTION","win_rate":30.0,"lift":0.5,"lift_n":900}]})
            } else if target.starts_with("/api/runs/metrics/cards") {
                json!({"rows":[{"id":"STRIKE","lift":-4.0,"lift_n":500},{"id":"DEFEND","lift":-2.0,"lift_n":500},
                    {"id":"CINDER","lift":3.0,"lift_n":500}]})
            } else if target.starts_with("/api/runs/deck-advisor") {
                json!({"available":true,"items":[{"id":"CINDER","name":"잿불","support":41.0}]})
            } else {
                return (404, "", "{}".into());
            };
            (200, "", body.to_string())
        });
        let http = remote::client().unwrap();
        let mut codex = remote::Codex::with_base_url(base);
        let deck = json!([{"id":"STRIKE","name":"타격"},{"id":"DEFEND","name":"수비"},{"id":"CINDER","name":"잿불"}]);
        let run = json!({"character":"IRONCLAD","act":1,"bossId":"THE_BOSS","deck":deck,"relics":[],
            "potionCapacity":2,"potions":[{"id":"FIRE_POTION","name":"화염"},{"id":"BLOCK_POTION","name":"방어"}]});

        // Map nodes pool their room type in this act; other bosses stay out of the boss pool.
        let map = json!({"screen":"map","run":run,"options":[
            {"key":"0,1","mapKind":"Elite"},{"key":"1,1","mapKind":"Monster"},{"key":"2,1","mapKind":"RestSite"}]});
        let stats = codex.data(&http, &map, false, false, || true);
        assert_eq!(stats["0,1"]["fatalPct"], 5.0);
        assert_eq!(stats["0,1"]["avgDamage"], 12.5);
        assert_eq!(stats["0,1"]["count"], 400);
        assert_eq!(stats["actRoomStats"]["elite"]["avgDamage"], 12.5);
        assert_eq!(stats["actRoomStats"]["monster"]["avgDamage"], 6.0);
        assert!(stats["actRoomStats"]["boss"].is_null());
        assert!(stats["_meta"]["encounterRisks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str().unwrap_or("").starts_with("[전투] M1")));
        assert!(stats["2,1"].is_null());
        let early = remote::preview(&map, &stats, false).unwrap();
        assert_eq!(early.insights.len(), 2);
        assert_eq!(early.meta.unwrap().deck_suggestions, ["잿불 (41%)"]);

        // Claimed reward relics and potions are always taken, so they carry no win-rate preview.
        let reward = json!({"screen":"reward","run":run,"options":[
            {"key":"reward:0:ANCHOR","id":"ANCHOR","kind":"relic","info":true},
            {"key":"reward:1:SWIFT_POTION","id":"SWIFT_POTION","kind":"potion","info":true}]});
        let stats = codex.data(&http, &reward, false, false, || true);
        assert!(stats["reward:0:ANCHOR"].is_null());
        assert!(stats["reward:1:SWIFT_POTION"].is_null());
        assert!(remote::preview(&reward, &stats, false).is_none());
        assert!(!decision::legal(&reward["options"][0], &run, "reward"));

        // Removal points at the deck's weakest cards; upgrades show each card's win delta.
        let shop = json!({"screen":"shop","run":run,"options":[{"key":"REMOVE","id":"REMOVE","kind":"remove"}]});
        let stats = codex.data(&http, &shop, false, false, || true);
        assert_eq!(stats["REMOVE"]["hint"], "제거 후보 타격, 수비");
        let upgrade = json!({"screen":"upgrade","run":run,"options":[{"key":"upgrade:0:CINDER","id":"CINDER","kind":"card"}]});
        let stats = codex.data(&http, &upgrade, false, false, || true);
        assert_eq!(stats["upgrade:0:CINDER"]["lift"], 3.0);
    }

    #[test]
    fn shop_event_rest_and_combat_connect_to_codex_endpoints() {
        let saw_plural_pairings = Arc::new(AtomicBool::new(false));
        let sp = saw_plural_pairings.clone();
        let base = spawn_mock(move |_, target, _, _| {
            if target.starts_with("/api/runs/metrics/shops") {
                return (
                    200,
                    "",
                    json!({"bracket":"solo","rows":[{"entity_type":"cards","id":"POMMEL_STRIKE","seen":56470,"bought":1381,"buy_rate":2.4,"win_rate":39.4,"lift":-0.8}]}).to_string(),
                );
            }
            if target.starts_with("/api/runs/deck-advisor") {
                return (
                    200,
                    "",
                    json!({"available":true,"items":[{"id":"POMMEL_STRIKE","etype":"cards","support":48.7,"name":"폼멜 타격"}]}).to_string(),
                );
            }
            if target.starts_with("/api/pairings/cards/CINDER") {
                sp.store(true, Ordering::SeqCst);
                return (
                    200,
                    "",
                    json!({"partners":{"cards":[{"id":"POMMEL_STRIKE","npmi":0.22,"winrate":0.41}],"relics":[]}}).to_string(),
                );
            }
            if target.starts_with("/api/runs/metrics/events") {
                return (
                    200,
                    "",
                    json!({"bracket":"solo:v0.111.1","rows":[
                        {"event":"SPIRALING_WHIRLPOOL","option":"OBSERVE","chosen":79282,"share":64.5,"win_rate":25.2,"lift":-0.5},
                        {"event":"SPIRALING_WHIRLPOOL","option":"DRINK","chosen":43694,"share":35.5,"win_rate":18.0,"lift":-7.1}
                    ]}).to_string(),
                );
            }
            if target.starts_with("/api/runs/metrics/campfires") {
                return (
                    200,
                    "",
                    json!({"bracket":"solo:v0.111.1","rows":[
                        {"choice":"HEAL","chosen":3991541,"share":45.4,"win_rate":29.3,"lift":-10.2,"low_hp_share":68.1},
                        {"choice":"SMITH","chosen":4500000,"share":53.0,"win_rate":41.2,"lift":2.1,"low_hp_share":18.0}
                    ]}).to_string(),
                );
            }
            if target.starts_with("/api/runs/encounter-stats") {
                return (
                    200,
                    "",
                    json!({"encounters":[{"encounter_id":"SLUDGE_SPINNER_WEAK","act":1,"room_type":"monster","total":1000,"fatal":20,"avg_damage":7.5,"avg_turns":3.5,"characters":[{"character":"IRONCLAD","total":500,"fatal":10,"avg_damage":8.4,"avg_turns":4.0}]}]}).to_string(),
                );
            }
            (404, "", "{}".into())
        });

        let http = remote::client().unwrap();
        let mut codex = remote::Codex::with_base_url(base);

        // Shop
        let shop = decision::semantic(&json!({
            "protocol":1,"gameVersion":"v0.111.1","session":"s","screen":"shop",
            "run":{"character":"IRONCLAD","players":1,"act":1,"hp":75,"maxHp":80,"gold":134,"deck":[{"id":"CINDER","modelId":"CINDER","name":"잿불","rarity":"Common"}],"relics":[],"potions":[]},
            "options":[
                {"id":"POMMEL_STRIKE","modelId":"POMMEL_STRIKE","kind":"card","name":"폼멜 타격","cost":26,"energyCost":1,"onSale":true,"enabled":true,"key":"shop:0:POMMEL_STRIKE"},
                {"id":"LEAVE","kind":"leave","name":"나가기","enabled":true,"key":"LEAVE"}
            ]
        }));
        let shop_stats = codex.data(&http, &shop, false, false, || true);
        assert_eq!(shop_stats["shop:0:POMMEL_STRIKE"]["lift"], -0.8);
        assert!(saw_plural_pairings.load(Ordering::SeqCst));
        assert!(!items(&shop_stats["_meta"], "deckSuggestions").is_empty());

        // Event
        let event = decision::semantic(&json!({
            "protocol":1,"gameVersion":"v0.111.1","session":"s","screen":"event","eventId":"SPIRALING_WHIRLPOOL",
            "run":{"character":"IRONCLAD","players":1,"act":1,"hp":78,"maxHp":80,"gold":117,"deck":[],"relics":[],"potions":[]},
            "options":[
                {"id":"SPIRALING_WHIRLPOOL.pages.INITIAL.options.OBSERVE","key":"SPIRALING_WHIRLPOOL.pages.INITIAL.options.OBSERVE","kind":"event","name":"관찰한다","description":"관찰한다\n인챈트","enabled":true},
                {"id":"SPIRALING_WHIRLPOOL.pages.INITIAL.options.DRINK","key":"SPIRALING_WHIRLPOOL.pages.INITIAL.options.DRINK","kind":"event","name":"마신다","description":"마신다\n체력을 26 회복합니다.","enabled":true}
            ]
        }));
        let ev_stats = codex.data(&http, &event, false, false, || true);
        assert_eq!(
            ev_stats["SPIRALING_WHIRLPOOL.pages.INITIAL.options.DRINK"]["lift"],
            -7.1
        );
        assert!(ev_stats["SPIRALING_WHIRLPOOL.pages.INITIAL.options.OBSERVE"]["rate"].is_number());

        // Rest
        let rest = decision::semantic(&json!({
            "protocol":1,"gameVersion":"v0.111.1","session":"s","screen":"rest",
            "run":{"character":"IRONCLAD","players":1,"act":1,"hp":65,"maxHp":80,"gold":79,"deck":[],"relics":[],"potions":[]},
            "options":[
                {"id":"HEAL","key":"HEAL","kind":"rest","name":"휴식","heal":24,"enabled":true},
                {"id":"SMITH","key":"SMITH","kind":"rest","name":"재련","enabled":true}
            ]
        }));
        let rest_stats = codex.data(&http, &rest, false, false, || true);
        assert_eq!(rest_stats["HEAL"]["lift"], -10.2);
        assert_eq!(rest_stats["HEAL"]["count"], 3991541);

        // Combat encounter danger
        let combat = decision::semantic(&json!({
            "protocol":1,"gameVersion":"v0.111.1","session":"s","screen":"combat",
            "run":{"character":"IRONCLAD","players":1,"act":1,"hp":80,"maxHp":80,"energy":3,"block":0,"encounterId":"SLUDGE_SPINNER_WEAK","deck":[],"relics":[],"potions":[]},
            "options":[{"id":"STRIKE_IRONCLAD","modelId":"STRIKE_IRONCLAD","kind":"card","name":"타격","cost":1,"damage":6,"target":"AnyEnemy","targets":["SLUDGE_SPINNER:1"],"enabled":true,"playable":true,"key":"hand:0:STRIKE_IRONCLAD"}],
            "enemies":[{"id":"SLUDGE_SPINNER:1","modelId":"SLUDGE_SPINNER","name":"오물팽이","hp":39,"maxHp":39,"hittable":true,"damage":8,"hits":1,"intent":"Attack"}]
        }));
        let combat_stats = codex.data(&http, &combat, false, false, || true);
        // The panel shows the encounter's danger before any plan is requested.
        let early = remote::preview(&combat, &combat_stats, false).unwrap();
        assert!(early.detail.contains("SLUDGE_SPINNER_WEAK"), "{}", early.detail);
        assert!(early.choice.is_none() && early.combat_plan.is_none());
        assert!(items(&combat_stats["_meta"], "encounterRisks")
            .iter()
            .any(|v| v
                .as_str()
                .is_some_and(|s| s.contains("SLUDGE_SPINNER_WEAK"))));
    }

    #[test]
    fn public_data_reports_rate_limit_and_cancels_stale_requests() {
        let base = spawn_mock(|_, target, _, _| {
            if target.starts_with("/api/runs/metrics/cards") {
                return (429, "Retry-After: 45\r\n", "{\"detail\":\"rate limit\"}".into());
            }
            (429, "Retry-After: 45\r\n", "{}".into())
        });
        let http = remote::client().unwrap();
        let mut codex = remote::Codex::with_base_url(base);
        let frame = decision::semantic(&reward_frame("v0.111.1"));
        let stats = codex.data(&http, &frame, false, false, || true);
        assert!(s(&stats["_meta"], "statusNote").contains("45s"));

        // Stale request: active() returns false while server sleeps
        let slow_base = spawn_mock(|_, _, _, _| {
            thread::sleep(Duration::from_millis(250));
            (200, "", "{\"rows\":[]}".into())
        });
        let mut slow_codex = remote::Codex::with_base_url(slow_base);
        let active_flag = Arc::new(AtomicBool::new(true));
        let flag_clone = active_flag.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(40));
            flag_clone.store(false, Ordering::SeqCst);
        });
        let cancelled = slow_codex.data(&http, &frame, false, false, || {
            active_flag.load(Ordering::SeqCst)
        });
        assert!(cancelled["reward:0:BODY_SLAM"].is_null());
    }

    #[test]
    fn codex_key_lifecycle_and_connection_test_distinguish_errors() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(settings::optional_codex_key(dir.path()).unwrap(), None);
        settings::write_codex_key(dir.path(), "sk-codex-first_key_1234").unwrap();
        assert_eq!(
            settings::optional_codex_key(dir.path()).unwrap().as_deref(),
            Some("sk-codex-first_key_1234")
        );
        assert!(dir.path().join("spirepilot-keys/spire-codex.txt").is_file());
        settings::write_codex_key(dir.path(), "sk-codex-second_key_5678").unwrap();
        assert_eq!(
            settings::optional_codex_key(dir.path()).unwrap().as_deref(),
            Some("sk-codex-second_key_5678")
        );
        settings::write_codex_key(dir.path(), "").unwrap();
        assert!(!dir.path().join("spirepilot-keys/spire-codex.txt").exists());

        let base = spawn_mock(|_, target, head, _| {
            if target != "/api/runs/versions" {
                return (403, "", "Forbidden".into());
            }
            if head
                .to_ascii_lowercase()
                .contains("x-api-key: sk-codex-bad_key")
            {
                return (401, "", "{\"detail\":\"invalid key\"}".into());
            }
            if head
                .to_ascii_lowercase()
                .contains("x-api-key: sk-codex-rl_key")
            {
                return (
                    429,
                    "Retry-After: 12\r\n",
                    "{\"detail\":\"rate limited\"}".into(),
                );
            }
            if head
                .to_ascii_lowercase()
                .contains("x-api-key: sk-codex-wrong_body")
            {
                return (200, "", "{\"error\":\"unavailable\"}".into());
            }
            let headers = if head
                .to_ascii_lowercase()
                .contains("x-api-key: sk-codex-unknown_key")
            {
                "X-RateLimit-Remaining: 59\r\n"
            } else {
                ""
            };
            (200, headers, "{\"versions\":[\"v0.111.1\"]}".into())
        });
        let http = remote::client().unwrap();
        let ok_pub = remote::test_codex_at(&http, &base, None, false).unwrap();
        assert!(ok_pub.contains("공개 API"));
        let ok_key =
            remote::test_codex_at(&http, &base, Some("sk-codex-unknown_key"), false).unwrap();
        assert!(ok_key.contains("59"));
        assert!(ok_key.contains("키 유효성 미확인"));
        let no_quota =
            remote::test_codex_at(&http, &base, Some("sk-codex-no_quota"), true).unwrap();
        assert!(no_quota.contains("key validity unconfirmed"));
        assert!(remote::test_codex_at(&http, &base, Some("sk-codex-wrong_body"), false).is_err());
        let bad_key =
            remote::test_codex_at(&http, &base, Some("sk-codex-bad_key"), false).unwrap_err();
        assert!(bad_key.contains("거부"));
        let rl_key =
            remote::test_codex_at(&http, &base, Some("sk-codex-rl_key"), false).unwrap_err();
        assert!(rl_key.contains("12s"));
    }

    #[test]
    fn codex_draft_save_and_delete_keep_results_with_the_tested_key() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.set_offline(true);
        coach
            .save_codex_key_and_test(" sk-codex-saved-test ")
            .unwrap();
        assert!(matches!(
            coach.codex_connection,
            CodexConnection::Finished(Err(_))
        ));
        assert!(coach.save_codex_key_and_test("other-provider-key").is_err());
        assert_eq!(
            coach.codex_request_key("  ").unwrap().as_deref(),
            Some("sk-codex-saved-test")
        );
        assert_eq!(
            coach
                .codex_request_key(" sk-codex-draft-test ")
                .unwrap()
                .as_deref(),
            Some("sk-codex-draft-test")
        );
        assert!(coach.codex_request_key("sk-codex-").is_err());
        assert!(coach.codex_request_key("sk-codex-invalid key").is_err());

        let version = coach.codex_test_version;
        coach.codex_connection = CodexConnection::Checking;
        coach.status = "AI profile result".into();
        coach.handle(Event::CodexTest(version, Ok("Current result".into())));
        assert_eq!(
            coach.codex_connection,
            CodexConnection::Finished(Ok("Current result".into()))
        );
        assert_eq!(coach.status, "AI profile result");

        coach.remove_codex_key().unwrap();
        coach.handle(Event::CodexTest(version, Err("Obsolete result".into())));
        assert_eq!(coach.codex_connection, CodexConnection::Idle);
        assert_eq!(coach.codex_request_key("").unwrap(), None);
        coach.set_offline(false);
        coach.test_codex_connection("other-provider-key");
        assert!(matches!(
            coach.codex_connection,
            CodexConnection::Finished(Err(_))
        ));
        assert!(!coach.busy());
    }

    #[test]
    #[ignore = "contacts the live Spire Codex public API"]
    fn live_codex_connection_with_public_and_saved_key() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.settings.language = "en".into();
        coach.test_codex_connection("");
        let event = coach.rx.recv_timeout(Duration::from_secs(10)).unwrap();
        coach.handle(event);
        assert!(
            matches!(&coach.codex_connection, CodexConnection::Finished(Ok(m)) if m.contains("public API connected")),
            "{:?}",
            coach.codex_connection
        );

        coach
            .save_codex_key_and_test("sk-codex-spirepilot-diagnostic-placeholder-never-use")
            .unwrap();
        assert_eq!(coach.codex_connection, CodexConnection::Checking);
        let event = coach.rx.recv_timeout(Duration::from_secs(10)).unwrap();
        coach.handle(event);
        match coach.codex_connection {
            CodexConnection::Finished(Ok(ref msg)) => {
                assert!(msg.contains("key validity unconfirmed"))
            }
            CodexConnection::Finished(Err(ref msg)) => {
                assert!(msg.contains("denied access"), "{msg}")
            }
            ref state => panic!("Expected a completed request, got {state:?}"),
        }
    }

    #[test]
    fn claimed_rewards_proceed_and_single_choice_screens_skip_ai() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        let profile = coach
            .settings
            .profile(&coach.settings.live_profile)
            .unwrap()
            .clone();
        settings::write_key(&coach.dir, &profile, "mock-key").unwrap();
        coach.settings.ai_enabled = true;

        // 1. NRewardsScreen claimed relic/potion (`info: true`) must not schedule AI or stats.
        let claimed = json!({"protocol":1,"session":"s","screen":"reward","hudProtocol":2,"hudRevision":1,
            "run":{"character":"IRONCLAD","gold":50},"options":[
                {"key":"reward:0:ANCHOR","id":"ANCHOR","kind":"relic","info":true,"enabled":true},
                {"key":"reward:1:POT","id":"POT","kind":"potion","info":true,"enabled":true}]});
        coach.update(&claimed);
        assert_eq!(coach.live_state, LiveState::Idle);
        assert!(coach.due.is_none());

        // 2. Event screen with only a Proceed button must not request AI.
        let proceed = json!({"protocol":1,"session":"s","screen":"event","hudProtocol":2,"hudRevision":2,
            "run":{"character":"IRONCLAD"},"options":[
                {"key":"PROCEED","id":"PROCEED","kind":"event","proceed":true,"enabled":true}]});
        coach.update(&proceed);
        assert_eq!(coach.live_state, LiveState::Idle);

        // 3. Shop where nothing is affordable (only LEAVE legal) must not request AI.
        let broke_shop = json!({"protocol":1,"session":"s","screen":"shop","hudProtocol":2,"hudRevision":3,
            "run":{"character":"IRONCLAD","gold":10},"options":[
                {"key":"shop:0:CARD","id":"CARD","kind":"card","cost":50,"enabled":false},
                {"key":"LEAVE","id":"LEAVE","kind":"leave","enabled":true}]});
        coach.update(&broke_shop);
        assert_eq!(coach.live_state, LiveState::Idle);
        assert!(coach.stats_only);

        // 4. Forced 1-option map node must not request AI.
        let single_map = json!({"protocol":1,"session":"s","screen":"map","hudProtocol":2,"hudRevision":4,
            "run":{"character":"IRONCLAD"},"options":[
                {"key":"2,14","id":"2,14","kind":"map","mapKind":"Boss","col":2,"row":14,"enabled":true}]});
        coach.update(&single_map);
        assert_eq!(coach.live_state, LiveState::Idle);
        assert!(coach.stats_only);
    }

    #[test]
    fn reopening_same_decision_and_display_settings_hit_cache_without_ai_calls() {
        let calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let base = spawn_mock(move |_, path, _, body| {
            if path != "/api/model" {
                return (200, "", "{\"rows\":[]}".into());
            }
            count.fetch_add(1, Ordering::SeqCst);
            let req: Value = serde_json::from_str(body).unwrap();
            let data: Value = serde_json::from_str(s(&req["messages"][0], "content")).unwrap();
            let refs: Vec<_> = items(&data["game"], "options").iter().map(decision::key).collect();
            (200, "", anthropic_response(&reward_reply(refs[0], refs[1], &refs)))
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.queue = worker(coach.rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
            (remote::Codex::with_base_url(base), Ok(http))
        });
        let profile = coach.settings.profile(&coach.settings.live_profile).unwrap().clone();
        settings::write_key(&coach.dir, &profile, "mock-key").unwrap();
        coach.settings.ai_enabled = true;

        let mut frame = json!({"protocol":1,"session":"s","screen":"reward","hudProtocol":2,"hudRevision":10,
            "run":{"character":"IRONCLAD","gold":50},"options":[
                {"key":"reward:0:A","id":"A","kind":"card","name":"Card A","enabled":true},
                {"key":"reward:1:B","id":"B","kind":"card","name":"Card B","enabled":true}]});
        coach.update(&frame);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(coach.advice.as_ref().and_then(|a| a.choice.as_deref()), Some("reward:0:A"));

        // Changing display-only settings must not re-call AI.
        let mut display = coach.settings.clone();
        display.font_size = 18.0;
        display.position = "top-right".into();
        coach.apply_settings(display, &profile.id, None).unwrap();
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Peeking at Deck (`idle`) and returning (`hudRevision` bumped) must hit cache with 0 AI calls.
        coach.update(&json!({"protocol":1,"session":"s","screen":"idle","run":{},"options":[]}));
        assert!(coach.advice.is_none());
        frame["hudRevision"] = json!(11);
        coach.update(&frame);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(coach.advice.as_ref().and_then(|a| a.choice.as_deref()), Some("reward:0:A"));
    }

    #[test]
    fn shop_bundle_tracking_advances_after_purchase_without_extra_ai_call() {
        let calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let base = spawn_mock(move |_, path, _, _| {
            if path != "/api/model" {
                return (200, "", "{\"rows\":[]}".into());
            }
            count.fetch_add(1, Ordering::SeqCst);
            let reply = json!({
                "pick": "shop:0:A",
                "reason": "Buy A and B together.",
                "target": "",
                "ratings": [
                    {"ref": "shop:0:A", "reason": "Core card"},
                    {"ref": "shop:1:B", "reason": "Great relic"},
                    {"ref": "LEAVE", "reason": "Keep gold"}
                ],
                "bundle": ["shop:0:A", "shop:1:B"],
                "alternativeBundle": []
            });
            (200, "", anthropic_response(&reply))
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.queue = worker(coach.rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
            (remote::Codex::with_base_url(base), Ok(http))
        });
        let profile = coach.settings.profile(&coach.settings.live_profile).unwrap().clone();
        settings::write_key(&coach.dir, &profile, "mock-key").unwrap();
        coach.settings.ai_enabled = true;

        let shop1 = json!({"protocol":1,"session":"s","screen":"shop","hudProtocol":2,"hudRevision":1,
            "run":{"character":"IRONCLAD","gold":200},"options":[
                {"key":"shop:0:A","id":"A","modelId":"A","kind":"card","name":"Card A","cost":60,"enabled":true},
                {"key":"shop:1:B","id":"B","modelId":"B","kind":"relic","name":"Relic B","cost":120,"enabled":true},
                {"key":"LEAVE","id":"LEAVE","kind":"leave","name":"Leave","enabled":true}]});
        coach.update(&shop1);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(coach.advice.as_ref().and_then(|a| a.choice.as_deref()), Some("shop:0:A"));

        // Player buys A (60G); B shifts to index 0 (`shop:0:B`). Tracking must advance to B with 0 AI calls.
        let shop2 = json!({"protocol":1,"session":"s","screen":"shop","hudProtocol":2,"hudRevision":2,
            "run":{"character":"IRONCLAD","gold":140},"options":[
                {"key":"shop:0:B","id":"B","modelId":"B","kind":"relic","name":"Relic B","cost":120,"enabled":true},
                {"key":"LEAVE","id":"LEAVE","kind":"leave","name":"Leave","enabled":true}]});
        coach.update(&shop2);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(coach.advice.as_ref().and_then(|a| a.choice.as_deref()), Some("shop:0:B"));
        assert_eq!(coach.advice.as_ref().unwrap().purchases[0].remaining, 20);
    }

    #[test]
    fn stun_after_a_kill_invalidates_the_remaining_defend_but_normal_progress_keeps_it() {
        let mut f = combat::tests::frame();
        f["options"][0]["block"] = json!(3);
        f["options"][1]["damage"] = json!(6);
        f["enemies"] = json!([
            {"id":"slug:1","name":"Slug","hp":20,"damage":6,"hits":1},
            {"id":"slug:2","name":"Slug","hp":6,"damage":4,"hits":1}
        ]);
        let reply = json!({"headline":"Guard","summary":"Guard against the survivor","cardGuides":[],
            "openingSteps":[{"ref":"hand:b","target":"slug:2","why":"Finish"},
                            {"ref":"hand:a","target":"","why":"Prevent damage"}]});
        let (plan, _) = combat::parse(&f, reply).unwrap();
        let advice = Advice {
            combat_plan: Some(plan),
            ..Default::default()
        };
        let anchor = BriefingAnchor::start(&f, &advice).unwrap();
        let strategy = strategy::StrategyTracker::default();
        combat::tests::play(&mut f, "hand:b", "slug:2");
        f["enemies"].as_array_mut().unwrap().pop();
        let progress = anchor.reconciled(&f, false, &strategy);
        assert_eq!(progress.choice.as_deref(), Some("hand:a"));
        assert_eq!(
            progress
                .combat_plan
                .unwrap()
                .outcome
                .unwrap()
                .expected_kills,
            0
        );
        f["enemies"][0]["damage"] = json!(0);
        f["enemies"][0]["intent"] = json!("Stun");
        let live = anchor.reconciled(&f, false, &strategy);
        assert!(live.choice.is_none());
        assert!(live.combat_plan.unwrap().outcome.is_none());
    }

    #[test]
    fn losing_the_selected_guides_target_rechecks_even_with_a_playable_backup() {
        let mut frame = combat::tests::frame();
        let reply = json!({"headline":"Focus fire","summary":"Attack the priority target",
            "cardGuides":[{"ref":"hand:b","target":"slug:1","role":"core","priority":1},
                          {"ref":"hand:a","role":"defend","priority":2}]});
        let (plan, _) = combat::parse(&frame, reply).unwrap();
        let advice = Advice { combat_plan: Some(plan), ..Default::default() };
        let anchor = BriefingAnchor::start(&frame, &advice).unwrap();
        let strategy = strategy::StrategyTracker::default();
        assert_eq!(anchor.reconciled(&frame, false, &strategy).choice.as_deref(), Some("hand:b"));

        frame["enemies"].as_array_mut().unwrap().remove(0);
        let live = anchor.reconciled(&frame, false, &strategy);
        assert!(live.choice.is_none());
        assert!(live.combat_plan.unwrap().briefing.unwrap().needs_reassessment);
    }

    #[test]
    fn late_briefing_rechecks_its_request_board_and_spends_at_most_one_refresh() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.settings.ai_enabled = true;
        coach.settings.auto_strategy = false;
        coach.settings.auto_turn_budget = 1;
        let profile = coach
            .settings
            .profile(&coach.settings.live_profile)
            .unwrap()
            .clone();
        settings::write_key(&coach.dir, &profile, "mock-key").unwrap();
        let mut request = combat::tests::frame();
        request["options"][0]["block"] = json!(3);
        request["enemies"][0]["hp"] = json!(20);
        request["enemies"][0]["damage"] = json!(6);
        let reply = json!({"headline":"Guard","summary":"Prevent incoming damage",
            "cardGuides":[], "openingSteps":[{"ref":"hand:a","target":"","why":"Block"}]});
        let (plan, _) = combat::parse(&request, reply).unwrap();
        let old_advice = Advice {
            combat_plan: Some(plan),
            ..Default::default()
        };
        coach.pending_combat_frame = Some(request.clone());
        request["enemies"][0]["damage"] = json!(0);
        request["enemies"][0]["intent"] = json!("Stun");
        coach.current = Some(request.clone());
        let rev = coach.scene_revision();
        coach.handle(Event::Live(rev, Ok(old_advice)));
        assert!(coach.advice.as_ref().unwrap().choice.is_none());
        assert_eq!(coach.live_state, LiveState::Waiting);
        assert!(coach.due.is_some());
        assert!(!coach.claim_turn_budget());
        // The fresh model may still choose the same card for a different reason.
        let fresh = json!({"headline":"Guard","summary":"Preserve block with the current effect",
            "openingSteps":[{"ref":"hand:a","target":"","why":"Retain block"}]});
        let (plan, _) = combat::parse(&request, fresh).unwrap();
        coach.due = None;
        coach.pending_combat_frame = Some(request);
        coach.handle(Event::Live(
            rev,
            Ok(Advice {
                combat_plan: Some(plan),
                ..Default::default()
            }),
        ));
        assert_eq!(
            coach.advice.as_ref().unwrap().choice.as_deref(),
            Some("hand:a")
        );
        assert_eq!(coach.live_state, LiveState::Idle);
        assert!(coach.due.is_none());
    }

    #[test]
    fn combat_briefing_survives_multiplayer_ally_plays_and_supports_reanalyze_and_cancel() {
        use super::combat::tests::frame;
        let calls = Arc::new(AtomicU64::new(0));
        let last_focus = Arc::new(Mutex::new(String::new()));
        let count = calls.clone();
        let focus_seen = last_focus.clone();
        let base = spawn_mock(move |_, path, _, body| {
            if path != "/api/model" {
                return (200, "", "{\"encounters\":[]}".into());
            }
            let n = count.fetch_add(1, Ordering::SeqCst);
            let req: Value = serde_json::from_str(body).unwrap();
            let payload: Value = serde_json::from_str(s(&req["messages"][0], "content")).unwrap();
            *focus_seen.lock().unwrap() = s(&payload, "focus").to_owned();
            if n == 2 {
                // Slow 3rd call so we can test explicit cancel!
                thread::sleep(Duration::from_millis(250));
            }
            let reply = json!({
                "headline": format!("브리핑 #{n}"),
                "planStyle": if s(&payload, "focus") == "defensive" { "defensive" } else { "coop" },
                "summary": "아군 행동과 무관하게 유지되는 전략 브리핑입니다.",
                "priorityTarget": "slug:2",
                "targetReason": "위협 우선 차단",
                "cardGuides": [
                    {"ref": "hand:a", "role": "defend", "priority": 1, "target": "", "note": "방어 확보"},
                    {"ref": "hand:c", "role": "core", "priority": 2, "target": "slug:2", "note": "목표 집중"},
                    {"ref": "hand:b", "role": "optional", "priority": 3, "target": "slug:1", "note": "남은 에너지"}
                ],
                "contingencies": ["아군이 슬러그 #2 처치 시 #1로 전환"],
                "coopNote": "아군 1명이 공격 카드 보유",
                "openingSteps": [{"ref": "hand:a", "target": "", "why": "선 방어"}]
            });
            (200, "", anthropic_response(&reply))
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.queue = worker(coach.rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{base}/model"), Duration::from_secs(2)));
            (remote::Codex::with_base_url(base), Ok(http))
        });
        let profile = coach.settings.profile(&coach.settings.live_profile).unwrap().clone();
        settings::write_key(&coach.dir, &profile, "mock-key").unwrap();
        coach.settings.ai_enabled = true;
        coach.settings.combat_auto_mode = AutoMode::Manual;

        let mut f = frame();
        f["allies"] = json!([
            {"id":"p:me","name":"Me","hp":60,"isSelf":true,"ready":false},
            {"id":"p:ally","name":"Ally","hp":55,"isSelf":false,"energy":3,"ready":false,"hand":[{"id":"BASH","name":"강타"}]}
        ]);
        coach.update(&f);
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::CombatReady);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        // Request briefing with coop focus. While waiting, ally plays a card and damages enemy!
        coach.request_combat_with_focus(Some("coop"), false);
        coach.poll();
        assert_eq!(coach.live_state, LiveState::Waiting);
        f["combatTurn"]["allyPlays"] = json!(1);
        f["allies"][1]["energy"] = json!(2);
        f["enemies"][1]["hp"] = json!(12);
        coach.update(&f);
        // MUST NOT cancel the in-flight request!
        assert_eq!(coach.live_state, LiveState::Waiting);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(last_focus.lock().unwrap().as_str(), "coop");
        assert_eq!(
            coach.advice.as_ref().unwrap().combat_plan.as_ref().unwrap().briefing.as_ref().unwrap().headline,
            "브리핑 #0"
        );

        // Ally plays another card and kills slug:2! Briefing MUST survive with 0 extra AI calls!
        f["combatTurn"]["allyPlays"] = json!(2);
        f["allies"][1]["ready"] = json!(true);
        f["enemies"].as_array_mut().unwrap().retain(|e| e["id"] != "slug:2");
        coach.update(&f);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let b = coach.advice.as_ref().unwrap().combat_plan.as_ref().unwrap().briefing.as_ref().unwrap();
        assert_eq!(b.headline, "브리핑 #0");
        assert!(b.priority_target.is_empty());
        assert!(b.stale_hint.is_some());

        // Force re-analyze with defensive focus!
        coach.request_combat_with_focus(Some("defensive"), true);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(last_focus.lock().unwrap().as_str(), "defensive");
        assert_eq!(
            coach.advice.as_ref().unwrap().combat_plan.as_ref().unwrap().briefing.as_ref().unwrap().headline,
            "브리핑 #1"
        );

        // Start a 3rd re-analyze and explicitly cancel it — previous briefing #1 is restored cleanly!
        coach.request_combat_with_focus(Some("aggressive"), true);
        coach.poll();
        assert_eq!(coach.live_state, LiveState::Waiting);
        coach.cancel_combat();
        assert_eq!(coach.live_state, LiveState::Idle);
        assert_eq!(
            coach.advice.as_ref().unwrap().combat_plan.as_ref().unwrap().briefing.as_ref().unwrap().headline,
            "브리핑 #1"
        );

        // With auto-continue on, draws re-analyze until the turn's automatic budget runs out; later draws just mark the briefing stale.
        thread::sleep(Duration::from_millis(300));
        coach.settings.combat_auto_continue = true;
        coach.settings.auto_turn_budget = 1;
        let before = calls.load(Ordering::SeqCst);
        f["combatTurn"]["interruptions"] = json!(1);
        coach.update(&f);
        assert_eq!(coach.live_state, LiveState::Waiting);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), before + 1);
        f["combatTurn"]["interruptions"] = json!(2);
        coach.update(&f);
        assert_ne!(coach.live_state, LiveState::Waiting);
        assert_eq!(calls.load(Ordering::SeqCst), before + 1);
    }

    #[test]
    fn map_route_persists_across_peeks_choke_points_and_provides_0ms_local_preview() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.settings.ai_enabled = false; // NeedsSetup mode

        let nodes = json!([
            {"col":1,"row":0,"kind":"Monster","children":[[1,1]]},
            {"col":1,"row":1,"kind":"RestSite","children":[[1,2]]},
            {"col":1,"row":2,"kind":"Shop","children":[[2,3]]},
            {"col":4,"row":0,"kind":"Elite","children":[[4,1]]},
            {"col":4,"row":1,"kind":"Elite","children":[[2,3]]},
            {"col":2,"row":3,"kind":"Boss","children":[]}
        ]);

        // 1. Even without AI (NeedsSetup), opening the map produces instant 0ms local routes!
        let floor0 = json!({
            "protocol":1,"session":"s1","screen":"map","hudProtocol":2,"hudRevision":1,
            "run":{"character":"IRONCLAD","act":1,"hp":30,"maxHp":80,"gold":120},
            "map":{"nodes":nodes},
            "options":[
                {"key":"1,0","id":"1,0","kind":"map","mapKind":"Monster","col":1,"row":0,"enabled":true},
                {"key":"4,0","id":"4,0","kind":"map","mapKind":"Elite","col":4,"row":0,"enabled":true}
            ]
        });
        coach.update(&floor0);
        assert_eq!(coach.live_state, LiveState::NeedsSetup);
        assert_eq!(coach.advice.as_ref().unwrap().routes.len(), 2);

        // 2. Simulate an AI-selected act route stored in map_tracking.
        let ai_advice = Advice {
            title: "지도".into(),
            detail: "Take left branch to rest and shop.".into(),
            source: "mock".into(),
            choice: Some("1,0".into()),
            routes: vec![Route {
                option_key: "1,0".into(),
                name: "전투 → 휴식 → 상점 → 보스".into(),
                nodes: vec![(1, 0), (1, 1), (1, 2), (2, 3)],
                stats: RouteStats::default(),
            }],
            ..Default::default()
        };
        coach.map_tracking = MapTracking::from_advice(&decision::semantic(&floor0), &ai_advice);

        // 3. Enter combat (non-map screen), then peek at the map (options: [], current: 1,0).
        let combat = json!({"protocol":1,"session":"s1","screen":"combat","hudProtocol":2,"hudRevision":2,
            "run":{"character":"IRONCLAD","act":1,"hp":25,"maxHp":80,"turn":1},"options":[]});
        coach.update(&combat);
        let peek = json!({
            "protocol":1,"session":"s1","screen":"map","hudProtocol":2,"hudRevision":3,
            "run":{"character":"IRONCLAD","act":1,"hp":25,"maxHp":80},
            "map":{"current":{"col":1,"row":0},"nodes":nodes},
            "options":[]
        });
        coach.update(&peek);
        let peek_route = coach.advice.as_ref().unwrap().recommended_route().unwrap();
        assert_eq!(peek_route.nodes, vec![(1, 1), (1, 2), (2, 3)]);

        // 4. Advance to single-exit choke point (1,1): tracked route continues with 0 AI calls!
        let choke = json!({
            "protocol":1,"session":"s1","screen":"map","hudProtocol":2,"hudRevision":4,
            "run":{"character":"IRONCLAD","act":1,"hp":25,"maxHp":80},
            "map":{"current":{"col":1,"row":0},"nodes":nodes},
            "options":[{"key":"1,1","id":"1,1","kind":"map","mapKind":"RestSite","col":1,"row":1,"enabled":true}]
        });
        coach.update(&choke);
        assert_eq!(coach.live_state, LiveState::Idle);
        let choke_route = coach.advice.as_ref().unwrap().recommended_route().unwrap();
        assert_eq!(choke_route.option_key, "1,1");
        assert_eq!(choke_route.nodes, vec![(1, 1), (1, 2), (2, 3)]);
    }

    /// Coach whose turn and strategy workers talk to `base`; profiles "fast" (realtime) and "deep"
    /// (analysis) share one stored Anthropic key.
    fn two_role_coach(dir: &Path, base: String) -> Coach {
        let mut coach = Coach::open(dir.to_owned());
        let turn_base = base.clone();
        coach.queue = worker(coach.rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{turn_base}/model"), Duration::from_secs(5)));
            (remote::Codex::with_base_url(turn_base), Ok(http))
        });
        coach.strategy_queue = strategy_worker(coach.strategy_rev.clone(), coach.tx.clone(), move || {
            let mut http = remote::client().unwrap();
            http.mock_provider = Some((format!("{base}/strategy"), Duration::from_secs(5)));
            Ok(http)
        });
        settings::write_provider_key(&coach.dir, "anthropic", "shared-key").unwrap();
        let mut deep = Profile::default();
        deep.id = "deep".into();
        deep.model = "claude-opus-5-5".into();
        coach.settings.profiles.push(deep);
        coach.settings.analysis_profile = "deep".into();
        coach.settings.ai_enabled = true;
        coach
    }

    fn wait_for(coach: &mut Coach, done: impl Fn(&Coach) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done(coach) {
            assert!(Instant::now() < deadline, "condition not reached");
            thread::sleep(Duration::from_millis(5));
            coach.poll();
        }
    }

    #[test]
    fn slow_strategy_never_delays_turn_briefings_and_steers_later_ones() {
        use super::combat::tests::frame;
        let briefs = Arc::new(Mutex::new(Vec::<Value>::new()));
        let seen = briefs.clone();
        let base = spawn_mock(move |_, path, _, body| {
            let req: Value = serde_json::from_str(body).unwrap_or_default();
            let payload: Value =
                serde_json::from_str(s(&req["messages"][0], "content")).unwrap_or_default();
            match path {
                "/api/strategy" => {
                    thread::sleep(Duration::from_millis(800));
                    let plan = json!({"winCondition":"Kill slug 2 first","targetOrder":["slug:2","slug:1"],
                        "threats":[],"potionPolicy":"","hpBudget":-1,"holdCards":[]});
                    (200, "", anthropic_response(&plan))
                }
                "/api/model" => {
                    let target = items(&payload["game"], "enemies").last().unwrap()["id"].clone();
                    seen.lock().unwrap().push(payload);
                    let reply = json!({"headline":"Focus the living target","planStyle":"coop","summary":"Focus the slug the strategy names.",
                        "priorityTarget":target,"targetReason":"","contingencies":[],"coopNote":"",
                        "cardGuides":[{"ref":"hand:c","role":"core","priority":1,"target":target,"note":""}],
                        "openingSteps":[]});
                    (200, "", anthropic_response(&reply))
                }
                _ => (200, "", "{}".into()),
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = two_role_coach(dir.path(), base);
        let mut f = frame();
        f["allies"] = json!([
            {"id":"p:me","isSelf":true,"hp":60,"ready":false},
            {"id":"p:ally","isSelf":false,"hp":50,"ready":false}
        ]);
        f["enemies"][0]["intent"] = json!("Attack");
        f["enemies"][0]["hp"] = json!(30);

        coach.update(&f);
        assert_eq!(coach.live_state, LiveState::Waiting, "automatic mode briefs the turn unasked");
        assert!(coach.strategy_pending());
        assert_eq!(coach.combat_focus, "coop", "teammates make co-op the default focus");
        finish_live(&mut coach);
        assert!(coach.strategy_pending(), "the turn briefing arrived while strategy was still planning");
        assert!(briefs.lock().unwrap()[0]["strategy"].is_null());

        wait_for(&mut coach, |c| !c.strategy_pending());
        let briefing = |c: &Coach| c.advice.as_ref().unwrap().combat_plan.as_ref().unwrap().briefing.clone().unwrap();
        assert!(briefing(&coach).contingencies[0].contains("Kill slug 2 first"));

        // The strategy retargets immediately. The only recommended attack lost its target, so queue one re-brief.
        f["enemies"].as_array_mut().unwrap().retain(|e| e["id"] != "slug:2");
        coach.update(&f);
        assert_eq!(briefing(&coach).priority_target, "slug:1");
        assert!(coach.advice.as_ref().unwrap().choice.is_none());
        assert_eq!(coach.live_state, LiveState::Waiting);

        // A sharp rise in incoming damage queues one re-brief after the board settles;
        // further ally plays push it back, and it fires at once when every teammate is done.
        f["enemies"][0]["damage"] = json!(20);
        f["enemies"][0]["hits"] = json!(1);
        coach.update(&f);
        assert_eq!(coach.live_state, LiveState::Waiting);
        let settle = coach.due.unwrap();
        f["combatTurn"]["allyPlays"] = json!(1);
        coach.update(&f);
        assert!(coach.due.unwrap() >= settle);
        f["allies"][1]["ready"] = json!(true);
        coach.update(&f);
        assert!(coach.due.unwrap() <= Instant::now());
        finish_live(&mut coach);
        let briefs = briefs.lock().unwrap();
        assert_eq!(briefs.len(), 2);
        assert_eq!(briefs[1]["strategy"]["targetOrder"], json!(["slug:2", "slug:1"]));
    }

    #[test]
    fn off_mode_makes_no_model_calls_in_combat() {
        use super::combat::tests::frame;
        let calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let base = spawn_mock(move |_, path, _, _| {
            if path == "/api/model" || path == "/api/strategy" {
                count.fetch_add(1, Ordering::SeqCst);
            }
            (200, "", "{}".into())
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = two_role_coach(dir.path(), base);
        coach.settings.combat_auto_mode = AutoMode::Off;
        coach.update(&frame());
        coach.request_combat_with_focus(None, true);
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::Idle);
        assert!(!coach.strategy_pending());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn non_combat_decisions_follow_the_analysis_route() {
        let models = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = models.clone();
        let base = spawn_mock(move |_, path, _, body| {
            if path == "/api/model" {
                let req: Value = serde_json::from_str(body).unwrap_or_default();
                seen.lock().unwrap().push(s(&req, "model").to_owned());
            }
            (200, "", "{}".into())
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = two_role_coach(dir.path(), base);
        coach.update(&reward_frame("v1"));
        finish_live(&mut coach);
        coach.settings.decisions_use_analysis = true;
        coach.clear();
        coach.update(&reward_frame("v2"));
        finish_live(&mut coach);
        assert_eq!(*models.lock().unwrap(), ["claude-haiku-5-5", "claude-opus-5-5"]);
    }

    #[test]
    fn phase_transition_reruns_strategy_busy_tracks_it_and_leaving_combat_resets_it() {
        use super::combat::tests::frame;
        let strat_calls = Arc::new(AtomicU64::new(0));
        let sc = strat_calls.clone();
        let base = spawn_mock(move |_, path, _, _| match path {
            "/api/strategy" => {
                let n = sc.fetch_add(1, Ordering::SeqCst);
                let plan = json!({
                    "winCondition": format!("Phase {n} plan"),
                    "targetOrder": ["slug:1"],
                    "threats": [],
                    "potionPolicy": "",
                    "hpBudget": -1,
                    "holdCards": ["DEFEND", "HALLUCINATED_CARD"]
                });
                (200, "", anthropic_response(&plan))
            }
            "/api/model" => {
                let reply = json!({
                    "headline": "Turn brief",
                    "planStyle": "balanced",
                    "summary": "Keep fighting",
                    "priorityTarget": "slug:1",
                    "targetReason": "",
                    "contingencies": [],
                    "coopNote": "",
                    "cardGuides": [{"ref":"hand:a","role":"defend","priority":1,"target":"","note":""}],
                    "openingSteps": []
                });
                (200, "", anthropic_response(&reply))
            }
            _ => (200, "", "{}".into()),
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = two_role_coach(dir.path(), base);
        let mut f = frame();
        f["options"][0]["id"] = json!("DEFEND");
        coach.update(&f);
        assert!(coach.busy(), "busy() must be true while strategy is pending");
        wait_for(&mut coach, |c| !c.strategy_pending() && c.live_state != LiveState::Waiting);
        assert_eq!(strat_calls.load(Ordering::SeqCst), 1);
        assert_eq!(coach.strategy.strategy.as_ref().unwrap().hold_cards, vec!["DEFEND"]);

        // Spawning a new enemy triggers Phase 1 strategy even though Phase 0 strategy is Some!
        f["enemies"].as_array_mut().unwrap().push(json!({"id":"slug:3","name":"Slug","hp":20,"damage":5,"hits":1}));
        coach.update(&f);
        assert!(coach.strategy_pending());
        assert!(coach.busy(), "busy() must remain true while Phase 1 strategy is pending");
        wait_for(&mut coach, |c| !c.strategy_pending());
        assert_eq!(strat_calls.load(Ordering::SeqCst), 2);
        assert_eq!(coach.strategy.strategy.as_ref().unwrap().win_condition, "Phase 1 plan");

        // Leaving combat clears cached strategy cleanly.
        coach.update(&reward_frame("after-combat"));
        assert!(coach.strategy.strategy.is_none());
        assert!(!coach.strategy_pending());
    }

    #[test]
    fn planned_step_before_unsimulated_card_and_copy_swap_keep_briefing_intact() {
        let mut f = combat::tests::frame();
        f["options"][0] = json!({"key":"hand:a","id":"STRIKE","name":"Strike","kind":"card","cardType":"Attack",
            "cost":1,"damage":6,"damageByTarget":{"slug:1":6,"slug:2":6},"damageModel":{"slug:1":[6.0,1.0,null],"slug:2":[6.0,1.0,null]},
            "powered":true,"hits":1,"target":"AnyEnemy","targets":["slug:1","slug:2"],"playable":true,
            "applies":[{"power":"VULNERABLE_POWER","amount":2,"to":"target"}]});
        f["options"][1] = json!({"key":"hand:b","id":"STRIKE","name":"Strike","kind":"card","cardType":"Attack",
            "cost":1,"damage":6,"damageByTarget":{"slug:1":6,"slug:2":6},"damageModel":{"slug:1":[6.0,1.0,null],"slug:2":[6.0,1.0,null]},
            "powered":true,"hits":1,"target":"AnyEnemy","targets":["slug:1","slug:2"],"playable":true,
            "applies":[{"power":"VULNERABLE_POWER","amount":2,"to":"target"}]});
        f["options"][2] = json!({"key":"hand:c","id":"POMMEL","name":"Pommel","kind":"card","cardType":"Attack",
            "cost":1,"damage":9,"draw":1,"effectsIncomplete":true,"target":"AnyEnemy","targets":["slug:1","slug:2"],"playable":true});
        let reply = json!({
            "headline": "Apply Vulnerable then draw",
            "planStyle": "aggressive",
            "summary": "Debuff first, then Pommel Strike.",
            "priorityTarget": "slug:1",
            "targetReason": "Front target",
            "cardGuides": [
                {"ref":"hand:a","role":"opener","priority":1,"target":"slug:1","note":"Debuff"},
                {"ref":"hand:c","role":"core","priority":2,"target":"slug:1","note":"Draw"}
            ],
            "openingSteps": [
                {"ref":"hand:a","target":"slug:1","why":"Apply Vulnerable"},
                {"ref":"hand:c","target":"slug:1","why":"Hit and draw"}
            ]
        });
        let (plan, _) = combat::parse(&f, reply).unwrap();
        let advice = Advice { combat_plan: Some(plan), ..Default::default() };
        let anchor = BriefingAnchor::start(&f, &advice).unwrap();
        let strategy = strategy::StrategyTracker::default();

        // Play identical copy hand:b instead of hand:a on slug:1, which applies Vulnerable to slug:1.
        combat::tests::play(&mut f, "hand:b", "slug:1");
        f["enemies"][0]["hp"] = json!(12);
        f["enemies"][0]["powers"] = json!([{"id":"VULNERABLE_POWER","amount":2}]);
        let live = anchor.reconciled(&f, false, &strategy);
        let b = live.combat_plan.as_ref().unwrap().briefing.as_ref().unwrap();
        assert!(!b.needs_reassessment, "following step 0 before unsimulated step 1 must not self-invalidate");
        assert_eq!(live.choice.as_deref(), Some("hand:c"));
        assert_eq!(b.opening_next, 1);
    }

    #[test]
    fn failed_live_and_manual_cancel_do_not_auto_retrigger_in_same_turn() {
        use super::combat::tests::frame;
        let calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let base = spawn_mock(move |_, path, _, _| {
            if path == "/api/model" {
                let n = count.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    return (500, "", "{\"error\":{\"message\":\"boom\"}}".into());
                }
                thread::sleep(Duration::from_millis(120));
            }
            (200, "", "{}".into())
        });
        let dir = tempfile::tempdir().unwrap();
        let mut coach = two_role_coach(dir.path(), base);
        coach.settings.auto_strategy = false;
        coach.settings.combat_auto_mode = AutoMode::Always;
        coach.settings.auto_turn_budget = 3;

        let mut f = frame();
        coach.update(&f);
        finish_live(&mut coach);
        assert!(matches!(coach.live_state, LiveState::Failed(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Board changes in the same turn must NOT auto-retry a failed request!
        f["combatTurn"]["allyPlays"] = json!(1);
        coach.update(&f);
        finish_live(&mut coach);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(matches!(coach.live_state, LiveState::Failed(_)));

        // Manual retry starts a new request; cancelling it must NOT auto-restart when ready toggles.
        coach.request_combat_with_focus(None, true);
        coach.poll();
        assert_eq!(coach.live_state, LiveState::Waiting);
        coach.cancel_combat();
        assert_eq!(coach.live_state, LiveState::CombatReady);
        f["combatTurn"]["ready"] = json!(false);
        coach.update(&f);
        f["combatTurn"]["ready"] = json!(true);
        coach.update(&f);
        assert_eq!(coach.live_state, LiveState::CombatReady, "Cancel must stay suppressed for the rest of the turn");
    }

    #[test]
    fn skill_brackets_compose_and_custom_tier_pack_validates_patch_changes() {
        assert_eq!(CodexBracket::All.compose(1), "solo");
        assert_eq!(CodexBracket::A10.compose(1), "solo:a10");
        assert_eq!(CodexBracket::Wr50.compose(1), "solo:wr50");
        assert_eq!(CodexBracket::Wr50.compose(2), "2p:a10");

        let base = spawn_mock(|_, path, _, _| {
            if path.starts_with("/api/runs/metrics/cards?") {
                assert!(path.contains("bracket=solo%3Awr50%3Av0.114.0"));
                return (
                    200,
                    "",
                    json!({
                        "character": "IRONCLAD",
                        "bracket": "solo:wr50:v0.114.0",
                        "rows": [
                            {"id": "ASHEN_STRIKE", "offered": 250, "tier": "B", "win_rate": 52.0, "pick_rate": 21.0},
                            {"id": "BODY_SLAM", "offered": 220, "tier": "C", "win_rate": 48.0, "pick_rate": 14.0}
                        ]
                    })
                    .to_string(),
                );
            }
            if path.starts_with("/api/changelogs/0.114.0") {
                return (
                    200,
                    "",
                    json!({
                        "game_version": "0.114.0",
                        "categories": [{
                            "id": "cards",
                            "added": [],
                            "removed": [],
                            "changed": [{"id": "BODY_SLAM", "changes": [{"field": "cost"}]}]
                        }]
                    })
                    .to_string(),
                );
            }
            if path == "/api/tierlists/shared/test_share" {
                return (
                    200,
                    "",
                    json!({
                        "title": "Community A10",
                        "entity_type": "cards",
                        "username": "TopRunner",
                        "tiers": [
                            {"id": "s", "label": "S", "color": "#ffd700", "items": ["ASHEN_STRIKE"]}
                        ]
                    })
                    .to_string(),
                );
            }
            (404, "", "{}".into())
        });

        let (pack, _) = tier_pack::parse_pack_input(
            "[IRONCLAD]\nS: Ashen Strike - exhaust core\nA: Body Slam - block payoff\n",
            "My Pack",
            "Tester",
            "v0.113.1",
        )
        .unwrap();

        let http = remote::client().unwrap();
        let mut codex = remote::Codex::with_base_url(&base);
        let frame = decision::semantic(&json!({
            "gameVersion": "v0.114.0",
            "screen": "reward",
            "run": {"character": "IRONCLAD", "playerCount": 1, "act": 1},
            "options": [
                {"id": "ASHEN_STRIKE", "kind": "card", "name": "Ashen Strike"},
                {"id": "BODY_SLAM", "kind": "card", "name": "Body Slam"}
            ]
        }));

        // Both mode: Codex first, custom second; unchanged custom stays graded while changed card is invalidated.
        let stats_both = codex.data_with_tiers(
            &http,
            &frame,
            false,
            true,
            remote::TierQuery {
                bracket: CodexBracket::Wr50,
                display: TierDisplayMode::Both,
                custom_pack: Some(&pack),
            },
            || true,
        );
        let preview_both = remote::preview(&frame, &stats_both, true).unwrap();
        let ash = preview_both
            .insights
            .iter()
            .find(|i| i.id == "ASHEN_STRIKE")
            .unwrap();
        assert_eq!(ash.card_tiers.len(), 2);
        assert_eq!(ash.badge_tier().as_deref(), Some("B"));
        assert_eq!(ash.tier_label(true).as_deref(), Some("Tier B · My Pack S"));
        assert_eq!(ash.card_tiers[1].basis, card_tier::TierBasis::AcrossPatches);
        assert_eq!(ash.card_tiers[1].note.as_deref(), Some("exhaust core"));

        let slam = preview_both
            .insights
            .iter()
            .find(|i| i.id == "BODY_SLAM")
            .unwrap();
        assert_eq!(slam.card_tiers.len(), 2);
        assert_eq!(slam.card_tiers[1].basis, card_tier::TierBasis::CardChanged);
        assert!(slam.card_tiers[1].grade.is_none());

        // CustomFirst mode puts custom grade on the compact HUD badge.
        let stats_custom = codex.data_with_tiers(
            &http,
            &frame,
            false,
            true,
            remote::TierQuery {
                bracket: CodexBracket::Wr50,
                display: TierDisplayMode::CustomFirst,
                custom_pack: Some(&pack),
            },
            || true,
        );
        let preview_custom = remote::preview(&frame, &stats_custom, true).unwrap();
        let ash_custom = preview_custom
            .insights
            .iter()
            .find(|i| i.id == "ASHEN_STRIKE")
            .unwrap();
        assert_eq!(ash_custom.badge_tier().as_deref(), Some("S"));

        // Shared tier list endpoint fetch & parse.
        let shared = remote::fetch_shared_tierlist_at(&http, &base, None, "test_share", true).unwrap();
        let (shared_pack, report) = tier_pack::parse_codex_shared_tierlist("test_share", &shared).unwrap();
        assert_eq!(shared_pack.name, "Community A10");
        assert_eq!(report.matched, 1);

        // Offline custom-only stats keep older-patch grades visible as CustomUnverified.
        let offline_stats = remote::custom_only_stats(&frame, &pack);
        let offline_preview = remote::preview(&frame, &offline_stats, true).unwrap();
        let ash_offline = offline_preview
            .insights
            .iter()
            .find(|i| i.id == "ASHEN_STRIKE")
            .unwrap();
        assert_eq!(ash_offline.badge_tier().as_deref(), Some("S"));
        assert_eq!(
            ash_offline.card_tiers[0].basis,
            card_tier::TierBasis::CustomUnverified
        );
    }

    fn branching_map_nodes() -> Value {
        json!([
            {"col":1,"row":0,"kind":"Monster","children":[[1,1],[2,1]]},
            {"col":4,"row":0,"kind":"Elite","children":[[4,1]]},
            {"col":1,"row":1,"kind":"RestSite","children":[[1,2],[2,2]]},
            {"col":2,"row":1,"kind":"Elite","children":[[2,2]]},
            {"col":4,"row":1,"kind":"Shop","children":[[3,2],[4,2]]},
            {"col":1,"row":2,"kind":"Shop","children":[[2,3]]},
            {"col":2,"row":2,"kind":"Monster","children":[[2,3]]},
            {"col":3,"row":2,"kind":"RestSite","children":[[2,3]]},
            {"col":4,"row":2,"kind":"Elite","children":[[2,3]]},
            {"col":2,"row":3,"kind":"Boss","children":[]}
        ])
    }

    #[test]
    fn map_fast_ai_gatekeeper_keeps_on_route_plan_without_slow_ai_and_caches_reopen() {
        let model_calls = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let codex_calls = Arc::new(AtomicU64::new(0));
        let calls_ref = model_calls.clone();
        let codex_ref = codex_calls.clone();
        let base = spawn_mock(move |_, path, _, body| {
            if path != "/api/model" {
                codex_ref.fetch_add(1, Ordering::SeqCst);
                return (200, "", "{}".into());
            }
            let req: Value = serde_json::from_str(body).unwrap();
            let model = s(&req, "model").to_owned();
            let input: Value = serde_json::from_str(s(&req["messages"][0], "content")).unwrap();
            let role = input["role"].as_str().unwrap_or("plan").to_owned();
            calls_ref.lock().unwrap().push((model.clone(), role.clone()));
            if role == "map_review" {
                assert_eq!(model, "claude-haiku-5-5", "gatekeeper must run on fast realtime AI");
                assert!(req["max_tokens"].as_u64().unwrap() <= 160);
                assert_eq!(req["thinking"]["type"], "disabled");
                assert_eq!(req["system"][0]["cache_control"]["type"], "ephemeral");
                assert_eq!(input["planned"]["next"], "1,1");
                assert_eq!(input["changes"]["hpDelta"], -5);
                assert_eq!(input["changes"]["goldDelta"], 20);
                return (200, "", anthropic_response(&json!({"replan": false, "reason": ""})));
            }
            assert_eq!(model, "claude-opus-5-5", "full map plan must run on slow analysis AI");
            let mut reply = model_reply("1,0", "", &["1,0", "4,0"]);
            reply["reason"] = json!("Left route gives safe rest and shop.");
            reply["ratings"][0]["path"] = json!(["1,0", "1,1", "1,2", "2,3"]);
            reply["ratings"][1]["path"] = json!(["4,0", "4,1", "4,2", "2,3"]);
            (200, "", anthropic_response(&reply))
        });

        let dir = tempfile::tempdir().unwrap();
        let mut coach = two_role_coach(dir.path(), base);
        let nodes = branching_map_nodes();

        // Floor 0: no tracked plan -> slow AI plans the full act.
        let floor0 = json!({
            "protocol":1,"session":"s1","screen":"map","hudProtocol":2,"hudRevision":1,
            "run":{"character":"IRONCLAD","act":1,"floor":0,"hp":70,"maxHp":80,"gold":100,"deck":[{"id":"STRIKE"}],"relics":[],"potions":[]},
            "map":{"nodes":nodes},
            "options":[
                {"key":"1,0","id":"1,0","kind":"map","mapKind":"Monster","col":1,"row":0,"enabled":true},
                {"key":"4,0","id":"4,0","kind":"map","mapKind":"Elite","col":4,"row":0,"enabled":true}
            ]
        });
        coach.update(&floor0);
        assert_eq!(coach.live_state, LiveState::Waiting);
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::Idle);
        assert_eq!(coach.advice.as_ref().unwrap().choice.as_deref(), Some("1,0"));
        let codex_after_floor0 = codex_calls.load(Ordering::SeqCst);

        // Floor 1 (on-route branch): 0ms kept recommendation immediately visible, fast AI runs in background.
        let mut floor1 = json!({
            "protocol":1,"session":"s1","screen":"map","hudProtocol":2,"hudRevision":2,
            "run":{"character":"IRONCLAD","act":1,"floor":1,"hp":65,"maxHp":80,"gold":120,"deck":[{"id":"STRIKE"}],"relics":[],"potions":[]},
            "map":{"current":{"col":1,"row":0},"nodes":nodes},
            "options":[
                {"key":"1,1","id":"1,1","kind":"map","mapKind":"RestSite","col":1,"row":1,"enabled":true},
                {"key":"2,1","id":"2,1","kind":"map","mapKind":"Elite","col":2,"row":1,"enabled":true}
            ]
        });
        coach.update(&floor1);
        assert_eq!(coach.live_state, LiveState::Idle, "kept route must not block HUD with Waiting");
        assert!(coach.map_review_pending());
        assert_eq!(coach.advice.as_ref().unwrap().choice.as_deref(), Some("1,1"));
        assert_eq!(
            coach.advice.as_ref().unwrap().recommended_route().unwrap().nodes,
            vec![(1, 1), (1, 2), (2, 3)]
        );

        finish_live(&mut coach);
        assert!(!coach.map_review_pending());
        assert_eq!(coach.live_state, LiveState::Idle);
        assert_eq!(coach.advice.as_ref().unwrap().choice.as_deref(), Some("1,1"));
        assert_eq!(
            codex_calls.load(Ordering::SeqCst),
            codex_after_floor0,
            "KEEP path must make 0 Codex HTTP calls"
        );
        assert_eq!(
            *model_calls.lock().unwrap(),
            vec![
                ("claude-opus-5-5".into(), "plan".into()),
                ("claude-haiku-5-5".into(), "map_review".into()),
            ]
        );

        // Reopening Floor 1 map hits advice_cache: 0 fast AI calls and 0 slow AI calls.
        floor1["hudRevision"] = json!(3);
        coach.update(&floor1);
        assert!(!coach.map_review_pending());
        assert!(coach.due.is_none());
        assert_eq!(coach.advice.as_ref().unwrap().choice.as_deref(), Some("1,1"));
        assert_eq!(model_calls.lock().unwrap().len(), 2);
    }

    #[test]
    fn map_fast_ai_replan_hands_off_to_slow_ai_and_supports_off_route_and_manual_replan() {
        let seen = Arc::new(Mutex::new(Vec::<(String, String, Value)>::new()));
        let seen_ref = seen.clone();
        let base = spawn_mock(move |_, path, _, body| {
            if path != "/api/model" {
                return (200, "", "{}".into());
            }
            let req: Value = serde_json::from_str(body).unwrap();
            let model = s(&req, "model").to_owned();
            let input: Value = serde_json::from_str(s(&req["messages"][0], "content")).unwrap();
            let role = input["role"].as_str().unwrap_or("plan").to_owned();
            seen_ref.lock().unwrap().push((model.clone(), role.clone(), input.clone()));
            if role == "map_review" {
                return (
                    200,
                    "",
                    anthropic_response(&json!({"replan": true, "reason": "체력 급감으로 경로 재검토"})),
                );
            }
            let opts = items(&input["game"], "options");
            let keys: Vec<&str> = opts.iter().map(decision::key).collect();
            let mut reply = model_reply(keys[0], "", &keys);
            if keys.contains(&"1,0") {
                reply["ratings"][0]["path"] = json!(["1,0", "1,1", "1,2", "2,3"]);
                reply["ratings"][1]["path"] = json!(["4,0", "4,1", "4,2", "2,3"]);
            } else if keys.contains(&"1,1") {
                reply["pick"] = json!("1,1");
                reply["reason"] = json!("Replanned to rest immediately.");
                reply["ratings"][0]["path"] = json!(["1,1", "1,2", "2,3"]);
                reply["ratings"][1]["path"] = json!(["2,1", "2,2", "2,3"]);
            } else {
                reply["pick"] = json!("3,2");
                reply["reason"] = json!("Recovered off-route branch.");
                reply["ratings"][0]["path"] = json!(["3,2", "2,3"]);
                reply["ratings"][1]["path"] = json!(["4,2", "2,3"]);
            }
            (200, "", anthropic_response(&reply))
        });

        let dir = tempfile::tempdir().unwrap();
        let mut coach = two_role_coach(dir.path(), base);
        let nodes = branching_map_nodes();

        // 1. Floor 0 initial plan by slow AI.
        let floor0 = json!({
            "protocol":1,"session":"s1","screen":"map","hudProtocol":2,"hudRevision":1,
            "run":{"character":"IRONCLAD","act":1,"floor":0,"hp":70,"maxHp":80,"gold":100,"deck":[],"relics":[],"potions":[]},
            "map":{"nodes":nodes},
            "options":[
                {"key":"1,0","id":"1,0","kind":"map","mapKind":"Monster","col":1,"row":0,"enabled":true},
                {"key":"4,0","id":"4,0","kind":"map","mapKind":"Elite","col":4,"row":0,"enabled":true}
            ]
        });
        coach.update(&floor0);
        finish_live(&mut coach);

        // 2. Floor 1 on-route: fast AI triggers replan -> worker hands off directly to slow AI in same turn.
        let floor1 = json!({
            "protocol":1,"session":"s1","screen":"map","hudProtocol":2,"hudRevision":2,
            "run":{"character":"IRONCLAD","act":1,"floor":1,"hp":22,"maxHp":80,"gold":100,"deck":[],"relics":[],"potions":[]},
            "map":{"current":{"col":1,"row":0},"nodes":nodes},
            "options":[
                {"key":"1,1","id":"1,1","kind":"map","mapKind":"RestSite","col":1,"row":1,"enabled":true},
                {"key":"2,1","id":"2,1","kind":"map","mapKind":"Elite","col":2,"row":1,"enabled":true}
            ]
        });
        coach.update(&floor1);
        finish_live(&mut coach);
        assert_eq!(coach.live_state, LiveState::Idle);
        assert_eq!(coach.advice.as_ref().unwrap().detail, "Replanned to rest immediately.");

        // 3. Manual re-plan on Floor 1 bypasses cache & fast AI, invoking slow AI directly with 0ms due.
        coach.request_map_replan();
        assert_eq!(coach.live_state, LiveState::Waiting);
        assert!(!coach.map_review_pending());
        finish_live(&mut coach);

        // 4. Off-route branch (3,2 / 4,2 not in planned [(1,1),(1,2),(2,3)]): skips fast AI, goes straight to slow AI!
        let off_route = json!({
            "protocol":1,"session":"s1","screen":"map","hudProtocol":2,"hudRevision":3,
            "run":{"character":"IRONCLAD","act":1,"floor":2,"hp":22,"maxHp":80,"gold":100,"deck":[],"relics":[],"potions":[]},
            "map":{"current":{"col":4,"row":1},"nodes":nodes},
            "options":[
                {"key":"3,2","id":"3,2","kind":"map","mapKind":"RestSite","col":3,"row":2,"enabled":true},
                {"key":"4,2","id":"4,2","kind":"map","mapKind":"Elite","col":4,"row":2,"enabled":true}
            ]
        });
        coach.update(&off_route);
        assert_eq!(coach.live_state, LiveState::Waiting);
        assert!(!coach.map_review_pending(), "off-route must bypass fast AI gatekeeper");
        finish_live(&mut coach);

        let log = seen.lock().unwrap();
        let summary: Vec<(&str, &str)> = log.iter().map(|(m, r, _)| (m.as_str(), r.as_str())).collect();
        assert_eq!(
            summary,
            vec![
                ("claude-opus-5-5", "plan"),        // Floor 0 initial
                ("claude-haiku-5-5", "map_review"), // Floor 1 fast AI check
                ("claude-opus-5-5", "plan"),        // Floor 1 immediate slow AI replan
                ("claude-opus-5-5", "plan"),        // Floor 1 manual replan (bypassed fast AI)
                ("claude-opus-5-5", "plan"),        // Floor 2 off-route (bypassed fast AI)
            ]
        );
        assert_eq!(
            log[2].2["game"]["map"]["previousPlan"]["replanReason"],
            "체력 급감으로 경로 재검토"
        );
        assert_eq!(log[4].2["game"]["map"]["previousPlan"]["diverged"], true);
    }

    #[test]
    fn map_tracking_survives_act2_transient_empty_run_and_stats_do_not_overwrite_routes() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().to_owned());
        coach.settings.ai_enabled = false;
        let nodes = branching_map_nodes();

        let act2_floor0 = json!({
            "protocol":1,"session":"s2","screen":"map","hudProtocol":2,"hudRevision":1,
            "run":{"character":"IRONCLAD","act":2,"floor":18,"hp":50,"maxHp":80,"gold":150},
            "map":{"nodes":nodes},
            "options":[
                {"key":"1,0","id":"1,0","kind":"map","mapKind":"Monster","col":1,"row":0,"enabled":true},
                {"key":"4,0","id":"4,0","kind":"map","mapKind":"Elite","col":4,"row":0,"enabled":true}
            ]
        });
        let tracked = Advice {
            title: "지도".into(),
            detail: "Act 2 plan.".into(),
            source: "mock".into(),
            choice: Some("1,0".into()),
            routes: vec![Route {
                option_key: "1,0".into(),
                name: "전투 → 휴식 → 상점 → 보스".into(),
                nodes: vec![(1, 0), (1, 1), (1, 2), (2, 3)],
                stats: RouteStats::default(),
            }],
            ..Default::default()
        };
        coach.map_tracking = MapTracking::from_advice(&decision::semantic(&act2_floor0), &tracked);

        // Transient idle frame with empty `run` between rooms must NOT wipe Act 2 map_tracking.
        let transient_idle = json!({"protocol":1,"session":"s2","screen":"idle","run":{},"options":[]});
        coach.update(&transient_idle);
        assert!(coach.map_tracking.is_some(), "Act 2 map_tracking must survive empty-run idle frame");

        // Returning to map in Act 2 still slices the tracked route, and Event::Stats preserves existing routes.
        let act2_floor1 = json!({
            "protocol":1,"session":"s2","screen":"map","hudProtocol":2,"hudRevision":2,
            "run":{"character":"IRONCLAD","act":2,"floor":19,"hp":45,"maxHp":80,"gold":170},
            "map":{"current":{"col":1,"row":0},"nodes":nodes},
            "options":[
                {"key":"1,1","id":"1,1","kind":"map","mapKind":"RestSite","col":1,"row":1,"enabled":true},
                {"key":"2,1","id":"2,1","kind":"map","mapKind":"Elite","col":2,"row":1,"enabled":true}
            ]
        });
        coach.update(&act2_floor1);
        let before_routes = coach.advice.as_ref().unwrap().routes.clone();
        let rev = coach.rev.load(Ordering::Acquire);
        let stats_preview = Advice {
            title: "지도".into(),
            source: "Spire Codex".into(),
            routes: vec![Route {
                option_key: "2,1".into(),
                name: "엘리트 → 전투 → 보스".into(),
                nodes: vec![(2, 1), (2, 2), (2, 3)],
                stats: RouteStats::default(),
            }],
            meta: Some(CodexMeta {
                source: "Spire Codex".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        coach.handle(Event::Stats(rev, Some(stats_preview), true));
        assert_eq!(coach.advice.as_ref().unwrap().routes, before_routes);
        assert!(coach.advice.as_ref().unwrap().meta.is_some());
    }
