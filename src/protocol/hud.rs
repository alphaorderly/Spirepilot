use crate::coach::{Advice, LiveState, Settings};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(crate) fn integrated(frame: &Value) -> bool {
    frame["hudOwner"] == "mod" && frame["hudProtocol"] == 2 && frame["hudRevision"].is_u64()
}

pub(crate) struct ReplyContext<'a> {
    pub hidden: bool,
    pub selected_route: Option<&'a str>,
    pub ai_available: bool,
}

pub(crate) struct Client {
    id: String,
    last_request: Option<(String, u64)>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum HudAction {
    Explain,
    Cancel,
    SetRlEnabled(bool),
    SetCombatRlEnabled(bool),
}

#[derive(serde::Deserialize)]
struct HudRequest<'a> {
    client: &'a str,
    revision: u64,
    number: u64,
    #[serde(default = "legacy_action")]
    action: &'a str,
    enabled: Option<bool>,
}

// Early HUD v2 clients only sent explanation requests and omitted the action.
fn legacy_action() -> &'static str {
    "explain"
}

impl HudRequest<'_> {
    fn parse_action(&self) -> Option<HudAction> {
        match self.action {
            "explain" => Some(HudAction::Explain),
            "cancel" => Some(HudAction::Cancel),
            "setRlEnabled" => self.enabled.map(HudAction::SetRlEnabled),
            "setCombatRlEnabled" => self.enabled.map(HudAction::SetCombatRlEnabled),
            _ => None,
        }
    }
}

impl Client {
    pub fn new() -> Self {
        let start = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Self {
            id: format!("{}-{}", std::process::id(), start.as_nanos()),
            last_request: None,
        }
    }

    pub fn display_settings(
        &self,
        settings: &Settings,
        spirenet_reset_flags: Option<i32>,
    ) -> Value {
        let vocab_dir =
            crate::rl::sidecar::locate_server_root().map(|r| r.join("vocab").display().to_string());
        json!({"protocol":2,"client":self.id,"language":settings.language,
            "overlay":settings.show_overlay,"guide":settings.show_guide,
            "position":settings.normalized_position(),"fontSize":settings.font_size.round() as u32,
            "rlEnabled":settings.rl_enabled,"combatRlEnabled":settings.combat_rl_enabled,
            "rlEngine":settings.rl_engine.as_wire(),
            "spirenetResetFlags":spirenet_reset_flags,
            "spirenetVocabDir":vocab_dir,
            "showTopbarWinrate":settings.show_topbar_winrate,
            "showDetailedMetrics":settings.show_detailed_metrics,
            "aiEnabled":settings.ai_enabled,"coopAutoAi":settings.coop_auto_ai})
    }

    pub fn poll_request(&mut self, frame: &Value) -> Option<HudAction> {
        let raw = frame.get("hudRequest").filter(|r| r.is_object())?;
        let request: HudRequest = serde::Deserialize::deserialize(raw).ok()?;
        if !integrated(frame)
            || request.client != self.id
            || request.revision != frame["hudRevision"].as_u64()?
        {
            return None;
        }
        let session = frame["session"].as_str()?;
        if self
            .last_request
            .as_ref()
            .is_some_and(|(s, n)| s == session && *n >= request.number)
        {
            return None;
        }
        let action = request.parse_action()?;
        self.last_request = Some((session.to_owned(), request.number));
        Some(action)
    }

    #[cfg(test)]
    pub fn requested(&mut self, frame: &Value) -> bool {
        matches!(self.poll_request(frame), Some(HudAction::Explain))
    }

    #[cfg(test)]
    pub fn reply(
        &self,
        frame: &Value,
        settings: &Settings,
        live: &LiveState,
        advice: Option<&Advice>,
        hidden: bool,
    ) -> Value {
        self.reply_with_context(
            frame,
            settings,
            live,
            advice,
            ReplyContext {
                hidden,
                selected_route: None,
                ai_available: true,
            },
        )
    }

