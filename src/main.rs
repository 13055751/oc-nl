mod agent;
mod config;
mod engine;
mod logs;
mod models;
mod o2a;
mod triggers;
mod tui;
mod ui;
mod web;

use config::{Config, APP_VERSION};
use serde_json::json;

fn usage() -> String {
    let ink = ui::Ink::stdout();
    let row = |cmd: &str, desc: &str| -> String {
        format!(
            "  {}  {}",
            ink.bold(&ui::pad_right(cmd, 26)),
            ink.muted(desc)
        )
    };
    let mut out = String::new();
    out.push_str(&ink.header(
        &format!("oc-nl v{}", APP_VERSION),
        "OpenCode 驱动的终端自然语言任务代理",
    ));
    out.push_str("\n\n");
    out.push_str(&format!("{}\n", ink.muted("常用命令:")));
    out.push_str(&format!("{}\n", row("oc-nl setup", "启动首次配置向导 (OOBE TUI)")));
    out.push_str(&format!("{}\n", row("oc-nl web [--port N]", "启动本地 Web 配置台（加 --no-open 不自动打开）")));
    out.push_str(&format!("{}\n", row("oc-nl agent <需求>", "在当前终端多步执行自然语言任务并保留会话记忆")));
    out.push_str(&format!("{}\n", row("oc-nl run <需求>", "agent 的别名")));
    out.push_str(&format!("{}\n", row("oc-nl models [--json]", "列出内置免费模型与当前启用状态")));
    out.push_str(&format!("{}\n", row("oc-nl doctor", "环境、插件与配置自检")));
    out.push_str(&format!("{}\n", row("oc-nl ping [--model ID]", "测试当前模型连通性并输出 JSON")));
    out.push_str(&format!("{}\n", row("oc-nl config show|get|set", "查看或修改配置项（另支持 path / reset / shell）")));
    out.push_str(&format!("{}\n", row("oc-nl query --prompt ...", "低层接口：生成或修复单条命令并输出 JSON")));
    out.push_str(&format!("{}\n", row("oc-nl version", "输出版本号")));
    out
}

#[derive(Default)]
struct Flags {
    values: Vec<(String, String)>,
    positionals: Vec<String>,
}

impl Flags {
    fn parse(args: &[String]) -> Self {
        let mut f = Flags::default();
        let mut i = 0;
        while i < args.len() {
            let a = &args[i];
            if a == "-h" {
                f.values.push(("help".into(), "true".into()));
            } else if a == "-v" || a == "-V" {
                f.values.push(("version".into(), "true".into()));
            } else if let Some(rest) = a.strip_prefix("--") {
                if rest.is_empty() {
                    i += 1;
                    continue;
                }
                if let Some(eq) = rest.find('=') {
                    let (k, v) = rest.split_at(eq);
                    f.values.push((k.to_string(), v[1..].to_string()));
                } else if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                    f.values.push((rest.to_string(), args[i + 1].clone()));
                    i += 1;
                } else {
                    f.values.push((rest.to_string(), "true".into()));
                }
            } else {
                f.positionals.push(a.clone());
            }
            i += 1;
        }
        f
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.values
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" | "y" | "开" => Some(true),
        "0" | "false" | "off" | "no" | "n" | "关" => Some(false),
        _ => None,
    }
}

fn lookup(cfg: &Config, key: &str) -> Result<String, String> {
    let v = match key {
        "version" => cfg.version.to_string(),
        "enabled" => cfg.enabled.to_string(),
        "model.base_url" => cfg.model.base_url.clone(),
        "model.api_key" => cfg.model.api_key.clone(),
        "model.model" => cfg.model.model.clone(),
        "model.fallback" => cfg.model.fallback.join(","),
        "model.effort" => cfg.model.effort.clone(),
        "model.timeout_secs" => cfg.model.timeout_secs.to_string(),
        "triggers.chinese" => cfg.triggers.chinese.to_string(),
        "triggers.english_min_words" => cfg.triggers.english_min_words.to_string(),
        "triggers.ignore_prefixes" => cfg.triggers.ignore_prefixes.join(","),
        "prompt.cmd_system" => cfg.prompt.cmd_system.clone(),
        "prompt.fix_system" => cfg.prompt.fix_system.clone(),
        "prompt.agent_system" => cfg.prompt.agent_system.clone(),
        "ui.web_port" => cfg.ui.web_port.to_string(),
        "ui.open_browser" => cfg.ui.open_browser.to_string(),
        "ui.theme" => cfg.ui.theme.clone(),
        _ => return Err(format!("未知配置项: {}", key)),
    };
    Ok(v)
}

