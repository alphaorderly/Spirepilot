use super::super::decision::{items, s};
use super::super::Profile;
use super::Client;
use reqwest::RequestBuilder;
use serde_json::{json, Value};
use std::time::Duration;

fn endpoint(p: &Profile, models: bool) -> Result<&'static str, String> {
    match (p.provider.as_str(), models) {
        ("openai", false) => Ok("https://api.openai.com/v1/responses"),
        ("openai", true) => Ok("https://api.openai.com/v1/models"),
        ("deepseek", false) => Ok("https://api.deepseek.com/responses"),
        ("deepseek", true) => Ok("https://api.deepseek.com/models"),
        ("anthropic", false) => Ok("https://api.anthropic.com/v1/messages"),
        ("anthropic", true) => Ok("https://api.anthropic.com/v1/models?limit=100"),
        ("zai", false) => Ok("https://api.z.ai/api/paas/v4/chat/completions"),
        ("zai", true) => Ok("https://api.z.ai/api/paas/v4/models"),
        _ => Err("Unknown provider".into()),
    }
}
fn auth(request: RequestBuilder, p: &Profile, key: &str) -> RequestBuilder {
    if p.provider == "anthropic" {
        request
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01")
    } else {
        request.bearer_auth(key)
    }
}
fn extract_error_detail(body: &str) -> Option<String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return None;
    }
    let raw = if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        v["error"]["message"]
            .as_str()
            .or_else(|| v["error"].as_str())
            .or_else(|| v["message"].as_str())
            .or_else(|| v["detail"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)?
    } else {
        trimmed.lines().next().unwrap_or(trimmed).trim().to_owned()
    };
    let clean: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        return None;
    }
    let mut out: String = clean.chars().take(180).collect();
    if clean.chars().count() > 180 {
        out.push('…');
    }
    Some(out)
}

fn strip_json_fence(text: &str) -> &str {
    let trimmed = text.trim();
    let Some(rest) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    let rest = rest.split_once('\n').map(|(_, body)| body).unwrap_or(rest);
    rest.trim().strip_suffix("```").unwrap_or(rest).trim()
}

fn send(
    http: &Client,
    request: RequestBuilder,
    active: &dyn Fn() -> bool,
) -> Result<Value, String> {
    http.runtime.block_on(async {
        let operation = async {
            let response = request.send().await.map_err(|e| {
                if e.is_timeout() {
                    "Request timed out"
                } else if e.is_builder() {
                    "Invalid API key or request header"
                } else if e.is_connect() {
                    "Could not connect to provider"
                } else {
                    "Could not reach provider"
                }
                .to_owned()
            })?;
            let code = response.status();
            const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
            if response
                .content_length()
                .is_some_and(|len| len > MAX_RESPONSE_BYTES as u64)
            {
                return Err("Provider response too large".into());
            }
            let raw = response
                .bytes()
                .await
                .map_err(|_| "Invalid provider response".to_owned())?;
            if raw.len() > MAX_RESPONSE_BYTES {
                return Err("Provider response too large".into());
            }
            if !code.is_success() {
                let body = String::from_utf8_lossy(&raw);
                return Err(match extract_error_detail(&body) {
                    Some(detail) => format!("HTTP {} · {detail}", code.as_u16()),
                    None => format!("HTTP {}", code.as_u16()),
                });
            }
            serde_json::from_slice(&raw)
                .map_err(|_| "Invalid provider response".into())
        };
        let mut operation = std::pin::pin!(operation);
        // Dropping the request future also stops reading its response and frees the live worker.
        while active() {
            if let Ok(result) =
                tokio::time::timeout(Duration::from_millis(100), operation.as_mut()).await
            {
                return result;
            }
        }
        Err("Decision changed".into())
    })
}
pub fn models(http: &Client, p: &Profile, key: &str) -> Result<Vec<String>, String> {
    let v = send(
        http,
        auth(http.network.get(endpoint(p, true)?), p, key),
        &|| true,
    )?;
    let list = v["data"].as_array().ok_or("Invalid model list")?;
    let mut ids: Vec<String> = list
        .iter()
        .filter_map(|m| m["id"].as_str().map(str::to_owned))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}