    pub fn reply_with_context(
        &self,
        frame: &Value,
        settings: &Settings,
        live: &LiveState,
        advice: Option<&Advice>,
        context: ReplyContext<'_>,
    ) -> Value {
        let ReplyContext {
            hidden,
            selected_route,
            ai_available,
        } = context;
        let is_combat = frame["screen"] == "combat";
        let coop_combat = crate::coach::is_multiplayer(frame) && crate::coach::in_combat(frame);
        let has_advice = !coop_combat
            && advice.is_some_and(|a| {
                a.choice.is_some()
                    || a.combat_plan.is_some()
                    || !a.options.is_empty()
                    || a.explanation.is_some()
            });
        let rl_active = settings.rl_active_for(is_combat);
        let status = if coop_combat {
            "idle"
        } else if !rl_active {
            "off"
        } else {
            match live {
                LiveState::Idle if has_advice => "advice",
                LiveState::Idle => "idle",
                LiveState::Waiting => "waiting",
                LiveState::Failed(_) => "failed",
            }
        };
        let combat_active = is_combat && frame["combatTurn"]["playerTurn"] != false;
        let combat_tactics =
            combat_active.then(|| crate::coach::summarize_combat(frame).to_hud_json());
        let focus_target = (!coop_combat)
            .then(|| advice.and_then(Advice::combat_focus))
            .flatten();
        let choice = (!coop_combat)
            .then(|| advice.and_then(|a| a.choice.as_deref()))
            .flatten();
        let choices: Vec<&str> = if coop_combat || crate::coach::in_combat(frame) {
            Vec::new()
        } else {
            advice
                .map(|a| a.choices.iter().map(String::as_str).collect())
                .unwrap_or_default()
        };
        let target = (!coop_combat)
            .then(|| advice.and_then(Advice::combat_target))
            .flatten();
        let rl = (!coop_combat)
            .then(|| advice.and_then(|a| a.rl.as_ref()))
            .flatten();
        let rl_supported = rl.is_some_and(|r| r.coverage.is_supported());
        let rl_win_rate = rl.and_then(|r| r.win_rate);
        let rl_win_rate_delta = rl.and_then(|r| r.win_rate_delta);
        let rl_metrics = rl.map(|r| {
            json!({
                "engine": r.engine_kind.as_wire(),
                "brain": r.brain,
                "model": r.model_label,
                "winRate": r.win_rate,
                "winRateDelta": r.win_rate_delta,
                "stateValue": r.state_value,
                "expectedHp": r.expected_hp,
                "floorsPred": r.floors_pred,
                "entropy": r.entropy,
                "entropyNorm": r.entropy_norm,
                "isCloseCall": r.is_close_call,
                "latencyMs": r.latency_ms,
                "candidates": r.candidates.iter().take(6).map(|c| json!({
                    "key": c.key,
                    "label": c.label,
                    "target": c.target,
                    "prob": (c.prob * 1000.0).round() / 10.0,
                    "deltaWr": c.delta_wr,
                    "deltaLogit": c.delta_logit,
                    "banned": c.banned,
                    "best": c.is_best,
                })).collect::<Vec<_>>()
            })
        });
        let has_explanation = !coop_combat && advice.is_some_and(|a| a.explanation.is_some());
        let error_message = if coop_combat {
            None
        } else {
            match live {
                LiveState::Failed(msg) => Some(msg.as_str()),
                _ => None,
            }
        };
        json!({
            "protocol": 2, "client": self.id, "session": frame["session"],
            "screen": frame["screen"], "revision": frame["hudRevision"], "request": frame["hudRequest"]["number"],
            "status": status, "hidden": hidden,
            "choice": choice, "choices": choices, "target": target, "focusTarget": focus_target,
            "selectedRoute": (frame["screen"] == "map").then_some(selected_route).flatten(),
            "aiAvailable": !coop_combat && ai_available,
            "rlEnabled": settings.rl_enabled,
            "rlEngine": settings.rl_engine.as_wire(),
            "combatRlEnabled": settings.combat_rl_enabled,
            "coopAutoAi": settings.coop_auto_ai,
            "showTopbarWinrate": settings.show_topbar_winrate,
            "showDetailedMetrics": settings.show_detailed_metrics,
            "rlSupported": rl_supported,
            "rlWinRate": rl_win_rate,
            "rlWinRateDelta": rl_win_rate_delta,
            "rlMetrics": rl_metrics,
            "hasExplanation": has_explanation,
            "error": error_message,
            "combatTactics": combat_tactics,
            "combatState": frame["combatState"],
            "presentation": (!coop_combat)
                .then(|| advice.map(|a| super::hud_presentation::presentation(frame, a, settings.language == "en")))
                .flatten()
        })
    }
}

