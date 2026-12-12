use super::*;
use crate::rl::RlCoverage;
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::thread;
use std::time::{Duration, Instant};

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

fn anthropic_response(payload: &Value) -> String {
    json!({
        "id": "msg_test",
        "type": "message",
        "role": "assistant",
        "stop_reason": "end_turn",
        "content": [{"type": "text", "text": payload.to_string()}]
    })
    .to_string()
}

fn reward_frame(version: &str) -> Value {
    json!({
        "protocol": 1,
        "gameVersion": version,
        "session": "test-run",
        "connected": true,
        "screen": "reward",
        "run": {
            "character": "IRONCLAD",
            "players": 1,
            "act": 1,
            "floor": 3,
            "ascension": 10,
            "hp": 72,
            "maxHp": 80,
            "gold": 120,
            "deck": [
                {"id": "STRIKE_IRONCLAD", "modelId": "STRIKE_IRONCLAD", "name": "Strike", "upgraded": false},
                {"id": "DEFEND_IRONCLAD", "modelId": "DEFEND_IRONCLAD", "name": "Defend", "upgraded": false},
                {"id": "BASH", "modelId": "BASH", "name": "Bash", "upgraded": false}
            ],
            "relics": [{"id": "BURNING_BLOOD", "modelId": "BURNING_BLOOD", "name": "Burning Blood"}],
            "potions": []
        },
        "options": [
            {"key": "reward:0:POMMEL_STRIKE", "id": "POMMEL_STRIKE", "modelId": "POMMEL_STRIKE", "kind": "card", "name": "Pommel Strike", "cost": 1, "description": "Deal 9 damage. Draw 1 card.", "enabled": true},
            {"key": "reward:1:SHRUG_IT_OFF", "id": "SHRUG_IT_OFF", "modelId": "SHRUG_IT_OFF", "kind": "card", "name": "Shrug It Off", "cost": 1, "description": "Gain 8 Block. Draw 1 card.", "enabled": true},
            {"key": "reward:2:SKIP", "id": "SKIP", "kind": "skip", "name": "Skip", "enabled": true}
        ],
        "enemies": [],
        "map": {}
    })
}

