//! Pure-Rust length-prefixed binary TCP client for `vendor/spirenet-server/server/advisor_server.py`.
//!
//! Wire format (little-endian, matching `server/protocol.py`):
//! - Request:  `[u32 N][u32 J][J bytes UTF-8 JSON header][N - 4 - J bytes raw OBS frame]`
//! - Response: `[u32 N][N bytes UTF-8 JSON]`

use super::types::{RlCandidate, RlCoverage, RlEngineKind, RlRecommendation, RlStep};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;

/// Stable decision identity for a SpireNet inference request: `(game, decision_hash, reset_flags, state)`.
pub type SpireNetEvalKey = (String, u64, i32, String);

fn null_as_empty_string<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

/// One legal action entry mapped on the C# side from live CLR game objects to Spire Visor keys.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MappedAction {
    /// Zero-based action row index matching `ObsEncoder` / SpireNet `actions[].row`.
    pub row: usize,
    /// Spire Visor option key (`hand:...`, `potion:...`, `END_TURN`, `reward:...`, `shop:...`, `col,row`, etc.).
    #[serde(default, deserialize_with = "null_as_empty_string")]
    pub key: String,
    /// Optional combat target Spire Visor creature ID.
    #[serde(default)]
    pub target: Option<String>,
    /// Human-readable display label (localized).
    #[serde(default, deserialize_with = "null_as_empty_string")]
    pub label: String,
    /// Canonical verb name for diagnostics (`PlayCard`, `UsePotion`, `EndTurn`, etc.).
    #[serde(default, deserialize_with = "null_as_empty_string")]
    pub verb: String,
}

/// Decision-driven SpireNet OBS packet pushed from `SpireVisorBridge` over a dedicated IPC message
/// (never written into `bridge-v1.json`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpireNetObsPacket {
    #[serde(default, deserialize_with = "null_as_empty_string")]
    pub session: String,
    #[serde(default)]
    pub seq: u64,
    #[serde(default, deserialize_with = "null_as_empty_string")]
    pub screen: String,
    /// `"ask"`, `"auto"`, `"busy"`, `"multiplayer"`, or `"no_run"`.
    #[serde(default, deserialize_with = "null_as_empty_string")]
    pub state: String,
    /// Unique game/run identifier (`<session>-<episode>`).
    #[serde(default, deserialize_with = "null_as_empty_string")]
    pub game: String,
    /// Content hash of the binary OBS frame (changes only on distinct decision points).
    #[serde(default)]
    pub decision_hash: u64,
    #[serde(default = "default_neg_one")]
    pub prev_action: i32,
    #[serde(default = "default_neg_one")]
    pub prev_step_id: i32,
    #[serde(default)]
    pub peek: bool,
    #[serde(default)]
    pub reset_flags: i32,
    #[serde(default, deserialize_with = "null_as_empty_string")]
    pub game_mode: String,
    #[serde(default, deserialize_with = "null_as_empty_string")]
    pub character: String,
    #[serde(default)]
    pub is_combat: bool,
    #[serde(default)]
    pub multiplayer: bool,
    #[serde(default)]
    pub spireadvisor_conflict: bool,
    #[serde(default, deserialize_with = "null_as_empty_string")]
    pub version_warning: String,
    /// Base64-encoded binary OBS frame produced by `FrameSource.Encode(...)`.
    #[serde(default, deserialize_with = "null_as_empty_string")]
    pub obs_b64: String,
    /// 1:1 CLR-object-mapped action table indexed by `row`.
    #[serde(default)]
    pub actions: Vec<MappedAction>,
}

impl SpireNetObsPacket {
    pub fn eval_key(&self) -> SpireNetEvalKey {
        (
            self.game.clone(),
            self.decision_hash,
            self.reset_flags,
            self.state.clone(),
        )
    }
}

fn default_neg_one() -> i32 {
    -1
}

/// Synchronous TCP client speaking SpireAdvisor's length-prefixed wire protocol.
pub struct SpireNetClient {
    port: u16,
    stream: Option<TcpStream>,
    next_id: u64,
}

impl SpireNetClient {
    pub fn new(port: u16) -> Self {
        Self {
            port,
            stream: None,
            next_id: 1,
        }
    }

