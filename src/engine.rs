use crate::config::Config;
use crate::o2a;
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Attempt {
    pub model: String,
    pub ok: bool,
    pub latency_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueryResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub model: String,
    pub latency_ms: u64,
    pub attempts: Vec<Attempt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct QueryInput {
    pub mode: String,
    pub prompt: String,
    pub cmd: String,
    pub exit_code: String,
    pub note: String,
    pub cwd: String,
}

pub fn build_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("failed to build tokio runtime")
}

fn ensure_tls_provider() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

fn opencode_proxy_enabled() -> bool {
    for key in ["ZASK_OPENCODE_PROXY", "OC_NL_OPENCODE_PROXY"] {
        if let Ok(v) = std::env::var(key) {
            let trimmed = v.trim().to_ascii_lowercase();
            if matches!(trimmed.as_str(), "1" | "true" | "yes" | "on") {
                return true;
            }
            if matches!(trimmed.as_str(), "0" | "false" | "no" | "off") {
                return false;
            }
        }
    }
    false
}

fn should_bypass_proxy(base_url: &str) -> bool {
    o2a::is_opencode_free_lane(base_url) && !opencode_proxy_enabled()
}

fn build_http_client(timeout_secs: u64, base_url: &str) -> Result<reqwest::Client, String> {
    ensure_tls_provider();
    let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(timeout_secs));
    if should_bypass_proxy(base_url) {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败：{}", e))
}

fn normalize_effort(raw: &str) -> Option<String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "none" | "auto" => None,
        other => Some(other.to_string()),
    }
}

pub fn render_template(template: &str, input: &QueryInput) -> String {
    let cwd = if input.cwd.trim().is_empty() {
        std::env::current_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "~".to_string())
    } else {
        input.cwd.clone()
    };
    let note = if input.note.trim().is_empty() {
        "无".to_string()
    } else {
        input.note.clone()
    };
    template
        .replace("{cwd}", &cwd)
        .replace("{request}", input.prompt.trim())
        .replace("{cmd}", input.cmd.trim())
        .replace("{exit_code}", input.exit_code.trim())
        .replace("{note}", &note)
}

pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c2 in chars.by_ref() {
                    if c2.is_ascii_alphabetic() || c2 == '~' {
                        break;
                    }
                }
                continue;
            } else if chars.peek() == Some(&']') {
                chars.next();
                for c2 in chars.by_ref() {
                    if c2 == '\x07' {
                        break;
                    }
                }
                continue;
            }
        }
        out.push(c);
    }
    out
}

