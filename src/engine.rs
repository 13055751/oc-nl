use crate::config::Config;
use opencode_ai::providers::opencode::OpenCode;
use opencode_ai::{AiError, AiErrorReason, Client, ReasoningEffort, Request};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::future::IntoFuture;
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

fn parse_effort(raw: &str) -> Option<ReasoningEffort> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "none" | "auto" => None,
        "minimal" => Some(ReasoningEffort::Minimal),
        "low" => Some(ReasoningEffort::Low),
        "medium" => Some(ReasoningEffort::Medium),
        "high" => Some(ReasoningEffort::High),
        "xhigh" => Some(ReasoningEffort::XHigh),
        "max" => Some(ReasoningEffort::Max),
        other => Some(ReasoningEffort::Other(other.to_string())),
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
    // Lines wrapped in ```json fences or with prose around the JSON.
    for candidate in balanced_json_objects(trimmed) {
        if candidate.is_object() {
            return Some(candidate);
        }
    }
    // Try fenced blocks explicitly.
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
            // Keep only the first physical line.
            let first = t.lines().next().unwrap_or(t);
            return first.trim().to_string();
        }
    }
    String::new()
}

fn describe_ai_error(err: &AiError) -> String {
    let retry = err
        .retry_after()
        .map(|d| format!("，约 {} 秒后可重试", d.as_secs().max(1)))
        .unwrap_or_default();
    match err.reason() {
        AiErrorReason::RateLimit { .. } => format!("免费模型触发限流（429）{}", retry),
        AiErrorReason::QuotaExceeded { .. } => format!("免费额度已用完{}", retry),
        AiErrorReason::Authentication => "API Key 无效或未授权（若使用 OFM 本地转发，请在 DSH 设置 → Our Free Model → 本地转发 开启服务并检查密钥）".to_string(),
        AiErrorReason::ContextOverflow => "输入超出模型上下文长度".to_string(),
        AiErrorReason::PayloadTooLarge => "请求体超出大小限制".to_string(),
        AiErrorReason::ContentFilter => "内容被安全策略拦截".to_string(),
        AiErrorReason::InvalidRequest { parameter } => match parameter {
            Some(p) => {
                if p.starts_with("model") || p == "model" {
                    format!("模型不可用：{}", err.message().trim())
                } else {
                    format!("请求参数无效（{}）：{}", p, err.message().trim())
                }
            }
            None => format!("请求无效：{}", err.message().trim()),
        },
        _ => {
            let msg = err.message().trim();
            if msg.is_empty() {
                "模型调用失败".to_string()
            } else {
                format!("模型调用失败：{}", msg)
            }
        }
    }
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
        if !line.is_empty() && line.chars().count() <= 400 && !line.contains("抱歉") && !line.contains("无法") {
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
    let client = Client::default_http();
    let effort = parse_effort(&eff.model.effort);
    let mut attempts: Vec<Attempt> = Vec::new();
    let mut last_error = String::from("未尝试任何模型");
    let mut last_model = chain.first().cloned().unwrap_or_default();

    for model_id in &chain {
        last_model = model_id.clone();
        let attempt_started = Instant::now();
        let provider = OpenCode::from_env()
            .api_key(eff.model.api_key.clone())
            .base_url(eff.model.base_url.clone());
        let mut request = Request::prompt(provider.chat(model_id.as_str()), prompt.to_string())
            .max_tokens(max_tokens)
            .temperature(0.0);
        if let Some(e) = effort.clone() {
            request = request.reasoning_effort(e);
        }
        let result = tokio::time::timeout(
            Duration::from_secs(timeout_secs),
            client.generate(request).into_future(),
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
            Ok(Err(err)) => {
                let elapsed = attempt_started.elapsed().as_millis() as u64;
                let msg = describe_ai_error(&err);
                attempts.push(Attempt {
                    model: model_id.clone(),
                    ok: false,
                    latency_ms: elapsed,
                    error: Some(msg.clone()),
                });
                last_error = msg;
                continue;
            }
            Ok(Ok(response)) => {
                let elapsed = attempt_started.elapsed().as_millis() as u64;
                let text = response.message.text();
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
    let client = Client::default_http();
    let effort = parse_effort(&eff.model.effort);

    let mut attempts: Vec<Attempt> = Vec::new();
    let mut last_error = String::from("未尝试任何模型");
    let mut last_model = chain.first().cloned().unwrap_or_default();
    let mut last_raw: Option<String> = None;

    for model_id in &chain {
        last_model = model_id.clone();
        let attempt_started = Instant::now();
        let provider = OpenCode::from_env()
            .api_key(eff.model.api_key.clone())
            .base_url(eff.model.base_url.clone());
        let mut request = Request::prompt(provider.chat(model_id.as_str()), prompt.clone())
            .max_tokens(1024)
            .temperature(0.0);
        if let Some(e) = effort.clone() {
            request = request.reasoning_effort(e);
        }
        let result = tokio::time::timeout(
            Duration::from_secs(timeout_secs),
            client.generate(request).into_future(),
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
                // Do not fan out timeouts across every fallback model.
                break;
            }
            Ok(Err(err)) => {
                let elapsed = attempt_started.elapsed().as_millis() as u64;
                let msg = describe_ai_error(&err);
                attempts.push(Attempt {
                    model: model_id.clone(),
                    ok: false,
                    latency_ms: elapsed,
                    error: Some(msg.clone()),
                });
                last_error = msg;
                continue;
            }
            Ok(Ok(response)) => {
                let elapsed = attempt_started.elapsed().as_millis() as u64;
                let text = response.message.text();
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
    let client = Client::default_http();
    let provider = OpenCode::from_env()
        .api_key(eff.model.api_key.clone())
        .base_url(eff.model.base_url.clone());
    let mut request = Request::prompt(provider.chat(model_id.as_str()), "只回复 OK 两个字母，不要解释。")
        .max_tokens(256)
        .temperature(0.0);
    if let Some(e) = parse_effort(&eff.model.effort) {
        request = request.reasoning_effort(e);
    }
    let result = tokio::time::timeout(
        Duration::from_secs(timeout_secs),
        client.generate(request).into_future(),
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
        Ok(Err(err)) => PingResult {
            ok: false,
            model: model_id,
            latency_ms,
            error: Some(describe_ai_error(&err)),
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
