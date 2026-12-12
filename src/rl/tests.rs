use super::*;
use serde_json::json;
use std::path::PathBuf;

fn sample_map() -> serde_json::Value {
    json!({
        "current": {"col": 3, "row": 0},
        "boss": {"col": 3, "row": 3},
        "nodes": [
            {"col": 3, "row": 0, "kind": "Ancient", "visited": true, "children": [[2, 1], [4, 1]]},
            {"col": 2, "row": 1, "kind": "Monster", "visited": false, "children": [[2, 2]]},
            {"col": 4, "row": 1, "kind": "Unknown", "visited": false, "children": [[4, 2]]},
            {"col": 2, "row": 2, "kind": "RestSite", "visited": false, "children": [[3, 3]]},
            {"col": 4, "row": 2, "kind": "Shop", "visited": false, "children": [[3, 3]]},
            {"col": 3, "row": 3, "kind": "Boss", "visited": false, "children": []}
        ]
    })
}

fn starter_deck() -> serde_json::Value {
    json!([
        {"id": "STRIKE_IRONCLAD", "name": "Strike", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "AnyEnemy"},
        {"id": "STRIKE_IRONCLAD", "name": "Strike", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "AnyEnemy"},
        {"id": "STRIKE_IRONCLAD", "name": "Strike", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "AnyEnemy"},
        {"id": "STRIKE_IRONCLAD", "name": "Strike", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "AnyEnemy"},
        {"id": "STRIKE_IRONCLAD", "name": "Strike", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "AnyEnemy"},
        {"id": "DEFEND_IRONCLAD", "name": "Defend", "cardType": "Skill", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "Self"},
        {"id": "DEFEND_IRONCLAD", "name": "Defend", "cardType": "Skill", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "Self"},
        {"id": "DEFEND_IRONCLAD", "name": "Defend", "cardType": "Skill", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "Self"},
        {"id": "DEFEND_IRONCLAD", "name": "Defend", "cardType": "Skill", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "Self"},
        {"id": "BASH", "name": "Bash", "cardType": "Attack", "rarity": "Basic", "cost": 2, "upgrade": 0, "target": "AnyEnemy"}
    ])
}

fn dev_weights_if_present() -> Option<WeightPaths> {
    let main =
        PathBuf::from("ext/spire-mentor/sts2-pycli/data/e2e/allchar_e2e_d11000_ema0999.e2ew");
    if !main.is_file() {
        return None;
    }
    let fool114 =
        PathBuf::from("ext/spire-mentor/sts2-pycli/data/e2e/fool_e2e_v0114_d1650_ema0996.e2ew");
    Some(WeightPaths {
        main: Some(main),
        fool_v0114: fool114.is_file().then_some(fool114),
        fool_v0113: None,
        manifest_tag: "dev".into(),
    })
}

#[test]
fn coop_frames_return_unsupported_for_llm_fallback() {
    let frame = json!({
        "session": "s1",
        "screen": "combat",
        "gameVersion": "v0.114.0",
        "run": {"character": "IRONCLAD", "players": 2, "hp": 70, "maxHp": 80},
        "options": [{"key": "END_TURN", "kind": "endTurn", "id": "END_TURN"}]
    });
    let err = adapter::translate_frame(&frame, true).unwrap_err();
    assert!(err.contains("Co-op"));
}