fn assign(cfg: &mut Config, key: &str, value: &str) -> Result<(), String> {
    match key {
        "enabled" => {
            cfg.enabled = parse_bool(value).ok_or("enabled 需要 true/false")?;
        }
        "model.base_url" => cfg.model.base_url = value.trim().to_string(),
        "model.api_key" => cfg.model.api_key = value.trim().to_string(),
        "model.model" => cfg.model.model = value.trim().to_string(),
        "model.fallback" => {
            cfg.model.fallback = value
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        "model.effort" => cfg.model.effort = value.trim().to_string(),
        "model.timeout_secs" => {
            cfg.model.timeout_secs = value
                .trim()
                .trim_end_matches('s')
                .parse()
                .map_err(|_| "timeout_secs 需要数字")?;
        }
        "triggers.chinese" => {
            cfg.triggers.chinese = parse_bool(value).ok_or("triggers.chinese 需要 true/false")?;
        }
        "triggers.english_min_words" => {
            cfg.triggers.english_min_words = value
                .trim()
                .parse()
                .map_err(|_| "english_min_words 需要数字")?;
        }
        "triggers.ignore_prefixes" => {
            cfg.triggers.ignore_prefixes = value
                .split(',')
                .map(|p| p.trim_start().to_string())
                .filter(|p| !p.is_empty())
                .collect();
        }
        "prompt.cmd_system" => cfg.prompt.cmd_system = value.to_string(),
        "prompt.fix_system" => cfg.prompt.fix_system = value.to_string(),
        "prompt.agent_system" => cfg.prompt.agent_system = value.to_string(),
        "ui.web_port" => {
            cfg.ui.web_port = value.trim().parse().map_err(|_| "web_port 需要 0-65535")?;
        }
        "ui.open_browser" => {
            cfg.ui.open_browser = parse_bool(value).ok_or("open_browser 需要 true/false")?;
        }
        "ui.theme" => cfg.ui.theme = value.trim().to_string(),
        _ => return Err(format!("未知配置项: {}", key)),
    }
    cfg.validate()?;
    Ok(())
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn shell_export(cfg: &Config) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "OC_NL_ENABLED={}\n",
        if cfg.enabled { 1 } else { 0 }
    ));
    out.push_str(&format!(
        "OC_NL_CHINESE={}\n",
        if cfg.triggers.chinese { 1 } else { 0 }
    ));
    out.push_str(&format!(
        "OC_NL_ENGLISH_MIN_WORDS={}\n",
        cfg.triggers.english_min_words
    ));
    let items: Vec<String> = cfg
        .triggers
        .ignore_prefixes
        .iter()
        .map(|p| sh_quote(p))
        .collect();
    out.push_str(&format!(
        "OC_NL_IGNORE_PREFIXES=({})\n",
        items.join(" ")
    ));
    out
}