fn coop_combat_frame() -> Value {
    json!({
        "protocol": 1,
        "gameVersion": "v0.114.0",
        "session": "coop-run",
        "connected": true,
        "screen": "combat",
        "combatTurn": {"ready": true, "playerTurn": true, "turn": 1},
        "run": {
            "character": "IRONCLAD",
            "players": 2,
            "act": 1,
            "floor": 2,
            "hp": 68,
            "maxHp": 80,
            "energy": 3,
            "block": 5,
            "turn": 1
        },
        "allies": [
            {"id": "self", "name": "Ironclad", "isSelf": true, "hp": 68, "maxHp": 80, "ready": false},
            {"id": "ally:1", "name": "Silent", "isSelf": false, "hp": 60, "maxHp": 70, "ready": false}
        ],
        "enemies": [
            {"id": "JAW_WORM:1", "modelId": "JAW_WORM", "name": "Jaw Worm", "hp": 42, "maxHp": 42, "block": 0, "damage": 11, "hits": 1, "intent": "Attack", "hittable": true}
        ],
        "options": [
            {"key": "hand:0:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "modelId": "STRIKE_IRONCLAD", "kind": "card", "name": "Strike", "cost": 1, "target": "AnyEnemy", "targets": ["JAW_WORM:1"], "enabled": true, "playable": true},
            {"key": "hand:1:DEFEND_IRONCLAD", "id": "DEFEND_IRONCLAD", "modelId": "DEFEND_IRONCLAD", "kind": "card", "name": "Defend", "cost": 1, "target": "Self", "enabled": true, "playable": true}
        ]
    })
}

fn wait_until(coach: &mut Coach, timeout: Duration, pred: impl Fn(&Coach) -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        coach.poll();
        if pred(coach) {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    coach.poll();
    pred(coach)
}

#[test]
fn toggles_commit_together_and_only_refresh_when_needed() {
    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    coach.set_offline(true);
    let before = coach.scene_revision();
    coach
        .set_app_auto_update(!coach.settings.app_auto_update)
        .unwrap();
    assert_eq!(coach.scene_revision(), before);
    coach.set_rl_enabled(false).unwrap();
    coach.set_combat_rl_enabled(true).unwrap();
    let rev = coach.scene_revision();
    assert_eq!(rev, before + 2);
    coach.set_combat_rl_enabled(true).unwrap();
    assert_eq!(coach.scene_revision(), rev);
    let saved = settings::json_file(&dir.path().join(PREFS))
        .unwrap()
        .unwrap();
    assert_eq!(saved["rl_enabled"], true);
    assert_eq!(saved["combat_rl_enabled"], true);
}

#[test]
fn failed_preference_write_preserves_memory_and_advice_revision() {
    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    let initial = coach.settings.clone();
    let rev = coach.scene_revision();
    std::fs::create_dir(dir.path().join(PREFS)).unwrap();
    assert!(coach.set_coop_auto_ai(!initial.coop_auto_ai).is_err());
    assert_eq!(coach.settings, initial);
    assert_eq!(coach.scene_revision(), rev);
}

#[test]
fn decision_and_turn_readiness_remain_distinct() {
    let mut frame = json!({"screen":"combat", "options":[{"key":"END_TURN"}]});
    assert!(decision::can_infer(&frame));
    frame["combatTurn"] = json!({"playerTurn":false, "ready":true});
    assert!(decision::is_decision_screen(&frame));
    assert!(!decision::can_infer(&frame));
    frame["screen"] = json!("selection");
    assert!(decision::can_infer(&frame));
    frame["options"] = json!([]);
    assert!(!decision::is_decision_screen(&frame));
}

#[test]
fn settings_migration_prefers_legacy_analysis_profile_and_drops_fast_ai_fields() {
    let raw = json!({
        "language": "en",
        "ai_enabled": true,
        "live_profile": "fast-id",
        "analysis_profile": "smart-id",
        "combat_auto_mode": "always",
        "auto_strategy": true,
        "profiles": [
            {"id": "fast-id", "name": "Fast", "provider": "openai", "model": "gpt-5.4-mini", "effort": "low", "max_tokens": 800},
            {"id": "smart-id", "name": "Smart", "provider": "anthropic", "model": "claude-sonnet-4-6", "effort": "", "max_tokens": 1600}
        ]
    });
    let migrated = Settings::from_saved_value(raw).unwrap();
    assert_eq!(migrated.ai_profile, "smart-id");
    assert!(migrated.rl_enabled);
    assert!(migrated.rl_auto_update_weights);
    assert!(migrated.ai_enabled);
    assert_eq!(migrated.language, "en");
}

#[test]
fn obsolete_review_data_does_not_block_existing_settings() {
    let dir = tempfile::tempdir().unwrap();
    let mut saved = serde_json::to_value(Settings::default()).unwrap();
    saved["language"] = json!("en");
    saved["review_profile"] = json!("retired");
    std::fs::write(dir.path().join(PREFS), saved.to_string()).unwrap();

    let mut coach = Coach::open(dir.path().to_owned());
    assert_eq!(coach.settings.language, "en");
    coach
        .apply_settings(coach.settings.clone(), "default", None)
        .unwrap();
}

#[test]
fn legacy_import_migrates_native_spiresmith_settings_and_keys() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = tempfile::tempdir().unwrap();
    let old = Settings {
        language: "en".into(),
        ai_enabled: true,
        ..Settings::default()
    };
    std::fs::write(
        legacy.path().join(PREFS),
        serde_json::to_vec_pretty(&old).unwrap(),
    )
    .unwrap();
    let old_keys = legacy.path().join("spiresmith-keys");
    std::fs::create_dir_all(&old_keys).unwrap();
    let key_name = old.profile(&old.ai_profile).unwrap().key_name().to_owned();
    std::fs::write(
        old_keys.join(format!("{key_name}.txt")),
        b"sk-old-profile-key",
    )
    .unwrap();
    std::fs::write(old_keys.join("spire-codex.txt"), b"sk-codex-old-key").unwrap();

    let mut coach = Coach::open(dir.path().to_owned());
    coach.import_legacy(legacy.path()).unwrap();

    assert_eq!(coach.settings.language, "en");
    assert!(coach.settings.ai_enabled);
    assert_eq!(
        settings::optional_key(
            dir.path(),
            coach.settings.profile(&coach.settings.ai_profile).unwrap()
        )
        .unwrap()
        .as_deref(),
        Some("sk-old-profile-key")
    );
    assert_eq!(
        settings::optional_codex_key(dir.path()).unwrap().as_deref(),
        Some("sk-codex-old-key")
    );
    assert!(dir
        .path()
        .join("spire-visor-keys/spire-codex.txt")
        .is_file());
}

#[test]
fn update_never_auto_calls_llm_and_merges_codex_as_auxiliary() {
    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    coach.set_offline(true);

    let frame = reward_frame("v0.114.0");
    coach.update(&frame);

    // Wait for local RL worker to complete (even offline).
    let done = wait_until(&mut coach, Duration::from_secs(5), |c| !c.rl_pending());
    assert!(done, "local RL worker should finish");
    assert_eq!(coach.live_state, LiveState::Idle);
    assert!(
        !coach.explain_pending,
        "LLM must never be auto-invoked on update()"
    );

    // Merge auxiliary Codex stats preview without overriding RL's pick.
    let original_choice = coach.advice.as_ref().and_then(|a| a.choice.clone());
    let stats_preview = Advice {
        title: "Card Reward".into(),
        source: "Spire Codex".into(),
        choice: Some("reward:2:SKIP".into()),
        insights: vec![OptionInsight {
            key: "reward:0:POMMEL_STRIKE".into(),
            win_rate: Some(54.2),
            pick_or_buy_rate: Some(41.0),
            ..Default::default()
        }],
        ..Default::default()
    };
    let rev = coach.rev.load(AtomicOrdering::Acquire);
    coach.handle(Event::Stats(rev, Some(stats_preview)));
    assert_eq!(
        coach.advice.as_ref().and_then(|a| a.choice.clone()),
        original_choice,
        "auxiliary Codex preview must never override RL choice"
    );
    assert!(coach
        .advice
        .as_ref()
        .unwrap()
        .insights
        .iter()
        .any(|i| i.key == "reward:0:POMMEL_STRIKE" && i.win_rate == Some(54.2)));
}

#[test]
fn manual_explain_rl_never_overrides_rl_decision_and_cancel_preserves_rl() {
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_seen = Arc::clone(&calls);
    let base = spawn_mock(move |_, _, _, raw| {
        calls_seen.fetch_add(1, AtomicOrdering::SeqCst);
        let body: Value = serde_json::from_str(raw).unwrap();
        let content = s(&body["messages"][0], "content");
        assert!(content.contains("rlDecision"));
        let reply = json!({
            "headline": "Shrug It Off stabilizes defense and cycles",
            "summary": "The RL policy favors Shrug It Off for immediate block density and card draw.",
            "stepNotes": [],
            "optionNotes": [
                {"ref": "reward:1:SHRUG_IT_OFF", "reason": "Best defensive draw option"},
                {"ref": "reward:0:POMMEL_STRIKE", "reason": "Solid attack alternative"}
            ],
            "alternativeNote": "Pommel Strike is close if you need frontload damage.",
            "caveat": ""
        });
        (200, "", anthropic_response(&reply))
    });

    let mut http = remote::client().unwrap();
    http.mock_provider = Some((base, Duration::from_secs(2)));

    let frame = decision::semantic(&reward_frame("v0.114.0"));
    let rl = crate::rl::RlRecommendation {
        engine_kind: crate::rl::RlEngineKind::SpireMentor,
        brain: "instinct".into(),
        coverage: RlCoverage::Exact,
        choice: Some("reward:1:SHRUG_IT_OFF".into()),
        choices: Vec::new(),
        target: None,
        win_rate: Some(64.0),
        win_rate_delta: None,
        state_value: None,
        expected_hp: None,
        floors_pred: None,
        entropy: None,
        entropy_norm: None,
        is_close_call: false,
        model_label: "Spire Mentor (Instinct)".into(),
        is_lethal: false,
        candidates: vec![
            crate::rl::types::RlCandidate {
                key: "reward:1:SHRUG_IT_OFF".into(),
                target: None,
                label: "Shrug It Off".into(),
                prob: 0.78,
                win_rate: Some(64.0),
                delta_wr: Some(0.0),
                delta_logit: None,
                banned: false,
                is_best: true,
            },
            crate::rl::types::RlCandidate {
                key: "reward:0:POMMEL_STRIKE".into(),
                target: None,
                label: "Pommel Strike".into(),
                prob: 0.22,
                win_rate: Some(60.9),
                delta_wr: Some(-3.1),
                delta_logit: None,
                banned: false,
                is_best: false,
            },
        ],
        pv: vec![],
        route_nodes: vec![],
        latency_ms: 8,
        fingerprint: "fp-test-1".into(),
        note: String::new(),
    };

    let mut p = Profile::new();
    p.provider = "anthropic".into();
    p.model = "claude-sonnet-4-6".into();

    let exp = remote::explain_rl(
        &http,
        &p,
        "sk-test",
        &frame,
        &rl,
        &Value::Null,
        true,
        &|| true,
    )
    .unwrap();
    assert_eq!(calls.load(AtomicOrdering::SeqCst), 1);
    assert_eq!(exp.rl_fingerprint, "fp-test-1");
    assert!(exp.headline.contains("Shrug It Off"));

    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    coach.set_offline(true);
    coach.current = Some(frame);
    coach.apply_rl(rl);
    assert_eq!(
        coach.advice.as_ref().and_then(|a| a.choice.as_deref()),
        Some("reward:1:SHRUG_IT_OFF")
    );
    coach.apply_explanation(exp);
    assert_eq!(
        coach.advice.as_ref().and_then(|a| a.choice.as_deref()),
        Some("reward:1:SHRUG_IT_OFF"),
        "AI explanation must never mutate RL's authoritative choice"
    );
    assert!(coach.advice.as_ref().unwrap().explanation.is_some());

    // Cancelling a pending explanation keeps RL advice intact.
    coach.live_state = LiveState::Waiting;
    coach.explain_pending = true;
    coach.cancel_explain();
    assert_eq!(coach.live_state, LiveState::Idle);
    assert!(!coach.explain_pending);
    assert_eq!(
        coach.advice.as_ref().and_then(|a| a.choice.as_deref()),
        Some("reward:1:SHRUG_IT_OFF")
    );
}

#[test]
fn coop_combat_disables_all_ai_and_keeps_hud_vitals_summary() {
    let frame = coop_combat_frame();
    let summary = summarize_combat(&frame);
    assert_eq!(summary.incoming_damage, 11);
    assert_eq!(summary.current_block, 5);
    assert_eq!(summary.unblocked_incoming, 6);
    assert_eq!(summary.allies_total, 1);
    assert_eq!(summary.allies_acting, 1);

    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    enable_test_ai(&mut coach, true);
    coach.update(&frame);
    assert!(!coach.rl_pending(), "co-op combat must not dispatch RL");
    assert!(
        !coach.auto_ai_pending(),
        "co-op combat must not schedule auto AI"
    );
    assert!(!coach.explain_pending, "co-op combat must not dispatch AI");
    assert!(
        coach.advice.is_none(),
        "co-op combat must not produce AI/RL advice"
    );
    assert_eq!(coach.live_state, LiveState::Idle);

    // Manual Ask AI / hotkey must also be a no-op during multiplayer combat.
    coach.request_explain();
    assert!(!coach.explain_pending);
    assert_eq!(coach.live_state, LiveState::Idle);
    assert!(coach.advice.is_none());
}

#[test]
fn combat_rl_toggle_disables_combat_without_affecting_non_combat() {
    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    coach.set_offline(true);

    coach.set_combat_rl_enabled(false).unwrap();
    assert!(coach.settings.rl_enabled);
    assert!(!coach.settings.combat_rl_enabled);

    // Combat screen should not dispatch RL when combat RL is off.
    let combat = coop_combat_frame();
    coach.update(&combat);
    assert!(!coach.rl_pending());
    assert!(coach.advice.is_none());

    // Non-combat reward screen still dispatches RL.
    let reward = reward_frame("0.114.0");
    coach.update(&reward);
    assert!(coach.rl_pending());

    // Re-enabling combat RL when global RL was off re-enables both.
    coach.set_rl_enabled(false).unwrap();
    assert!(!coach.settings.rl_enabled);
    coach.set_combat_rl_enabled(true).unwrap();
    assert!(coach.settings.rl_enabled);
    assert!(coach.settings.combat_rl_enabled);
}

#[test]
fn rl_combat_plan_surfaces_only_single_next_action() {
    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    coach.set_offline(true);
    let combat = json!({
        "connected": true,
        "session": "single-action-test",
        "screen": "combat",
        "gameVersion": "v0.114.0",
        "run": {"character": "IRONCLAD", "players": 1, "hp": 70, "maxHp": 80, "energy": 3, "seed": "SEED1"},
        "enemies": [{"id": "NIBBIT:1", "name": "Nibbit", "hp": 20, "maxHp": 40}],
        "options": [
            {"key": "hand:1:BASH", "id": "BASH", "kind": "card", "name": "Bash", "playable": true, "enabled": true},
            {"key": "hand:2:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "kind": "card", "name": "Strike", "playable": true, "enabled": true},
            {"key": "END_TURN", "id": "END_TURN", "kind": "endTurn", "name": "End Turn", "enabled": true}
        ]
    });
    let sem = decision::semantic(&combat);
    assert_eq!(sem["run"]["seed"], "SEED1");
    coach.current = Some(sem);
    coach.apply_rl(crate::rl::RlRecommendation {
        engine_kind: crate::rl::RlEngineKind::SpireMentor,
        brain: "instinct".into(),
        coverage: crate::rl::RlCoverage::Exact,
        choice: Some("hand:1:BASH".into()),
        choices: Vec::new(),
        target: Some("NIBBIT:1".into()),
        win_rate: Some(82.0),
        win_rate_delta: None,
        state_value: None,
        expected_hp: None,
        floors_pred: None,
        entropy: None,
        entropy_norm: None,
        is_close_call: false,
        model_label: "Spire Mentor (Instinct)".into(),
        pv: vec![
            crate::rl::types::RlStep {
                key: "hand:1:BASH".into(),
                target: "NIBBIT:1".into(),
                label: "Bash".into(),
            },
            crate::rl::types::RlStep {
                key: "hand:2:STRIKE_IRONCLAD".into(),
                target: "NIBBIT:1".into(),
                label: "Strike".into(),
            },
            crate::rl::types::RlStep {
                key: "END_TURN".into(),
                target: String::new(),
                label: "End Turn".into(),
            },
        ],
        is_lethal: true,
        candidates: vec![crate::rl::types::RlCandidate {
            key: "hand:1:BASH".into(),
            label: "Bash".into(),
            target: Some("NIBBIT:1".into()),
            prob: 0.91,
            win_rate: Some(82.0),
            delta_wr: Some(0.0),
            delta_logit: None,
            banned: false,
            is_best: true,
        }],
        route_nodes: Vec::new(),
        latency_ms: 9,
        note: String::new(),
        fingerprint: "fp-test".into(),
    });
    let advice = coach.advice.as_ref().unwrap();
    let plan = advice.combat_plan.as_ref().unwrap();
    assert_eq!(
        plan.steps.len(),
        1,
        "combat plan must surface only the single next action"
    );
    assert_eq!(plan.steps[0].key, "hand:1:BASH");
    assert_eq!(plan.steps[0].target, "NIBBIT:1");
    assert!(advice.title.contains("Bash"));
    assert!(plan.is_local_lethal);
}

fn coop_reward_frame(hud_rev: u64) -> Value {
    json!({
        "protocol": 1,
        "hudProtocol": 2,
        "hudRevision": hud_rev,
        "gameVersion": "v0.114.0",
        "session": "coop-run",
        "connected": true,
        "screen": "reward",
        "run": {
            "character": "IRONCLAD",
            "players": 2,
            "act": 1,
            "floor": 4,
            "ascension": 10,
            "hp": 68,
            "maxHp": 80,
            "gold": 120,
            "deck": [
                {"id": "STRIKE_IRONCLAD", "modelId": "STRIKE_IRONCLAD", "name": "Strike", "upgraded": false},
                {"id": "BASH", "modelId": "BASH", "name": "Bash", "upgraded": false}
            ],
            "relics": [{"id": "BURNING_BLOOD", "modelId": "BURNING_BLOOD", "name": "Burning Blood"}],
            "potions": []
        },
        "allies": [
            {"id": "1", "character": "IRONCLAD", "isSelf": true, "hp": 68, "maxHp": 80, "gold": 120},
            {"id": "2", "character": "SILENT", "isSelf": false, "hp": 52, "maxHp": 70, "gold": 90}
        ],
        "options": [
            {"key": "reward:0:POMMEL_STRIKE", "id": "POMMEL_STRIKE", "modelId": "POMMEL_STRIKE", "kind": "card", "name": "Pommel Strike", "cost": 1, "description": "Deal 9 damage. Draw 1 card.", "enabled": true},
            {"key": "reward:1:SHRUG_IT_OFF", "id": "SHRUG_IT_OFF", "modelId": "SHRUG_IT_OFF", "kind": "card", "name": "Shrug It Off", "cost": 1, "description": "Gain 8 Block. Draw 1 card.", "enabled": true},
            {"key": "reward:2:SKIP", "id": "SKIP", "kind": "skip", "name": "Skip", "enabled": true}
        ],
        "enemies": [],
        "map": {}
    })
}

fn enable_test_ai(coach: &mut Coach, coop_auto_ai: bool) {
    let mut s = coach.settings.clone();
    s.ai_enabled = true;
    s.coop_auto_ai = coop_auto_ai;
    let id = s.ai_profile.clone();
    coach
        .apply_settings(s, &id, Some("sk-ant-test-1234567890"))
        .unwrap();
}

#[test]
fn coop_frames_skip_rl_worker_and_mark_unsupported_immediately() {
    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    coach.set_offline(true);

    let frame = coop_reward_frame(1);
    coach.update(&frame);
    assert!(
        !coach.rl_pending(),
        "co-op frame must not dispatch to the RL worker thread"
    );
    assert!(
        !coach.rl_supported(),
        "co-op frame must mark RL unsupported synchronously"
    );
    assert_eq!(
        coach.live_state,
        LiveState::Idle,
        "without coop_auto_ai opt-in, co-op reward must stay idle"
    );
}

#[test]
fn coop_auto_ai_guards_combat_in_combat_selection_trivial_screens_and_caches_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    coach.auto_ai_debounce = Duration::from_millis(25);
    enable_test_ai(&mut coach, true);

    // 1. Co-op combat must NEVER auto-trigger AI.
    coach.update(&coop_combat_frame());
    assert!(!coach.auto_ai_pending());
    assert!(!coach.explain_pending);
    assert_eq!(coach.live_state, LiveState::Idle);

    // 2. Co-op in-combat card selection (inCombat == true) must NEVER auto-trigger or allow manual AI or Codex.
    let in_combat_sel = json!({
        "protocol": 1,
        "session": "coop-run",
        "connected": true,
        "screen": "selection",
        "inCombat": true,
        "run": {"character": "IRONCLAD", "players": 2, "hp": 60, "maxHp": 80, "energy": 2},
        "options": [
            {"key": "selection:0:STRIKE", "id": "STRIKE", "kind": "card", "name": "Strike", "enabled": true},
            {"key": "selection:1:DEFEND", "id": "DEFEND", "kind": "card", "name": "Defend", "enabled": true}
        ]
    });
    coach.update(&in_combat_sel);
    assert!(!coach.auto_ai_pending());
    assert!(!coach.stats_pending);
    assert_eq!(coach.live_state, LiveState::Idle);
    coach.request_explain();
    assert!(!coach.explain_pending);
    assert_eq!(coach.live_state, LiveState::Idle);

    // 3. Co-op mid-pick (selectedCount > 0) and trivial 1-option screen must NEVER auto-trigger AI.
    let mid_pick = json!({
        "protocol": 1,
        "session": "coop-run",
        "connected": true,
        "screen": "upgrade",
        "selectedCount": 1,
        "run": {"character": "IRONCLAD", "players": 2, "hp": 60, "maxHp": 80},
        "options": [
            {"key": "upgrade:0:STRIKE", "id": "STRIKE", "kind": "card", "name": "Strike", "enabled": true},
            {"key": "upgrade:1:SKIP", "id": "SKIP", "kind": "skip", "name": "Confirm", "enabled": true}
        ]
    });
    coach.update(&mid_pick);
    assert!(!coach.auto_ai_pending());
    assert_eq!(coach.live_state, LiveState::Idle);

    let single_option = json!({
        "protocol": 1,
        "session": "coop-run",
        "connected": true,
        "screen": "event",
        "run": {"character": "IRONCLAD", "players": 2, "hp": 60, "maxHp": 80},
        "options": [
            {"key": "event:0:CONTINUE", "id": "CONTINUE", "kind": "event", "name": "Continue", "enabled": true}
        ]
    });
    coach.update(&single_option);
    assert!(!coach.auto_ai_pending());
    assert_eq!(coach.live_state, LiveState::Idle);

    // 4. Co-op non-combat reward enters debounced Waiting, and cancelling aborts before dispatch.
    let reward = coop_reward_frame(10);
    coach.update(&reward);
    assert!(coach.auto_ai_pending());
    assert_eq!(coach.live_state, LiveState::Waiting);
    coach.cancel_explain();
    assert!(!coach.auto_ai_pending());
    assert!(!coach.explain_pending);
    assert_eq!(coach.live_state, LiveState::Idle);

    // 5. Populating fallback cache serves reopened screen (bumped hudRevision) immediately with 0 calls.
    let cached_advice = Advice {
        title: "카드 보상".into(),
        detail: "Shrug It Off keeps party defense stable.".into(),
        source: "anthropic · claude-haiku-5-5".into(),
        choice: Some("reward:1:SHRUG_IT_OFF".into()),
        ..Default::default()
    };
    let sem = decision::semantic(&reward);
    coach.store_fallback_cache(&sem, &cached_advice);

    let reopened = coop_reward_frame(11);
    coach.update(&reopened);
    assert!(
        !coach.auto_ai_pending() && !coach.explain_pending,
        "reopened co-op screen must hit fallback cache without scheduling a new LLM call"
    );
    assert_eq!(coach.live_state, LiveState::Idle);
    assert_eq!(
        coach.advice.as_ref().and_then(|a| a.choice.as_deref()),
        Some("reward:1:SHRUG_IT_OFF")
    );
    assert!(coach.has_fallback_advice());
}

#[test]
fn coop_map_ally_and_vote_changes_do_not_retrigger_or_wipe_advice() {
    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    coach.set_offline(true);

    let mut map_frame = json!({
        "protocol": 1,
        "hudProtocol": 2,
        "hudRevision": 5,
        "session": "coop-run",
        "connected": true,
        "screen": "map",
        "run": {"character": "IRONCLAD", "players": 2, "act": 1, "floor": 2, "hp": 70, "maxHp": 80, "gold": 100},
        "allies": [
            {"id": "1", "character": "IRONCLAD", "isSelf": true, "hp": 70, "maxHp": 80, "gold": 100},
            {"id": "2", "character": "SILENT", "isSelf": false, "hp": 60, "maxHp": 70, "gold": 95}
        ],
        "map": {
            "nodes": [
                {"col": 1, "row": 0, "kind": "monster", "available": true, "children": [[1, 1]]},
                {"col": 3, "row": 0, "kind": "event", "available": true, "children": [[3, 1]]},
                {"col": 1, "row": 1, "kind": "rest", "available": false, "children": []},
                {"col": 3, "row": 1, "kind": "shop", "available": false, "children": []}
            ]
        },
        "options": [
            {"key": "1,0", "id": "1,0", "kind": "map", "mapKind": "monster", "name": "monster", "col": 1, "row": 0, "enabled": true},
            {"key": "3,0", "id": "3,0", "kind": "map", "mapKind": "event", "name": "event", "col": 3, "row": 0, "enabled": true}
        ]
    });

    coach.update(&map_frame);
    coach.apply_fallback_advice(Advice {
        title: "지도".into(),
        detail: "Take left route for rest.".into(),
        source: "anthropic · test".into(),
        choice: Some("1,0".into()),
        ..Default::default()
    });
    let rev_before = coach.scene_revision();

    // Teammate votes on node 3,0 and heals / spends gold.
    map_frame["options"][1]["votes"] = json!(["SILENT"]);
    map_frame["allies"][1]["hp"] = json!(65);
    map_frame["allies"][1]["gold"] = json!(40);
    coach.update(&map_frame);

    assert_eq!(
        coach.scene_revision(),
        rev_before,
        "ally HP/gold and map vote changes must not trigger recalculation"
    );
    assert_eq!(
        coach.advice.as_ref().and_then(|a| a.choice.as_deref()),
        Some("1,0"),
        "existing map advice must remain intact"
    );
    assert_eq!(
        coach.current.as_ref().unwrap()["options"][1]["votes"],
        json!(["SILENT"]),
        "latest votes must still be stored for manual re-ask"
    );
}

#[test]
fn coop_noncombat_preserves_ally_decks_relics_potions_strips_pii_and_builds_coop_guidance() {
    let mut frame = coop_reward_frame(42);
    frame["allies"][1] = json!({
        "id": "76561198000000002",
        "name": "FriendPlayer",
        "character": "SILENT",
        "isSelf": false,
        "hp": 52,
        "maxHp": 70,
        "gold": 90,
        "maxEnergy": 3,
        "deck": [
            {
                "id": "DEADLY_POISON",
                "name": "Deadly Poison",
                "cardType": "Skill",
                "rarity": "Common",
                "cost": 1,
                "upgrade": 1,
                "count": 2,
                "description": "Apply [gold]7[/gold] Poison."
            },
            {
                "id": "STRIKE_SILENT",
                "name": "Strike",
                "cardType": "Attack",
                "rarity": "Basic",
                "cost": 1,
                "upgrade": 0,
                "count": 4
            }
        ],
        "relics": [
            {
                "id": "RING_OF_THE_SNAKE",
                "name": "Ring of the Snake",
                "description": "At the start of each combat, draw [blue]2[/blue] additional cards."
            }
        ],
        "potions": [
            {
                "id": "POISON_POTION",
                "name": "Poison Potion",
                "description": "Apply 6 Poison.",
                "target": "AnyEnemy"
            }
        ]
    });

    let sem = decision::semantic(&frame);
    assert_eq!(sem["allies"][1]["maxEnergy"], 3);
    assert_eq!(sem["allies"][1]["deck"][0]["id"], "DEADLY_POISON");
    assert_eq!(sem["allies"][1]["deck"][0]["count"], 2);
    assert_eq!(sem["allies"][1]["relics"][0]["id"], "RING_OF_THE_SNAKE");
    assert_eq!(sem["allies"][1]["potions"][0]["id"], "POISON_POTION");

    let safe = decision::remote_input(&sem);
    assert!(
        safe["allies"][1].get("id").is_none(),
        "NetId must be stripped before LLM call"
    );
    assert!(
        safe["allies"][1].get("name").is_none(),
        "player username must be stripped before LLM call"
    );
    assert_eq!(safe["allies"][1]["character"], "SILENT");
    assert_eq!(
        safe["allies"][1]["deck"][0]["description"],
        "Apply 7 Poison."
    );
    assert_eq!(
        safe["allies"][1]["relics"][0]["description"],
        "At the start of each combat, draw 2 additional cards."
    );
    assert_eq!(
        safe["allies"][1]["potions"][0]["description"],
        "Apply 6 Poison."
    );

    // Adding a card to an ally's deck must not alter decision_identity on non-combat screens.
    let mut updated = frame.clone();
    updated["allies"][1]["deck"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id": "CATALYST",
            "name": "Catalyst",
            "cardType": "Skill",
            "rarity": "Uncommon",
            "cost": 1,
            "upgrade": 0,
            "count": 1,
            "description": "Double an enemy's Poison."
        }));
    assert_eq!(
        decision::decision_identity(&sem),
        decision::decision_identity(&decision::semantic(&updated))
    );

    let reward_guidance = remote::coop_noncombat_guidance(2, "reward");
    assert!(reward_guidance.contains("game.allies"));
    assert!(reward_guidance.contains("publicData"));
    assert!(reward_guidance.contains("cross-player synergies"));

    let map_guidance = remote::coop_noncombat_guidance(3, "map");
    assert!(map_guidance.contains("3-player co-op"));
    assert!(map_guidance.contains("votes"));
}