fn balanced_json_objects(text: &str) -> Vec<Value> {
    let bytes = text.as_bytes();
    let mut found: Vec<Value> = Vec::new();
    for s in 0..bytes.len() {
        if bytes[s] != b'{' {
            continue;
        }
        let mut depth = 0i32;
        let mut in_str = false;
        let mut esc = false;
        for (offset, b) in bytes[s..].iter().enumerate() {
            let b = *b;
            if in_str {
                if esc {
                    esc = false;
                } else if b == b'\\' {
                    esc = true;
                } else if b == b'"' {
                    in_str = false;
                }
                continue;
            }
            match b {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        let end = s + offset;
                        if let Ok(v) = serde_json::from_str::<Value>(&text[s..=end]) {
                            if v.is_object() {
                                found.push(v);
                            }
                        }
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    found
}

pub fn extract_json_object(raw_text: &str) -> Option<Value> {
    let text = strip_ansi(raw_text);
    let trimmed = text.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        if v.is_object() {
            return Some(v);
        }
    }
    for candidate in balanced_json_objects(trimmed) {
        if candidate.is_object() {
            return Some(candidate);
        }
    }
    let mut in_fence = false;
    let mut buf = String::new();
    for line in trimmed.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            if in_fence {
                if let Ok(v) = serde_json::from_str::<Value>(buf.trim()) {
                    if v.is_object() {
                        return Some(v);
                    }
                }
                buf.clear();
                in_fence = false;
            } else {
                in_fence = true;
                buf.clear();
            }
            continue;
        }
        if in_fence {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    if in_fence {
        if let Ok(v) = serde_json::from_str::<Value>(buf.trim()) {
            if v.is_object() {
                return Some(v);
            }
        }
    }
    None
}

pub fn clean_single_line(text: &str) -> String {
    let cleaned = strip_ansi(text).replace('\r', "");
    for line in cleaned.lines() {
        let mut t = line.trim();
        if t.is_empty() || t.starts_with("```") {
            continue;
        }
        t = t.trim_matches('`').trim();
        if let Some(rest) = t.strip_prefix("$ ") {
            t = rest.trim();
        }
        if !t.is_empty() {
            let first = t.lines().next().unwrap_or(t);
            return first.trim().to_string();
        }
    }
    String::new()
}

fn extract_error_detail(body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = v
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
        {
            return msg.trim().to_string();
        }
        if let Some(msg) = v.get("message").and_then(|m| m.as_str()) {
            return msg.trim().to_string();
        }
    }
    body.trim().chars().take(200).collect()
}

fn describe_http_error(status: u16, retry_after: Option<&str>, body: &str) -> String {
    let detail = extract_error_detail(body);
    let retry = retry_after
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|s| format!("，约 {} 秒后可重试", s.max(1)))
        .unwrap_or_default();
    match status {
        401 => "API Key 无效或未授权（401）".to_string(),
        403 => {
            if detail.is_empty() {
                "请求被上游拒绝（403）".to_string()
            } else {
                format!("请求被上游拒绝（403）：{}", detail)
            }
        }
        429 => {
            if detail.is_empty() {
                format!("免费模型触发限流（429）{}", retry)
            } else {
                format!("免费模型触发限流（429）{}：{}", retry, detail)
            }
        }
        400 => {
            if detail.is_empty() {
                "请求参数无效（400）".to_string()
            } else {
                format!("请求参数无效（400）：{}", detail)
            }
        }
        413 => "请求体超出大小限制（413）".to_string(),
        _ => {
            if detail.is_empty() {
                format!("模型调用失败（HTTP {}）", status)
            } else {
                format!("模型调用失败（HTTP {}）：{}", status, detail)
            }
        }
    }
}

fn extract_chat_text(v: &Value) -> String {
    let msg = match v
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|first| first.get("message"))
    {
        Some(m) => m,
        None => return String::new(),
    };

    if let Some(s) = msg.get("content").and_then(|c| c.as_str()) {
        return s.to_string();
    }
    if let Some(parts) = msg.get("content").and_then(|c| c.as_array()) {
        let mut out = String::new();
        for p in parts {
            if let Some(t) = p.get("text").and_then(|x| x.as_str()) {
                out.push_str(t);
            }
        }
        return out;
    }
    String::new()
}