// Called by the existing bridge watcher. A heartbeat expires transient recommendations after the app exits.
pub(crate) struct Writer {
    path: PathBuf,
    last: Option<Value>,
    next_write: Instant,
}
impl Writer {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            last: None,
            next_write: Instant::now(),
        }
    }
    pub fn poll(&mut self, message: Option<&Value>) -> Result<bool, String> {
        let Some(value) = message else {
            self.last = None;
            return Ok(false);
        };
        let now = Instant::now();
        if self.last.as_ref() == Some(value) {
            if now < self.next_write {
                return Ok(false);
            }
            // Refresh mtime without creating a temp file or fsyncing unchanged payloads.
            if std::fs::File::options()
                .write(true)
                .open(&self.path)
                .and_then(|f| f.set_modified(SystemTime::now()))
                .is_ok()
            {
                self.next_write = now + Duration::from_secs(2);
                return Ok(true);
            }
        }
        crate::coach::atomic_write(
            &self.path,
            &serde_json::to_vec(value).map_err(|e| e.to_string())?,
        )?;
        self.last = Some(value.clone());
        self.next_write = now + Duration::from_secs(2);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_requests_neither_explain_nor_consume_the_number() {
        let mut client = Client::new();
        let mut frame = json!({"session":"s","hudRevision":5,"hudOwner":"mod","hudProtocol":2,
            "hudRequest":{"client":client.id,"number":1,"revision":5}});
        for bad in [
            json!(null),
            json!(1),
            json!("unknown"),
            json!("setAutoMode"),
            json!("setRlEnabled"),
        ] {
            frame["hudRequest"]["action"] = bad;
            assert_eq!(client.poll_request(&frame), None);
        }
        frame["hudRequest"]["enabled"] = json!("false");
        assert_eq!(client.poll_request(&frame), None);
        frame["hudRequest"]["enabled"] = json!(false);
        assert_eq!(
            client.poll_request(&frame),
            Some(HudAction::SetRlEnabled(false))
        );
        assert_eq!(client.poll_request(&frame), None);
    }

    #[test]
    fn combat_requests_belong_to_one_client_and_are_consumed_once() {
        let mut client = Client::new();
        let mut frame = json!({"screen":"combat","session":"run","hudRevision":3,
            "hudOwner":"mod", "hudProtocol":2, "hudRequest":{"client":"old-client","number":1,"revision":2}});
        assert!(!client.requested(&frame));
        frame["hudRequest"]["client"] = json!(client.id);
        assert!(!client.requested(&frame));
        frame["hudRequest"]["revision"] = json!(3);
        assert!(client.requested(&frame));
        frame["seq"] = json!(99);
        assert!(!client.requested(&frame));
        frame["session"] = json!("new run");
        assert!(client.requested(&frame));
        frame["hudProtocol"] = json!(1);
        assert!(!integrated(&frame));
    }

    #[test]
    fn only_an_attached_renderer_owns_the_scene_and_its_input() {
        for screen in [
            "combat",
            "reward",
            "shop",
            "map",
            "event",
            "ancient",
            "rest",
            "selection",
            "upgrade",
        ] {
            let mut frame =
                json!({"screen":screen, "capabilities":[screen, "combatHud"], "hudRevision":7});
            assert!(!integrated(&frame));
            frame["hudProtocol"] = json!(2);
            assert!(!integrated(&frame));
            frame["hudOwner"] = json!("mod");
            assert!(integrated(&frame));
        }
    }

    #[test]
    fn abstention_keeps_conditions_and_population_units_without_a_selected_badge() {
        let frame = json!({"screen":"ancient","session":"s","hudProtocol":2,"hudOwner":"mod",
            "hudRevision":4,"options":[{"key":"pearl","name":"Pearl","enabled":true}]});
        let advice = Advice {
            insights: vec![crate::coach::OptionInsight {
                key: "pearl".into(),
                free_relic_offer: true,
                pick_or_buy_rate: Some(50.0),
                sample: Some(4),
                taken: Some(2),
                lift: Some(0.0),
                ..Default::default()
            }],
            ..Default::default()
        };
        let wire = Client::new().reply(
            &frame,
            &Settings::default(),
            &LiveState::Idle,
            Some(&advice),
            false,
        );
        let candidate = &wire["presentation"]["options"][0];
        assert!(wire["choice"].is_null());
        assert_eq!(candidate["selected"], false);
        assert_eq!(candidate["badge"], "표본↓");
        assert!(candidate["metrics"]
            .as_str()
            .unwrap()
            .contains("무료 유물 선택률 50% (2/4)"));
        assert!(candidate["facts"]
            .as_str()
            .unwrap()
            .contains("무료 유물 제시 4회"));
        assert_eq!(wire["screen"], "ancient");
    }

    #[test]
    fn published_plan_identifies_the_current_card_target_and_combat_view() {
        let frame = json!({"screen":"combat","session":"s","hudOwner":"mod","hudProtocol":2,"hudRevision":8});
        let advice: Advice = serde_json::from_value(json!({
            "title":"Plan", "detail":"Gain block.", "source":"AI", "options":[], "choice":"b",
            "combat_plan":{"next":1,"steps":[{"key":"a","target":"","label":"Block"},
                {"key":"b","target":"enemy:2","label":"Strike → Enemy"}]}
        }))
        .unwrap();
        let msg = Client::new().reply(
            &frame,
            &Settings::default(),
            &LiveState::Idle,
            Some(&advice),
            false,
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hud-v2.json");
        Writer::new(path.clone()).poll(Some(&msg)).unwrap();
        let wire: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(wire["revision"], 8);
        assert_eq!(wire["session"], "s");
        assert_eq!(wire["choice"], "b");
        assert_eq!(wire["target"], "enemy:2");
        assert_eq!(wire["protocol"], 2);
        assert_eq!(wire["presentation"]["title"], "Strike → Enemy");
        assert!(wire["presentation"]["notes"][1]
            .as_str()
            .unwrap()
            .contains("> 2."));
    }

    #[test]
    fn manual_explain_and_cancel_actions_and_rl_metadata_sync() {
        let mut client = Client::new();
        let settings = Settings::default();
        let frame = json!({
            "screen":"reward","session":"s","hudOwner":"mod","hudProtocol":2,"hudRevision":5,
            "hudRequest":{"client":client.id,"number":1,"revision":5,"action":"explain"}
        });
        assert_eq!(client.poll_request(&frame), Some(HudAction::Explain));
        let cancel_frame = json!({
            "screen":"reward","session":"s","hudOwner":"mod","hudProtocol":2,"hudRevision":5,
            "hudRequest":{"client":client.id,"number":2,"revision":5,"action":"cancel"}
        });
        assert_eq!(client.poll_request(&cancel_frame), Some(HudAction::Cancel));
        let toggle_frame = json!({
            "screen":"reward","session":"s","hudOwner":"mod","hudProtocol":2,"hudRevision":5,
            "hudRequest":{"client":client.id,"number":3,"revision":5,"action":"setRlEnabled","enabled":false}
        });
        assert_eq!(
            client.poll_request(&toggle_frame),
            Some(HudAction::SetRlEnabled(false))
        );
        let mut off_settings = settings.clone();
        off_settings.rl_enabled = false;
        let off_wire = client.reply(&toggle_frame, &off_settings, &LiveState::Idle, None, false);
        assert_eq!(off_wire["status"], "off");
        assert_eq!(off_wire["rlEnabled"], false);
        assert_eq!(
            client.display_settings(&off_settings, None)["rlEnabled"],
            false
        );
        let wire = client.reply(&frame, &settings, &LiveState::Waiting, None, false);
        assert_eq!(wire["status"], "waiting");
        assert_eq!(wire["aiAvailable"], true);
        assert_eq!(wire["rlEnabled"], true);
        assert_eq!(wire["combatRlEnabled"], true);
        assert_eq!(wire["rlSupported"], false);
        assert_eq!(client.display_settings(&settings, None)["rlEnabled"], true);
        assert_eq!(
            client.display_settings(&settings, None)["combatRlEnabled"],
            true
        );

        let combat_toggle_frame = json!({
            "screen":"combat","session":"s","hudOwner":"mod","hudProtocol":2,"hudRevision":5,
            "hudRequest":{"client":client.id,"number":4,"revision":5,"action":"setCombatRlEnabled","enabled":false}
        });
        assert_eq!(
            client.poll_request(&combat_toggle_frame),
            Some(HudAction::SetCombatRlEnabled(false))
        );
        let mut combat_off = settings.clone();
        combat_off.combat_rl_enabled = false;
        let combat_off_wire = client.reply(
            &combat_toggle_frame,
            &combat_off,
            &LiveState::Idle,
            None,
            false,
        );
        assert_eq!(combat_off_wire["status"], "off");
        assert_eq!(combat_off_wire["rlEnabled"], true);
        assert_eq!(combat_off_wire["combatRlEnabled"], false);
        assert_eq!(
            client.display_settings(&combat_off, None)["combatRlEnabled"],
            false
        );
        // Non-combat screens stay active when only combat RL is turned off.
        let reward_still_on = client.reply(&frame, &combat_off, &LiveState::Idle, None, false);
        assert_eq!(reward_still_on["status"], "idle");
        assert_eq!(reward_still_on["combatRlEnabled"], false);

        // Multiplayer combat disables AI availability and presentation while preserving combatTactics.
        let coop_combat = json!({
            "screen":"combat","session":"s","hudOwner":"mod","hudProtocol":2,"hudRevision":6,
            "run":{"players":2,"block":4},
            "enemies":[{"id":"E:1","hp":30,"damage":10,"hits":1}],
            "allies":[
                {"id":"P:1","isSelf":true,"hp":70,"maxHp":80},
                {"id":"P:2","isSelf":false,"hp":60,"maxHp":70,"ready":false}
            ],
            "combatTurn":{"playerTurn":true,"ready":true}
        });
        let coop_wire = client.reply(&coop_combat, &settings, &LiveState::Idle, None, false);
        assert_eq!(coop_wire["status"], "idle");
        assert_eq!(coop_wire["aiAvailable"], false);
        assert!(coop_wire["presentation"].is_null());
        assert_eq!(coop_wire["combatTactics"]["alliesTotal"], 1);
        assert_eq!(coop_wire["combatTactics"]["alliesActing"], 1);
    }

    #[test]
    fn multi_select_hud_emits_choices_only_outside_combat() {
        let client = Client::new();
        let settings = Settings::default();
        let advice = Advice {
            title: "카드 선택".into(),
            detail: "RL 추천 (2장): 타격 + 수비".into(),
            choice: Some("selection:0:STRIKE".into()),
            choices: vec!["selection:0:STRIKE".into(), "selection:2:DEFEND".into()],
            insights: vec![
                crate::coach::OptionInsight {
                    key: "selection:0:STRIKE".into(),
                    name: "타격".into(),
                    rl_prob: Some(65.0),
                    ..Default::default()
                },
                crate::coach::OptionInsight {
                    key: "selection:1:BASH".into(),
                    name: "강타".into(),
                    rl_prob: Some(5.0),
                    ..Default::default()
                },
                crate::coach::OptionInsight {
                    key: "selection:2:DEFEND".into(),
                    name: "수비".into(),
                    rl_prob: Some(30.0),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        // 1. Non-combat multi-select: exposes both choices and marks both options selected.
        let noncombat = json!({
            "screen": "selection",
            "session": "s",
            "hudProtocol": 2,
            "hudOwner": "mod",
            "hudRevision": 10,
            "options": [
                {"key": "selection:0:STRIKE", "name": "타격", "enabled": true},
                {"key": "selection:1:BASH", "name": "강타", "enabled": true},
                {"key": "selection:2:DEFEND", "name": "수비", "enabled": true}
            ]
        });
        let wire = client.reply(
            &noncombat,
            &settings,
            &LiveState::Idle,
            Some(&advice),
            false,
        );
        assert_eq!(
            wire["choices"],
            json!(["selection:0:STRIKE", "selection:2:DEFEND"])
        );
        assert_eq!(wire["presentation"]["tab"], "2장 추천");
        assert_eq!(wire["presentation"]["title"], "타격 + 수비");
        let opts = wire["presentation"]["options"].as_array().unwrap();
        assert_eq!(opts[0]["selected"], true);
        assert_eq!(opts[1]["selected"], false);
        assert_eq!(opts[2]["selected"], true);

        // 2. In-combat selection MUST strip `choices` and only mark the single primary choice.
        let mut in_combat = noncombat.clone();
        in_combat["inCombat"] = json!(true);
        let combat_wire = client.reply(
            &in_combat,
            &settings,
            &LiveState::Idle,
            Some(&advice),
            false,
        );
        assert_eq!(combat_wire["choices"], json!([]));
        let combat_opts = combat_wire["presentation"]["options"].as_array().unwrap();
        assert_eq!(combat_opts[0]["selected"], true);
        assert_eq!(combat_opts[1]["selected"], false);
        assert_eq!(combat_opts[2]["selected"], false);
    }

    #[test]
    fn spirenet_wire_emits_engine_reset_flags_win_rate_delta_and_detailed_metrics() {
        let client = Client::new();
        let settings = Settings {
            rl_engine: crate::rl::RlEngineKind::SpireNet,
            show_topbar_winrate: true,
            show_detailed_metrics: true,
            ..Settings::default()
        };

        let disp = client.display_settings(&settings, Some(268434203));
        assert_eq!(disp["rlEngine"], "spirenet");
        assert_eq!(disp["spirenetResetFlags"], 268434203);
        assert_eq!(disp["showTopbarWinrate"], true);
        assert_eq!(disp["showDetailedMetrics"], true);

        let mut rl = crate::rl::RlRecommendation {
            engine_kind: crate::rl::RlEngineKind::SpireNet,
            brain: "spirenet".into(),
            coverage: crate::rl::RlCoverage::Exact,
            choice: Some("hand:1:ZAP".into()),
            choices: Vec::new(),
            target: None,
            win_rate: Some(88.5),
            win_rate_delta: Some(3.2),
            state_value: Some(0.94),
            expected_hp: Some(52.0),
            floors_pred: Some(50.5),
            entropy: Some(0.68),
            entropy_norm: Some(0.71),
            is_close_call: false,
            model_label: "SpireNet DEFECT (DEFECT-s48d12)".into(),
            pv: Vec::new(),
            is_lethal: false,
            candidates: vec![
                crate::rl::types::RlCandidate {
                    key: "hand:1:ZAP".into(),
                    label: "Zap".into(),
                    target: None,
                    prob: 0.54,
                    win_rate: Some(88.5),
                    delta_wr: None,
                    delta_logit: Some(0.0),
                    banned: false,
                    is_best: true,
                },
                crate::rl::types::RlCandidate {
                    key: "hand:2:DUALCAST".into(),
                    label: "Dualcast".into(),
                    target: None,
                    prob: 0.46,
                    win_rate: None,
                    delta_wr: None,
                    delta_logit: Some(-0.16),
                    banned: false,
                    is_best: false,
                },
            ],
            route_nodes: Vec::new(),
            latency_ms: 14,
            note: String::new(),
            fingerprint: "sn-1".into(),
        };
        rl.populate_derived_metrics();
        assert!(rl.is_close_call);

        let advice = Advice {
            choice: rl.choice.clone(),
            rl: Some(rl),
            ..Default::default()
        };
        let frame = json!({
            "screen": "combat", "session": "s", "hudOwner": "mod", "hudProtocol": 2, "hudRevision": 3,
            "options": [{"key": "hand:1:ZAP", "name": "Zap", "enabled": true}]
        });
        let wire = client.reply(&frame, &settings, &LiveState::Idle, Some(&advice), false);
        assert_eq!(wire["rlEngine"], "spirenet");
        assert_eq!(wire["rlWinRate"], 88.5);
        assert_eq!(wire["rlWinRateDelta"], 3.2);
        assert_eq!(wire["rlMetrics"]["stateValue"], 0.94);
        assert_eq!(wire["rlMetrics"]["expectedHp"], 52.0);
        assert_eq!(wire["rlMetrics"]["isCloseCall"], true);
        assert_eq!(wire["rlMetrics"]["candidates"][1]["deltaLogit"], -0.16);
    }
}