    fn ensure_connected(&mut self) -> Result<&mut TcpStream, String> {
        if self.stream.is_none() {
            let addr = format!("127.0.0.1:{}", self.port);
            let stream = TcpStream::connect_timeout(
                &addr
                    .parse()
                    .map_err(|e| format!("invalid addr {addr}: {e}"))?,
                Duration::from_secs(3),
            )
            .map_err(|e| format!("connect {addr}: {e}"))?;
            let _ = stream.set_nodelay(true);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
            self.stream = Some(stream);
        }
        Ok(self.stream.as_mut().unwrap())
    }

    pub fn call(&mut self, header: &Value, frame_bytes: &[u8]) -> Result<Value, String> {
        let header_bytes = serde_json::to_vec(header).map_err(|e| e.to_string())?;
        let payload_len = 4usize
            .checked_add(header_bytes.len())
            .and_then(|v| v.checked_add(frame_bytes.len()))
            .ok_or_else(|| "SpireNet request size overflow".to_owned())?;
        if payload_len > MAX_MESSAGE_BYTES {
            return Err(format!("SpireNet request too large ({payload_len} bytes)"));
        }

        let mut buf = Vec::with_capacity(4 + payload_len);
        buf.extend_from_slice(&(payload_len as u32).to_le_bytes());
        buf.extend_from_slice(&(header_bytes.len() as u32).to_le_bytes());
        buf.extend_from_slice(&header_bytes);
        buf.extend_from_slice(frame_bytes);

        let res = (|| -> Result<Value, String> {
            let stream = self.ensure_connected()?;
            stream
                .write_all(&buf)
                .map_err(|e| format!("write error: {e}"))?;
            let mut len_buf = [0u8; 4];
            stream
                .read_exact(&mut len_buf)
                .map_err(|e| format!("read header error: {e}"))?;
            let n = u32::from_le_bytes(len_buf) as usize;
            if n == 0 || n > MAX_MESSAGE_BYTES {
                return Err(format!("invalid response length: {n}"));
            }
            let mut body = vec![0u8; n];
            stream
                .read_exact(&mut body)
                .map_err(|e| format!("read body error: {e}"))?;
            serde_json::from_slice(&body).map_err(|e| format!("invalid response JSON: {e}"))
        })();

        if res.is_err() {
            self.stream = None;
        }
        res
    }

    pub fn hello(&mut self) -> Result<Value, String> {
        self.call(&json!({ "op": "hello" }), &[])
    }

    pub fn reset(&mut self, game: &str) -> Result<Value, String> {
        self.call(&json!({ "op": "reset", "game": game }), &[])
    }

    pub fn infer(&mut self, pkt: &SpireNetObsPacket, obs_bytes: &[u8]) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let mut obj = serde_json::Map::new();
        obj.insert("op".into(), json!("infer"));
        obj.insert("id".into(), json!(id));
        obj.insert("game".into(), json!(pkt.game));
        obj.insert("prev_action".into(), json!(pkt.prev_action));
        obj.insert("peek".into(), json!(pkt.peek));
        if pkt.prev_step_id >= 0 {
            obj.insert("prev_step_id".into(), json!(pkt.prev_step_id));
        }
        if pkt.reset_flags > 0 {
            obj.insert("reset_flags".into(), json!(pkt.reset_flags));
        }
        if !pkt.game_mode.is_empty() {
            obj.insert("game_mode".into(), json!(pkt.game_mode));
        }
        self.call(&Value::Object(obj), obs_bytes)
    }
}

/// Result of parsing a SpireNet `infer` JSON reply, including any required `reset_flags` sync.
pub struct ParsedSpireNetReply {
    pub rec: RlRecommendation,
    pub server_reset_flags: Option<i32>,
    pub model_file: Option<String>,
    pub model_character: Option<String>,
    pub device: Option<String>,
    pub encode_ms: Option<f64>,
    pub infer_ms: Option<f64>,
    pub ux_guard_event: Option<String>,
}