async fn send_chat_completion(
    client: &reqwest::Client,
    eff: &Config,
    model_id: &str,
    prompt: &str,
    max_tokens: u64,
    effort: Option<&str>,
) -> Result<String, String> {
    let url = o2a::chat_completions_url(&eff.model.base_url);
    let is_free_lane = o2a::is_opencode_free_lane(&eff.model.base_url);
    let (headers, body) = if is_free_lane {
        let h = o2a::build_opencode_headers(&eff.model.api_key);
        let b = o2a::build_opencode_chat_body(model_id, prompt, max_tokens, effort);
        (h, b)
    } else {
        let mut h = HeaderMap::new();
        h.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let key = eff.model.api_key.trim();
        if !key.is_empty() {
            if let Ok(v) = HeaderValue::from_str(&format!("Bearer {}", key)) {
                h.insert(AUTHORIZATION, v);
            }
        }
        let mut b = json!({
            "model": model_id,
            "messages": [{ "role": "user", "content": prompt }],
            "temperature": 0.0,
            "max_tokens": max_tokens
        });
        if let Some(e) = effort {
            if let Some(obj) = b.as_object_mut() {
                obj.insert("reasoning_effort".to_string(), Value::String(e.to_string()));
            }
        }
        (h, b)
    };

    let mut req = client
        .post(&url)
        .headers(headers)
        .json(&body)
        .build()
        .map_err(|e| format!("构造请求失败：{}", e))?;
    if is_free_lane {
        req.headers_mut().remove(reqwest::header::ACCEPT);
    }
    let resp = client
        .execute(req)
        .await
        .map_err(|e| {
            if e.is_timeout() {
                format!("请求超时（{}s）", eff.model.timeout_secs.clamp(3, 300))
            } else {
                format!("网络请求失败：{}", e)
            }
        })?;

    let status = resp.status().as_u16();
    let retry_after = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let text_body = resp
        .text()
        .await
        .map_err(|e| format!("读取响应失败：{}", e))?;

    if !(200..300).contains(&status) {
        return Err(describe_http_error(
            status,
            retry_after.as_deref(),
            &text_body,
        ));
    }

    let parsed: Value = serde_json::from_str(&text_body)
        .map_err(|e| format!("解析响应 JSON 失败：{}", e))?;
    Ok(extract_chat_text(&parsed))
}

fn parse_model_output(
    mode: &str,
    text: &str,
) -> Result<(String, Option<String>), String> {
    if let Some(v) = extract_json_object(text) {
        let command = v
            .get("command")
            .and_then(|c| c.as_str())
            .map(clean_single_line)
            .unwrap_or_default();
        let reason = v
            .get("reason")
            .and_then(|c| c.as_str())
            .map(clean_single_line)
            .unwrap_or_default();
        if !command.is_empty() {
            return Ok((
                command,
                if reason.is_empty() { None } else { Some(reason) },
            ));
        }
    }
    if mode == "cmd" {
        let line = clean_single_line(text);
        if !line.is_empty()
            && line.chars().count() <= 400
            && !line.contains("抱歉")
            && !line.contains("无法")
        {
            return Ok((line, None));
        }
    }
    Err("模型未返回有效的命令 JSON".to_string())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TextResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub model: String,
    pub latency_ms: u64,
    pub attempts: Vec<Attempt>,
}