fn cmd_config(args: &[String]) -> i32 {
    let flags = Flags::parse(args);
    let pos = &flags.positionals;
    let action = pos.first().map(|s| s.as_str()).unwrap_or("show");
    match action {
        "path" => {
            println!("{}", config::config_path().display());
            0
        }
        "show" => {
            let (cfg, _) = config::load_with_exists();
            match toml::to_string_pretty(&cfg) {
                Ok(t) => {
                    print!("{}", t);
                    0
                }
                Err(e) => {
                    eprintln!("序列化失败: {}", e);
                    1
                }
            }
        }
        "reset" => {
            let cfg = Config::default();
            if let Err(e) = config::save(&cfg) {
                eprintln!("{}", e);
                return 1;
            }
            println!("已恢复默认配置 → {}", config::config_path().display());
            0
        }
        "shell" => {
            let (cfg, _) = config::load_with_exists();
            print!("{}", shell_export(&cfg));
            0
        }
        "get" => {
            let key = match pos.get(1) {
                Some(k) => k,
                None => {
                    eprintln!("用法: oc-nl config get <key>");
                    return 1;
                }
            };
            let (cfg, _) = config::load_with_exists();
            match lookup(&cfg, key) {
                Ok(v) => {
                    println!("{}", v);
                    0
                }
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        "set" => {
            let key = match pos.get(1) {
                Some(k) => k,
                None => {
                    eprintln!("用法: oc-nl config set <key> <value>");
                    return 1;
                }
            };
            let value = pos.get(2).cloned().unwrap_or_default();
            let (mut cfg, _) = config::load_with_exists();
            match assign(&mut cfg, key, &value) {
                Ok(()) => match config::save(&cfg) {
                    Ok(()) => {
                        println!("已更新 {} = {}", key, value);
                        0
                    }
                    Err(e) => {
                        eprintln!("{}", e);
                        1
                    }
                },
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        other => {
            eprintln!("未知 config 子命令: {}", other);
            1
        }
    }
}

fn preview_for_log(input: &engine::QueryInput) -> String {
    if input.mode == "fix" {
        format!(
            "fix: {}{}",
            input.cmd.trim(),
            if input.note.trim().is_empty() {
                String::new()
            } else {
                format!(" （{}）", input.note.trim())
            }
        )
    } else {
        input.prompt.trim().to_string()
    }
}

fn cmd_query(args: &[String]) -> i32 {
    let flags = Flags::parse(args);
    let mode = flags.get("mode").unwrap_or("cmd").to_string();
    let cwd = flags
        .get("cwd")
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            std::env::current_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        });
    let input = engine::QueryInput {
        mode: mode.clone(),
        prompt: flags.get("prompt").unwrap_or("").to_string(),
        cmd: flags.get("cmd").unwrap_or("").to_string(),
        exit_code: flags.get("exit-code").unwrap_or("").to_string(),
        note: flags.get("note").unwrap_or("").to_string(),
        cwd,
    };
    let cfg = config::load();
    let result = engine::query_blocking(&cfg, &input, flags.get("model"));
    let entry = logs::make_entry(
        if mode == "fix" { "fix" } else { "cmd" },
        &result.model,
        result.latency_ms,
        result.ok,
        result.error.clone(),
        &preview_for_log(&input),
    );
    logs::append(&entry);
    if flags
        .get("format")
        .map(|f| f.eq_ignore_ascii_case("zsh"))
        .unwrap_or(false)
    {
        let one = |s: &str| s.replace(['\r', '\n'], " ");
        let cmd = one(result.command.as_deref().unwrap_or(""));
        let reason = one(result.reason.as_deref().unwrap_or(""));
        let err = one(result.error.as_deref().unwrap_or(""));
        println!("OCNL_QUERY_OK={}", if result.ok { 1 } else { 0 });
        println!("OCNL_CMD={}", sh_quote(&cmd));
        println!("OCNL_REASON={}", sh_quote(&reason));
        println!("OCNL_ERR={}", sh_quote(&err));
        println!("OCNL_MODEL={}", sh_quote(&result.model));
        println!("OCNL_LATENCY_MS={}", result.latency_ms);
        return if result.ok { 0 } else { 1 };
    }
    match serde_json::to_string(&result) {
        Ok(s) => println!("{}", s),
        Err(e) => {
            eprintln!("序列化结果失败: {}", e);
            return 1;
        }
    }
    if result.ok {
        0
    } else {
        1
    }
}

fn join_positionals(flags: &Flags) -> String {
    flags.positionals.join(" ").trim().to_string()
}

fn cmd_agent(args: &[String]) -> i32 {
    let flags = Flags::parse(args);
    let mode = flags.get("mode").unwrap_or("cmd").to_string();
    let note = flags.get("note").unwrap_or("").to_string();
    let mut request = flags
        .get("request")
        .map(|s| s.to_string())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| join_positionals(&flags));
    if request.trim().is_empty() && mode == "fix" {
        request = if note.trim().is_empty() {
            "修复上一条失败命令".to_string()
        } else {
            format!("修复上一条失败命令：{}", note.trim())
        };
    }
    if request.trim().is_empty() {
        eprintln!("用法: oc-nl agent <自然语言需求> [--mode cmd|fix] [--cwd DIR] [--session ID]");
        return 1;
    }
    let cwd = flags
        .get("cwd")
        .map(|s| s.to_string())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            std::env::current_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        });
    let max_steps = flags
        .get("max-steps")
        .and_then(|v| v.trim().parse::<usize>().ok())
        .or_else(|| {
            std::env::var("OC_NL_MAX_STEPS")
                .ok()
                .and_then(|v| v.trim().parse::<usize>().ok())
        })
        .unwrap_or(agent::DEFAULT_MAX_STEPS)
        .clamp(1, 20);
    let format = flags.get("format").unwrap_or("human").to_ascii_lowercase();
    let json_output = format == "json";
    let auto_approve = flags
        .get("yes")
        .map(|v| parse_bool(v).unwrap_or(true))
        .unwrap_or(false);
    let opts = agent::AgentOptions {
        prompt: request.clone(),
        mode: mode.clone(),
        cmd: flags.get("cmd").unwrap_or("").to_string(),
        exit_code: flags.get("exit-code").unwrap_or("").to_string(),
        note: note.clone(),
        cwd,
        last_cmd: flags.get("last-cmd").unwrap_or("").to_string(),
        last_exit: flags.get("last-exit").unwrap_or("").to_string(),
        session: flags.get("session").map(|s| s.to_string()),
        max_steps,
        auto_approve,
        cwd_file: flags.get("cwd-file").map(|s| s.to_string()),
        model: flags.get("model").map(|s| s.to_string()),
        stream: !json_output,
    };
    let outcome = agent::run_blocking(opts);
    if let Some(path) = flags.get("cwd-file") {
        let _ = std::fs::write(path, format!("{}\n", outcome.final_cwd.display()));
    }
    let entry = logs::make_entry(
        if mode == "fix" { "fix" } else { "agent" },
        &outcome.model,
        outcome.latency_ms,
        outcome.ok,
        outcome.error.clone().or_else(|| {
            if outcome.ok {
                None
            } else {
                outcome.message.clone()
            }
        }),
        &request,
    );
    logs::append(&entry);
    if json_output {
        match serde_json::to_string(&outcome) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("序列化结果失败: {}", e);
                return 1;
            }
        }
    }
    if outcome.ok {
        0
    } else {
        1
    }
}

