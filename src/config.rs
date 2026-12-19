use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

fn default_base_url() -> String {
    "http://127.0.0.1:18899/v1".to_string()
}
fn default_api_key() -> String {
    String::new()
}
fn default_model() -> String {
    "deepseek-v4.1-flash-free".to_string()
}
fn default_fallback() -> Vec<String> {
    vec![
        "big-pickle".to_string(),
        "mimo-v2.6-flash-free".to_string(),
        "flint-v1.1-free".to_string(),
    ]
}
fn default_effort() -> String {
    String::new()
}
fn default_timeout() -> u64 {
    90
}
fn default_true() -> bool {
    true
}
fn default_english_min_words() -> u32 {
    3
}
fn default_ignore_prefixes() -> Vec<String> {
    vec![
        "#", "!", "\\", "sudo ", "export ", "local ", "typeset ", "alias ", "unalias ", "cd ",
        "source ", ". ", "eval ", "exec ",
    ]
    .into_iter()
    .map(|s| s.to_string())
    .collect()
}
fn default_theme() -> String {
    "paper".to_string()
}

pub fn default_cmd_system() -> String {
    concat!(
        "你是 Linux/Ubuntu zsh 命令生成器。不要调用任何工具，只输出一个 JSON 对象。\n",
        "当前目录: {cwd}\n",
        "用户需求: {request}\n",
        "要求:\n",
        "- command: 可直接执行的单行 zsh 命令（不要 markdown 代码块、反引号或解释）\n",
        "输出格式: {\"command\":\"...\"}"
    )
    .to_string()
}

pub fn default_fix_system() -> String {
    concat!(
        "你是 Linux/Ubuntu zsh 排错助手。不要调用任何工具，只输出一个 JSON 对象。\n",
        "当前目录: {cwd}\n",
        "上一条命令: {cmd}\n",
        "退出码: {exit_code}\n",
        "用户补充说明: {note}\n",
        "要求:\n",
        "- command: 修复后可直接执行的单行 zsh 命令（不要 markdown 代码块或反引号）\n",
        "- reason: 一句简短中文解释出错原因与改动点\n",
        "输出格式: {\"command\":\"...\",\"reason\":\"...\"}"
    )
    .to_string()
}

pub fn default_agent_system() -> String {
    concat!(
        "你是运行在用户 zsh 终端里的任务执行代理。你的职责是直接完成用户需求，而不是只给建议或只生成命令。\n",
        "当前目录: {cwd}\n",
        "用户需求: {request}\n",
        "上一条命令: {cmd}\n",
        "上一条退出码: {exit_code}\n",
        "补充说明: {note}\n",
        "\n",
        "工作方式:\n",
        "- 系统会按你的动作直接在当前终端执行 zsh 命令，并把真实输出反馈给你；你负责一步步完成任务。\n",
        "- 需要执行命令时只输出: {\"action\":\"run\",\"command\":\"单条可执行的 zsh 命令\",\"reason\":\"简短中文意图\"}\n",
        "- 任务完成时只输出: {\"action\":\"done\",\"message\":\"简短中文结果说明\",\"ok\":true}\n",
        "- 命令在非交互环境运行，stdin 为空。不要运行 vim/top/less 等交互式程序，不要启动常驻后台服务，不要执行需要人工输入的命令。\n",
        "- 每次只做必要的最小步骤：先用只读命令观察，再修改；需要自动确认时使用 -y/--yes 等非交互参数。\n",
        "- 命令失败时根据退出码与错误输出调整后重试，尽量在几步内完成；不要重复执行失败过的同一命令。\n",
        "- 删除文件、sudo、改系统配置等破坏性操作必须确实必要；用户可能会拒绝，拒绝后请换安全方案或结束。\n",
        "- 不要输出 Markdown 代码块、反引号或多余解释，只输出一个 JSON 对象。"
    )
    .to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ModelConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub fallback: Vec<String>,
    pub effort: String,
    pub timeout_secs: u64,
}