/// Ask the model chain for free-form text (used by the multi-step agent loop).
pub async fn generate_text(
    cfg: &Config,
    prompt: &str,
    model_override: Option<&str>,
    max_tokens: u64,
) -> TextResult {
    let eff = cfg.effective();
    let started = Instant::now();
    let chain: Vec<String> = match model_override {
        Some(m) if !m.trim().is_empty() => vec![m.trim().to_string()],
        _ => eff.model_chain(),
    };
    if chain.is_empty() {
        return TextResult {
            ok: false,
            text: None,
            error: Some("未配置任何模型".to_string()),
            model: String::new(),
            latency_ms: 0,
            attempts: Vec::new(),
        };
    }
    let timeout_secs = eff.model.timeout_secs.clamp(3, 300);
    let client = match build_http_client(timeout_secs, &eff.model.base_url) {
        Ok(c) => c,
        Err(e) => {
            return TextResult {
                ok: false,
                text: None,
                error: Some(e),
                model: chain.first().cloned().unwrap_or_default(),
                latency_ms: 0,
                attempts: Vec::new(),
            };
        }
    };
    let effort = normalize_effort(&eff.model.effort);
    let mut attempts: Vec<Attempt> = Vec::new();
    let mut last_error = String::from("未尝试任何模型");
    let mut last_model = chain.first().cloned().unwrap_or_default();

    for model_id in &chain {
        last_model = model_id.clone();
        let attempt_started = Instant::now();
        let result = tokio::time::timeout(
            Duration::from_secs(timeout_secs),
            send_chat_completion(
                &client,
                &eff,
                model_id,
                prompt,
                max_tokens,
                effort.as_deref(),
            ),
        )
        .await;
        match result {
            Err(_) => {
                let elapsed = attempt_started.elapsed().as_millis() as u64;
                let msg = format!("请求超时（{}s）", timeout_secs);
                attempts.push(Attempt {
                    model: model_id.clone(),
                    ok: false,
                    latency_ms: elapsed,
                    error: Some(msg.clone()),
                });
                last_error = msg;
                break;
            }
            Ok(Err(msg)) => {
                let elapsed = attempt_started.elapsed().as_millis() as u64;
                attempts.push(Attempt {
                    model: model_id.clone(),
                    ok: false,
                    latency_ms: elapsed,
                    error: Some(msg.clone()),
                });
                last_error = msg;
                continue;
            }
            Ok(Ok(text)) => {
                let elapsed = attempt_started.elapsed().as_millis() as u64;
                if text.trim().is_empty() {
                    let msg = "模型返回了空内容".to_string();
                    attempts.push(Attempt {
                        model: model_id.clone(),
                        ok: false,
                        latency_ms: elapsed,
                        error: Some(msg.clone()),
                    });
                    last_error = msg;
                    continue;
                }
                attempts.push(Attempt {
                    model: model_id.clone(),
                    ok: true,
                    latency_ms: elapsed,
                    error: None,
                });
                return TextResult {
                    ok: true,
                    text: Some(text),
                    error: None,
                    model: model_id.clone(),
                    latency_ms: started.elapsed().as_millis() as u64,
                    attempts,
                };
            }
        }
    }

    if attempts.len() > 1 {
        last_error = format!("{}（已尝试 {} 个模型）", last_error, attempts.len());
    }
    TextResult {
        ok: false,
        text: None,
        error: Some(last_error),
        model: last_model,
        latency_ms: started.elapsed().as_millis() as u64,
        attempts,
    }
}

pub fn generate_text_blocking(
    cfg: &Config,
    prompt: &str,
    model_override: Option<&str>,
    max_tokens: u64,
) -> TextResult {
    let rt = build_runtime();
    rt.block_on(generate_text(cfg, prompt, model_override, max_tokens))
}

