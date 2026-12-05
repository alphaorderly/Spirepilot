use super::super::Advice;
use super::briefing::pick_from_guides;
use super::sim::*;
use super::types::*;
use serde_json::{json, Value};
    use super::*;

    pub(in crate::coach) fn frame() -> Value {
        json!({
            "session":"game","screen":"combat","run":{"turn":1,"energy":3,"stars":0,"block":0,"hp":60},
            "combatTurn":{"combatId":11,"playerTurn":true,"ready":true,"interruptions":0,"plays":[]},
            "enemies":[{"id":"slug:1","name":"Slug"},{"id":"slug:2","name":"Slug"}],
            "options":[
                {"key":"hand:a","id":"GUARD","name":"Guard","kind":"card","cost":1,"playable":true},
                {"key":"hand:b","id":"HIT","name":"Hit","kind":"card","cost":1,"target":"AnyEnemy","targets":["slug:1","slug:2"]},
                {"key":"hand:c","id":"HIT","name":"Hit","kind":"card","cost":1,"target":"AnyEnemy","targets":["slug:1","slug:2"]},
                {"key":"END_TURN","kind":"endTurn","name":"End turn"}
            ]
        })
    }

    pub(in crate::coach) fn reply() -> Value {
        json!({
            "reason":"Block before attacking.",
            "steps":[
                {"ref":"hand:a","target":"","why":"Mitigate incoming"},
                {"ref":"hand:c","target":"slug:2","why":"Chip slug 2"},
                {"ref":"hand:b","target":"slug:1","why":"Chip slug 1"}
            ],
            "outcome":{"expectedBlock":5,"expectedDamageTaken":0,"expectedKills":0},
            "alternative":null
        })
    }

    pub(in crate::coach) fn play(frame: &mut Value, key: &str, target: &str) {
        frame["combatTurn"]["plays"]
            .as_array_mut()
            .unwrap()
            .push(json!({"key":key,"target":target}));
        frame["options"]
            .as_array_mut()
            .unwrap()
            .retain(|o| o["key"] != key);
        frame["run"]["energy"] = json!(frame["run"]["energy"].as_i64().unwrap() - 1);
    }

    fn accepted(frame: &Value) -> Advice {
        let (plan, detail) = parse(frame, reply()).unwrap();
        Advice {
            choice: Some(plan.steps[0].key.clone()),
            combat_plan: Some(plan),
            detail,
            ..Default::default()
        }
    }

    #[test]
    fn follows_finished_card_instances_across_intermediate_and_coalesced_frames() {
        let initial = frame();
        let mut f = initial.clone();
        let mut tracker = Tracking::start(&f, &accepted(&f)).unwrap();
        f["combatTurn"]["ready"] = json!(false);
        f["options"].as_array_mut().unwrap().remove(0);
        assert!(matches!(tracker.observe(&f), Progress::Resolving));
        f = initial;
        play(&mut f, "hand:a", "");
        play(&mut f, "hand:c", "slug:2");
        let Progress::Show(advice) = tracker.observe(&f) else {
            panic!("expected third step")
        };
        assert_eq!(advice.choice.as_deref(), Some("hand:b"));
        assert_eq!(advice.combat_target(), Some("slug:1"));
        assert_eq!(advice.combat_plan.unwrap().next, 2);
        play(&mut f, "hand:b", "slug:1");
        assert!(matches!(tracker.observe(&f), Progress::Stop));
    }

    #[test]
    fn allows_swapping_identical_card_copies_and_remaps_remaining_steps() {
        let initial = frame();
        let mut f = initial.clone();
        let mut tracker = Tracking::start(&f, &accepted(&f)).unwrap();
        play(&mut f, "hand:a", "");
        // Player plays identical copy hand:b -> slug:2 instead of hand:c -> slug:2
        play(&mut f, "hand:b", "slug:2");
        let Progress::Show(advice) = tracker.observe(&f) else {
            panic!("identical copy swap should preserve plan")
        };
        // Step 3 should seamlessly remap to the remaining copy hand:c -> slug:1!
        assert_eq!(advice.choice.as_deref(), Some("hand:c"));
        assert_eq!(advice.combat_target(), Some("slug:1"));
        assert_eq!(advice.combat_plan.unwrap().next, 2);
    }

    #[test]
    fn rejects_non_identical_copy_swap() {
        let mut initial = frame();
        initial["options"][1]["upgrade"] = json!(1); // hand:b is upgraded, hand:c is not
        let mut f = initial.clone();
        let mut tracker = Tracking::start(&f, &accepted(&f)).unwrap();
        play(&mut f, "hand:a", "");
        play(&mut f, "hand:b", "slug:2");
        assert!(matches!(tracker.observe(&f), Progress::Stop));
    }

    #[test]
    fn discards_unverified_or_divergent_sequences() {
        let initial = frame();
        for variant in [
            "discard",
            "wrong target",
            "energy",
            "dead target",
            "end turn",
            "new turn",
            "new fight",
            "missing log",
            "new card",
        ] {
            let mut tracker = Tracking::start(&initial, &accepted(&initial)).unwrap();
            let mut f = initial.clone();
            play(&mut f, "hand:a", "");
            match variant {
                "discard" => f["combatTurn"]["plays"] = json!([]),
                "wrong target" => play(&mut f, "hand:c", "slug:1"),
                "energy" => f["run"]["energy"] = json!(0),
                "dead target" => f["options"][1]["targets"] = json!(["slug:1"]),
                "end turn" => f["combatTurn"]["playerTurn"] = json!(false),
                "new turn" => f["run"]["turn"] = json!(2),
                "new fight" => f["combatTurn"]["combatId"] = json!(12),
                "missing log" => f["combatTurn"] = Value::Null,
                "new card" => f["options"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"key":"new"})),
                _ => unreachable!(),
            }
            assert!(matches!(tracker.observe(&f), Progress::Stop), "{variant}");
        }
        // Draw interruption is signaled distinctly for optional auto-continue
        let mut tracker = Tracking::start(&initial, &accepted(&initial)).unwrap();
        let mut f = initial.clone();
        play(&mut f, "hand:a", "");
        f["combatTurn"]["interruptions"] = json!(1);
        assert!(matches!(tracker.observe(&f), Progress::DrawInterrupted));

        let mut legacy = initial;
        legacy.as_object_mut().unwrap().remove("combatTurn");
        assert!(Tracking::start(&legacy, &accepted(&legacy)).is_none());
    }

    #[test]
    fn validates_sequence_boundaries_energy_and_future_actions() {
        let mut f = frame();
        f["options"][2]["playable"] = json!(false);
        // A future card can become playable after an earlier card resolves.
        assert!(parse(&f, reply()).is_ok());
        let mut r = reply();
        r["steps"][0]["ref"] = json!("hand:c");
        assert!(parse(&f, r).is_err());
        for invalid in [
            json!([{"ref":"hand:a","target":"","why":""},{"ref":"hand:a","target":"","why":""}]),
            json!([{"ref":"END_TURN","target":"","why":""},{"ref":"hand:b","target":"slug:2","why":""}]),
            json!([{"ref":"missing","target":"","why":""}]),
            json!([{"ref":"hand:a","target":"slug:1","why":""}]),
            json!([{"ref":"hand:b","target":"missing","why":""}]),
        ] {
            assert!(parse(&f, json!({"steps":invalid,"reason":"test"})).is_err());
        }
        // Cumulative energy validation rejects 4 energy spent when only 3 available
        f["options"][1]["cost"] = json!(2);
        f["options"][2]["cost"] = json!(2);
        assert!(parse(&f, reply()).is_err());

        // Restore cost and test draw stop
        f["options"][1]["cost"] = json!(1);
        f["options"][2]["cost"] = json!(1);
        f["options"][0]["draw"] = json!(1);
        assert!(parse(&f, reply()).is_err());
        assert!(parse(&f, json!({"steps":[],"reason":"Wait for the draw."})).is_ok());
    }

    #[test]
    fn local_solver_finds_guaranteed_lethal_and_safety_warnings() {
        let lethal_frame = json!({
            "session":"game","screen":"combat",
            "run":{"turn":2,"energy":3,"stars":0,"block":0,"hp":50},
            "combatTurn":{"combatId":1,"playerTurn":true,"ready":true,"interruptions":0,"plays":[]},
            "enemies":[
                {"id":"e:1","name":"Cultist","hp":12,"block":0,"damage":11,"hits":1,"powers":[]}
            ],
            "options":[
                {"key":"hand:1","id":"STRIKE","name":"타격","kind":"card","cardType":"Attack","cost":1,"damage":6,"hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true},
                {"key":"hand:2","id":"STRIKE","name":"타격","kind":"card","cardType":"Attack","cost":1,"damage":6,"hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true},
                {"key":"hand:3","id":"DEFEND","name":"수비","kind":"card","cardType":"Skill","cost":1,"block":5,"target":"Self","targets":[],"playable":true},
                {"key":"END_TURN","kind":"endTurn","name":"턴 종료"}
            ]
        });
        let analysis = analyze(&lethal_frame, false);
        let lethal = analysis.lethal_plan.as_ref().expect("should find 2-card lethal");
        assert!(lethal.is_local_lethal);
        assert_eq!(lethal.steps.len(), 2);
        assert_eq!(lethal.outcome.as_ref().unwrap().expected_kills, 1);
        assert_eq!(lethal.outcome.as_ref().unwrap().expected_damage_taken, 0);
        assert!(analysis.safety_warning.is_none());

        // Non-lethal incoming attack with playable block triggers safety warning
        let mut defend_frame = lethal_frame;
        defend_frame["enemies"][0]["hp"] = json!(40);
        let analysis2 = analyze(&defend_frame, false);
        assert!(analysis2.lethal_plan.is_none());
        assert_eq!(analysis2.min_damage_taken, 6);
        assert!(analysis2.safety_warning.is_some());
    }

    #[test]
    fn enemy_pattern_feeds_next_turn_tactics_and_semantic_snapshot() {
        let f = json!({
            "session":"game","screen":"combat",
            "run":{"turn":1,"energy":3,"stars":0,"block":0,"hp":50,"roomType":"Monster"},
            "combatTurn":{"combatId":1,"playerTurn":true,"ready":true,"interruptions":0,"plays":[]},
            "enemies":[
                {
                    "id":"e:1","name":"Brute","hp":60,"block":0,"intent":"Buff","powers":[],
                    "pattern":{
                        "currentStateId":"CHARGE",
                        "next":[{"stateId":"SMASH","kind":"Attack","damage":24,"hits":1,"prob":100}],
                        "threat":{"nextMaxDamage":24,"nextGuaranteedAttack":true,"nextNoAttack":false,"nextHeavyDebuff":false}
                    }
                },
                {
                    "id":"e:2","name":"Buffer","hp":30,"block":0,"intent":"Attack","damage":6,"hits":1,"powers":[],
                    "pattern":{
                        "currentStateId":"POKE",
                        "next":[{"stateId":"GUARD","kind":"Defend","prob":100}],
                        "threat":{"nextMaxDamage":0,"nextGuaranteedAttack":false,"nextNoAttack":true,"nextHeavyDebuff":false}
                    }
                }
            ],
            "options":[
                {"key":"hand:1","id":"DEFEND","name":"수비","kind":"card","cardType":"Skill","cost":1,"block":6,"target":"Self","targets":[],"playable":true},
                {"key":"END_TURN","kind":"endTurn","name":"턴 종료"}
            ]
        });

        let sem = super::super::decision::semantic(&f);
        assert_eq!(sem["enemies"][0]["pattern"]["threat"]["nextMaxDamage"], json!(24));

        // After blocking the current 6 damage, next-turn guaranteed 24 still triggers warning and danger flag.
        let mut blocked = f;
        blocked["run"]["block"] = json!(6);
        let analysis = analyze(&blocked, false);
        assert_eq!(analysis.next_turn_guaranteed_damage, 24);
        assert_eq!(analysis.next_turn_max_damage, 24);
        assert_eq!(analysis.next_turn_no_attack_enemies, vec!["e:2"]);
        assert_eq!(analysis.next_turn_heavy_threat_enemies, vec!["e:1"]);
        assert!(is_dangerous_turn(&blocked, &analysis));
        assert!(analysis.safety_warning.as_deref().unwrap_or("").contains("24"));
        let prompt = analysis.to_prompt_json();
        assert_eq!(prompt["nextTurnGuaranteedDamage"], json!(24));
        assert_eq!(prompt["nextTurnNoAttackEnemies"], json!(["e:2"]));
    }

    #[test]
    fn briefing_parses_reconciles_out_of_order_plays_draws_and_enemy_deaths() {
        let f = frame();
        let briefing_reply = json!({
            "headline": "슬러그 #2 우선 처치 + 수비 확보",
            "planStyle": "aggressive",
            "summary": "슬러그 #2를 먼저 정리하고 남은 에너지로 방어를 채웁니다.",
            "priorityTarget": "slug:2",
            "targetReason": "먼저 정리해 피격 감소",
            "cardGuides": [
                {"ref": "hand:c", "role": "opener", "priority": 1, "target": "slug:2", "note": "슬러그 #2 선공"},
                {"ref": "hand:a", "role": "defend", "priority": 2, "target": "", "note": "예고 피해 차단"},
                {"ref": "hand:b", "role": "core", "priority": 3, "target": "slug:1", "note": "잔여 딜"}
            ],
            "contingencies": ["드로우 시 방어 카드 우선"],
            "coopNote": "",
            "openingSteps": [
                {"ref": "hand:c", "target": "slug:2", "why": "선공"},
                {"ref": "hand:a", "target": "", "why": "방어"}
            ]
        });
        let (plan, detail) = parse_with_focus(&f, briefing_reply, "aggressive").unwrap();
        assert_eq!(detail, "슬러그 #2를 먼저 정리하고 남은 에너지로 방어를 채웁니다.");
        let b = plan.briefing.as_ref().expect("briefing parsed");
        assert_eq!(b.focus, "aggressive");
        assert_eq!(b.card_guides.len(), 3);
        assert_eq!(b.priority_target, "slug:2");

        // Player plays hand:a OUT OF ORDER (before hand:c), ally kills slug:2, and a new card is drawn!
        let initial = card_keys(&f);
        let mut f2 = f.clone();
        play(&mut f2, "hand:a", "");
        f2["enemies"].as_array_mut().unwrap().retain(|e| e["id"] != "slug:2");
        for opt in f2["options"].as_array_mut().unwrap() {
            if opt["targets"].is_array() {
                opt["targets"] = json!(["slug:1"]);
            }
        }
        f2["options"]
            .as_array_mut()
            .unwrap()
            .push(json!({"key":"hand:new","id":"CLEAVE","name":"절단","kind":"card","cost":1,"playable":true}));

        let (reconciled, choice, _target) = b.reconcile(&f2, &initial, 0, false);
        // Briefing survives! Remaining hand cards keep their guides, dead target clears, drawn card is noted.
        assert_eq!(reconciled.headline, "슬러그 #2 우선 처치 + 수비 확보");
        assert_eq!(reconciled.card_guides.len(), 2);
        assert!(reconciled.card_guides.iter().all(|g| g.key != "hand:a"));
        assert!(reconciled.priority_target.is_empty());
        assert_eq!(reconciled.drawn_since, 1);
        assert!(reconciled.stale_hint.as_deref().unwrap_or("").contains("+1"));
        assert_eq!(choice.as_deref(), Some("hand:b"));
    }

    #[test]
    fn local_solver_distrusts_thorns_for_lethal_and_tracks_multiplayer_allies() {
        let mut f = json!({
            "session":"game","screen":"combat",
            "run":{"turn":1,"energy":3,"stars":0,"block":0,"hp":10},
            "combatTurn":{"combatId":1,"playerTurn":true,"ready":true,"interruptions":0,"plays":[]},
            "allies":[
                {"id":"p:me","name":"Me","hp":10,"isSelf":true,"ready":false},
                {"id":"p:a1","name":"Ally1","hp":50,"isSelf":false,"ready":false},
                {"id":"p:a2","name":"Ally2","hp":50,"isSelf":false,"ready":true}
            ],
            "enemies":[
                {"id":"e:1","name":"Spiker","hp":6,"block":0,"damage":5,"hits":1,"powers":[{"id":"THORNS","amount":12}]}
            ],
            "options":[
                {"key":"hand:1","id":"STRIKE","name":"타격","kind":"card","cardType":"Attack","cost":1,"damage":6,"hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true},
                {"key":"END_TURN","kind":"endTurn","name":"턴 종료"}
            ]
        });
        let a = analyze(&f, false);
        assert!(a.lethal_plan.is_none(), "thorns must suppress naive lethal");
        assert_eq!(a.allies_total, 2);
        assert_eq!(a.allies_acting, 1);
        let hud = a.to_hud_json();
        assert_eq!(hud["alliesTotal"], json!(2));
        assert_eq!(hud["alliesActing"], json!(1));

        // Removing thorns enables 0ms lethal
        f["enemies"][0]["powers"] = json!([]);
        let a2 = analyze(&f, false);
        assert!(a2.lethal_plan.is_some());
    }

    /// Combat frame with the given enemies and options, energy 3 and 50 HP unless overridden.
    fn solver_frame(enemies: Value, options: Value) -> Value {
        json!({
            "session":"game","screen":"combat",
            "run":{"turn":2,"energy":3,"stars":0,"block":0,"hp":50},
            "combatTurn":{"combatId":1,"playerTurn":true,"ready":true,"interruptions":0,"plays":[]},
            "enemies":enemies,
            "options":options
        })
    }

    fn strike(key: &str, damage: i64, targets: Value) -> Value {
        json!({"key":key,"id":"STRIKE","name":"Strike","kind":"card","cardType":"Attack","cost":1,
            "damage":damage,"hits":1,"target":"AnyEnemy","targets":targets,"playable":true})
    }

    fn lethal_keys(a: &TacticalAnalysis) -> Vec<String> {
        a.lethal_plan
            .as_ref()
            .map(|p| p.steps.iter().map(|s| s.key.clone()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn solver_finds_the_shortest_lethal_behind_many_stronger_cards() {
        let mut options: Vec<Value> = (0..9)
            .map(|i| json!({"key":format!("b:{i}"),"id":"DEF","name":"Defend","kind":"card","cardType":"Skill",
                "cost":0,"block":20,"target":"Self","targets":[],"playable":true}))
            .collect();
        options.push(json!({"key":"aoe","id":"CLEAVE","name":"Cleave","kind":"card","cardType":"Attack",
            "cost":1,"damage":8,"hits":1,"target":"AllEnemies","targets":[],"playable":true}));
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"A","hp":8,"block":0,"damage":5,"hits":1,"powers":[]},
                   {"id":"e:2","name":"B","hp":8,"block":0,"damage":5,"hits":1,"powers":[]}]),
            json!(options),
        );
        f["run"]["energy"] = json!(1);
        let a = analyze(&f, false);
        assert_eq!(lethal_keys(&a), vec!["aoe"]);
        assert!(!a.truncated);
    }

    #[test]
    fn solver_search_stays_exact_on_wide_hands() {
        let targets = json!(["e:1", "e:2", "e:3"]);
        let options: Vec<Value> = (0..12)
            .map(|i| {
                let mut c = strike(&format!("s:{i}"), 6 + i, targets.clone());
                c["cost"] = json!(0);
                c
            })
            .collect();
        let f = solver_frame(
            json!([{"id":"e:1","name":"A","hp":200,"block":0,"damage":5,"hits":1,"powers":[]},
                   {"id":"e:2","name":"B","hp":200,"block":0,"damage":5,"hits":1,"powers":[]},
                   {"id":"e:3","name":"C","hp":200,"block":0,"damage":5,"hits":1,"powers":[]}]),
            json!(options),
        );
        let started = std::time::Instant::now();
        let a = analyze(&f, false);
        // Release builds (what ships) finish this worst case in tens of milliseconds; debug is ~10x slower.
        let budget = if cfg!(debug_assertions) { 3000 } else { 200 };
        assert!(started.elapsed() < std::time::Duration::from_millis(budget));
        assert!(a.lethal_plan.is_none());
        // Truncation is reported rather than silently returning partial figures.
        assert_eq!(a.to_hud_json()["estimated"], json!(a.truncated));
    }

    #[test]
    fn lethal_accounts_for_hp_and_leaves_potion_tradeoffs_to_the_briefing() {
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Thorns","hp":6,"damage":0,
            "powers":[{"id":"THORNS_POWER","amount":3}]}]),
            json!([strike("hit", 6, json!(["e:1"]))]),
        );
        let single = analyze(&f, false);
        assert_eq!(
            single.to_hud_json()["lethalOutcome"]["expectedDamageTaken"],
            3
        );
        assert!(single.card_previews["hit"].contains("HP 손실 0→3"));
        let mut potion = strike("fire", 6, json!(["e:1"]));
        potion["kind"] = json!("potion");
        potion["cost"] = json!(0);
        f["options"].as_array_mut().unwrap().push(potion);
        let alternatives = analyze(&f, false);
        assert!(alternatives.lethal_plan.is_none());
        let costs: Vec<_> = alternatives.to_prompt_json()["clearChoices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                (
                    p["hpLoss"].as_i64().unwrap(),
                    p["potions"].as_u64().unwrap(),
                )
            })
            .collect();
        assert!(costs.contains(&(0, 1)) && costs.contains(&(3, 0)));
        f["enemies"][0]["powers"] = json!([{"id":"CUSTOM_THORNS_DEFLECT","amount":1}]);
        let unknown = analyze(&f, false);
        assert!(unknown.killable_enemies.is_empty() && unknown.lethal_plan.is_none());
        assert!(unknown.card_previews["hit"].starts_with("≈"));
    }

    #[test]
    fn a_resource_word_or_a_potion_cannot_pay_for_a_later_card() {
        let mut f = frame();
        f["run"]["energy"] = json!(1);
        f["enemies"][0]["hp"] = json!(20);
        f["options"][0]["block"] = json!(3);
        f["options"][1]["damage"] = json!(6);
        f["options"][0]["description"] = json!("별 에너지 비용이 0 / free energy");
        let steps = json!([{"ref":"hand:a","target":""},{"ref":"hand:b","target":"slug:1"}]);
        let plan = |f: &Value| {
            parse(
                f,
                json!({"headline":"Play","summary":"Use the hand","openingSteps":steps}),
            )
            .unwrap()
            .0
        };
        assert_eq!(plan(&f).steps.len(), 1);
        f["options"][0]["kind"] = json!("potion");
        assert_eq!(plan(&f).steps.len(), 1);
        f["options"][0]["energyGain"] = json!(1);
        assert_eq!(plan(&f).steps.len(), 2);
        f["options"][1]["starCost"] = json!(1);
        assert_eq!(plan(&f).steps.len(), 1);
        f["options"][0]["starGain"] = json!(1);
        assert_eq!(plan(&f).steps.len(), 2);
        f["options"][0]["effectsIncomplete"] = json!(true);
        assert_eq!(plan(&f).steps.len(), 1);
    }

    #[test]
    fn canonical_combat_input_preserves_resources_damage_and_health_costs() {
        let mut f = solver_frame(
            one_enemy(6, 4),
            json!([modeled_attack(
                "hit",
                6,
                &["e:1"],
                json!({"powered":true,"selfHpLoss":3,"xHits":true,"xBonus":2,"effectsIncomplete":false,"starGain":1})
            )]),
        );
        f["run"]["hp"] = json!(3);
        f["run"]["endTurnBlock"] = json!(2);
        f["run"]["enemyVulnerableMultiplier"] = json!(1.75);
        f["run"]["enemyWeakMultiplier"] = json!(0.6);
        let canonical = super::super::decision::semantic(&f);
        for k in [
            "damageModel",
            "powered",
            "selfHpLoss",
            "xHits",
            "xBonus",
            "effectsIncomplete",
            "starGain",
        ] {
            assert_eq!(canonical["options"][0][k], f["options"][0][k], "{k}");
        }
        for k in [
            "endTurnBlock",
            "enemyWeakMultiplier",
            "enemyVulnerableMultiplier",
        ] {
            assert_eq!(canonical["run"][k], f["run"][k], "{k}");
        }
        assert_eq!(
            analyze(&f, false).to_hud_json(),
            analyze(&canonical, false).to_hud_json()
        );
        assert!(analyze(&canonical, false).lethal_plan.is_none());
    }

    #[test]
    fn solver_prefers_card_lines_over_spending_potions() {
        let f = solver_frame(
            json!([{"id":"e:1","name":"A","hp":10,"block":0,"damage":5,"hits":1,"powers":[]}]),
            json!([
                strike("s:1", 6, json!(["e:1"])),
                strike("s:2", 6, json!(["e:1"])),
                {"key":"potion:fire","id":"FIRE","name":"Fire Potion","kind":"potion","cost":0,"damage":20,
                 "hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true}
            ]),
        );
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["s:1", "s:2"]);

        // With only one Strike the potion is the sole kill line.
        let mut f2 = f.clone();
        f2["options"].as_array_mut().unwrap().remove(1);
        assert_eq!(lethal_keys(&analyze(&f2, false)), vec!["potion:fire"]);
    }

    #[test]
    fn solver_models_intangible_curl_up_and_survivable_thorns() {
        let intangible = solver_frame(
            json!([{"id":"e:1","name":"Ghost","hp":2,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"INTANGIBLE_POWER","amount":1}]}]),
            json!([strike("s:1", 30, json!(["e:1"])), strike("s:2", 30, json!(["e:1"]))]),
        );
        assert_eq!(lethal_keys(&analyze(&intangible, false)).len(), 2);

        // Curl Up blocks only after the first damaging card resolves: one 12 kills, two 6s do not (6, then 6 - 5).
        let curl = solver_frame(
            json!([{"id":"e:1","name":"Louse","hp":10,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"CURL_UP_POWER","amount":5}]}]),
            json!([strike("s:1", 12, json!(["e:1"]))]),
        );
        assert!(analyze(&curl, false).lethal_plan.is_some());
        let curl_two = solver_frame(
            json!([{"id":"e:1","name":"Louse","hp":10,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"CURL_UP_POWER","amount":5}]}]),
            json!([strike("s:1", 6, json!(["e:1"])), strike("s:2", 6, json!(["e:1"]))]),
        );
        assert!(analyze(&curl_two, false).lethal_plan.is_none());

        let thorns = solver_frame(
            json!([{"id":"e:1","name":"Spiker","hp":6,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"THORNS_POWER","amount":3}]}]),
            json!([strike("s:1", 6, json!(["e:1"]))]),
        );
        let a = analyze(&thorns, false);
        assert_eq!(lethal_keys(&a), vec!["s:1"]);

        let split = solver_frame(
            json!([{"id":"e:1","name":"Slime","hp":6,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"SPLIT_POWER","amount":1}]}]),
            json!([strike("s:1", 6, json!(["e:1"]))]),
        );
        assert!(analyze(&split, false).lethal_plan.is_none());
    }

    #[test]
    fn lethal_line_reaches_the_prompt() {
        let f = solver_frame(
            json!([{"id":"e:1","name":"A","hp":6,"block":0,"damage":5,"hits":1,"powers":[]}]),
            json!([strike("s:1", 6, json!(["e:1"]))]),
        );
        let prompt = analyze(&f, false).to_prompt_json();
        assert_eq!(prompt["clearSteps"][0]["ref"], json!("s:1"));
        assert_eq!(prompt["clearSteps"][0]["target"], json!("e:1"));
    }

    #[test]
    fn elite_rooms_only_count_as_dangerous_when_something_threatens() {
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Elite","hp":80,"block":0,"powers":[]}]),
            json!([strike("s:1", 6, json!(["e:1"]))]),
        );
        f["run"]["roomType"] = json!("Elite");
        f["run"]["turn"] = json!(1);
        assert!(is_dangerous_turn(&f, &analyze(&f, false)));
        f["run"]["turn"] = json!(3);
        assert!(!is_dangerous_turn(&f, &analyze(&f, false)));
        f["enemies"][0]["damage"] = json!(4);
        assert!(is_dangerous_turn(&f, &analyze(&f, false)));
    }

    #[test]
    fn solver_uses_per_enemy_damage_from_the_bridge() {
        // Strike shows 6 untargeted; the Vulnerable enemy takes 9, the Flutter enemy only 3.
        let mut card = strike("s:1", 6, json!(["e:vuln", "e:flutter"]));
        card["damageByTarget"] = json!({"e:vuln": 9, "e:flutter": 3});
        let f = solver_frame(
            json!([{"id":"e:vuln","name":"V","hp":9,"block":0,"damage":5,"hits":1,"powers":[]},
                   {"id":"e:flutter","name":"F","hp":5,"block":0,"damage":5,"hits":1,"powers":[]}]),
            json!([card]),
        );
        let a = analyze(&f, false);
        assert!(a.lethal_plan.is_none(), "one Strike cannot kill both");
        assert_eq!(a.killable_enemies, vec!["e:vuln"], "6 untargeted would wrongly kill the Flutter enemy");
    }

    #[test]
    fn solver_caps_hp_loss_and_counts_reactive_damage() {
        let mut multi = strike("s:1", 10, json!(["e:1"]));
        multi["hits"] = json!(3);
        let hard = solver_frame(
            json!([{"id":"e:1","name":"Tough","hp":20,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"HARD_TO_KILL_POWER","amount":5}]}]),
            json!([multi.clone()]),
        );
        assert!(analyze(&hard, false).lethal_plan.is_none(), "3 hits capped at 5 deal 15 < 20");

        let slippery = solver_frame(
            json!([{"id":"e:1","name":"Eel","hp":3,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"SLIPPERY_POWER","amount":1}]}]),
            json!([multi]),
        );
        assert!(analyze(&slippery, false).lethal_plan.is_some(), "3 hits of 1 kill a 3 HP enemy");

        let mut low = solver_frame(
            json!([{"id":"e:1","name":"Burner","hp":6,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"FLAME_BARRIER_POWER","amount":4}]}]),
            json!([strike("s:1", 6, json!(["e:1"]))]),
        );
        low["run"]["hp"] = json!(4);
        assert!(analyze(&low, false).lethal_plan.is_none(), "Flame Barrier would kill the player first");

        // Skittish blocks after the first card that deals unblocked damage.
        let skittish = solver_frame(
            json!([{"id":"e:1","name":"Gardener","hp":9,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"SKITTISH_POWER","amount":4}]}]),
            json!([strike("s:1", 6, json!(["e:1"])), strike("s:2", 6, json!(["e:1"]))]),
        );
        assert!(analyze(&skittish, false).lethal_plan.is_none(), "9 - 6 = 3, then 6 - 4 block = 2 leaves 1 HP");
    }

    #[test]
    fn enrage_raises_incoming_damage_for_each_skill() {
        let f = solver_frame(
            json!([{"id":"e:1","name":"Nob","hp":80,"block":0,"damage":10,"hits":2,
                    "powers":[{"id":"ENRAGE_POWER","amount":2}]}]),
            json!([{"key":"d:1","id":"DEF","name":"Defend","kind":"card","cardType":"Skill","cost":1,
                    "block":5,"target":"Self","targets":[],"playable":true}]),
        );
        // Without Enrage, Defend leaves 20 - 5 = 15; the Skill also adds 2 Strength to both hits: 24 - 5 = 19.
        let a = analyze(&f, false);
        assert_eq!(a.min_damage_taken, 19);
    }

    /// Hand card with the bridge's per-enemy damage breakdown (additive, multiplier, no cap).
    fn modeled_attack(key: &str, damage: i64, targets: &[&str], extra: Value) -> Value {
        let mut card = strike(key, damage, json!(targets));
        let model: serde_json::Map<String, Value> = targets
            .iter()
            .map(|t| ((*t).to_owned(), json!([damage as f64, 1.0, null])))
            .collect();
        card["damageModel"] = Value::Object(model);
        card["powered"] = json!(true);
        if let Value::Object(extra) = extra {
            for (k, v) in extra {
                card[k] = v;
            }
        }
        card
    }

    #[test]
    fn vulnerable_applied_first_raises_later_hits() {
        // Bash (8, applies Vulnerable) then Strike (6 -> 9) kills 17 HP; Strike first only reaches 14.
        let mut bash = modeled_attack("bash", 8, &["e:1"], json!({
            "applies":[{"power":"VULNERABLE_POWER","amount":2,"to":"target"}]
        }));
        bash["cost"] = json!(2);
        let f = solver_frame(
            json!([{"id":"e:1","name":"Cultist","hp":17,"block":0,"damage":6,"hits":1,"powers":[]}]),
            json!([modeled_attack("strike", 6, &["e:1"], json!({})), bash]),
        );
        let a = analyze(&f, false);
        assert_eq!(lethal_keys(&a), vec!["bash", "strike"]);
        assert!(a.lethal_plan.unwrap().steps[0].why.contains("취약"));
    }

    #[test]
    fn strength_and_energy_setup_cards_are_played_before_attacks() {
        let inflame = json!({"key":"inflame","id":"INFLAME","name":"Inflame","kind":"card","cardType":"Power",
            "cost":1,"target":"Self","targets":[],"playable":true,
            "applies":[{"power":"STRENGTH_POWER","amount":2,"to":"self"}]});
        let f = solver_frame(
            json!([{"id":"e:1","name":"Jaw","hp":16,"block":0,"damage":6,"hits":1,"powers":[]}]),
            json!([modeled_attack("s:1", 6, &["e:1"], json!({})), modeled_attack("s:2", 6, &["e:1"], json!({})), inflame]),
        );
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["inflame", "s:1", "s:2"]);

        // A 0-cost energy card unlocks a third Strike that 2 energy could not pay for.
        let mut f2 = solver_frame(
            json!([{"id":"e:1","name":"Jaw","hp":18,"block":0,"damage":6,"hits":1,"powers":[]}]),
            json!([
                modeled_attack("s:1", 6, &["e:1"], json!({})),
                modeled_attack("s:2", 6, &["e:1"], json!({})),
                modeled_attack("s:3", 6, &["e:1"], json!({})),
                {"key":"spark","id":"SPARK","name":"Spark","kind":"card","cardType":"Skill","cost":0,
                 "target":"Self","targets":[],"playable":true,"energyGain":1}
            ]),
        );
        f2["run"]["energy"] = json!(2);
        let keys = lethal_keys(&analyze(&f2, false));
        assert_eq!(keys.len(), 4);
        let spark = keys.iter().position(|k| k == "spark").unwrap();
        assert!(spark < 3, "the energy card has to come before the third Strike: {keys:?}");
    }

    #[test]
    fn reflect_damage_hits_block_first() {
        let mut card = modeled_attack("s:1", 3, &["e:1"], json!({}));
        card["hits"] = json!(2);
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Spiker","hp":6,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"THORNS_POWER","amount":3}]}]),
            json!([card]),
        );
        f["run"]["hp"] = json!(5);
        // 2 hits x 3 Thorns = 6 would kill a 5 HP player...
        assert!(analyze(&f, false).lethal_plan.is_none());
        // ...unless 4 block soaks part of it (2 HP lost).
        f["run"]["block"] = json!(4);
        assert!(analyze(&f, false).lethal_plan.is_some());
    }

    #[test]
    fn ai_opening_outcome_follows_step_order() {
        let mut bash = modeled_attack("bash", 8, &["e:1"], json!({
            "applies":[{"power":"VULNERABLE_POWER","amount":2,"to":"target"}]
        }));
        bash["cost"] = json!(2);
        let f = solver_frame(
            json!([{"id":"e:1","name":"Cultist","hp":40,"block":0,"damage":6,"hits":1,"powers":[]}]),
            json!([modeled_attack("strike", 6, &["e:1"], json!({})), bash]),
        );
        let step = |k: &str| CombatStep { key: k.into(), target: "e:1".into(), label: k.into(), why: String::new() };
        let after_bash = simulate_steps(&f, &[step("bash"), step("strike")]).unwrap();
        let after_strike = simulate_steps(&f, &[step("strike"), step("bash")]).unwrap();
        assert_eq!(after_bash.energy_left, 0);
        // Same cards, different order: Bash first leaves the Cultist 3 HP lower.
        let hp = |o: &CombatOutcome| o.expected_kills;
        assert_eq!(hp(&after_bash), hp(&after_strike));
        let sim = build_sim(&f, 31);
        let start = sim.start(3, 0, 0);
        let bash = sim.cards.iter().position(|c| c.key == "bash").unwrap();
        let strike = sim.cards.iter().position(|c| c.key == "strike").unwrap();
        let order_a = sim.play(&sim.play(&start, bash, Some(0)).unwrap(), strike, Some(0)).unwrap();
        let order_b = sim.play(&sim.play(&start, strike, Some(0)).unwrap(), bash, Some(0)).unwrap();
        assert_eq!(order_a.enemies[0].hp, 40 - 8 - 9);
        assert_eq!(order_b.enemies[0].hp, 40 - 6 - 8);
    }

    fn one_enemy(hp: i64, damage: i64) -> Value {
        json!([{"id":"e:1","name":"Jaw","hp":hp,"block":0,"damage":damage,"hits":1,"powers":[]}])
    }

    #[test]
    fn conditional_benefits_are_dropped_but_drawbacks_kept() {
        // Bash whose Vulnerable sits behind a branch: 8 + 6 = 14 cannot promise a 17 HP kill.
        let mut bash = modeled_attack("bash", 8, &["e:1"], json!({
            "applies":[{"power":"VULNERABLE_POWER","amount":2,"to":"target","conditional":true}]
        }));
        bash["cost"] = json!(2);
        let f = solver_frame(one_enemy(17, 6), json!([modeled_attack("strike", 6, &["e:1"], json!({})), bash]));
        assert!(analyze(&f, false).lethal_plan.is_none());

        let weak = json!({"power":"WEAK_POWER","amount":1,"to":"self","conditional":true});
        assert_eq!(effect_of(&weak, false, false, false), Some((Effect::SelfWeak, ApplyTo::Player)));
        let other = json!({"power":"VULNERABLE_POWER","amount":1,"to":"other"});
        assert_eq!(effect_of(&other, true, false, false), None);
    }

    #[test]
    fn x_cost_attack_hits_once_per_energy_spent() {
        let mut whirl = modeled_attack("whirl", 5, &["e:1"], json!({"xHits":true,"costX":true,"xBonus":0}));
        whirl["cost"] = json!(-2);
        whirl["target"] = json!("AllEnemies");
        whirl["targets"] = json!([]);
        let f = solver_frame(one_enemy(15, 6), json!([whirl.clone()]));
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["whirl"]);
        // A Strike first leaves 2 energy: 6 + 2 x 5 = 16 still kills; 3 x 5 alone does not reach 16.
        let f = solver_frame(one_enemy(16, 6), json!([whirl, modeled_attack("strike", 6, &["e:1"], json!({}))]));
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["strike", "whirl"]);
    }

    #[test]
    fn vigor_is_spent_by_the_first_attack() {
        // The game's current values already include 5 Vigor (11 per Strike); only the first one keeps it.
        let mut f = solver_frame(one_enemy(17, 6), json!([
            modeled_attack("s:1", 11, &["e:1"], json!({})),
            modeled_attack("s:2", 11, &["e:1"], json!({}))
        ]));
        f["run"]["powers"] = json!([{"id":"VIGOR_POWER","amount":5}]);
        assert!(analyze(&f, false).lethal_plan.is_some());
        f["enemies"][0]["hp"] = json!(18);
        assert!(analyze(&f, false).lethal_plan.is_none());

        // Vigor gained mid-turn lands on the next attack.
        let rally = json!({"key":"rally","id":"RALLY","name":"Rally","kind":"card","cardType":"Skill","cost":1,
            "target":"Self","targets":[],"playable":true,"applies":[{"power":"VIGOR_POWER","amount":4,"to":"self"}]});
        let f = solver_frame(one_enemy(10, 6), json!([modeled_attack("s:1", 6, &["e:1"], json!({})), rally]));
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["rally", "s:1"]);
    }

    #[test]
    fn enemy_strength_loss_lowers_incoming_damage() {
        let wail = json!({"key":"wail","id":"WAIL","name":"Wail","kind":"card","cardType":"Skill","cost":1,
            "target":"AnyEnemy","targets":["e:1"],"playable":true,
            "applies":[{"power":"STRENGTH_POWER","amount":-3,"to":"target"}]});
        let f = solver_frame(one_enemy(40, 10), json!([wail]));
        assert_eq!(analyze(&f, false).min_damage_taken, 7);
    }

    #[test]
    fn hp_payment_cannot_kill_the_player() {
        let mut f = solver_frame(one_enemy(40, 0), json!([
            {"key":"blood","id":"BLOODLETTING","name":"Bloodletting","kind":"card","cardType":"Skill","cost":0,
             "target":"Self","targets":[],"playable":true,"selfHpLoss":3,"energyGain":2},
            modeled_attack("s:1", 6, &["e:1"], json!({}))
        ]));
        f["run"]["hp"] = json!(3);
        let sim = build_sim(&f, 31);
        let blood = sim.cards.iter().position(|c| c.key == "blood").unwrap();
        assert!(sim.play(&sim.start(1, 0, 0), blood, None).is_none());
        f["run"]["hp"] = json!(4);
        let sim = build_sim(&f, 31);
        let after = sim.play(&sim.start(1, 0, 0), blood, None).unwrap();
        assert_eq!((after.energy, after.hp_lost), (3, 3));
    }

    #[test]
    fn random_target_is_simulated_only_against_a_single_enemy() {
        let mut flick = modeled_attack("flick", 10, &["e:1"], json!({}));
        flick["target"] = json!("RandomEnemy");
        flick["targets"] = json!([]);
        let f = solver_frame(one_enemy(10, 6), json!([flick.clone()]));
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["flick"]);
        let f = solver_frame(
            json!([{"id":"e:1","name":"A","hp":10,"block":0,"damage":5,"hits":1,"powers":[]},
                   {"id":"e:2","name":"B","hp":1,"block":0,"damage":5,"hits":1,"powers":[]}]),
            json!([flick]),
        );
        let sim = build_sim(&f, 31);
        assert!(sim.cards.is_empty());
        assert_eq!(sim.excluded, vec!["Strike".to_owned()]);
    }

    #[test]
    fn player_side_potion_buffs_the_player() {
        let potion = json!({"key":"potion:1:STRENGTH_POTION","id":"STRENGTH_POTION","name":"Strength Potion",
            "kind":"potion","cost":0,"target":"AnyPlayer","targets":[],"playable":true,
            "applies":[{"power":"STRENGTH_POWER","amount":2,"to":"target"}]});
        let mut f = solver_frame(one_enemy(8, 6), json!([potion, modeled_attack("s:1", 6, &["e:1"], json!({}))]));
        f["options"][0]["targets"] = json!(["IRONCLAD:1"]);
        f["allies"] = json!([{"id":"IRONCLAD:1","isSelf":true}]);
        let a = analyze(&f, false);
        assert_eq!(lethal_keys(&a), vec!["potion:1:STRENGTH_POTION", "s:1"]);
        assert_eq!(a.lethal_plan.unwrap().steps[0].target, "IRONCLAD:1");
    }

    #[test]
    fn buffer_and_end_turn_block_soften_incoming_hits() {
        // 3 hits of 6: Plating 4 + Frost 2 soak the first hit, Buffer cancels the second, the third lands.
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Jaw","hp":40,"block":0,"damage":6,"hits":3,"powers":[]}]),
            json!([]),
        );
        f["run"]["powers"] = json!([{"id":"PLATING_POWER","amount":4},{"id":"BUFFER_POWER","amount":1}]);
        f["run"]["endTurnBlock"] = json!(2);
        assert_eq!(analyze(&f, false).min_damage_taken, 6);
    }

    #[test]
    fn reflect_and_explosive_hurt_the_attacker() {
        // Reflect: 5 block on the enemy sends 5 back to a 5 HP player.
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Mirror","hp":20,"block":5,"damage":0,"hits":1,
                    "powers":[{"id":"REFLECT_POWER","amount":1}]}]),
            json!([modeled_attack("s:1", 8, &["e:1"], json!({}))]),
        );
        f["run"]["hp"] = json!(5);
        let sim = build_sim(&f, 31);
        assert!(sim.play(&sim.start(3, 0, 0), 0, Some(0)).is_none());
        assert_eq!(sim.play(&sim.start(3, 0, 2), 0, Some(0)).unwrap().hp_lost, 3);

        // Explosive: killing it costs 10 HP, so a 10 HP player cannot take that line.
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Bomb","hp":6,"block":0,"damage":0,"hits":1,
                    "powers":[{"id":"EXPLOSIVE_POWER","amount":10}]}]),
            json!([modeled_attack("s:1", 6, &["e:1"], json!({}))]),
        );
        f["run"]["hp"] = json!(10);
        assert!(analyze(&f, false).lethal_plan.is_none());
        f["run"]["hp"] = json!(11);
        assert!(analyze(&f, false).lethal_plan.is_some());
    }

    #[test]
    fn next_turn_estimate_adds_ritual_and_drops_expiring_weak() {
        let pattern = json!({"threat":{"nextGuaranteedAttack":true,"nextMaxDamage":6},
            "next":[{"damage":6,"hits":1}]});
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Cultist","hp":40,"block":0,"damage":6,"hits":1,
                    "powers":[{"id":"RITUAL_POWER","amount":3}],"pattern":pattern}]),
            json!([]),
        );
        assert_eq!(analyze(&f, false).next_turn_guaranteed_damage, 9);
        // Weak with one stack wears off after this enemy turn: 6 shown now is 8 next turn (+3 Ritual).
        f["enemies"][0]["powers"] = json!([{"id":"RITUAL_POWER","amount":3},{"id":"WEAK_POWER","amount":1}]);
        assert_eq!(analyze(&f, false).next_turn_guaranteed_damage, 11);
    }

    #[test]
    fn untargeted_pick_has_no_play_target_but_keeps_the_focus_enemy() {
        let guide = |key: &str, role: &str, target: &str| CardGuide {
            key: key.into(), label: key.into(), role: role.into(), target: target.into(), playable: true,
            ..Default::default()
        };
        let briefing = CombatBriefing {
            priority_target: "slug:1".into(),
            card_guides: vec![guide("hand:defend", "defend", ""), guide("hand:strike", "core", "slug:2")],
            ..Default::default()
        };
        let advice = |choice: &str| crate::coach::Advice {
            choice: Some(choice.into()),
            combat_plan: Some(CombatPlan { briefing: Some(briefing.clone()), ..Default::default() }),
            ..Default::default()
        };
        // Defend picks no creature: the focus enemy must not be shown as its target.
        assert_eq!(advice("hand:defend").combat_target(), None);
        assert_eq!(advice("hand:defend").combat_focus(), Some("slug:1"));
        // An aimed card keeps its own target, even when it differs from the focus enemy.
        assert_eq!(advice("hand:strike").combat_target(), Some("slug:2"));
        assert_eq!(pick_from_guides(&briefing.card_guides), (Some("hand:defend".into()), None));
    }

    #[test]
    fn common_sts2_powers_keep_local_lethal_active_and_pen_nib_is_consumed() {
        // Demon Form + Focus on player and Impaled on enemy must not turn off local lethal.
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Cultist","hp":12,"block":0,"damage":6,"hits":1,
                    "powers":[{"id":"IMPALED_POWER","amount":1}]}]),
            json!([modeled_attack("s:1", 6, &["e:1"], json!({})), modeled_attack("s:2", 6, &["e:1"], json!({}))]),
        );
        f["run"]["powers"] = json!([{"id":"DEMON_FORM_POWER","amount":2},{"id":"FOCUS_POWER","amount":2}]);
        assert_eq!(lethal_keys(&analyze(&f, false)).len(), 2);

        // Pen Nib active: bridge sends 12 (2x) on both strikes; only the first gets 2x (12 + 6 = 18, not 24).
        let mut nib = solver_frame(
            one_enemy(19, 6),
            json!([
                {"key":"s:1","id":"STRIKE","name":"Strike","kind":"card","cardType":"Attack","cost":1,
                 "damage":12,"damageByTarget":{"e:1":12},"damageModel":{"e:1":[6.0,2.0,null]},"powered":true,
                 "hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true},
                {"key":"s:2","id":"STRIKE","name":"Strike","kind":"card","cardType":"Attack","cost":1,
                 "damage":12,"damageByTarget":{"e:1":12},"damageModel":{"e:1":[6.0,2.0,null]},"powered":true,
                 "hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true}
            ]),
        );
        nib["run"]["penNibActive"] = json!(true);
        assert!(analyze(&nib, false).lethal_plan.is_none(), "second strike must not reuse Pen Nib 2x");
        nib["enemies"][0]["hp"] = json!(18);
        assert_eq!(lethal_keys(&analyze(&nib, false)).len(), 2);
    }

    #[test]
    fn solver_models_poison_doom_minions_osty_artifact_slippery_hardened_shell_and_replay() {
        // Poison ticks before enemy attacks: 6 dmg + 6 poison kills a 12 HP attacker with 0 HP lost.
        let poison_card = json!({"key":"p:1","id":"POISON_STAB","name":"Poison Stab","kind":"card","cardType":"Attack",
            "cost":1,"damage":6,"damageByTarget":{"e:1":6},"damageModel":{"e:1":[6.0,1.0,null]},"powered":true,
            "hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true,
            "applies":[{"power":"POISON_POWER","amount":6,"to":"target"}]});
        let f = solver_frame(one_enemy(12, 15), json!([poison_card]));
        let a = analyze(&f, false);
        assert_eq!(lethal_keys(&a), vec!["p:1"]);
        assert_eq!(a.lethal_plan.unwrap().outcome.unwrap().expected_damage_taken, 0);

        // Doom kills at end of enemy turn (after attacking), so blocking still reduces HP loss to 0.
        let doom_card = json!({"key":"d:1","id":"DOOM_CARD","name":"Doom","kind":"card","cardType":"Skill",
            "cost":1,"target":"AnyEnemy","targets":["e:1"],"playable":true,
            "applies":[{"power":"DOOM_POWER","amount":10,"to":"target"}]});
        let defend = json!({"key":"b:1","id":"DEFEND","name":"Defend","kind":"card","cardType":"Skill",
            "cost":1,"block":10,"target":"Self","targets":[],"playable":true});
        let f = solver_frame(one_enemy(10, 10), json!([doom_card, defend.clone()]));
        let a = analyze(&f, false);
        let plan = a.lethal_plan.expect("Doom + Defend should find a 0-HP-loss clear");
        assert_eq!(plan.steps.len(), 2);
        assert_eq!(plan.outcome.unwrap().expected_damage_taken, 0);

        // Secondary minion does not block lethal once the primary enemy dies.
        let f = solver_frame(
            json!([
                {"id":"boss:1","name":"Leader","hp":6,"block":0,"damage":10,"hits":1,"powers":[]},
                {"id":"min:1","name":"Minion","hp":50,"block":0,"damage":5,"hits":1,"isSecondary":true,"powers":[{"id":"MINION_POWER","amount":1}]}
            ]),
            json!([modeled_attack("s:1", 6, &["boss:1", "min:1"], json!({}))]),
        );
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["s:1"]);

        // Osty soak + Tungsten Rod + Orichalcum reduce incoming HP loss in hook order.
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Jaw","hp":40,"block":0,"damage":15,"hits":1,"powers":[]}]),
            json!([]),
        );
        f["run"]["orichalcumBlock"] = json!(6); // 15 - 6 = 9 unblocked
        f["run"]["ostySoak"] = json!(5);        // 9 - 5 = 4 after Osty
        f["run"]["tungstenRod"] = json!(1);     // 4 - 1 = 3 player HP lost
        assert_eq!(analyze(&f, false).min_damage_taken, 3);

        // Artifact blocks Vulnerable, preventing a false Vulnerable lethal.
        let bash = json!({"key":"bash","id":"BASH","name":"Bash","kind":"card","cardType":"Attack","cost":2,
            "damage":8,"damageByTarget":{"e:1":8},"damageModel":{"e:1":[8.0,1.0,null]},"powered":true,
            "hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true,
            "applies":[{"power":"VULNERABLE_POWER","amount":2,"to":"target"}]});
        let f = solver_frame(
            json!([{"id":"e:1","name":"Sentry","hp":17,"block":0,"damage":9,"hits":1,
                    "powers":[{"id":"ARTIFACT_POWER","amount":1}]}]),
            json!([bash, modeled_attack("s:1", 6, &["e:1"], json!({}))]),
        );
        assert!(analyze(&f, false).lethal_plan.is_none(), "Artifact blocks Vulnerable so 8 + 6 = 14 < 17");

        // Slippery 1 caps only the first hit to 1; the second hit deals full damage (1 + 10 = 11).
        let mut two_hit = modeled_attack("s:1", 10, &["e:1"], json!({}));
        two_hit["hits"] = json!(2);
        let f = solver_frame(
            json!([{"id":"e:1","name":"Eel","hp":11,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"SLIPPERY_POWER","amount":1}]}]),
            json!([two_hit]),
        );
        assert!(analyze(&f, false).lethal_plan.is_some());

        // Hardened Shell caps cumulative turn HP loss to its amount.
        let f = solver_frame(
            json!([{"id":"e:1","name":"Shell","hp":15,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"HARDENED_SHELL_POWER","amount":10}]}]),
            json!([modeled_attack("s:1", 10, &["e:1"], json!({})), modeled_attack("s:2", 10, &["e:1"], json!({}))]),
        );
        assert!(analyze(&f, false).lethal_plan.is_none(), "Hardened Shell caps turn HP loss at 10 < 15");

        // Replay multiplies Skill block too (Defend 5 with replay 1 gives 10 block).
        let mut replayed_defend = defend;
        replayed_defend["block"] = json!(5);
        replayed_defend["replay"] = json!(1);
        let f = solver_frame(one_enemy(40, 10), json!([replayed_defend]));
        assert_eq!(analyze(&f, false).min_damage_taken, 0);

        // NoBlock prevents card block gain.
        let mut f = solver_frame(one_enemy(40, 10), json!([
            {"key":"b:1","id":"DEFEND","name":"Defend","kind":"card","cardType":"Skill","cost":1,"block":8,"target":"Self","targets":[],"playable":true}
        ]));
        f["run"]["powers"] = json!([{"id":"NO_BLOCK_POWER","amount":1}]);
        assert_eq!(analyze(&f, false).min_damage_taken, 10);

        // Regent payEnergyWithStars lets excess energy cost be paid with Stars.
        let mut f = solver_frame(one_enemy(12, 6), json!([
            {"key":"big","id":"BIG","name":"Big","kind":"card","cardType":"Attack","cost":3,"starCost":1,
             "damage":12,"damageByTarget":{"e:1":12},"damageModel":{"e:1":[12.0,1.0,null]},"powered":true,
             "hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true}
        ]));
        f["run"]["energy"] = json!(1);
        f["run"]["stars"] = json!(3); // 1 starCost + 2 excess energy = 3 stars
        f["run"]["payEnergyWithStars"] = json!(true);
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["big"]);
    }

    #[test]
    fn unsafe_player_powers_block_local_lethal_while_no_energy_gain_and_constrict_are_modeled() {
        for power in ["VOID_FORM_POWER", "RINGING_POWER", "SMOGGY_POWER", "CHAINS_OF_BINDING_POWER", "STRETCH_POWER"] {
            let mut f = solver_frame(one_enemy(6, 5), json!([modeled_attack("s:1", 6, &["e:1"], json!({}))]));
            f["run"]["powers"] = json!([{"id": power, "amount": 1}]);
            let a = analyze(&f, false);
            assert!(a.uncertain_effects, "{power} must mark solver uncertain");
            assert!(a.lethal_plan.is_none(), "{power} must suppress local lethal");
        }

        // NO_ENERGY_GAIN blocks energyGain from skills/potions.
        let gain_e = json!({"key":"e:1","id":"ADRENALINE","name":"Energy","kind":"card","cardType":"Skill",
            "cost":0,"energyGain":2,"target":"Self","targets":[],"playable":true});
        let mut big = modeled_attack("a:1", 10, &["e:1"], json!({}));
        big["cost"] = json!(2);
        let mut f = solver_frame(one_enemy(10, 5), json!([gain_e, big]));
        f["run"]["energy"] = json!(0);
        f["run"]["powers"] = json!([{"id":"NO_ENERGY_GAIN_POWER","amount":1}]);
        assert!(analyze(&f, false).lethal_plan.is_none(), "NO_ENERGY_GAIN must block energyGain");

        // CONSTRICT hurts the player at player turn end even when Poison kills the enemy on enemy turn start,
        // unless the player directly kills all primary enemies this turn.
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Jaw","hp":6,"block":0,"damage":10,"hits":1,
                    "powers":[{"id":"POISON_POWER","amount":6}]}]),
            json!([]),
        );
        f["run"]["powers"] = json!([{"id":"CONSTRICT_POWER","amount":5}]);
        assert_eq!(analyze(&f, false).min_damage_taken, 5);
        // Direct kill ends combat before Constrict fires.
        let mut f2 = f.clone();
        f2["options"] = json!([modeled_attack("s:1", 6, &["e:1"], json!({}))]);
        assert_eq!(analyze(&f2, false).min_damage_taken, 0);
    }

    #[test]
    fn hardened_shell_zero_secondary_minions_and_unhittable_enemies_are_accurate() {
        // Hardened Shell with amount=0 (cap already exhausted this turn) stays trusted and blocks all damage.
        let f = solver_frame(
            json!([{"id":"e:1","name":"Shell","hp":5,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"HARDENED_SHELL_POWER","amount":0,"cap":15}]}]),
            json!([modeled_attack("s:1", 10, &["e:1"], json!({}))]),
        );
        let a = analyze(&f, false);
        assert!(!a.uncertain_effects, "explicit 0 remaining HardenedShell is known, not untrusted");
        assert!(a.lethal_plan.is_none());

        // Killing the only primary enemy stops surviving secondary minions from dealing incoming damage.
        let mut f = solver_frame(
            json!([
                {"id":"boss:1","name":"Leader","hp":6,"block":0,"damage":0,"hits":1,"powers":[]},
                {"id":"min:1","name":"Minion","hp":30,"block":0,"damage":25,"hits":1,"isSecondary":true,"powers":[]}
            ]),
            json!([modeled_attack("s:1", 6, &["boss:1"], json!({}))]),
        );
        f["run"]["hp"] = json!(10); // Would die to minion's 25 damage if minion attack weren't cleared on boss kill!
        let a = analyze(&f, false);
        assert_eq!(lethal_keys(&a), vec!["s:1"]);
        assert_eq!(a.lethal_plan.unwrap().outcome.unwrap().expected_damage_taken, 0);

        // Unhittable enemy ignores AoE damage and debuffs; RandomEnemy sees 1 hittable enemy.
        let aoe = json!({"key":"c:1","id":"CLEAVE","name":"Cleave","kind":"card","cardType":"Attack","cost":1,
            "damage":10,"damageByTarget":{"e:1":10,"e:2":10},"damageModel":{"e:1":[10.0,1.0,null],"e:2":[10.0,1.0,null]},
            "powered":true,"hits":1,"target":"AllEnemies","targets":[],"playable":true});
        let f = solver_frame(
            json!([
                {"id":"e:1","name":"Alive","hp":10,"block":0,"damage":5,"hits":1,"hittable":true,"powers":[]},
                {"id":"e:2","name":"Hidden","hp":10,"block":0,"damage":0,"hits":1,"hittable":false,"powers":[]}
            ]),
            json!([aoe]),
        );
        let a = analyze(&f, false);
        assert_eq!(a.killable_enemies, vec!["e:1"]);
        assert!(a.lethal_plan.is_none(), "AoE cannot kill unhittable enemy e:2");
    }

    #[test]
    fn regen_before_doom_depth0_poison_zero_now_buff_floor_weak_and_schema_fixes() {
        // REGEN heals before DOOM checks at enemy turn end.
        let doom = json!({"key":"d:1","id":"DOOM","name":"Doom","kind":"card","cardType":"Skill","cost":1,
            "target":"AnyEnemy","targets":["e:1"],"playable":true,
            "applies":[{"power":"DOOM_POWER","amount":10,"to":"target"}]});
        let f = solver_frame(
            json!([{"id":"e:1","name":"RegenFoe","hp":10,"maxHp":20,"block":0,"damage":0,"hits":1,
                    "powers":[{"id":"REGEN_POWER","amount":4}]}]),
            json!([doom]),
        );
        assert!(analyze(&f, false).lethal_plan.is_none(), "10 HP + 4 Regen = 14 > 10 Doom");

        // Depth-0 already-lethal Poison still emits END_TURN lethal AND computes max_total_block.
        let defend = json!({"key":"b:1","id":"DEFEND","name":"Defend","kind":"card","cardType":"Skill","cost":1,
            "block":7,"target":"Self","targets":[],"playable":true});
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Poisoned","hp":6,"block":0,"damage":10,"hits":1,
                    "powers":[{"id":"POISON_POWER","amount":6}]}]),
            json!([defend]),
        );
        f["options"].as_array_mut().unwrap().push(json!({"key":"END_TURN","kind":"endTurn","name":"End Turn","enabled":true}));
        let a = analyze(&f, false);
        assert_eq!(lethal_keys(&a), vec!["END_TURN"]);
        assert_eq!(a.max_total_block, 7, "depth-0 lethal must not skip exploring hand stats");

        // Attack reduced to 0 damage by negative Strength still keeps hit_models so Strength buff enables lethal.
        let inflame = json!({"key":"inf","id":"INFLAME","name":"Inflame","kind":"card","cardType":"Power","cost":1,
            "target":"Self","targets":[],"playable":true,
            "applies":[{"power":"STRENGTH_POWER","amount":6,"to":"self"}]});
        let zero_strike = json!({"key":"s:0","id":"STRIKE","name":"Strike","kind":"card","cardType":"Attack","cost":1,
            "damage":0,"damageByTarget":{"e:1":0},"damageModel":{"e:1":[-1.0,1.0,null]},"powered":true,
            "hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true});
        let f = solver_frame(one_enemy(5, 5), json!([inflame, zero_strike]));
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["inf", "s:0"]);

        // Enemy Weak mid-turn uses floor (5 * 0.75 = 3.75 -> 3 per hit, 3 * 3 = 9), not ceil (4 * 3 = 12).
        let weaken = json!({"key":"w:1","id":"WEAK","name":"Neutralize","kind":"card","cardType":"Skill","cost":0,
            "target":"AnyEnemy","targets":["e:1"],"playable":true,
            "applies":[{"power":"WEAK_POWER","amount":1,"to":"target"}]});
        let f = solver_frame(
            json!([{"id":"e:1","name":"Multi","hp":40,"block":0,"damage":5,"hits":3,"powers":[]}]),
            json!([weaken]),
        );
        assert_eq!(analyze(&f, false).min_damage_taken, 9);

        // WuppysLoyalty redirects pre-block attack hits to Osty (even overkill on the hit that kills Osty).
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Heavy","hp":40,"block":0,"damage":20,"hits":1,"powers":[]}]),
            json!([]),
        );
        f["run"]["ostyPreBlockSoak"] = json!(5);
        assert_eq!(analyze(&f, false).min_damage_taken, 0);

        // Skittish triggered=true does not grant block again this turn.
        let f = solver_frame(
            json!([{"id":"e:1","name":"Bug","hp":10,"block":0,"damage":5,"hits":1,
                    "powers":[{"id":"SKITTISH_POWER","amount":8,"triggered":true}]}]),
            json!([modeled_attack("s:1", 5, &["e:1"], json!({})), modeled_attack("s:2", 5, &["e:1"], json!({}))]),
        );
        assert_eq!(lethal_keys(&analyze(&f, false)), vec!["s:1", "s:2"]);

        // Expiring player Vulnerable lowers next-turn damage instead of clamping to nextMaxDamage; totalHits scales Ritual.
        let pattern = json!({"threat":{"nextGuaranteedAttack":true,"nextMaxDamage":15},
            "next":[{"damage":15,"hits":1,"totalHits":3}]});
        let mut f = solver_frame(
            json!([{"id":"e:1","name":"Foe","hp":40,"block":0,"damage":15,"hits":1,
                    "powers":[{"id":"RITUAL_POWER","amount":2}],"pattern":pattern}]),
            json!([]),
        );
        f["run"]["powers"] = json!([{"id":"VULNERABLE_POWER","amount":1}]);
        // 15 / 1.5 = 10 base, + 2 Ritual * 3 totalHits = 16; without Ritual (0), 10 < nextMaxDamage(15).
        assert_eq!(analyze(&f, false).next_turn_max_damage, 16);
        f["enemies"][0]["powers"] = json!([]);
        assert_eq!(analyze(&f, false).next_turn_max_damage, 10);

        // Schema excludes END_TURN from cardGuides[].ref and validate_steps rejects unplayable Curse at step > 0.
        let mut sf = frame();
        sf["options"].as_array_mut().unwrap().push(json!({"key":"curse:1","id":"DOUBT","name":"Doubt",
            "kind":"card","cardType":"Curse","cost":0,"target":"Self","targets":[],"playable":false,"enabled":false}));
        let sc = schema(&sf);
        let guide_enum = sc["properties"]["cardGuides"]["items"]["properties"]["ref"]["enum"].as_array().unwrap();
        assert!(!guide_enum.iter().any(|v| v == "END_TURN"));
        assert!(parse(&sf, json!({"reason":"test","steps":[
            {"ref":"hand:a","target":"","why":""},
            {"ref":"curse:1","target":"","why":""}
        ]})).is_err());
    }