pub(crate) fn generate(
    http: &Client,
    p: &Profile,
    key: &str,
    system: &str,
    input: &Value,
    schema: &Value,
    active: &dyn Fn() -> bool,
) -> Result<Value, String> {
    p.validate()?;
    let user = input.to_string();
    let cache_system = matches!(input["game"]["screen"].as_str(), Some("combat" | "map"))
        || input["role"] == "map_review";
    let mut body = match p.provider.as_str() {
        "anthropic" if cache_system => {
            json!({
                "model": p.model,
                "system": [{"type": "text", "text": system, "cache_control": {"type": "ephemeral"}}],
                "max_tokens": p.max_tokens,
                "messages": [{"role": "user", "content": user}],
                "output_config": {"format": {"type": "json_schema", "schema": schema}}
            })
        }
        "anthropic" => {
            json!({"model":p.model,"system":system,"max_tokens":p.max_tokens,"messages":[{"role":"user","content":user}],"output_config":{"format":{"type":"json_schema","schema":schema}}})
        }
        "zai" => {
            json!({"model":p.model,"max_tokens":p.max_tokens,"response_format":{"type":"json_object"},"messages":[{"role":"system","content":format!("{system}\nReturn JSON matching {schema}")},{"role":"user","content":user}]})
        }
        _ => {
            json!({"model":p.model,"instructions":system,"input":user,"max_output_tokens":p.max_tokens,"store":false,"text":{"format":{"type":"json_schema","name":"spirepilot_guide","strict":true,"schema":schema}}})
        }
    };
    if !p.effort.is_empty() {
        match p.provider.as_str() {
            "anthropic" => body["output_config"]["effort"] = json!(p.effort),
            "zai" if ["none", "enabled"].contains(&p.effort.as_str()) => {
                body["thinking"] = json!({"type":if p.effort=="none"{"disabled"}else{"enabled"}})
            }
            "zai" => body["reasoning_effort"] = json!(p.effort),
            _ => body["reasoning"] = json!({"effort":p.effort}),
        }
    }
    if p.provider == "anthropic" && !p.thinking.is_empty() {
        body["thinking"] = json!({"type":p.thinking});
    }
    let endpoint = endpoint(p, false)?;
    let timeout = if input["role"] == "map_review" {
        Duration::from_secs(12)
    } else if input["game"]["screen"] == "map" || input["role"] == "strategy" {
        Duration::from_secs(60)
    } else {
        Duration::from_secs(30)
    };
    #[cfg(test)]
    let (endpoint, timeout) = http
        .mock_provider
        .as_ref()
        .map(|(url, timeout)| (url.as_str(), *timeout))
        .unwrap_or((endpoint, timeout));
    let v = send(
        http,
        auth(http.network.post(endpoint), p, key)
            .timeout(timeout)
            .json(&body),
        active,
    )?;
    let text = match p.provider.as_str() {
        "anthropic" if v["stop_reason"] == "end_turn" => items(&v, "content")
            .iter()
            .find(|m| m["type"] == "text")
            .and_then(|m| m["text"].as_str()),
        "zai" if v["choices"][0]["finish_reason"] == "stop" => {
            v["choices"][0]["message"]["content"].as_str()
        }
        "openai" | "deepseek" if v["status"] == "completed" => items(&v, "output")
            .iter()
            .filter(|m| m["type"] == "message")
            .flat_map(|m| items(m, "content"))
            .find(|c| c["type"] == "output_text")
            .and_then(|c| c["text"].as_str()),
        _ => None,
    }
    .ok_or_else(|| {
        let reason = v["incomplete_details"]["reason"]
            .as_str()
            .or_else(|| v["stop_reason"].as_str())
            .or_else(|| v["choices"][0]["finish_reason"].as_str())
            .or_else(|| v["status"].as_str());
        match reason {
            Some(r) if !r.is_empty() => format!("Incomplete model response ({r})"),
            _ => "Incomplete model response".into(),
        }
    })?;
    serde_json::from_str(strip_json_fence(text)).map_err(|_| "Model returned invalid JSON".into())
}
/// True when the provider rejected the prompt itself through its safety classifier
/// (OpenAI: "Invalid prompt: your prompt was flagged as potentially violating our usage policy").
fn is_flagged_prompt(err: &str) -> bool {
    err.starts_with("HTTP 400") && (err.contains("Invalid prompt") || err.contains("flagged"))
}

