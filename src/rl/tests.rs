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
    let main = PathBuf::from("ext/spire-mentor/sts2-pycli/data/e2e/allchar_e2e_d11000_ema0999.e2ew");
    if !main.is_file() {
        return None;
    }
    let fool114 = PathBuf::from("ext/spire-mentor/sts2-pycli/data/e2e/fool_e2e_v0114_d1650_ema0996.e2ew");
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
fn in_combat_card_select_returns_unsupported() {
    let frame = json!({
        "session": "s1",
        "screen": "selection",
        "subscreen": "NCombatPileCardSelectScreen",
        "inCombat": true,
        "gameVersion": "v0.114.0",
        "run": {"character": "IRONCLAD", "players": 1, "hp": 70, "maxHp": 80},
        "options": [{"key": "selection:0:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "kind": "card"}]
    });
    assert!(adapter::translate_frame(&frame, false).is_err());
}

#[test]
fn weight_install_verifies_sha256_and_supports_rollback() {
    let dir = tempfile::tempdir().unwrap();
    let models = weights::models_dir(dir.path());
    // Reject bad sha256 immediately.
    let err = weights::atomic_install_weight(&models, "allchar", b"corrupt", "deadbeef").unwrap_err();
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
    assert!(
        map_rec.coverage.is_supported(),
        "map failed: {:?}",
        map_rec
    );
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
    assert!(!combat_rec.pv.is_empty(), "expected non-empty combat PV: {:?}", combat_rec);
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

    let mut run_bench = |name: &str, frame: &serde_json::Value, mode: RlSearchMode, iters: usize| {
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
    run_bench("combat_balanced_80sims", &combat_frame, RlSearchMode::Balanced, 10);
    run_bench("combat_deep_240sims", &combat_frame, RlSearchMode::Deep, 5);
}