impl Default for ModelConfig {
    fn default() -> Self {
        Self {
            base_url: default_base_url(),
            api_key: default_api_key(),
            model: default_model(),
            fallback: default_fallback(),
            effort: default_effort(),
            timeout_secs: default_timeout(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TriggersConfig {
    pub chinese: bool,
    pub english_min_words: u32,
    pub ignore_prefixes: Vec<String>,
}

impl Default for TriggersConfig {
    fn default() -> Self {
        Self {
            chinese: true,
            english_min_words: default_english_min_words(),
            ignore_prefixes: default_ignore_prefixes(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PromptConfig {
    pub cmd_system: String,
    pub fix_system: String,
    #[serde(default = "default_agent_system")]
    pub agent_system: String,
}

impl Default for PromptConfig {
    fn default() -> Self {
        Self {
            cmd_system: default_cmd_system(),
            fix_system: default_fix_system(),
            agent_system: default_agent_system(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct UiConfig {
    pub web_port: u16,
    pub open_browser: bool,
    pub theme: String,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            web_port: 0,
            open_browser: true,
            theme: default_theme(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub enabled: bool,
    pub model: ModelConfig,
    pub triggers: TriggersConfig,
    pub prompt: PromptConfig,
    pub ui: UiConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            enabled: true,
            model: ModelConfig::default(),
            triggers: TriggersConfig::default(),
            prompt: PromptConfig::default(),
            ui: UiConfig::default(),
        }
    }
}

impl Config {
    /// Effective config for API calls: config file + environment overrides (never persisted).
    pub fn effective(&self) -> Config {
        let mut c = self.clone();
        if let Some(v) = env_any(&["OC_NL_MODEL", "AGY_NL_MODEL"]) {
            if !v.trim().is_empty() {
                c.model.model = v.trim().to_string();
            }
        }
        if let Some(v) = env_any(&["OC_NL_FALLBACK_MODELS"]) {
            let list: Vec<String> = v
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            c.model.fallback = list;
        }
        if let Some(v) = env_any(&["OC_NL_API_KEY", "AGY_NL_API_KEY"]) {
            if !v.trim().is_empty() {
                c.model.api_key = v.trim().to_string();
            }
        }
        if let Some(v) = env_any(&["OC_NL_BASE_URL"]) {
            if !v.trim().is_empty() {
                c.model.base_url = v.trim().to_string();
            }
        }
        if let Some(v) = env_any(&["OC_NL_EFFORT", "AGY_NL_EFFORT"]) {
            c.model.effort = v.trim().to_string();
        }
        if let Some(v) = env_any(&["OC_NL_TIMEOUT", "AGY_NL_TIMEOUT"]) {
            if let Some(secs) = parse_timeout(&v) {
                c.model.timeout_secs = secs;
            }
        }
        let explicit_base = env_any(&["OC_NL_BASE_URL"]).is_some();
        let explicit_key = env_any(&["OC_NL_API_KEY", "AGY_NL_API_KEY"]).is_some();
        let base_is_loopback = c.model.base_url.starts_with("http://127.0.0.1")
            || c.model.base_url.starts_with("http://localhost");
        let key_unset = c.model.api_key.trim().is_empty() || c.model.api_key.trim() == "public";
        if base_is_loopback && (key_unset && !explicit_key) {
            if let Some((ofm_url, ofm_key)) = detect_ofm_gateway() {
                if !explicit_base && c.model.base_url.trim_end_matches('/') == "http://127.0.0.1:18899/v1" {
                    c.model.base_url = ofm_url;
                }
                c.model.api_key = ofm_key;
            }
        }
        c
    }

    /// Ordered unique model chain: primary first, then fallback models.
    pub fn model_chain(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut push = |m: &str| {
            let m = m.trim();
            if !m.is_empty() && !out.iter().any(|x| x.as_str() == m) {
                out.push(m.to_string());
            }
        };
        push(&self.model.model);
        for m in &self.model.fallback {
            push(m);
        }
        out
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.model.model.trim().is_empty() {
            return Err("默认模型不能为空".to_string());
        }
        let base_url = self.model.base_url.trim();
        if base_url.is_empty() {
            return Err("Base URL 不能为空".to_string());
        }
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
            return Err("Base URL 需以 http:// 或 https:// 开头".to_string());
        }
        if self.model.timeout_secs < 3 || self.model.timeout_secs > 300 {
            return Err("超时时间需在 3–300 秒之间".to_string());
        }
        if self.triggers.english_min_words < 1 || self.triggers.english_min_words > 12 {
            return Err("英文最少词数需在 1–12 之间".to_string());
        }
        if self.prompt.cmd_system.trim().is_empty() || self.prompt.fix_system.trim().is_empty() {
            return Err("Prompt 模板不能为空".to_string());
        }
        Ok(())
    }
}

pub fn env_any(keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Ok(v) = std::env::var(k) {
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    None
}

/// Parse timeout like "90", "90s", "90.5s" into clamped seconds (3..=300).
fn parse_timeout(raw: &str) -> Option<u64> {
    let t = raw.trim().to_ascii_lowercase();
    let t = t.strip_suffix('s').unwrap_or(&t);
    let v: f64 = t.parse().ok()?;
    Some(v.round().clamp(3.0, 300.0) as u64)
}

pub fn config_path() -> PathBuf {
    if let Ok(p) = std::env::var("OC_NL_CONFIG") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    let base = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"));
    base.join("oc-nl").join("config.toml")
}

pub fn state_dir() -> PathBuf {
    let base = std::env::var("XDG_STATE_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local").join("state"));
    base.join("oc-nl")
}

pub fn history_path() -> PathBuf {
    state_dir().join("history.jsonl")
}

pub fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/root"))
}

pub fn zshrc_path() -> PathBuf {
    home_dir().join(".zshrc")
}

/// Load config from disk, falling back to defaults when missing or unparsable.
pub fn load() -> Config {
    load_with_exists().0
}

pub fn load_with_exists() -> (Config, bool) {
    let path = config_path();
    if !path.exists() {
        return (Config::default(), false);
    }
    match fs::read_to_string(&path) {
        Ok(text) => match toml::from_str::<Config>(&text) {
            Ok(mut cfg) => {
                // Fill empty collections/strings with defaults so a hand-edited partial file still works.
                let d = Config::default();
                if cfg.version == 0 {
                    cfg.version = d.version;
                }
                if cfg.model.effort.is_empty() {
                    cfg.model.effort = d.model.effort;
                }
                if cfg.model.timeout_secs == 0 {
                    cfg.model.timeout_secs = d.model.timeout_secs;
                }
                if cfg.prompt.cmd_system.trim().is_empty() {
                    cfg.prompt.cmd_system = d.prompt.cmd_system;
                }
                if cfg.prompt.fix_system.trim().is_empty() {
                    cfg.prompt.fix_system = d.prompt.fix_system;
                }
                if cfg.prompt.agent_system.trim().is_empty() {
                    cfg.prompt.agent_system = d.prompt.agent_system;
                }
                (cfg, true)
            }
            Err(_) => (Config::default(), true),
        },
        Err(_) => (Config::default(), true),
    }
}

pub fn save(cfg: &Config) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("无法创建配置目录 {}: {}", parent.display(), e))?;
    }
    let text = toml::to_string_pretty(cfg).map_err(|e| format!("序列化配置失败: {}", e))?;
    fs::write(&path, text).map_err(|e| format!("写入配置失败 {}: {}", path.display(), e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn zshrc_has_plugin() -> bool {
    fs::read_to_string(zshrc_path())
        .map(|s| {
            s.contains("opencode-nl")
                || s.lines().any(|l| {
                    let t = l.trim();
                    t == "oc-nl" || t.contains(" oc-nl") || t.starts_with("oc-nl")
                })
        })
        .unwrap_or(false)
}

pub fn ofm_settings_path() -> PathBuf {
    let dsh_home = std::env::var("DSH_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".dsh"));
    dsh_home.join("our-free-model").join("settings.json")
}

/// Auto-discover a running OFM (dsh-our-free-model) local OpenAI-compatible forward gateway.
/// Returns `Some((base_url, forward_key))` when `forward.enabled` is true and `forwardKey` is set.
pub fn detect_ofm_gateway() -> Option<(String, String)> {
    let text = fs::read_to_string(ofm_settings_path()).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let forward = v.get("forward")?;
    let enabled = forward.get("enabled").and_then(|b| b.as_bool()).unwrap_or(false);
    if !enabled {
        return None;
    }
    let key = v
        .get("forwardKey")
        .and_then(|s| s.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let host = forward
        .get("host")
        .and_then(|s| s.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("127.0.0.1");
    let port = forward
        .get("port")
        .and_then(|p| p.as_u64())
        .filter(|p| *p > 0 && *p <= 65535)
        .unwrap_or(18899);
    Some((format!("http://{}:{}/v1", host, port), key.to_string()))
}