fn cmd_models(args: &[String]) -> i32 {
    let flags = Flags::parse(args);
    let list = models::builtin_models();
    if flags.has("json") {
        match serde_json::to_string(&list) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        }
    } else {
        let ink = ui::Ink::stdout();
        let cfg = config::load();
        let width = ui::term_width();
        println!(
            "{}",
            ink.header("oc-nl models", &format!("{} 个内置免费模型", list.len()))
        );
        println!(
            "{}  {}  {}  {}",
            ink.muted(&ui::pad_right("ID", 28)),
            ink.muted(&ui::pad_right("名称", 26)),
            ink.muted(&ui::pad_left("上下文", 6)),
            ink.muted("状态 / 能力")
        );
        println!("{}", ink.rule(width.min(88)));
        for m in list {
            let is_primary = cfg.model.model == m.id;
            let is_fallback = !is_primary && cfg.model.fallback.iter().any(|f| f == &m.id);
            let id_col = ui::pad_right(&m.id, 28);
            let name_col = ui::pad_right(&m.name, 26);
            let ctx_col = ui::pad_left(&models::format_context(m.context), 6);
            let badge = if is_primary {
                format!("{} ", ink.ok_bold("[主]"))
            } else if is_fallback {
                format!("{} ", ink.info("[备]"))
            } else {
                String::new()
            };
            let caps = if m.capabilities.is_empty() {
                ink.muted("通用对话")
            } else {
                ink.muted(&m.capabilities.join(", "))
            };
            let id_styled = if is_primary {
                ink.bold(&id_col)
            } else {
                id_col
            };
            println!(
                "{}  {}  {}  {}{}",
                id_styled,
                name_col,
                ink.muted(&ctx_col),
                badge,
                caps
            );
        }
    }
    0
}