pub fn extract_server_reset_flags(resp: &Value) -> Option<i32> {
    resp.get("reset_flags")
        .and_then(Value::as_i64)
        .or_else(|| {
            resp.pointer("/model/tokenizer/reset_flags")
                .and_then(Value::as_i64)
        })
        .and_then(|v| i32::try_from(v).ok())
        .filter(|&v| v > 0)
}

pub fn format_model_label(resp: &Value) -> String {
    let file = resp
        .pointer("/model/file")
        .and_then(Value::as_str)
        .or_else(|| resp.get("model_file").and_then(Value::as_str))
        .or_else(|| resp.get("model").and_then(Value::as_str))
        .unwrap_or("");
    let ch = resp
        .pointer("/model/character")
        .and_then(Value::as_str)
        .or_else(|| resp.get("model_character").and_then(Value::as_str))
        .unwrap_or("");
    let is_dread = resp
        .pointer("/model/is_dread")
        .and_then(Value::as_bool)
        .or_else(|| resp.get("model_is_dread").and_then(Value::as_bool))
        .unwrap_or(false);
    let stem = file.strip_suffix(".pt").unwrap_or(file);
    if !ch.is_empty() && !stem.is_empty() {
        let short = stem.split('-').take(2).collect::<Vec<_>>().join("-");
        if is_dread {
            format!("SpireNet {ch} [Dread] ({short})")
        } else {
            format!("SpireNet {ch} ({short})")
        }
    } else if !stem.is_empty() {
        format!("SpireNet ({stem})")
    } else {
        "SpireNet".into()
    }
}