#[test]
fn in_combat_card_selections_translate_with_embedded_combat_and_rank_correctly() {
    // 1. Hand exhaust (Burning Pact / True Grit): worst card (unupgraded Basic) chosen over Rare/upgraded
    let exhaust_frame = json!({
        "session": "s1",
        "screen": "selection",
        "subscreen": "NPlayerHand",
        "inCombat": true,
        "promptKey": "TO_EXHAUST",
        "selectionSource": "FromHand",
        "sourceModel": "BURNING_PACT",
        "sourceKind": "card",
        "minSelect": 1,
        "maxSelect": 1,
        "cancelable": false,
        "gameVersion": "v0.114.0",
        "run": {
            "character": "IRONCLAD",
            "players": 1,
            "hp": 70,
            "maxHp": 80,
            "energy": 2,
            "maxEnergy": 3,
            "seed": "TESTSEED",
            "deck": starter_deck(),
            "hand": [
                {"id": "STRIKE_IRONCLAD", "name": "Strike+", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 1},
                {"id": "STRIKE_IRONCLAD", "name": "Strike", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0},
                {"id": "OFFERING", "name": "Offering", "cardType": "Skill", "rarity": "Rare", "cost": 0, "upgrade": 0}
            ]
        },
        "enemies": [
            {"id": "NIBBIT:1", "modelId": "NIBBIT", "name": "Nibbit", "hp": 30, "maxHp": 42, "block": 0, "hittable": true, "intents": [{"kind": "Attack", "damage": 12, "hits": 1}]}
        ],
        "options": [
            {"key": "selection:0:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "name": "Strike+", "kind": "card", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 1},
            {"key": "selection:1:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "name": "Strike", "kind": "card", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0},
            {"key": "selection:2:OFFERING", "id": "OFFERING", "name": "Offering", "kind": "card", "cardType": "Skill", "rarity": "Rare", "cost": 0, "upgrade": 0}
        ]
    });
    let req = adapter::translate_frame(&exhaust_frame, false).unwrap();
    assert_eq!(req.advice_for, "card_select");
    assert!(req.state["combat"].is_object());
    assert_eq!(req.state["prompt_key"], "TO_EXHAUST");
    assert_eq!(req.state["source_model"], "BURNING_PACT");
    assert_eq!(req.state["seed"], "TESTSEED");
    let ranked = sts2_advisor::hand_select::rank(&req.state).unwrap();
    let parsed = adapter::parse_advice(&ranked, req.advice_for, &req.mapping, 1, false).unwrap();
    assert_eq!(
        parsed.choice.as_deref(),
        Some("selection:1:STRIKE_IRONCLAD")
    );

    // 2. Discard pile retrieval (Hologram / Headbutt): best card (Rare) chosen over Basic
    let discard_retrieve_frame = json!({
        "session": "s1",
        "screen": "selection",
        "subscreen": "NCombatPileCardSelectScreen",
        "inCombat": true,
        "promptKey": "HOLOGRAM.selectionScreenPrompt",
        "selectionSource": "FromCombatPile",
        "sourceModel": "HOLOGRAM",
        "sourceKind": "card",
        "minSelect": 1,
        "maxSelect": 1,
        "cancelable": false,
        "gameVersion": "v0.114.0",
        "run": {"character": "DEFECT", "players": 1, "hp": 70, "maxHp": 75, "energy": 2, "maxEnergy": 3},
        "enemies": [{"id": "NIBBIT:1", "modelId": "NIBBIT", "name": "Nibbit", "hp": 30, "maxHp": 42, "block": 0, "hittable": true, "intents": []}],
        "options": [
            {"key": "selection:0:STRIKE_DEFECT", "id": "STRIKE_DEFECT", "name": "Strike", "kind": "card", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0},
            {"key": "selection:1:SEEK", "id": "SEEK", "name": "Seek+", "kind": "card", "cardType": "Skill", "rarity": "Rare", "cost": 0, "upgrade": 1}
        ]
    });
    let req2 = adapter::translate_frame(&discard_retrieve_frame, false).unwrap();
    assert_eq!(req2.advice_for, "card_select");
    assert!(req2.state["combat"].is_object());
    let ranked2 = sts2_advisor::hand_select::rank(&req2.state).unwrap();
    let parsed2 =
        adapter::parse_advice(&ranked2, req2.advice_for, &req2.mapping, 1, false).unwrap();
    assert_eq!(parsed2.choice.as_deref(), Some("selection:1:SEEK"));

    // 3. In-combat choose-a-card (Discovery / Skill Potion): attaches embedded combat + choose_a_card surface
    let choose_frame = json!({
        "session": "s1",
        "screen": "reward",
        "subscreen": "NChooseACardSelectionScreen",
        "inCombat": true,
        "selectionSource": "FromChooseACardScreen",
        "sourceModel": "SKILL_POTION",
        "sourceKind": "potion",
        "gameVersion": "v0.114.0",
        "run": {"character": "IRONCLAD", "players": 1, "hp": 70, "maxHp": 80, "energy": 3, "maxEnergy": 3},
        "enemies": [{"id": "NIBBIT:1", "modelId": "NIBBIT", "name": "Nibbit", "hp": 30, "maxHp": 42, "block": 0, "hittable": true, "intents": []}],
        "options": [
            {"key": "reward:0:SHRUG_IT_OFF", "id": "SHRUG_IT_OFF", "name": "Shrug It Off", "kind": "card", "cardType": "Skill", "rarity": "Common", "cost": 1},
            {"key": "reward:1:OFFERING", "id": "OFFERING", "name": "Offering", "kind": "card", "cardType": "Skill", "rarity": "Rare", "cost": 0}
        ]
    });
    let req3 = adapter::translate_frame(&choose_frame, false).unwrap();
    assert_eq!(req3.advice_for, "card_reward");
    assert!(sts2_advisor::screen_advice::is_fight_offer(&req3.state));
    assert_eq!(req3.state["source_model"], "SKILL_POTION");
}

#[test]
fn enchant_transform_relic_treasure_and_potion_swap_translate_cleanly() {
    // 1. Enchant carries pending_enchantment
    let enchant_frame = json!({
        "session": "s1",
        "screen": "selection",
        "subscreen": "NDeckEnchantSelectScreen",
        "pendingEnchantment": "NIMBLE",
        "promptKey": "TO_ENCHANT",
        "minSelect": 1,
        "maxSelect": 1,
        "gameVersion": "v0.114.0",
        "run": {"character": "IRONCLAD", "players": 1, "hp": 70, "maxHp": 80, "deck": starter_deck()},
        "options": [{"key": "selection:0:DEFEND_IRONCLAD", "id": "DEFEND_IRONCLAD", "name": "Defend", "kind": "card"}]
    });
    let req = adapter::translate_frame(&enchant_frame, false).unwrap();
    assert_eq!(req.state["pending_enchantment"], "NIMBLE");
    assert_eq!(req.state["prompt_key"], "TO_ENCHANT");

    // 2. Korean "변환" prompt maps to TO_TRANSFORM
    let ko_transform = json!({
        "session": "s1",
        "screen": "selection",
        "subscreen": "NSimpleCardSelectScreen",
        "prompt": "변환할 카드를 선택하세요.",
        "gameVersion": "v0.114.0",
        "run": {"character": "IRONCLAD", "players": 1, "hp": 70, "maxHp": 80},
        "options": [{"key": "selection:0:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "name": "타격", "kind": "card"}]
    });
    let req_tr = adapter::translate_frame(&ko_transform, false).unwrap();
    assert_eq!(req_tr.state["prompt_key"], "TO_TRANSFORM");

    // 3. Boss relic choice
    let relic_frame = json!({
        "session": "s1",
        "screen": "relic",
        "subscreen": "NChooseARelicSelection",
        "gameVersion": "v0.114.0",
        "run": {"character": "IRONCLAD", "players": 1, "hp": 70, "maxHp": 80},
        "options": [
            {"key": "relic:0:COFFEE_DRIPPER", "id": "COFFEE_DRIPPER", "modelId": "COFFEE_DRIPPER", "name": "Coffee Dripper", "kind": "relic"},
            {"key": "relic:1:SNECKO_EYE", "id": "SNECKO_EYE", "modelId": "SNECKO_EYE", "name": "Snecko Eye", "kind": "relic"}
        ]
    });
    let req_relic = adapter::translate_frame(&relic_frame, false).unwrap();
    assert_eq!(req_relic.advice_for, "boss_relic");
    assert_eq!(
        req_relic.state["options"][0]["relic"]["id"],
        "COFFEE_DRIPPER"
    );

    // 4. Potion swap
    let swap_frame = json!({
        "session": "s1",
        "screen": "potion_swap",
        "subscreen": "NRewardsScreen",
        "rewardPotion": {"id": "FIRE_POTION", "modelId": "FIRE_POTION", "name": "Fire Potion"},
        "gameVersion": "v0.114.0",
        "run": {
            "character": "IRONCLAD",
            "players": 1,
            "hp": 70,
            "maxHp": 80,
            "potionCapacity": 2,
            "potions": [
                {"id": "BLOCK_POTION", "name": "Block Potion", "slot": 0},
                {"id": "WEAK_POTION", "name": "Weak Potion", "slot": 1}
            ]
        },
        "options": [
            {"key": "potion_swap:decline", "id": "DECLINE", "kind": "skip", "name": "Leave Fire Potion"},
            {"key": "potion_swap:discard:0", "id": "BLOCK_POTION", "kind": "potion_discard", "slot": 0, "name": "Discard Block Potion"},
            {"key": "potion_swap:discard:1", "id": "WEAK_POTION", "kind": "potion_discard", "slot": 1, "name": "Discard Weak Potion"}
        ]
    });
    let req_swap = adapter::translate_frame(&swap_frame, false).unwrap();
    assert_eq!(req_swap.advice_for, "potion_swap");
    assert!(req_swap.state["options"][0]["discard_slot"].is_null());
    assert_eq!(req_swap.state["options"][1]["discard_slot"], 0);
    assert_eq!(req_swap.state["options"][0]["reward"]["id"], "FIRE_POTION");
}

#[test]
fn weight_install_verifies_sha256_and_supports_rollback() {
    let dir = tempfile::tempdir().unwrap();
    let models = weights::models_dir(dir.path());
    // Reject bad sha256 immediately.
    let err =
        weights::atomic_install_weight(&models, "allchar", b"corrupt", "deadbeef").unwrap_err();
    assert!(err.contains("SHA-256 mismatch"));

    // Reject valid sha256 with invalid .e2ew payload.
    let bad_bytes = b"not an e2ew file";
    let bad_sha = weights::sha256_bytes(bad_bytes);
    assert!(weights::atomic_install_weight(&models, "allchar", bad_bytes, &bad_sha).is_err());

    // If real dev weights exist, test full atomic install + backup + rollback!
    if let Some(paths) = dev_weights_if_present() {
        let bytes = std::fs::read(paths.main.unwrap()).unwrap();
        let sha = weights::sha256_bytes(&bytes);
        let installed = weights::atomic_install_weight(&models, "allchar", &bytes, &sha).unwrap();
        assert!(installed.is_file());
        // Second install creates `.prev` backup.
        weights::atomic_install_weight(&models, "allchar", &bytes, &sha).unwrap();
        assert!(models.join("allchar.e2ew.prev").is_file());
        // Corrupt active file, then rollback restores valid net!
        std::fs::write(&installed, b"broken").unwrap();
        let restored = weights::rollback_weight(&models, "allchar").unwrap();
        assert_eq!(weights::sha256_file(&restored).unwrap(), sha);
    }
}

#[test]
fn instinct_evaluates_card_reward_and_map_and_combat_when_weights_present() {
    let Some(paths) = dev_weights_if_present() else {
        return;
    };
    let mut engine = RlEngine::from_paths(paths);

    // 1. Card reward screen
    let reward_frame = json!({
        "session": "test-run-1",
        "screen": "reward",
        "gameVersion": "v0.111.0",
        "map": sample_map(),
        "run": {
            "character": "IRONCLAD",
            "players": 1,
            "act": 1,
            "floor": 1,
            "hp": 74,
            "maxHp": 80,
            "gold": 115,
            "ascension": 10,
            "roomType": "Monster",
            "potionCapacity": 3,
            "potions": [],
            "relics": [{"id": "BURNING_BLOOD", "name": "Burning Blood"}],
            "deck": starter_deck(),
        },
        "options": [
            {"key": "reward:0:POMMEL_STRIKE", "id": "POMMEL_STRIKE", "kind": "card", "name": "Pommel Strike", "cardType": "Attack", "rarity": "Common", "cost": 1, "upgrade": 0, "target": "AnyEnemy", "enabled": true},
            {"key": "reward:1:SHRUG_IT_OFF", "id": "SHRUG_IT_OFF", "kind": "card", "name": "Shrug It Off", "cardType": "Skill", "rarity": "Common", "cost": 1, "upgrade": 0, "target": "Self", "enabled": true},
            {"key": "reward:2:ANGER", "id": "ANGER", "kind": "card", "name": "Anger", "cardType": "Attack", "rarity": "Common", "cost": 0, "upgrade": 0, "target": "AnyEnemy", "enabled": true},
            {"key": "reward:3:SKIP", "id": "SKIP", "kind": "skip", "name": "Skip", "enabled": true}
        ]
    });
    let reward_rec = engine.evaluate(&reward_frame, RlSearchMode::Fast, true);
    assert!(
        reward_rec.coverage.is_supported(),
        "reward failed: {:?}",
        reward_rec
    );
    assert!(reward_rec.choice.is_some());
    assert!(!reward_rec.candidates.is_empty());

    // 2. Map screen
    let map_frame = json!({
        "session": "test-run-1",
        "screen": "map",
        "gameVersion": "v0.111.0",
        "map": sample_map(),
        "run": {
            "character": "IRONCLAD",
            "players": 1,
            "act": 1,
            "floor": 0,
            "hp": 80,
            "maxHp": 80,
            "gold": 99,
            "ascension": 10,
            "potionCapacity": 3,
            "potions": [],
            "relics": [{"id": "BURNING_BLOOD", "name": "Burning Blood"}],
            "deck": starter_deck(),
        },
        "options": [
            {"key": "2,1", "id": "2,1", "kind": "map", "mapKind": "Monster", "name": "Monster", "col": 2, "row": 1, "enabled": true},
            {"key": "4,1", "id": "4,1", "kind": "map", "mapKind": "Unknown", "name": "Unknown", "col": 4, "row": 1, "enabled": true}
        ]
    });
    let map_rec = engine.evaluate(&map_frame, RlSearchMode::Fast, true);
    assert!(map_rec.coverage.is_supported(), "map failed: {:?}", map_rec);
    assert!(matches!(map_rec.choice.as_deref(), Some("2,1" | "4,1")));

    // 3. Combat screen
    let combat_frame = json!({
        "session": "test-run-1",
        "screen": "combat",
        "gameVersion": "v0.111.0",
        "map": sample_map(),
        "run": {
            "character": "IRONCLAD",
            "players": 1,
            "act": 1,
            "floor": 1,
            "turn": 1,
            "hp": 80,
            "maxHp": 80,
            "block": 0,
            "energy": 3,
            "maxEnergy": 3,
            "gold": 99,
            "ascension": 10,
            "roomType": "Monster",
            "potionCapacity": 3,
            "potions": [],
            "relics": [{"id": "BURNING_BLOOD", "name": "Burning Blood"}],
            "deck": starter_deck(),
            "powers": [],
            "drawCount": 5,
            "drawPile": [
                {"id": "STRIKE_IRONCLAD", "name": "Strike", "cardType": "Attack", "cost": 1, "upgrade": 0, "count": 2},
                {"id": "DEFEND_IRONCLAD", "name": "Defend", "cardType": "Skill", "cost": 1, "upgrade": 0, "count": 3}
            ],
            "discardPile": [],
            "exhaustPile": []
        },
        "enemies": [
            {
                "id": "NIBBIT:1",
                "modelId": "NIBBIT",
                "name": "Nibbit",
                "hp": 42,
                "maxHp": 42,
                "block": 0,
                "hittable": true,
                "powers": [],
                "moveId": "BUTT_MOVE",
                "intents": [{"kind": "Attack", "damage": 12, "hits": 1}]
            }
        ],
        "options": [
            {"key": "hand:1:BASH", "id": "BASH", "kind": "card", "name": "Bash", "cardType": "Attack", "rarity": "Basic", "cost": 2, "upgrade": 0, "target": "AnyEnemy", "targets": ["NIBBIT:1"], "playable": true, "enabled": true, "damage": 8},
            {"key": "hand:2:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "kind": "card", "name": "Strike", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "AnyEnemy", "targets": ["NIBBIT:1"], "playable": true, "enabled": true, "damage": 6},
            {"key": "hand:3:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "kind": "card", "name": "Strike", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "AnyEnemy", "targets": ["NIBBIT:1"], "playable": true, "enabled": true, "damage": 6},
            {"key": "hand:4:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "kind": "card", "name": "Strike", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "AnyEnemy", "targets": ["NIBBIT:1"], "playable": true, "enabled": true, "damage": 6},
            {"key": "hand:5:DEFEND_IRONCLAD", "id": "DEFEND_IRONCLAD", "kind": "card", "name": "Defend", "cardType": "Skill", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "Self", "targets": [], "playable": true, "enabled": true, "block": 5},
            {"key": "END_TURN", "id": "END_TURN", "kind": "endTurn", "name": "End Turn", "enabled": true}
        ]
    });
    let combat_rec = engine.evaluate(&combat_frame, RlSearchMode::Fast, true);
    assert!(
        combat_rec.coverage.is_supported(),
        "combat failed: {:?}",
        combat_rec
    );
    assert!(combat_rec.choice.is_some());
    assert!(
        !combat_rec.pv.is_empty(),
        "expected non-empty combat PV: {:?}",
        combat_rec
    );
}

#[cfg(unix)]
fn current_rss_kib() -> Option<u64> {
    let pid = std::process::id().to_string();
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &pid])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

#[cfg(not(unix))]
fn current_rss_kib() -> Option<u64> {
    None
}

fn summarize_latencies(mut samples_us: Vec<u128>) -> (f64, f64, f64, f64) {
    samples_us.sort_unstable();
    let n = samples_us.len().max(1);
    let mean = samples_us.iter().sum::<u128>() as f64 / n as f64 / 1000.0;
    let p50 = samples_us[n / 2] as f64 / 1000.0;
    let p95 = samples_us[((n * 95) / 100).min(n - 1)] as f64 / 1000.0;
    let max = *samples_us.last().unwrap_or(&0) as f64 / 1000.0;
    (mean, p50, p95, max)
}

#[test]
#[ignore = "Manual resource benchmark: cargo test --release --locked -- --ignored benchmark_inference_resources --nocapture"]
fn benchmark_inference_resources() {
    let paths = dev_weights_if_present().expect("dev weights required in ext/spire-mentor");
    let rss_before = current_rss_kib().unwrap_or(0);

    let load_start = std::time::Instant::now();
    let mut engine = RlEngine::from_paths(paths);

    let reward_frame = json!({
        "session": "bench-run",
        "screen": "reward",
        "gameVersion": "v0.114.0",
        "map": sample_map(),
        "run": {
            "character": "IRONCLAD",
            "players": 1,
            "act": 1,
            "floor": 1,
            "hp": 74,
            "maxHp": 80,
            "gold": 115,
            "ascension": 10,
            "roomType": "Monster",
            "potionCapacity": 3,
            "potions": [],
            "relics": [{"id": "BURNING_BLOOD", "name": "Burning Blood"}],
            "deck": starter_deck(),
        },
        "options": [
            {"key": "reward:0:POMMEL_STRIKE", "id": "POMMEL_STRIKE", "kind": "card", "name": "Pommel Strike", "cardType": "Attack", "rarity": "Common", "cost": 1, "upgrade": 0, "target": "AnyEnemy", "enabled": true},
            {"key": "reward:1:SHRUG_IT_OFF", "id": "SHRUG_IT_OFF", "kind": "card", "name": "Shrug It Off", "cardType": "Skill", "rarity": "Common", "cost": 1, "upgrade": 0, "target": "Self", "enabled": true},
            {"key": "reward:2:ANGER", "id": "ANGER", "kind": "card", "name": "Anger", "cardType": "Attack", "rarity": "Common", "cost": 0, "upgrade": 0, "target": "AnyEnemy", "enabled": true},
            {"key": "reward:3:SKIP", "id": "SKIP", "kind": "skip", "name": "Skip", "enabled": true}
        ]
    });
    let map_frame = json!({
        "session": "bench-run",
        "screen": "map",
        "gameVersion": "v0.114.0",
        "map": sample_map(),
        "run": {
            "character": "IRONCLAD",
            "players": 1,
            "act": 1,
            "floor": 0,
            "hp": 80,
            "maxHp": 80,
            "gold": 99,
            "ascension": 10,
            "potionCapacity": 3,
            "potions": [],
            "relics": [{"id": "BURNING_BLOOD", "name": "Burning Blood"}],
            "deck": starter_deck(),
        },
        "options": [
            {"key": "2,1", "id": "2,1", "kind": "map", "mapKind": "Monster", "name": "Monster", "col": 2, "row": 1, "enabled": true},
            {"key": "4,1", "id": "4,1", "kind": "map", "mapKind": "Unknown", "name": "Unknown", "col": 4, "row": 1, "enabled": true}
        ]
    });
    let combat_frame = json!({
        "session": "bench-run",
        "screen": "combat",
        "gameVersion": "v0.114.0",
        "map": sample_map(),
        "run": {
            "character": "IRONCLAD",
            "players": 1,
            "act": 1,
            "floor": 1,
            "turn": 1,
            "round": 1,
            "hp": 80,
            "maxHp": 80,
            "block": 0,
            "energy": 3,
            "maxEnergy": 3,
            "gold": 99,
            "ascension": 10,
            "roomType": "Monster",
            "potionCapacity": 3,
            "potions": [],
            "relics": [{"id": "BURNING_BLOOD", "name": "Burning Blood"}],
            "deck": starter_deck(),
            "powers": [],
            "drawCount": 5,
            "drawPile": [
                {"id": "STRIKE_IRONCLAD", "name": "Strike", "cardType": "Attack", "cost": 1, "upgrade": 0, "count": 2},
                {"id": "DEFEND_IRONCLAD", "name": "Defend", "cardType": "Skill", "cost": 1, "upgrade": 0, "count": 3}
            ],
            "discardPile": [],
            "exhaustPile": []
        },
        "enemies": [
            {
                "id": "NIBBIT:1",
                "modelId": "NIBBIT",
                "name": "Nibbit",
                "hp": 42,
                "maxHp": 42,
                "block": 0,
                "hittable": true,
                "powers": [],
                "moveId": "BUTT_MOVE",
                "intents": [{"kind": "Attack", "damage": 12, "hits": 1}]
            }
        ],
        "options": [
            {"key": "hand:1:BASH", "id": "BASH", "kind": "card", "name": "Bash", "cardType": "Attack", "rarity": "Basic", "cost": 2, "upgrade": 0, "target": "AnyEnemy", "targets": ["NIBBIT:1"], "playable": true, "enabled": true, "damage": 8},
            {"key": "hand:2:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "kind": "card", "name": "Strike", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "AnyEnemy", "targets": ["NIBBIT:1"], "playable": true, "enabled": true, "damage": 6},
            {"key": "hand:3:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "kind": "card", "name": "Strike", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "AnyEnemy", "targets": ["NIBBIT:1"], "playable": true, "enabled": true, "damage": 6},
            {"key": "hand:4:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "kind": "card", "name": "Strike", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "AnyEnemy", "targets": ["NIBBIT:1"], "playable": true, "enabled": true, "damage": 6},
            {"key": "hand:5:DEFEND_IRONCLAD", "id": "DEFEND_IRONCLAD", "kind": "card", "name": "Defend", "cardType": "Skill", "rarity": "Basic", "cost": 1, "upgrade": 0, "target": "Self", "targets": [], "playable": true, "enabled": true, "block": 5},
            {"key": "END_TURN", "id": "END_TURN", "kind": "endTurn", "name": "End Turn", "enabled": true}
        ]
    });

    // Warmup + model load
    let warm = engine.evaluate(&reward_frame, RlSearchMode::Fast, true);
    assert!(warm.coverage.is_supported());
    let cold_load_ms = load_start.elapsed().as_secs_f64() * 1000.0;
    let rss_loaded = current_rss_kib().unwrap_or(0);

    let mut run_bench = |name: &str,
                         frame: &serde_json::Value,
                         mode: RlSearchMode,
                         iters: usize| {
        let mut samples = Vec::with_capacity(iters);
        let wall = std::time::Instant::now();
        for _ in 0..iters {
            let t0 = std::time::Instant::now();
            let rec = engine.evaluate(frame, mode, true);
            assert!(rec.coverage.is_supported());
            samples.push(t0.elapsed().as_micros());
        }
        let total_ms = wall.elapsed().as_secs_f64() * 1000.0;
        let (mean, p50, p95, max) = summarize_latencies(samples);
        let rss_now = current_rss_kib().unwrap_or(0);
        println!(
            "BENCH|{name}|iters={iters}|mean={mean:.2}ms|p50={p50:.2}ms|p95={p95:.2}ms|max={max:.2}ms|total={total_ms:.1}ms|rss={:.1}MB",
            rss_now as f64 / 1024.0
        );
    };

    println!(
        "BENCH|cold_load|ms={cold_load_ms:.1}|rss_before={:.1}MB|rss_loaded={:.1}MB|delta={:.1}MB",
        rss_before as f64 / 1024.0,
        rss_loaded as f64 / 1024.0,
        rss_loaded.saturating_sub(rss_before) as f64 / 1024.0
    );

    run_bench("reward_fast", &reward_frame, RlSearchMode::Fast, 50);
    run_bench("map_fast", &map_frame, RlSearchMode::Fast, 50);
    run_bench("combat_fast", &combat_frame, RlSearchMode::Fast, 50);
    run_bench(
        "combat_balanced_80sims",
        &combat_frame,
        RlSearchMode::Balanced,
        10,
    );
    run_bench("combat_deep_240sims", &combat_frame, RlSearchMode::Deep, 5);
}

#[test]
fn noncombat_multi_select_translates_selected_cards_and_keeps_in_combat_isolated() {
    // 1. Non-combat multi-select with 1 card already chosen appends selectedCards at the tail
    // and passes picked_indices so remaining card indices stay 1-to-1 with option_keys.
    let noncombat_multi = json!({
        "session": "s1",
        "screen": "selection",
        "subscreen": "NDeckTransformSelectScreen",
        "promptKey": "TO_TRANSFORM",
        "minSelect": 2,
        "maxSelect": 2,
        "selectedCount": 1,
        "selectedCards": [
            {"id": "STRIKE_IRONCLAD", "name": "Strike", "cardType": "Attack", "rarity": "Basic", "cost": 1, "upgrade": 0}
        ],
        "gameVersion": "v0.114.0",
        "run": {"character": "IRONCLAD", "players": 1, "hp": 70, "maxHp": 80, "deck": starter_deck()},
        "options": [
            {"key": "selection:0:DEFEND_IRONCLAD", "id": "DEFEND_IRONCLAD", "name": "Defend", "kind": "card", "cardType": "Skill", "cost": 1},
            {"key": "selection:1:BASH", "id": "BASH", "name": "Bash", "kind": "card", "cardType": "Attack", "cost": 2}
        ]
    });
    let req = adapter::translate_frame(&noncombat_multi, false).unwrap();
    assert_eq!(req.advice_for, "card_select");
    assert_eq!(req.state["cards"].as_array().unwrap().len(), 3);
    assert_eq!(req.state["cards"][0]["index"], 0);
    assert_eq!(req.state["cards"][1]["index"], 1);
    assert_eq!(req.state["cards"][2]["index"], 2);
    assert_eq!(req.state["picked_indices"], json!([2]));
    assert_eq!(req.mapping.option_keys.len(), 2);
    assert_eq!(req.mapping.option_keys[0].0, "selection:0:DEFEND_IRONCLAD");
    assert_eq!(req.mapping.option_keys[1].0, "selection:1:BASH");

    // 2. In-combat multi-select must NOT emit picked_indices (stays single-step combat mirror).
    let combat_multi = json!({
        "session": "s1",
        "screen": "selection",
        "subscreen": "NPlayerHand",
        "inCombat": true,
        "promptKey": "GAMBLERS_BREW.selectionScreenPrompt",
        "minSelect": 0,
        "maxSelect": 5,
        "gameVersion": "v0.114.0",
        "run": {"character": "IRONCLAD", "players": 1, "hp": 70, "maxHp": 80, "energy": 3, "maxEnergy": 3, "deck": starter_deck()},
        "enemies": [{"id": "NIBBIT:1", "modelId": "NIBBIT", "name": "Nibbit", "hp": 30, "maxHp": 42, "block": 0, "hittable": true, "intents": []}],
        "options": [
            {"key": "selection:0:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "name": "Strike", "kind": "card", "cardType": "Attack", "cost": 1},
            {"key": "selection:1:DEFEND_IRONCLAD", "id": "DEFEND_IRONCLAD", "name": "Defend", "kind": "card", "cardType": "Skill", "cost": 1}
        ]
    });
    let req_combat = adapter::translate_frame(&combat_multi, false).unwrap();
    assert!(req_combat.state.get("picked_indices").is_none());
    assert!(req_combat.state["combat"].is_object());
}

#[test]
fn local_rl_rolls_out_noncombat_multi_select_and_keeps_combat_single() {
    let Some(paths) = dev_weights_if_present() else {
        return;
    };
    let mut engine = RlEngine::from_paths(paths);
    let deck = starter_deck();
    let deck_arr = deck.as_array().unwrap();
    let all_options: Vec<Value> = deck_arr
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut o = c.clone();
            o["key"] = json!(format!("selection:{i}:{}", c["id"].as_str().unwrap()));
            o["kind"] = json!("card");
            o["enabled"] = json!(true);
            o
        })
        .collect();
    let multi_transform = json!({
        "session": "rl-multi-test",
        "screen": "selection",
        "subscreen": "NDeckTransformSelectScreen",
        "promptKey": "TO_TRANSFORM",
        "minSelect": 2,
        "maxSelect": 2,
        "gameVersion": "v0.111.0",
        "map": sample_map(),
        "run": {
            "character": "IRONCLAD",
            "players": 1,
            "act": 1,
            "floor": 3,
            "hp": 72,
            "maxHp": 80,
            "gold": 99,
            "ascension": 10,
            "roomType": "Event",
            "potionCapacity": 3,
            "potions": [],
            "relics": [{"id": "BURNING_BLOOD", "name": "Burning Blood"}],
            "deck": deck
        },
        "options": all_options
    });
    let rec = engine.evaluate(&multi_transform, RlSearchMode::Fast, false);
    assert!(
        rec.coverage.is_supported(),
        "unexpected unsupported: {}",
        rec.note
    );
    assert_eq!(
        rec.choices.len(),
        2,
        "expected 2 rollout picks, got {:?}",
        rec.choices
    );
    assert_ne!(
        rec.choices[0], rec.choices[1],
        "rolled out picks must be distinct"
    );
    assert_eq!(rec.choice.as_deref(), Some(rec.choices[0].as_str()));

    // After picking 1 card (1 remaining out of 2), RL replays `selectedCards` via `picked_indices`
    // and returns a single remaining choice (so `choices` is empty).
    let remaining_options: Vec<Value> = deck_arr
        .iter()
        .skip(1)
        .enumerate()
        .map(|(i, c)| {
            let mut o = c.clone();
            o["key"] = json!(format!("selection:{i}:{}", c["id"].as_str().unwrap()));
            o["kind"] = json!("card");
            o["enabled"] = json!(true);
            o
        })
        .collect();
    let after_one = json!({
        "session": "rl-multi-test",
        "screen": "selection",
        "subscreen": "NDeckTransformSelectScreen",
        "promptKey": "TO_TRANSFORM",
        "minSelect": 2,
        "maxSelect": 2,
        "selectedCount": 1,
        "selectedCards": [deck[0].clone()],
        "gameVersion": "v0.111.0",
        "map": sample_map(),
        "run": {
            "character": "IRONCLAD",
            "players": 1,
            "act": 1,
            "floor": 3,
            "hp": 72,
            "maxHp": 80,
            "gold": 99,
            "ascension": 10,
            "roomType": "Event",
            "potionCapacity": 3,
            "potions": [],
            "relics": [{"id": "BURNING_BLOOD", "name": "Burning Blood"}],
            "deck": deck
        },
        "options": remaining_options
    });
    let rec2 = engine.evaluate(&after_one, RlSearchMode::Fast, false);
    assert!(
        rec2.coverage.is_supported(),
        "unexpected unsupported: {}",
        rec2.note
    );
    assert!(rec2.choice.is_some());
    assert!(
        rec2.choices.is_empty(),
        "only 1 pick left, choices should be empty"
    );
}