#[test]
fn shop_tracking_reuses_remaining_bundle_locally_without_retriggering_ai() {
    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    enable_test_ai(&mut coach, true);

    let shop_before = json!({
        "protocol": 1,
        "hudProtocol": 2,
        "hudRevision": 20,
        "session": "coop-run",
        "connected": true,
        "screen": "shop",
        "run": {"character": "IRONCLAD", "players": 2, "act": 1, "floor": 5, "hp": 70, "maxHp": 80, "gold": 250, "potionCapacity": 3, "potions": []},
        "options": [
            {"key": "shop:0:SHRUG_IT_OFF", "id": "SHRUG_IT_OFF", "modelId": "SHRUG_IT_OFF", "kind": "card", "name": "Shrug It Off", "cost": 75, "enabled": true},
            {"key": "shop:1:BAG_OF_PREP", "id": "BAG_OF_PREP", "modelId": "BAG_OF_PREP", "kind": "relic", "name": "Bag of Preparation", "cost": 150, "enabled": true},
            {"key": "shop:2:LEAVE", "id": "LEAVE", "kind": "leave", "name": "Leave", "enabled": true}
        ]
    });
    coach.update(&shop_before);
    coach.cancel_explain();

    // Simulate LLM recommending buying both Shrug It Off + Bag of Preparation.
    coach.apply_fallback_advice(Advice {
        title: "상점".into(),
        detail: "Buy Shrug It Off + Bag of Preparation.".into(),
        source: "anthropic · test".into(),
        choice: Some("shop:0:SHRUG_IT_OFF".into()),
        purchases: vec![Purchase {
            alternative: false,
            keys: vec!["shop:0:SHRUG_IT_OFF".into(), "shop:1:BAG_OF_PREP".into()],
            cost: 225,
            remaining: 25,
        }],
        insights: vec![
            OptionInsight {
                key: "shop:0:SHRUG_IT_OFF".into(),
                id: "SHRUG_IT_OFF".into(),
                name: "Shrug It Off".into(),
                summary: "Efficient block and draw.".into(),
                ..Default::default()
            },
            OptionInsight {
                key: "shop:1:BAG_OF_PREP".into(),
                id: "BAG_OF_PREP".into(),
                name: "Bag of Preparation".into(),
                summary: "Strong turn-1 setup.".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    });

    // Player buys Shrug It Off (75G); Bag of Preparation shifts to key shop:0:BAG_OF_PREP.
    let shop_after = json!({
        "protocol": 1,
        "hudProtocol": 2,
        "hudRevision": 21,
        "session": "coop-run",
        "connected": true,
        "screen": "shop",
        "run": {"character": "IRONCLAD", "players": 2, "act": 1, "floor": 5, "hp": 70, "maxHp": 80, "gold": 175, "potionCapacity": 3, "potions": []},
        "options": [
            {"key": "shop:0:BAG_OF_PREP", "id": "BAG_OF_PREP", "modelId": "BAG_OF_PREP", "kind": "relic", "name": "Bag of Preparation", "cost": 150, "enabled": true},
            {"key": "shop:1:LEAVE", "id": "LEAVE", "kind": "leave", "name": "Leave", "enabled": true}
        ]
    });
    coach.update(&shop_after);

    assert!(
        !coach.auto_ai_pending() && !coach.explain_pending,
        "buying an item from the planned bundle must update locally without re-calling AI"
    );
    assert_eq!(coach.live_state, LiveState::Idle);
    assert_eq!(
        coach.advice.as_ref().and_then(|a| a.choice.as_deref()),
        Some("shop:0:BAG_OF_PREP")
    );
    assert_eq!(
        coach.advice.as_ref().unwrap().purchases[0].keys,
        vec!["shop:0:BAG_OF_PREP"]
    );
}

#[test]
fn multi_select_tracking_updates_remaining_picks_locally_without_retriggering_ai() {
    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    coach.auto_ai_debounce = Duration::from_millis(25);
    enable_test_ai(&mut coach, true);

    let sel_before = json!({
        "protocol": 1,
        "hudProtocol": 2,
        "hudRevision": 30,
        "session": "coop-run",
        "connected": true,
        "screen": "selection",
        "subscreen": "NDeckTransformSelectScreen",
        "promptKey": "TO_TRANSFORM",
        "minSelect": 2,
        "maxSelect": 2,
        "run": {"character": "IRONCLAD", "players": 2, "act": 1, "floor": 4, "hp": 70, "maxHp": 80},
        "options": [
            {"key": "selection:0:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "modelId": "STRIKE_IRONCLAD", "kind": "card", "name": "Strike", "upgrade": 0, "enabled": true},
            {"key": "selection:1:DEFEND_IRONCLAD", "id": "DEFEND_IRONCLAD", "modelId": "DEFEND_IRONCLAD", "kind": "card", "name": "Defend", "upgrade": 0, "enabled": true},
            {"key": "selection:2:BASH", "id": "BASH", "modelId": "BASH", "kind": "card", "name": "Bash", "upgrade": 0, "enabled": true}
        ]
    });
    coach.update(&sel_before);
    coach.cancel_explain();

    coach.apply_fallback_advice(Advice {
        title: "카드 선택".into(),
        detail: "Transform Strike and Defend.".into(),
        source: "anthropic · test".into(),
        choice: Some("selection:0:STRIKE_IRONCLAD".into()),
        choices: vec![
            "selection:0:STRIKE_IRONCLAD".into(),
            "selection:1:DEFEND_IRONCLAD".into(),
        ],
        insights: vec![
            OptionInsight {
                key: "selection:0:STRIKE_IRONCLAD".into(),
                id: "STRIKE_IRONCLAD".into(),
                name: "Strike".into(),
                summary: "Weak basic attack.".into(),
                ..Default::default()
            },
            OptionInsight {
                key: "selection:1:DEFEND_IRONCLAD".into(),
                id: "DEFEND_IRONCLAD".into(),
                name: "Defend".into(),
                summary: "Low-impact basic skill.".into(),
                ..Default::default()
            },
            OptionInsight {
                key: "selection:2:BASH".into(),
                id: "BASH".into(),
                name: "Bash".into(),
                summary: "Keep Vulnerable source.".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    });

    // Player clicks Strike; Defend shifts to selection:0:DEFEND_IRONCLAD and selectedCount becomes 1.
    let sel_after = json!({
        "protocol": 1,
        "hudProtocol": 2,
        "hudRevision": 31,
        "session": "coop-run",
        "connected": true,
        "screen": "selection",
        "subscreen": "NDeckTransformSelectScreen",
        "promptKey": "TO_TRANSFORM",
        "minSelect": 2,
        "maxSelect": 2,
        "selectedCount": 1,
        "selectedCards": [
            {"id": "STRIKE_IRONCLAD", "modelId": "STRIKE_IRONCLAD", "kind": "card", "name": "Strike", "upgrade": 0}
        ],
        "run": {"character": "IRONCLAD", "players": 2, "act": 1, "floor": 4, "hp": 70, "maxHp": 80},
        "options": [
            {"key": "selection:0:DEFEND_IRONCLAD", "id": "DEFEND_IRONCLAD", "modelId": "DEFEND_IRONCLAD", "kind": "card", "name": "Defend", "upgrade": 0, "enabled": true},
            {"key": "selection:1:BASH", "id": "BASH", "modelId": "BASH", "kind": "card", "name": "Bash", "upgrade": 0, "enabled": true}
        ]
    });
    coach.update(&sel_after);

    assert!(!coach.auto_ai_pending() && !coach.explain_pending);
    assert_eq!(coach.live_state, LiveState::Idle);
    assert_eq!(
        coach.advice.as_ref().and_then(|a| a.choice.as_deref()),
        Some("selection:0:DEFEND_IRONCLAD")
    );
    assert!(
        coach.advice.as_ref().unwrap().choices.is_empty(),
        "only 1 remaining pick left, so choices collapses cleanly to single choice"
    );
}

#[test]
fn noncombat_multi_select_llm_fallback_returns_all_choices() {
    let base = spawn_mock(move |_, _, _, _| {
        let reply = json!({
            "pick": "selection:0:STRIKE_IRONCLAD",
            "reason": "Transform two Strikes to improve deck quality.",
            "target": "",
            "ratings": [
                {"ref": "selection:0:STRIKE_IRONCLAD", "reason": "Lowest value attack."},
                {"ref": "selection:1:STRIKE_IRONCLAD", "reason": "Second weakest basic card."},
                {"ref": "selection:2:BASH", "reason": "Keep Vulnerable."}
            ],
            "bundle": ["selection:0:STRIKE_IRONCLAD", "selection:1:STRIKE_IRONCLAD"],
            "alternativeBundle": []
        });
        (200, "", anthropic_response(&reply))
    });
    let mut http = remote::client().unwrap();
    http.mock_provider = Some((base, Duration::from_secs(2)));
    let profile = Settings::default().active_ai_profile().unwrap().clone();
    let frame = decision::semantic(&json!({
        "protocol": 1,
        "session": "coop-run",
        "screen": "selection",
        "subscreen": "NDeckTransformSelectScreen",
        "promptKey": "TO_TRANSFORM",
        "minSelect": 2,
        "maxSelect": 2,
        "run": {"character": "IRONCLAD", "players": 2, "hp": 70, "maxHp": 80},
        "options": [
            {"key": "selection:0:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "kind": "card", "name": "Strike", "enabled": true},
            {"key": "selection:1:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "kind": "card", "name": "Strike", "enabled": true},
            {"key": "selection:2:BASH", "id": "BASH", "kind": "card", "name": "Bash", "enabled": true}
        ]
    }));
    let advice = remote::advise_fallback(
        &http,
        &profile,
        "sk-test",
        &frame,
        &Value::Null,
        true,
        &|| true,
    )
    .unwrap();
    assert_eq!(
        advice.choice.as_deref(),
        Some("selection:0:STRIKE_IRONCLAD")
    );
    assert_eq!(
        advice.choices,
        vec!["selection:0:STRIKE_IRONCLAD", "selection:1:STRIKE_IRONCLAD"]
    );
}

#[test]
fn spirenet_result_survives_rev_bump_scales_hp_pred_and_avoids_double_target() {
    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    coach.set_offline(true);
    coach.settings.rl_engine = RlEngineKind::SpireNet;

    let mut frame = json!({
        "connected": true,
        "session": "sn-race",
        "screen": "combat",
        "gameVersion": "v0.114.0",
        "run": {"character": "IRONCLAD", "players": 1, "hp": 61, "maxHp": 80, "energy": 3, "seed": "SEED2"},
        "enemies": [{"id": "NIBBIT:1", "name": "Nibbit", "hp": 44, "maxHp": 44}],
        "options": [
            {"key": "hand:1:STRIKE_IRONCLAD", "id": "STRIKE_IRONCLAD", "kind": "card", "name": "Strike", "playable": true, "enabled": true},
            {"key": "END_TURN", "id": "END_TURN", "kind": "endTurn", "name": "End Turn", "enabled": true}
        ]
    });
    let pkt = SpireNetObsPacket {
        session: "sn-race".into(),
        screen: "combat".into(),
        state: "ask".into(),
        game: "sn-race-1".into(),
        decision_hash: 123456,
        reset_flags: 134216475,
        character: "IRONCLAD".into(),
        is_combat: true,
        actions: vec![crate::rl::spirenet::MappedAction {
            key: "hand:1:STRIKE_IRONCLAD".into(),
            target: Some("NIBBIT:1".into()),
            label: "Strike → Nibbit".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let key = pkt.eval_key();

    coach.stage_spirenet_obs(pkt);
    coach.update(&frame);
    let rev_before = coach.scene_revision();

    // Simulate a follow-up frame arriving while SpireNet inference is still running (bumps rev).
    frame["run"]["block"] = json!(5);
    coach.update(&frame);
    assert!(coach.scene_revision() > rev_before);

    // Inference completes after the rev bump; it must still apply instead of being dropped.
    coach.set_offline(false);
    coach.handle(Event::SpireNetRl(
        key,
        Ok(workers::SpireNetInference {
            raw: json!({
                "ok": true, "pwin": 0.902, "hp_pred": 0.875,
                "actions": [{"row": 0, "prob": 0.72}]
            }),
            latency_ms: 42,
        }),
    ));

    let advice = coach
        .advice
        .as_ref()
        .expect("SpireNet advice must apply after rev bump");
    let rl = advice.rl.as_ref().unwrap();
    assert!(
        (rl.expected_hp.unwrap() - 70.0).abs() < 0.01,
        "0.875 * 80 maxHp must scale to 70 HP"
    );
    assert_eq!(advice.choice.as_deref(), Some("hand:1:STRIKE_IRONCLAD"));
    let step_label = &advice.combat_plan.as_ref().unwrap().steps[0].label;
    assert_eq!(
        step_label.matches("Nibbit").count(),
        1,
        "must not duplicate target suffix"
    );

    // Another harmless frame update with the same obs must re-apply synchronously from cache.
    frame["run"]["block"] = json!(6);
    coach.update(&frame);
    assert!(coach.advice.as_ref().and_then(|a| a.rl.as_ref()).is_some());
}

#[test]
fn spirenet_log_keeps_only_the_latest_entries() {
    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    coach.set_offline(true);
    coach.clear_spirenet_logs();
    for n in 0..1000 {
        coach.push_spirenet_log(n.to_string());
    }
    assert_eq!(coach.spirenet_logs.len(), 250);
    assert_eq!(coach.spirenet_logs[0], "750");
    assert_eq!(coach.spirenet_logs[249], "999");
}

#[test]
fn spirenet_remaps_in_flight_and_cached_rows_without_another_inference() {
    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    coach.set_offline(true);
    coach.settings.rl_engine = RlEngineKind::SpireNet;
    coach.update(&json!({
        "connected": true, "session": "s", "screen": "reward",
        "run": {"players": 1, "seed": "seed"},
        "options": [{"key":"reward:A", "name":"A"}, {"key":"reward:B", "name":"B"}]
    }));
    let mut packet = SpireNetObsPacket {
        session: "s".into(),
        screen: "reward".into(),
        game: "s-1".into(),
        state: "ask".into(),
        decision_hash: 123,
        actions: vec![Default::default()],
        ..Default::default()
    };
    let key = packet.eval_key();
    coach.stage_spirenet_obs(packet.clone());
    coach.spirenet_in_flight = Some(key.clone());
    coach.offline = false;
    packet.peek = true;
    packet.actions[0].key = "reward:A".into();
    coach.observe_spirenet_obs(packet.clone());
    coach.handle(Event::SpireNetRl(
        key,
        Ok(workers::SpireNetInference {
            raw: json!({"ok": true, "pwin": 0.7, "actions": [{"row": 0, "prob": 1.0}]}),
            latency_ms: 15,
        }),
    ));
    let choice = |coach: &Coach| coach.advice.as_ref().unwrap().choice.clone();
    assert_eq!(choice(&coach).as_deref(), Some("reward:A"));

    packet.actions[0].key.clear();
    coach.observe_spirenet_obs(packet.clone());
    assert_eq!(choice(&coach), None);
    assert!(coach.advice.as_ref().unwrap().insights.is_empty());
    packet.actions[0].key = "reward:B".into();
    coach.observe_spirenet_obs(packet.clone());
    assert_eq!(choice(&coach).as_deref(), Some("reward:B"));

    packet.actions[0].label = "Updated label".into();
    coach.observe_spirenet_obs(packet);
    let rl = coach.advice.as_ref().unwrap().rl.as_ref().unwrap();
    assert_eq!(rl.candidates[0].label, "Updated label");
    assert_eq!(rl.win_rate_delta, None);
    assert!(coach.spirenet_in_flight.is_none());
    assert!(!coach.rl_pending());
}

#[test]
fn shop_fallback_accepts_leave_echoed_in_bundle_and_alternative_bundle() {
    let shop_frame = decision::semantic(&json!({
        "protocol": 1,
        "session": "coop-shop",
        "screen": "shop",
        "run": {"character": "IRONCLAD", "players": 2, "hp": 70, "maxHp": 80, "gold": 120, "potionCapacity": 3, "potions": []},
        "options": [
            {"key": "shop:0:SHRUG_IT_OFF", "id": "SHRUG_IT_OFF", "modelId": "SHRUG_IT_OFF", "kind": "card", "name": "Shrug It Off", "cost": 75, "enabled": true},
            {"key": "LEAVE", "id": "LEAVE", "kind": "leave", "name": "Leave shop", "enabled": true}
        ]
    }));
    let profile = Settings::default().active_ai_profile().unwrap().clone();

    // Case 1: Model picks LEAVE and echoes ["LEAVE"] inside `bundle`.
    let base1 = spawn_mock(move |_, _, _, _| {
        let reply = json!({
            "pick": "LEAVE",
            "reason": "Save gold for the next shop.",
            "target": "",
            "ratings": [
                {"ref": "shop:0:SHRUG_IT_OFF", "reason": "Deck already has enough block."},
                {"ref": "LEAVE", "reason": "Preserving gold is stronger."}
            ],
            "bundle": ["LEAVE"],
            "alternativeBundle": ["shop:0:SHRUG_IT_OFF"]
        });
        (200, "", anthropic_response(&reply))
    });
    let mut http1 = remote::client().unwrap();
    http1.mock_provider = Some((base1, Duration::from_secs(2)));
    let advice1 = remote::advise_fallback(
        &http1,
        &profile,
        "sk-test",
        &shop_frame,
        &Value::Null,
        true,
        &|| true,
    )
    .expect("LEAVE echoed in bundle must normalize cleanly");
    assert_eq!(advice1.choice.as_deref(), Some("LEAVE"));
    assert_eq!(advice1.purchases.len(), 1);
    assert!(advice1.purchases[0].alternative);
    assert_eq!(advice1.purchases[0].keys, vec!["shop:0:SHRUG_IT_OFF"]);

    // Case 2: Model picks a card and names ["LEAVE"] as `alternativeBundle`.
    let base2 = spawn_mock(move |_, _, _, _| {
        let reply = json!({
            "pick": "shop:0:SHRUG_IT_OFF",
            "reason": "Solid block and draw upgrade.",
            "target": "",
            "ratings": [
                {"ref": "shop:0:SHRUG_IT_OFF", "reason": "Adds reliable block."},
                {"ref": "LEAVE", "reason": "Saving gold is viable."}
            ],
            "bundle": ["shop:0:SHRUG_IT_OFF"],
            "alternativeBundle": ["LEAVE"]
        });
        (200, "", anthropic_response(&reply))
    });
    let mut http2 = remote::client().unwrap();
    http2.mock_provider = Some((base2, Duration::from_secs(2)));
    let advice2 = remote::advise_fallback(
        &http2,
        &profile,
        "sk-test",
        &shop_frame,
        &Value::Null,
        true,
        &|| true,
    )
    .expect("LEAVE inside alternativeBundle must normalize cleanly");
    assert_eq!(advice2.choice.as_deref(), Some("shop:0:SHRUG_IT_OFF"));
    assert_eq!(advice2.purchases.len(), 1);
    assert!(!advice2.purchases[0].alternative);
    assert_eq!(advice2.purchases[0].keys, vec!["shop:0:SHRUG_IT_OFF"]);
}

#[test]
fn shop_tracking_transitions_to_leave_after_final_planned_purchase_and_lone_leave_triggers_locally()
{
    let dir = tempfile::tempdir().unwrap();
    let mut coach = Coach::open(dir.path().to_owned());
    enable_test_ai(&mut coach, true);

    let shop_before = json!({
        "protocol": 1,
        "hudProtocol": 2,
        "hudRevision": 40,
        "session": "coop-shop-leave",
        "connected": true,
        "screen": "shop",
        "run": {"character": "IRONCLAD", "players": 2, "act": 1, "floor": 5, "hp": 70, "maxHp": 80, "gold": 150, "potionCapacity": 3, "potions": []},
        "options": [
            {"key": "shop:0:SHRUG_IT_OFF", "id": "SHRUG_IT_OFF", "modelId": "SHRUG_IT_OFF", "kind": "card", "name": "Shrug It Off", "cost": 75, "enabled": true},
            {"key": "shop:1:POMMEL_STRIKE", "id": "POMMEL_STRIKE", "modelId": "POMMEL_STRIKE", "kind": "card", "name": "Pommel Strike", "cost": 55, "enabled": true},
            {"key": "LEAVE", "id": "LEAVE", "kind": "leave", "name": "Leave shop", "enabled": true}
        ]
    });
    coach.update(&shop_before);
    coach.cancel_explain();

    // Planned 1-item purchase: buy Shrug It Off (75G), leaving 75G (Pommel Strike still affordable).
    coach.apply_fallback_advice(Advice {
        title: "상점".into(),
        detail: "Buy Shrug It Off.".into(),
        source: "anthropic · test".into(),
        choice: Some("shop:0:SHRUG_IT_OFF".into()),
        purchases: vec![Purchase {
            alternative: false,
            keys: vec!["shop:0:SHRUG_IT_OFF".into()],
            cost: 75,
            remaining: 75,
        }],
        insights: vec![OptionInsight {
            key: "shop:0:SHRUG_IT_OFF".into(),
            id: "SHRUG_IT_OFF".into(),
            name: "Shrug It Off".into(),
            summary: "Efficient block and draw.".into(),
            ..Default::default()
        }],
        ..Default::default()
    });

    // Player buys Shrug It Off; tracking should transition locally to LEAVE without calling AI again.
    let shop_after = json!({
        "protocol": 1,
        "hudProtocol": 2,
        "hudRevision": 41,
        "session": "coop-shop-leave",
        "connected": true,
        "screen": "shop",
        "run": {"character": "IRONCLAD", "players": 2, "act": 1, "floor": 5, "hp": 70, "maxHp": 80, "gold": 75, "potionCapacity": 3, "potions": []},
        "options": [
            {"key": "shop:0:POMMEL_STRIKE", "id": "POMMEL_STRIKE", "modelId": "POMMEL_STRIKE", "kind": "card", "name": "Pommel Strike", "cost": 55, "enabled": true},
            {"key": "LEAVE", "id": "LEAVE", "kind": "leave", "name": "Leave shop", "enabled": true}
        ]
    });
    coach.update(&shop_after);
    assert!(!coach.auto_ai_pending() && !coach.explain_pending);
    assert_eq!(
        coach.advice.as_ref().and_then(|a| a.choice.as_deref()),
        Some("LEAVE")
    );

    // Peeking at deck (`idle`) and returning to shop preserves the local LEAVE recommendation.
    let idle = json!({
        "protocol": 1,
        "hudProtocol": 2,
        "hudRevision": 42,
        "session": "coop-shop-leave",
        "connected": true,
        "screen": "idle",
        "run": {"character": "IRONCLAD", "players": 2, "act": 1, "floor": 5, "hp": 70, "maxHp": 80, "gold": 75},
        "options": []
    });
    coach.update(&idle);
    let mut shop_return = shop_after.clone();
    shop_return["hudRevision"] = json!(43);
    coach.update(&shop_return);
    assert_eq!(
        coach.advice.as_ref().and_then(|a| a.choice.as_deref()),
        Some("LEAVE")
    );

    // Fresh shop with insufficient gold for any item immediately synthesizes local LEAVE advice.
    let broke_shop = json!({
        "protocol": 1,
        "hudProtocol": 2,
        "hudRevision": 44,
        "session": "coop-shop-leave",
        "connected": true,
        "screen": "shop",
        "run": {"character": "IRONCLAD", "players": 2, "act": 1, "floor": 7, "hp": 70, "maxHp": 80, "gold": 12, "potionCapacity": 3, "potions": []},
        "options": [
            {"key": "shop:0:SHRUG_IT_OFF", "id": "SHRUG_IT_OFF", "modelId": "SHRUG_IT_OFF", "kind": "card", "name": "Shrug It Off", "cost": 75, "enabled": false},
            {"key": "LEAVE", "id": "LEAVE", "kind": "leave", "name": "Leave shop", "enabled": true}
        ]
    });
    coach.update(&broke_shop);
    assert!(!coach.auto_ai_pending() && !coach.explain_pending);
    assert_eq!(
        coach.advice.as_ref().and_then(|a| a.choice.as_deref()),
        Some("LEAVE")
    );
}