pub fn parse_infer_reply(
    resp: &Value,
    pkt: &SpireNetObsPacket,
    latency_ms: u32,
    en: bool,
) -> ParsedSpireNetReply {
    let server_reset_flags = extract_server_reset_flags(resp);
    let model_file = resp
        .pointer("/model/file")
        .and_then(Value::as_str)
        .or_else(|| resp.get("model_file").and_then(Value::as_str))
        .map(str::to_owned);
    let model_character = resp
        .pointer("/model/character")
        .and_then(Value::as_str)
        .or_else(|| resp.get("model_character").and_then(Value::as_str))
        .map(str::to_owned);
    let device = resp
        .get("device")
        .and_then(Value::as_str)
        .or_else(|| resp.pointer("/model/device").and_then(Value::as_str))
        .map(str::to_owned);
    let encode_ms = resp.get("encode_ms").and_then(Value::as_f64);
    let infer_ms = resp.get("infer_ms").and_then(Value::as_f64);
    let ux_guard_event = resp
        .get("ux_guard_event")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    if resp["ok"].as_bool() != Some(true) {
        let err = resp["error"]
            .as_str()
            .unwrap_or("SpireNet inference failed")
            .to_owned();
        return ParsedSpireNetReply {
            rec: RlRecommendation::unsupported_for(RlEngineKind::SpireNet, err),
            server_reset_flags,
            model_file,
            model_character,
            device,
            encode_ms,
            infer_ms,
            ux_guard_event,
        };
    }

    let action_by_row: HashMap<usize, &MappedAction> =
        pkt.actions.iter().map(|a| (a.row, a)).collect();

    let pwin_pct = resp
        .get("pwin")
        .or_else(|| resp.get("p_win"))
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map(|v| (v * 100.0).clamp(0.0, 100.0));
    let state_value = resp
        .get("value")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite());
    let expected_hp = resp
        .get("hp_pred")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0);
    let floors_pred = resp
        .get("floors_pred")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0);
    let entropy = resp
        .get("entropy")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0);
    let entropy_norm = resp
        .get("entropy_norm")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(0.0, 1.0));

    let mut candidates = Vec::new();
    let mut unmapped_top = false;
    if let Some(actions) = resp["actions"].as_array() {
        for (rank, item) in actions.iter().enumerate() {
            let Some(row) = item["row"].as_u64().map(|v| v as usize) else {
                continue;
            };
            let prob = item["prob"]
                .as_f64()
                .filter(|v| v.is_finite())
                .unwrap_or(0.0)
                .clamp(0.0, 1.0);
            let delta_logit = item["delta_logit"]
                .as_f64()
                .filter(|v| v.is_finite());
            let banned = item["banned"].as_bool().unwrap_or(false);
            let mapped = action_by_row.get(&row).copied();
            let (key, target, label) = match mapped {
                Some(m) => {
                    let lbl = if !m.label.is_empty() {
                        m.label.clone()
                    } else if !m.key.is_empty() {
                        m.key.clone()
                    } else {
                        format!("#{row}")
                    };
                    (m.key.clone(), m.target.clone(), lbl)
                }
                None => {
                    if rank == 0 {
                        unmapped_top = true;
                    }
                    (String::new(), None, format!("Action #{row}"))
                }
            };
            let is_best = rank == 0 && !banned;
            candidates.push(RlCandidate {
                key,
                label,
                target,
                prob,
                win_rate: if is_best { pwin_pct } else { None },
                delta_wr: None,
                delta_logit,
                banned,
                is_best,
            });
        }
    }

    // Ensure at least the first non-banned candidate is marked best.
    if !candidates.iter().any(|c| c.is_best) {
        if let Some(first_ok) = candidates.iter_mut().find(|c| !c.banned) {
            first_ok.is_best = true;
        }
    }

    let best = candidates.iter().find(|c| c.is_best);
    let choice = best.filter(|c| !c.key.is_empty()).map(|c| c.key.clone());
    let target = best.and_then(|c| c.target.clone());
    let pv = if pkt.is_combat {
        best.filter(|c| !c.key.is_empty())
            .map(|c| {
                vec![RlStep {
                    key: c.key.clone(),
                    target: c.target.clone().unwrap_or_default(),
                    label: c.label.clone(),
                }]
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut reasons = Vec::new();
    if !pkt.version_warning.is_empty() {
        reasons.push(pkt.version_warning.clone());
    }
    if unmapped_top {
        reasons.push(if en {
            "Top SpireNet action could not map to a UI slot".into()
        } else {
            "SpireNet 최우선 행동의 UI 슬롯 매핑 누락".into()
        });
    }
    let coverage = if reasons.is_empty() {
        RlCoverage::Exact
    } else {
        RlCoverage::Approximate { reasons }
    };

    let model_label = format_model_label(resp);
    let note = if let Some(warn) = resp.get("auto_switch_error").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        warn.to_owned()
    } else if !pkt.version_warning.is_empty() {
        pkt.version_warning.clone()
    } else {
        String::new()
    };

    let fp = format!(
        "spirenet:{}:{}:{}:{}",
        pkt.game,
        pkt.decision_hash,
        choice.as_deref().unwrap_or("-"),
        target.as_deref().unwrap_or("-")
    );

    let mut rec = RlRecommendation {
        engine_kind: RlEngineKind::SpireNet,
        brain: "spirenet".into(),
        coverage,
        choice,
        choices: Vec::new(),
        target,
        win_rate: pwin_pct,
        win_rate_delta: None,
        state_value,
        expected_hp,
        floors_pred,
        entropy,
        entropy_norm,
        is_close_call: false,
        model_label,
        pv,
        is_lethal: false,
        candidates,
        route_nodes: Vec::new(),
        latency_ms,
        note,
        fingerprint: fp,
    };
    rec.populate_derived_metrics();

    ParsedSpireNetReply {
        rec,
        server_reset_flags,
        model_file,
        model_character,
        device,
        encode_ms,
        infer_ms,
        ux_guard_event,
    }
}

/// Decode standard Base64 (RFC 4648) with zero external dependencies.
pub fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0u8;
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(format!("invalid base64 byte: 0x{b:02x}")),
        };
        acc = (acc << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn base64_roundtrip_matches_rfc4648() {
        assert_eq!(decode_base64("").unwrap(), b"");
        assert_eq!(decode_base64("Zg==").unwrap(), b"f");
        assert_eq!(decode_base64("Zm8=").unwrap(), b"fo");
        assert_eq!(decode_base64("Zm9v").unwrap(), b"foo");
        assert_eq!(decode_base64("SGVsbG8sIFdvcmxkIQ==").unwrap(), b"Hello, World!");
    }

    #[test]
    fn binary_tcp_wire_framing_roundtrips_with_mock_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut n_buf = [0u8; 4];
            sock.read_exact(&mut n_buf).unwrap();
            let n = u32::from_le_bytes(n_buf) as usize;
            let mut payload = vec![0u8; n];
            sock.read_exact(&mut payload).unwrap();
            let j = u32::from_le_bytes(payload[..4].try_into().unwrap()) as usize;
            let hdr: Value = serde_json::from_slice(&payload[4..4 + j]).unwrap();
            let frame = &payload[4 + j..];
            assert_eq!(hdr["op"], "infer");
            assert_eq!(frame, b"\xDE\xAD\xBE\xEF");
            let reply = serde_json::to_vec(&json!({
                "ok": true,
                "pwin": 0.876,
                "value": 0.91,
                "hp_pred": 54.2,
                "floors_pred": 51.0,
                "entropy": 0.42,
                "entropy_norm": 0.38,
                "reset_flags": 134216475,
                "model": { "file": "DEFECT-s48d12-h15-v104813-ema.pt", "character": "DEFECT", "is_dread": false },
                "actions": [
                    { "row": 0, "prob": 0.72, "logit": 2.4, "delta_logit": 0.0, "banned": false },
                    { "row": 1, "prob": 0.28, "logit": 1.45, "delta_logit": -0.95, "banned": false }
                ]
            }))
            .unwrap();
            sock.write_all(&(reply.len() as u32).to_le_bytes()).unwrap();
            sock.write_all(&reply).unwrap();
        });

        let mut client = SpireNetClient::new(port);
        let pkt = SpireNetObsPacket {
            game: "s1-1".into(),
            decision_hash: 42,
            is_combat: true,
            actions: vec![
                MappedAction {
                    row: 0,
                    key: "hand:0".into(),
                    target: Some("enemy:0".into()),
                    label: "Zap".into(),
                    verb: "PlayCard".into(),
                },
                MappedAction {
                    row: 1,
                    key: "END_TURN".into(),
                    target: None,
                    label: "End Turn".into(),
                    verb: "EndTurn".into(),
                },
            ],
            ..Default::default()
        };
        let raw_reply = client.infer(&pkt, b"\xDE\xAD\xBE\xEF").unwrap();
        let parsed = parse_infer_reply(&raw_reply, &pkt, 12, true);
        assert_eq!(parsed.server_reset_flags, Some(134216475));
        assert_eq!(parsed.rec.choice.as_deref(), Some("hand:0"));
        assert_eq!(parsed.rec.target.as_deref(), Some("enemy:0"));
        assert!((parsed.rec.win_rate.unwrap() - 87.6).abs() < 0.01);
        assert!((parsed.rec.expected_hp.unwrap() - 54.2).abs() < 0.01);
        assert_eq!(parsed.rec.candidates.len(), 2);
        assert!(!parsed.rec.is_close_call);
        srv.join().unwrap();
    }

    #[test]
    fn banned_top_action_falls_back_to_first_unbanned_and_marks_close_call() {
        let pkt = SpireNetObsPacket {
            game: "s1-2".into(),
            decision_hash: 99,
            is_combat: false,
            actions: vec![
                MappedAction {
                    row: 0,
                    key: "reward:0:CARD_A".into(),
                    target: None,
                    label: "Card A".into(),
                    verb: "PickOfferCard".into(),
                },
                MappedAction {
                    row: 1,
                    key: "reward:1:CARD_B".into(),
                    target: None,
                    label: "Card B".into(),
                    verb: "PickOfferCard".into(),
                },
            ],
            ..Default::default()
        };
        let reply = json!({
            "ok": true,
            "pwin": 0.62,
            "value": 0.45,
            "entropy": 0.66,
            "entropy_norm": 0.95,
            "actions": [
                { "row": 0, "prob": 0.51, "logit": 1.0, "delta_logit": 0.0, "banned": true },
                { "row": 1, "prob": 0.49, "logit": 0.96, "delta_logit": -0.04, "banned": false }
            ]
        });
        let parsed = parse_infer_reply(&reply, &pkt, 9, false);
        assert_eq!(parsed.rec.choice.as_deref(), Some("reward:1:CARD_B"));
        assert!(parsed.rec.candidates[0].banned);
        assert!(parsed.rec.candidates[1].is_best);
        assert!(parsed.rec.is_close_call);
    }
}