fn cmd_doctor() -> i32 {
    let ink = ui::Ink::stdout();
    let (cfg, exists) = config::load_with_exists();
    let bin = std::env::current_exe()
        .map(|p| ui::shorten_home(&p.display().to_string()))
        .unwrap_or_else(|_| "?".into());
    let zshrc_ok = config::zshrc_has_plugin();
    let plugin_file = config::home_dir()
        .join(".oh-my-zsh/custom/plugins/oc-nl/oc-nl.plugin.zsh");
    let plugin_ok = plugin_file.exists();
    let hist = logs::load(1000);
    let sessions_dir = config::state_dir().join("sessions");
    let session_count = std::fs::read_dir(&sessions_dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("json"))
                .count()
        })
        .unwrap_or(0);

    let kv = |label: &str, val: &str| {
        println!(
            "{} {}  {}",
            ink.muted(ink.g_rail()),
            ink.muted(&ui::pad_right(label, 10)),
            val
        );
    };
    let ok_tag = |msg: &str| format!("{} {}", ink.ok(ink.g_ok()), msg);
    let warn_tag = |msg: &str| format!("{} {}", ink.warn("!"), ink.warn(msg));

    println!("{}", ink.header("oc-nl doctor", &format!("v{}", APP_VERSION)));
    kv("二进制", &bin);
    kv(
        "配置文件",
        &format!(
            "{} {}",
            ui::shorten_home(&config::config_path().display().to_string()),
            if exists {
                ok_tag("已存在")
            } else {
                warn_tag("未创建")
            }
        ),
    );
    kv(
        "启用状态",
        &if cfg.enabled {
            ok_tag("开启")
        } else {
            warn_tag("关闭")
        },
    );
    kv("默认模型", &ink.bold(&cfg.model.model));
    kv(
        "备用模型",
        &ink.muted(&cfg.model.fallback.join(&format!(" {} ", ink.g_arrow()))),
    );
    kv("Base URL", &cfg.model.base_url);
    kv("超时", &format!("{}s", cfg.model.timeout_secs));
    kv(
        "zshrc 插件",
        &if zshrc_ok {
            ok_tag("已启用 (oc-nl)")
        } else {
            warn_tag("未检测到 oc-nl（可将 oc-nl 加入 plugins=()）")
        },
    );
    kv(
        "插件文件",
        &format!(
            "{} {}",
            ui::shorten_home(&plugin_file.display().to_string()),
            if plugin_ok {
                ok_tag("已安装")
            } else {
                warn_tag("未安装")
            }
        ),
    );
    kv(
        "请求日志",
        &format!(
            "{} {}",
            ui::shorten_home(&config::history_path().display().to_string()),
            ink.muted(&format!("({} 条)", hist.len()))
        ),
    );
    println!(
        "{} {}  {} {}",
        ink.muted(ink.g_bot()),
        ink.muted(&ui::pad_right("会话记忆", 10)),
        ui::shorten_home(&sessions_dir.display().to_string()),
        ink.muted(&format!("({} 个终端会话)", session_count))
    );
    0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&args);
    std::process::exit(code);
}

fn run(args: &[String]) -> i32 {
    if args.is_empty() {
        print!("{}", usage());
        return 0;
    }
    let cmd = args[0].as_str();
    let rest = &args[1..];
    match cmd {
        "help" | "--help" | "-h" => {
            print!("{}", usage());
            0
        }
        "version" | "--version" | "-v" | "-V" => {
            println!("oc-nl {}", APP_VERSION);
            0
        }
        "setup" | "init" | "oobe" => tui::run_setup(),
        "web" | "ui" => {
            let flags = Flags::parse(rest);
            let port = flags.get("port").and_then(|p| p.parse::<u16>().ok());
            let no_open = flags.has("no-open") || flags.get("open").map(|v| v == "false").unwrap_or(false);
            web::run(port, no_open)
        }
        "agent" | "run" | "agent-run" => cmd_agent(rest),
        "query" | "q" => cmd_query(rest),
        "ping" => {
            let flags = Flags::parse(rest);
            let cfg = config::load();
            let r = engine::ping_blocking(&cfg, flags.get("model"));
            match serde_json::to_string(&r) {
                Ok(s) => println!("{}", s),
                Err(e) => {
                    eprintln!("{}", e);
                    return 1;
                }
            }
            if r.ok {
                0
            } else {
                1
            }
        }
        "config" | "cfg" => cmd_config(rest),
        "models" => cmd_models(rest),
        "setup-status" => {
            if config::config_path().exists() {
                println!("configured");
                0
            } else {
                println!("not-configured");
                1
            }
        }
        "doctor" => cmd_doctor(),
        "trigger-check" => {
            let flags = Flags::parse(rest);
            let input = flags.get("input").unwrap_or("").to_string();
            let (cfg, _) = config::load_with_exists();
            let d = triggers::check(&input, &cfg.triggers);
            println!(
                "{}",
                serde_json::to_string(&d).unwrap_or_else(|_| json!({"intercept": false, "reason": ""}).to_string())
            );
            0
        }
        other => {
            eprintln!("未知命令: {}\n", other);
            print!("{}", usage());
            1
        }
    }
}