pub async fn query(
    cfg: &Config,
    input: &QueryInput,
    model_override: Option<&str>,
) -> QueryResult {
    let eff = cfg.effective();
    let started = Instant::now();
    let chain: Vec<String> = match model_override {
        Some(m) if !m.trim().is_empty() => vec![m.trim().to_string()],
        _ => eff.model_chain(),
    };
    if chain.is_empty() {
        return QueryResult {
            ok: false,
            command: None,
            reason: None,
            error: Some("未配置任何模型".to_string()),
            model: String::new(),
            latency_ms: 0,
            attempts: Vec::new(),
            raw: None,
        };
    }
    let mode = if input.mode == "fix" { "fix" } else { "cmd" };
    let template = if mode == "fix" {
        &eff.prompt.fix_system
    } else {
        &eff.prompt.cmd_system
    };
    let prompt = render_template(template, input);
    let timeout_secs = eff.model.timeout_secs.clamp(3, 300);
    let client = match build_http_client(timeout_secs, &eff.model.base_url) {
        Ok(c) => c,
        Err(e) => {
            return QueryResult {
                ok: false,
                command: None,
                reason: None,
                error: Some(e),
                model: chain.first().cloned().unwrap_or_default(),
                latency_ms: 0,
                attempts: Vec::new(),
                raw: None,
            };
        }
    };
    let effort = normalize_effort(&eff.model.effort);

    let mut attempts: Vec<Attempt> = Vec::new();
    let mut last_error = String::from("未尝试任何模型");
    let mut last_model = chain.first().cloned().unwrap_or_default();
    let mut last_raw: Option<String> = None;

    for model_id in &chain {
        last_model = model_id.clone();
        let attempt_started = Instant::now();
        let result = tokio::time::timeout(
            Duration::from_secs(timeout_secs),
            send_chat_completion(
                &client,
                &eff,
                model_id,
                &prompt,
                1024,
                effort.as_deref(),
            ),
        )
        .await;

        match result {
            Err(_) => {
                let elapsed = attempt_started.elapsed().as_millis() as u64;
                let msg = format!("请求超时（{}s）", timeout_secs);
                attempts.push(Attempt {
                    model: model_id.clone(),
                    ok: false,
                    latency_ms: elapsed,
                    error: Some(msg.clone()),
                });
                last_error = msg;
                break;
            }
            Ok(Err(msg)) => {
                let elapsed = attempt_started.elapsed().as_millis() as u64;
                attempts.push(Attempt {
                    model: model_id.clone(),
                    ok: false,
                    latency_ms: elapsed,
                    error: Some(msg.clone()),
                });
                last_error = msg;
                continue;
            }
            Ok(Ok(text)) => {
                let elapsed = attempt_started.elapsed().as_millis() as u64;
                let raw_preview: String = text.chars().take(600).collect();
                match parse_model_output(mode, &text) {
                    Ok((command, reason)) => {
                        attempts.push(Attempt {
                            model: model_id.clone(),
                            ok: true,
                            latency_ms: elapsed,
                            error: None,
                        });
                        return QueryResult {
                            ok: true,
                            command: Some(command),
                            reason,
                            error: None,
                            model: model_id.clone(),
                            latency_ms: started.elapsed().as_millis() as u64,
                            attempts,
                            raw: Some(raw_preview),
                        };
                    }
                    Err(msg) => {
                        attempts.push(Attempt {
                            model: model_id.clone(),
                            ok: false,
                            latency_ms: elapsed,
                            error: Some(msg.clone()),
                        });
                        last_error = msg;
                        last_raw = Some(raw_preview);
                        continue;
                    }
                }
            }
        }
    }

    QueryResult {
        ok: false,
        command: None,
        reason: None,
        error: Some(last_error),
        model: last_model,
        latency_ms: started.elapsed().as_millis() as u64,
        attempts,
        raw: last_raw,
    }
}

pub fn query_blocking(
    cfg: &Config,
    input: &QueryInput,
    model_override: Option<&str>,
) -> QueryResult {
    let rt = build_runtime();
    rt.block_on(query(cfg, input, model_override))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PingResult {
    pub ok: bool,
    pub model: String,
    pub latency_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub async fn ping(cfg: &Config, model_override: Option<&str>) -> PingResult {
    let eff = cfg.effective();
    let model_id = match model_override {
        Some(m) if !m.trim().is_empty() => m.trim().to_string(),
        _ => eff.model.model.clone(),
    };
    let timeout_secs = eff.model.timeout_secs.clamp(3, 300);
    let started = Instant::now();
    let client = match build_http_client(timeout_secs, &eff.model.base_url) {
        Ok(c) => c,
        Err(e) => {
            return PingResult {
                ok: false,
                model: model_id,
                latency_ms: 0,
                error: Some(e),
            };
        }
    };
    let effort = normalize_effort(&eff.model.effort);
    let result = tokio::time::timeout(
        Duration::from_secs(timeout_secs),
        send_chat_completion(
            &client,
            &eff,
            &model_id,
            "只回复 OK 两个字母，不要解释。",
            256,
            effort.as_deref(),
        ),
    )
    .await;
    let latency_ms = started.elapsed().as_millis() as u64;
    match result {
        Err(_) => PingResult {
            ok: false,
            model: model_id,
            latency_ms,
            error: Some(format!("请求超时（{}s）", timeout_secs)),
        },
        Ok(Err(msg)) => PingResult {
            ok: false,
            model: model_id,
            latency_ms,
            error: Some(msg),
        },
        Ok(Ok(_)) => PingResult {
            ok: true,
            model: model_id,
            latency_ms,
            error: None,
        },
    }
}

pub fn ping_blocking(cfg: &Config, model_override: Option<&str>) -> PingResult {
    let rt = build_runtime();
    rt.block_on(ping(cfg, model_override))
}
