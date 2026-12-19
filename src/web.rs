use crate::config::{self, Config, APP_VERSION};
use crate::engine::{self, QueryInput};
use crate::logs;
use crate::models;
use crate::triggers;
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

const INDEX_HTML: &str = include_str!("../assets/web/index.html");
const STYLES_CSS: &str = include_str!("../assets/web/styles.css");
const APP_JS: &str = include_str!("../assets/web/app.js");

fn make_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u128;
    let mut x = (nanos ^ (pid << 29) ^ 0x9e37_79b9_7f4a_7c15) as u64;
    let mut out = String::with_capacity(64);
    for _ in 0..8 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.push_str(&format!("{:08x}", (x & 0xffff_ffff) as u32));
    }
    out
}

fn header_value(req: &Request, name: &'static str) -> Option<String> {
    req.headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str().to_string())
}

fn query_param(query: Option<&str>, key: &str) -> Option<String> {
    let q = query?;
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn make_header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).unwrap_or_else(|_| {
        Header::from_bytes("Content-Type", "text/plain; charset=utf-8").unwrap()
    })
}

fn respond_text(req: Request, status: u16, content_type: &str, body: String) {
    let resp = Response::from_data(body.into_bytes())
        .with_status_code(StatusCode(status))
        .with_header(make_header("Content-Type", content_type))
        .with_header(make_header("Cache-Control", "no-store"))
        .with_header(make_header("X-Content-Type-Options", "nosniff"));
    let _ = req.respond(resp);
}

fn respond_json(req: Request, status: u16, body: Value) {
    let text = serde_json::to_string(&body).unwrap_or_else(|_| {
        "{\"ok\":false,\"error\":\"json serialize failed\"}".to_string()
    });
    respond_text(req, status, "application/json; charset=utf-8", text);
}

fn read_body(req: &mut Request) -> Result<String, String> {
    let mut s = String::new();
    let reader = req.as_reader();
    reader
        .read_to_string(&mut s)
        .map_err(|e| format!("读取请求体失败: {}", e))?;
    Ok(s)
}

fn open_browser(url: &str) {
    #[cfg(target_os = "linux")]
    let candidates: &[(&str, &[&str])] = &[("xdg-open", &[]), ("gio", &["open"])];
    #[cfg(target_os = "macos")]
    let candidates: &[(&str, &[&str])] = &[("open", &[])];
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let candidates: &[(&str, &[&str])] = &[];
    for (prog, pre) in candidates {
        let mut cmd = std::process::Command::new(prog);
        for p in pre.iter() {
            cmd.arg(p);
        }
        cmd.arg(url);
        cmd.stdout(std::process::Stdio::null());
        cmd.stderr(std::process::Stdio::null());
        if cmd.spawn().is_ok() {
            break;
        }
    }
}

fn build_logs_json() -> Value {
    let entries = logs::load(200);
    let total = entries.len();
    let ok_count = entries.iter().filter(|e| e.ok).count();
    let fail_count = total - ok_count;
    let total_latency: u64 = entries.iter().map(|e| e.latency_ms).sum();
    let avg = if total > 0 { total_latency / total as u64 } else { 0 };
    let mut by_model: Vec<(String, u64, u64)> = Vec::new();
    for e in &entries {
        if let Some(slot) = by_model.iter_mut().find(|(m, _, _)| *m == e.model) {
            slot.1 += 1;
            if e.ok {
                slot.2 += 1;
            }
        } else {
            by_model.push((e.model.clone(), 1, if e.ok { 1 } else { 0 }));
        }
    }
    let by_model_json: Vec<Value> = by_model
        .into_iter()
        .map(|(m, c, ok)| json!({ "model": m, "count": c, "ok": ok }))
        .collect();
    json!({
        "ok": true,
        "entries": entries,
        "stats": {
            "total": total,
            "ok": ok_count,
            "fail": fail_count,
            "avg_latency_ms": avg,
            "by_model": by_model_json,
        }
    })
}