/// Removes every display `name` from game data. Localized card and enemy names ("Strangle", "Murder",
/// "Hang", "Corpse Slug") are what tips an otherwise neutral combat prompt over a safety classifier;
/// ids, refs, numbers and effect descriptions are enough for the model to plan.
fn strip_names(v: &mut Value) {
    match v {
        Value::Object(m) => {
            m.remove("name");
            m.values_mut().for_each(strip_names);
        }
        Value::Array(a) => a.iter_mut().for_each(strip_names),
        _ => {}
    }
}

/// [`generate`] for combat prompts: if the provider flags the prompt, retry once with display names
/// removed from `input["game"]` so a single unlucky hand does not cost the whole recommendation.
pub(crate) fn generate_combat(
    http: &Client,
    p: &Profile,
    key: &str,
    system: &str,
    input: &Value,
    schema: &Value,
    active: &dyn Fn() -> bool,
) -> Result<Value, String> {
    match generate(http, p, key, system, input, schema, active) {
        Err(err) if is_flagged_prompt(&err) => {
            let mut neutral = input.clone();
            strip_names(&mut neutral["game"]);
            // Also remove localized card display names from tactics.notSimulated and free-text strategy prose.
            if let Some(tactics) = neutral.get_mut("tactics").and_then(Value::as_object_mut) {
                tactics.remove("notSimulated");
            }
            if let Some(strat) = neutral.get_mut("strategy").and_then(Value::as_object_mut) {
                strat.remove("winCondition");
                strat.remove("threats");
                strat.remove("potionPolicy");
            }
            let system = format!(
                "{system} Display names were removed from the game data; refer to cards by type or effect and to enemies by id."
            );
            generate(http, p, key, &system, &neutral, schema, active)
        }
        result => result,
    }
}

/// Minimum-latency [`generate`] for lightweight gatekeeper checks (e.g. map plan keep-vs-replan).
/// Forces the fastest supported reasoning effort, disables Anthropic thinking, and caps output tokens.
pub(crate) fn generate_fast(
    http: &Client,
    p: &Profile,
    key: &str,
    system: &str,
    input: &Value,
    schema: &Value,
    active: &dyn Fn() -> bool,
) -> Result<Value, String> {
    let mut fast = p.clone();
    fast.max_tokens = fast.max_tokens.min(160).max(64);
    if fast.provider == "anthropic" {
        fast.thinking = "disabled".into();
    }
    let supported = fast.efforts();
    fast.effort = ["none", "minimal", "low"]
        .iter()
        .find(|&&e| supported.contains(&e))
        .map(|&e| e.to_owned())
        .unwrap_or_default();
    generate(http, &fast, key, system, input, schema, active)
}

pub fn test(http: &Client, p: &Profile, key: &str) -> Result<(), String> {
    let schema = json!({"type":"object","properties":{"line":{"type":"string"}},"required":["line"],"additionalProperties":false});
    let v = generate(
        http,
        p,
        key,
        "Reply with OK in line.",
        &json!({"test":true}),
        &schema,
        &|| true,
    )?;
    if s(&v, "line").trim().is_empty() {
        Err("Empty model response".into())
    } else {
        Ok(())
    }
}