fn handle_request(mut request: Request, token: &str) {
    let url = request.url().to_string();
    let (path, query) = match url.split_once('?') {
        Some((p, q)) => (p.to_string(), Some(q.to_string())),
        None => (url.clone(), None),
    };
    let q = query.as_deref();
    let method = request.method().clone();

    // Static assets (no token needed: they contain no secrets).
    if method == Method::Get && path == "/styles.css" {
        respond_text(request, 200, "text/css; charset=utf-8", STYLES_CSS.to_string());
        return;
    }
    if method == Method::Get && path == "/app.js" {
        respond_text(
            request,
            200,
            "application/javascript; charset=utf-8",
            APP_JS.to_string(),
        );
        return;
    }
    if method == Method::Get && path == "/favicon.ico" {
        respond_text(request, 204, "image/x-icon", String::new());
        return;
    }

    if method == Method::Get && path == "/" {
        let token_ok = query_param(q, "token").map(|t| t == token).unwrap_or(false);
        if !token_ok {
            let html = "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>oc-nl</title></head><body style=\"font-family:system-ui;background:#fbf7ee;color:#18181b;padding:40px\"><h2>需要访问令牌</h2><p>请使用终端里打印的完整链接（含 <code>?token=…</code>）打开本页面。</p></body></html>";
            respond_text(request, 403, "text/html; charset=utf-8", html.to_string());
            return;
        }
        respond_text(request, 200, "text/html; charset=utf-8", INDEX_HTML.to_string());
        return;
    }

    if !path.starts_with("/api/") {
        respond_json(request, 404, json!({"ok": false, "error": "not found"}));
        return;
    }

    let token_ok = header_value(&request, "X-OCNL-Token")
        .map(|t| t == token)
        .unwrap_or(false)
        || query_param(q, "token").map(|t| t == token).unwrap_or(false);
    if !token_ok {
        respond_json(request, 401, json!({"ok": false, "error": "未授权：缺少有效 token"}));
        return;
    }

    match (method.as_str(), path.as_str()) {
        ("GET", "/api/config") => {
            let (cfg, exists) = config::load_with_exists();
            let bin = std::env::current_exe()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let body = json!({
                "config": cfg,
                "meta": {
                    "version": APP_VERSION,
                    "binary": bin,
                    "config_path": config::config_path().display().to_string(),
                    "config_exists": exists,
                    "zshrc_enabled": config::zshrc_has_plugin(),
                    "history_path": config::history_path().display().to_string(),
                    "defaults": Config::default(),
                }
            });
            respond_json(request, 200, body);
        }
        ("PUT", "/api/config") => {
            let body = match read_body(&mut request) {
                Ok(b) => b,
                Err(e) => {
                    respond_json(request, 400, json!({"ok": false, "error": e}));
                    return;
                }
            };
            let mut cfg: Config = match serde_json::from_str(&body) {
                Ok(c) => c,
                Err(e) => {
                    respond_json(
                        request,
                        400,
                        json!({"ok": false, "error": format!("配置 JSON 解析失败: {}", e)}),
                    );
                    return;
                }
            };
            cfg.version = 1;
            if let Err(e) = cfg.validate() {
                respond_json(request, 400, json!({"ok": false, "error": e}));
                return;
            }
            match config::save(&cfg) {
                Ok(()) => respond_json(request, 200, json!({"ok": true, "config": cfg})),
                Err(e) => respond_json(request, 500, json!({"ok": false, "error": e})),
            }
        }
        ("POST", "/api/config/reset") => {
            let cfg = Config::default();
            match config::save(&cfg) {
                Ok(()) => respond_json(request, 200, json!({"ok": true, "config": cfg})),
                Err(e) => respond_json(request, 500, json!({"ok": false, "error": e})),
            }
        }
        ("GET", "/api/models") => {
            let list = models::builtin_models();
            respond_json(
                request,
                200,
                json!({"ok": true, "source": "builtin", "models": list}),
            );
        }
        ("POST", "/api/ping") => {
            let body = read_body(&mut request).unwrap_or_default();
            let v: Value = serde_json::from_str(&body).unwrap_or_else(|_| json!({}));
            let model_override = v.get("model").and_then(|m| m.as_str());
            let cfg = config::load();
            let result = engine::ping_blocking(&cfg, model_override);
            let val = serde_json::to_value(&result).unwrap_or_else(|_| json!({"ok": false}));
            respond_json(request, 200, val);
        }
        ("POST", "/api/test") => {
            let body = read_body(&mut request).unwrap_or_default();
            let v: Value = match serde_json::from_str(&body) {
                Ok(v) => v,
                Err(e) => {
                    respond_json(
                        request,
                        400,
                        json!({"ok": false, "error": format!("请求 JSON 无效: {}", e)}),
                    );
                    return;
                }
            };
            let mode = v.get("mode").and_then(|m| m.as_str()).unwrap_or("cmd").to_string();
            let cwd = v
                .get("cwd")
                .and_then(|c| c.as_str())
                .map(|s| s.to_string())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    std::env::current_dir()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default()
                });
            let input = QueryInput {
                mode: mode.clone(),
                prompt: v.get("prompt").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                cmd: v.get("cmd").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                exit_code: v
                    .get("exit_code")
                    .and_then(|x| {
                        x.as_str()
                            .map(|s| s.to_string())
                            .or_else(|| x.as_i64().map(|n| n.to_string()))
                    })
                    .unwrap_or_default(),
                note: v.get("note").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                cwd,
            };
            let cfg = config::load();
            let result = engine::query_blocking(&cfg, &input, None);
            let preview = if mode == "fix" {
                format!("fix: {}", input.cmd.trim())
            } else {
                input.prompt.trim().to_string()
            };
            let entry = logs::make_entry(
                if mode == "fix" { "fix" } else { "cmd" },
                &result.model,
                result.latency_ms,
                result.ok,
                result.error.clone(),
                &preview,
            );
            logs::append(&entry);
            let val = serde_json::to_value(&result).unwrap_or_else(|_| json!({"ok": false}));
            respond_json(request, 200, val);
        }
        ("POST", "/api/triggers/check") => {
            let body = read_body(&mut request).unwrap_or_default();
            let v: Value = serde_json::from_str(&body).unwrap_or_else(|_| json!({}));
            let input = v.get("input").and_then(|x| x.as_str()).unwrap_or("");
            let tr = match v.get("triggers") {
                Some(t) => serde_json::from_value::<config::TriggersConfig>(t.clone())
                    .unwrap_or_else(|_| config::load().triggers),
                None => config::load().triggers,
            };
            let decision = triggers::check(input, &tr);
            let val = serde_json::to_value(&decision).unwrap_or_else(|_| json!({}));
            respond_json(request, 200, val);
        }
        ("GET", "/api/logs") => {
            respond_json(request, 200, build_logs_json());
        }
        ("POST", "/api/logs/clear") => match logs::clear() {
            Ok(()) => respond_json(request, 200, json!({"ok": true})),
            Err(e) => respond_json(request, 500, json!({"ok": false, "error": e})),
        },
        _ => {
            respond_json(
                request,
                404,
                json!({"ok": false, "error": format!("未知接口: {} {}", method.as_str(), path)}),
            );
        }
    }
}

pub fn run(port_flag: Option<u16>, no_open: bool) -> i32 {
    let cfg = config::load();
    let requested_port = match port_flag {
        Some(p) if p > 0 => p,
        _ => cfg.ui.web_port,
    };
    let server = match Server::http(("127.0.0.1", requested_port)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("无法在 127.0.0.1:{} 启动 Web 配置台: {}", requested_port, e);
            return 1;
        }
    };
    let actual_port = server
        .server_addr()
        .to_ip()
        .map(|a| a.port())
        .unwrap_or(requested_port);
    let token = make_token();
    let url = format!("http://127.0.0.1:{}/?token={}", actual_port, token);
    println!("oc-nl web 配置台已启动");
    println!("  地址: {}", url);
    println!("  提示: 按 Ctrl+C 停止服务");
    use std::io::Write;
    let _ = std::io::stdout().flush();
    if cfg.ui.open_browser && !no_open {
        open_browser(&url);
    }
    for request in server.incoming_requests() {
        handle_request(request, &token);
    }
    0
}
