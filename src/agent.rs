//! Multi-step terminal agent: a natural-language request is executed directly in the
//! current terminal. The model plans actions as JSON; oc-nl runs each zsh command,
//! streams and captures output, feeds it back, and repeats until the task is done or
//! the step limit is hit. Per-terminal conversation memory lives under
//! `~/.local/state/oc-nl/sessions/<id>.json`.

use crate::config::{self, Config};
use crate::engine;
use crate::ui::{self, ColorLevel, Ink};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, is_raw_mode_enabled};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Once;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const DEFAULT_MAX_STEPS: usize = 8;
const MAX_CAPTURE_BYTES: usize = 64 * 1024;
const DEFAULT_CMD_TIMEOUT_SECS: u64 = 180;
const SESSION_KEEP_TURNS: usize = 30;
const SESSION_KEEP_FILES: usize = 80;
const SESSION_CONTEXT_CHARS: usize = 6000;

#[derive(Clone, Debug)]
pub struct AgentOptions {
    pub prompt: String,
    pub mode: String,
    pub cmd: String,
    pub exit_code: String,
    pub note: String,
    pub cwd: String,
    pub last_cmd: String,
    pub last_exit: String,
    pub session: Option<String>,
    pub max_steps: usize,
    pub auto_approve: bool,
    pub cwd_file: Option<String>,
    pub model: Option<String>,
    pub stream: bool,
}

impl Default for AgentOptions {
    fn default() -> Self {
        Self {
            prompt: String::new(),
            mode: "cmd".to_string(),
            cmd: String::new(),
            exit_code: String::new(),
            note: String::new(),
            cwd: String::new(),
            last_cmd: String::new(),
            last_exit: String::new(),
            session: None,
            max_steps: DEFAULT_MAX_STEPS,
            auto_approve: false,
            cwd_file: None,
            model: None,
            stream: true,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentOutcome {
    pub ok: bool,
    pub exit_code: i32,
    pub model: String,
    pub latency_ms: u64,
    pub error: Option<String>,
    pub message: Option<String>,
    pub steps: usize,
    pub final_cwd: PathBuf,
    #[serde(default)]
    pub commands: Vec<SessionCommand>,
}

// ---------- Session memory ----------

fn now_unix() -> i64 {
    chrono::Utc::now().timestamp()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionCommand {
    pub command: String,
    pub exit_code: i32,
    pub output: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default)]
    pub denied: bool,
    #[serde(default)]
    pub duration_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionTurn {
    pub ts: i64,
    pub mode: String,
    pub request: String,
    pub commands: Vec<SessionCommand>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    pub ok: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Session {
    pub id: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub cwd: String,
    pub turns: Vec<SessionTurn>,
}

impl Session {
    fn context_text(&self, max_chars: usize) -> String {
        let mut blocks: VecDeque<String> = VecDeque::new();
        let mut total = 0usize;
        for turn in self.turns.iter().rev() {
            let mut b = String::new();
            let tag = if turn.mode == "fix" { "fix" } else { "cmd" };
            b.push_str(&format!("### [{}] 用户: {}\n", tag, turn.request));
            for c in &turn.commands {
                b.push_str(&format!("- 命令: {}\n", c.command));
                if c.denied {
                    b.push_str("  结果: 用户未授权，未执行\n");
                } else {
                    b.push_str(&format!("  退出码: {}\n", c.exit_code));
                    b.push_str(&format!("  输出: {}\n", compact_output(&c.output, 700)));
                }
            }
            if let Some(m) = &turn.message {
                b.push_str(&format!("- 结论: {}\n", m));
            }
            if let Some(e) = &turn.error {
                b.push_str(&format!("- 错误: {}\n", e));
            }
            let bl = b.chars().count();
            if total + bl > max_chars && !blocks.is_empty() {
                break;
            }
            total += bl;
            blocks.push_front(b);
            if blocks.len() >= 6 {
                break;
            }
        }
        blocks.into_iter().collect::<Vec<_>>().join("\n")
    }
}

pub fn sanitize_session_id(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if ch == '.' || ch == ':' || ch == '/' || ch == ' ' {
            out.push('-');
        }
        if out.len() >= 64 {
            break;
        }
    }
    if out.is_empty() {
        "default".to_string()
    } else {
        out
    }
}

fn sessions_dir() -> PathBuf {
    config::state_dir().join("sessions")
}

fn session_path(id: &str) -> PathBuf {
    sessions_dir().join(format!("{}.json", sanitize_session_id(id)))
}

fn load_session(id: &str) -> Session {
    let path = session_path(id);
    let mut s = fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<Session>(&t).ok())
        .unwrap_or_default();
    if s.id.is_empty() {
        s.id = sanitize_session_id(id);
    }
    if s.created_at == 0 {
        s.created_at = now_unix();
    }
    s
}

fn trim_turns(session: &mut Session) {
    if session.turns.len() > SESSION_KEEP_TURNS {
        let drop = session.turns.len() - SESSION_KEEP_TURNS;
        session.turns.drain(0..drop);
    }
}

fn set_mode_600(path: &Path, dir: bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if dir { 0o700 } else { 0o600 };
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    {
        let _ = (path, dir);
    }
}

fn prune_sessions() {
    let dir = sessions_dir();
    let entries = match fs::read_dir(&dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for ent in entries.flatten() {
        let p = ent.path();
        if p.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(meta) = ent.metadata() {
            if let Ok(modified) = meta.modified() {
                files.push((modified, p));
            }
        }
    }
    if files.len() <= SESSION_KEEP_FILES {
        return;
    }
    files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, p) in files.into_iter().skip(SESSION_KEEP_FILES) {
        let _ = fs::remove_file(p);
    }
}

fn save_session(session: &Session) {
    let dir = sessions_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    set_mode_600(&dir, true);
    let path = session_path(&session.id);
    let text = match serde_json::to_string_pretty(session) {
        Ok(t) => t,
        Err(_) => return,
    };
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, text).is_err() {
        return;
    }
    set_mode_600(&tmp, false);
    if fs::rename(&tmp, &path).is_err() {
        let _ = fs::write(&path, "");
        let _ = fs::remove_file(&tmp);
        return;
    }
    set_mode_600(&path, false);
    prune_sessions();
}

// ---------- Text helpers ----------

fn compact_output(s: &str, max_chars: usize) -> String {
    let cleaned = engine::strip_ansi(s).replace('\r', "");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return "（无输出）".to_string();
    }
    truncate_mid(trimmed, max_chars).replace('\n', " ⏎ ")
}

fn truncate_mid(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let head = max / 2;
    let tail = max.saturating_sub(head + 1);
    let mut out: String = s.chars().take(head).collect();
    out.push_str(&format!("…（省略 {} 字符）…", n - head - tail));
    out.extend(s.chars().skip(n - tail));
    out
}

fn preview_raw(t: &str) -> String {
    let s = engine::strip_ansi(t);
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    one.chars().take(180).collect()
}

// ---------- Thinking spinner & raw-mode TTY guard ----------

const SPINNER_PALETTE_RGB: [(u8, u8, u8); 4] = [
    (220, 38, 38), // Crimson
    (217, 119, 6), // Amber
    (21, 128, 61), // Emerald
    (2, 132, 199), // Sky
];
const SPINNER_PALETTE_256: [u8; 4] = [160, 172, 28, 38];
const SPINNER_PALETTE_BASIC: [&str; 4] = ["31", "33", "32", "36"];
const SPINNER_MUTED_RGB: (u8, u8, u8) = (113, 113, 122);

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    let v = a as f32 + (b as f32 - a as f32) * t.clamp(0.0, 1.0);
    v.round().clamp(0.0, 255.0) as u8
}

fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    (lerp_u8(a.0, b.0, t), lerp_u8(a.1, b.1, t), lerp_u8(a.2, b.2, t))
}

fn paint_rgb(c: (u8, u8, u8), text: &str) -> String {
    format!("\x1b[38;2;{};{};{}m{}\x1b[0m", c.0, c.1, c.2, text)
}

fn paint_256(code: u8, text: &str) -> String {
    format!("\x1b[38;5;{}m{}\x1b[0m", code, text)
}

fn paint_basic(code: &str, text: &str) -> String {
    format!("\x1b[{}m{}\x1b[0m", code, text)
}

/// Render the single-cell sparkling star breathing animation (`· + * ◆ * +`)
/// with breathing brightness and per-cycle color/gradient shift.
fn render_spark(ink: Ink, idx: usize) -> String {
    const UNICODE_FRAMES: [&str; 6] = ["·", "+", "*", "◆", "*", "+"];
    const ASCII_FRAMES: [&str; 6] = [".", "+", "*", "#", "*", "+"];
    const BREATH: [f32; 6] = [0.35, 0.65, 0.90, 1.0, 0.85, 0.55];

    let step_in_cycle = idx % UNICODE_FRAMES.len();
    let cycle = idx / UNICODE_FRAMES.len();
    let frame = if ink.unicode {
        UNICODE_FRAMES[step_in_cycle]
    } else {
        ASCII_FRAMES[step_in_cycle]
    };

    match ink.level {
        ColorLevel::TrueColor => {
            let cur_rgb = SPINNER_PALETTE_RGB[cycle % SPINNER_PALETTE_RGB.len()];
            let next_rgb = SPINNER_PALETTE_RGB[(cycle + 1) % SPINNER_PALETTE_RGB.len()];
            let progress = step_in_cycle as f32 / UNICODE_FRAMES.len() as f32;
            let accent = lerp_rgb(cur_rgb, next_rgb, progress * 0.65);
            let tinted = lerp_rgb(SPINNER_MUTED_RGB, accent, BREATH[step_in_cycle]);
            if step_in_cycle == 3 {
                format!(
                    "\x1b[1;38;2;{};{};{}m{}\x1b[0m",
                    tinted.0, tinted.1, tinted.2, frame
                )
            } else {
                paint_rgb(tinted, frame)
            }
        }
        ColorLevel::Ansi256 => {
            let accent = SPINNER_PALETTE_256[cycle % SPINNER_PALETTE_256.len()];
            if step_in_cycle == 0 {
                ink.muted(frame)
            } else if step_in_cycle == 3 {
                format!("\x1b[1;38;5;{}m{}\x1b[0m", accent, frame)
            } else {
                paint_256(accent, frame)
            }
        }
        ColorLevel::Basic => {
            let accent = SPINNER_PALETTE_BASIC[cycle % SPINNER_PALETTE_BASIC.len()];
            if step_in_cycle == 0 {
                ink.muted(frame)
            } else if step_in_cycle == 3 {
                format!("\x1b[1;{}m{}\x1b[0m", accent, frame)
            } else {
                paint_basic(accent, frame)
            }
        }
        ColorLevel::None => frame.to_string(),
    }
}

/// Optional 4-cell ink-rail sliding bar (`OC_NL_SPINNER=bar`) with per-cycle color shift.
fn render_ink_bar(ink: Ink, idx: usize) -> String {
    const POSITIONS: [usize; 6] = [0, 1, 2, 3, 2, 1];
    let step_in_cycle = idx % POSITIONS.len();
    let cycle = idx / POSITIONS.len();
    let pos = POSITIONS[step_in_cycle];
    let hi_ch = if ink.unicode { "━" } else { "=" };
    let lo_ch = if ink.unicode { "─" } else { "-" };

    let mut out = String::new();
    match ink.level {
        ColorLevel::TrueColor => {
            let cur_rgb = SPINNER_PALETTE_RGB[cycle % SPINNER_PALETTE_RGB.len()];
            let next_rgb = SPINNER_PALETTE_RGB[(cycle + 1) % SPINNER_PALETTE_RGB.len()];
            let progress = step_in_cycle as f32 / POSITIONS.len() as f32;
            let accent = lerp_rgb(cur_rgb, next_rgb, progress * 0.65);
            let trail = lerp_rgb(SPINNER_MUTED_RGB, accent, 0.45);
            for i in 0..4 {
                if i == pos {
                    out.push_str(&paint_rgb(accent, hi_ch));
                } else if i.abs_diff(pos) == 1 {
                    out.push_str(&paint_rgb(trail, lo_ch));
                } else {
                    out.push_str(&paint_rgb(SPINNER_MUTED_RGB, lo_ch));
                }
            }
        }
        ColorLevel::Ansi256 => {
            let accent = SPINNER_PALETTE_256[cycle % SPINNER_PALETTE_256.len()];
            for i in 0..4 {
                if i == pos {
                    out.push_str(&paint_256(accent, hi_ch));
                } else {
                    out.push_str(&ink.muted(lo_ch));
                }
            }
        }
        ColorLevel::Basic => {
            let accent = SPINNER_PALETTE_BASIC[cycle % SPINNER_PALETTE_BASIC.len()];
            for i in 0..4 {
                if i == pos {
                    out.push_str(&paint_basic(accent, hi_ch));
                } else {
                    out.push_str(&ink.muted(lo_ch));
                }
            }
        }
        ColorLevel::None => {
            for i in 0..4 {
                out.push_str(if i == pos { hi_ch } else { lo_ch });
            }
        }
    }
    out
}

/// Subtle text shimmer tinted by the current cycle color on TrueColor terminals.
fn render_shimmer_label(ink: Ink, label: &str, idx: usize) -> String {
    if ink.level != ColorLevel::TrueColor {
        return ink.muted(label);
    }
    let cycle = idx / 6;
    let accent = SPINNER_PALETTE_RGB[cycle % SPINNER_PALETTE_RGB.len()];
    let highlight = lerp_rgb(SPINNER_MUTED_RGB, accent, 0.72);
    let chars: Vec<char> = label.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    let span = chars.len() + 6;
    let wave = idx % span;
    let mut out = String::with_capacity(label.len() * 16);
    for (i, ch) in chars.iter().enumerate() {
        let dist = i.abs_diff(wave);
        let c = match dist {
            0 => highlight,
            1 => lerp_rgb(SPINNER_MUTED_RGB, highlight, 0.55),
            2 => lerp_rgb(SPINNER_MUTED_RGB, highlight, 0.25),
            _ => SPINNER_MUTED_RGB,
        };
        let mut buf = [0u8; 4];
        out.push_str(&paint_rgb(c, ch.encode_utf8(&mut buf)));
    }
    out
}

struct Spinner {
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
    active: bool,
}

impl Spinner {
    fn start(ink: Ink, step: usize, max_steps: usize, enabled: bool) -> Self {
        let active = enabled && io::stderr().is_terminal();
        if !active {
            return Self {
                stop: Arc::new(AtomicBool::new(true)),
                handle: None,
                active: false,
            };
        }
        let style = std::env::var("OC_NL_SPINNER")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let handle = thread::spawn(move || {
            let started = Instant::now();
            let mut idx = 0usize;
            for _ in 0..3 {
                if stop_flag.load(Ordering::Relaxed) {
                    return;
                }
                thread::sleep(Duration::from_millis(40));
            }
            while !stop_flag.load(Ordering::Relaxed) {
                let elapsed_ms = started.elapsed().as_millis() as u64;
                let elapsed = ui::format_duration(elapsed_ms);
                let phase = if elapsed_ms < 4_000 {
                    "思考中…"
                } else if elapsed_ms < 12_000 {
                    "正在规划步骤…"
                } else {
                    "等待模型响应…"
                };
                let label = format!("{} 步骤 {}/{}", phase, step, max_steps);
                let glyph = match style.as_str() {
                    "bar" => render_ink_bar(ink, idx),
                    "wave" => {
                        const FRAMES: &[&str] = &["▁▃▅▃", "▃▅▇▅", "▅▇▅▃", "▃▅▃▁"];
                        let f = if ink.unicode { FRAMES[idx % FRAMES.len()] } else { "==--" };
                        ink.info(f)
                    }
                    "dots" => {
                        const FRAMES: &[&str] = &[".  ", ".. ", "..."];
                        ink.info(FRAMES[idx % FRAMES.len()])
                    }
                    _ => render_spark(ink, idx),
                };
                let styled_label = render_shimmer_label(ink, &label, idx);
                let line = format!(
                    "\r\x1b[2K{} {} {} {}",
                    glyph,
                    styled_label,
                    ink.muted(ink.g_dot()),
                    ink.muted(&elapsed)
                );
                let mut err = io::stderr().lock();
                let _ = err.write_all(line.as_bytes());
                let _ = err.flush();
                drop(err);
                idx = idx.wrapping_add(1);
                thread::sleep(Duration::from_millis(130));
            }
        });
        Self {
            stop,
            handle: Some(handle),
            active: true,
        }
    }

    fn finish(mut self) {
        self.cleanup();
    }

    fn cleanup(&mut self) {
        if !self.active {
            return;
        }
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        let mut err = io::stderr().lock();
        let _ = err.write_all(b"\r\x1b[2K");
        let _ = err.flush();
        self.active = false;
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        self.cleanup();
    }
}

static PANIC_HOOK_INIT: Once = Once::new();

struct RawModeGuard {
    active: bool,
}

impl RawModeGuard {
    fn enter() -> io::Result<Self> {
        PANIC_HOOK_INIT.call_once(|| {
            let default_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                let _ = disable_raw_mode();
                let _ = io::stderr().write_all(b"\r\n");
                default_hook(info);
            }));
        });
        let already = is_raw_mode_enabled().unwrap_or(false);
        if !already {
            enable_raw_mode()?;
        }
        Ok(Self { active: !already })
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = disable_raw_mode();
            self.active = false;
        }
    }
}

// ---------- Safety ----------

fn add_reason(r: &mut Vec<&'static str>, cond: bool, label: &'static str) {
    if cond && !r.contains(&label) {
        r.push(label);
    }
}

pub fn danger_reasons(cmd: &str) -> Vec<&'static str> {
    let c = cmd.to_ascii_lowercase();
    let padded = format!(" {} ", c.split_whitespace().collect::<Vec<_>>().join(" "));
    let mut r: Vec<&'static str> = Vec::new();
    add_reason(
        &mut r,
        padded.contains(" sudo ")
            || padded.starts_with("sudo ")
            || c.contains("&&sudo ")
            || c.contains("&& sudo ")
            || c.contains("; sudo ")
            || c.contains(";sudo ")
            || c.contains("| sudo "),
        "使用 sudo 提权",
    );
    add_reason(
        &mut r,
        padded.contains(" rm ") || padded.starts_with("rm "),
        "删除文件 (rm)",
    );
    add_reason(
        &mut r,
        c.contains("mkfs")
            || c.contains("wipefs")
            || c.contains("fdisk")
            || c.contains("parted")
            || c.contains("mkswap")
            || padded.contains(" dd ")
            || padded.starts_with("dd ")
            || c.contains("shred "),
        "磁盘/分区操作",
    );
    add_reason(
        &mut r,
        c.contains("shutdown") || c.contains("reboot") || c.contains("poweroff") || c.contains("halt"),
        "关机/重启",
    );
    add_reason(&mut r, c.contains("chmod -r") || c.contains("chmod 777"), "危险权限修改");
    add_reason(&mut r, c.contains("chown -r"), "递归修改属主");
    add_reason(
        &mut r,
        c.contains("git reset --hard")
            || c.contains("git clean -f")
            || c.contains("git push --force")
            || c.contains("git push -f"),
        "Git 破坏性操作",
    );
    add_reason(
        &mut r,
        c.contains("kill -9") || c.contains("pkill") || c.contains("killall"),
        "强制结束进程",
    );
    add_reason(&mut r, c.contains("systemctl "), "系统服务操作");
    add_reason(&mut r, c.contains("iptables") || c.contains("ufw ") || c.contains("nft "), "防火墙规则");
    add_reason(&mut r, c.contains("userdel") || c.contains("passwd") || c.contains("visudo"), "用户/权限管理");
    add_reason(&mut r, c.contains("crontab -r"), "删除计划任务");
    add_reason(&mut r, c.contains(":(){") || c.contains("fork bomb"), "Fork 炸弹");
    add_reason(
        &mut r,
        c.contains("| sh")
            || c.contains("|sh")
            || c.contains("| bash")
            || c.contains("|bash")
            || c.contains("| zsh")
            || c.contains("|zsh"),
        "管道执行下载内容",
    );
    add_reason(
        &mut r,
        c.contains("> /etc/")
            || c.contains(">/etc/")
            || c.contains("tee /etc/")
            || c.contains("> /dev/sd")
            || c.contains(">/dev/sd")
            || c.contains("of=/dev/sd"),
        "写入系统关键路径",
    );
    add_reason(
        &mut r,
        c.contains("docker system prune") || c.contains("docker volume rm") || c.contains("docker rm -f"),
        "Docker 资源删除",
    );
    add_reason(&mut r, c.contains("kubectl delete") || c.contains("terraform destroy"), "集群/基础设施删除");
    add_reason(
        &mut r,
        c.contains("npm publish") || c.contains("cargo publish") || c.contains("gh release delete"),
        "发布/删除版本",
    );
    add_reason(&mut r, c.contains("base64 -d | sh") || c.contains("eval \"$(curl") || c.contains("eval $(curl"), "下载即执行");
    r
}

enum Confirm {
    Once,
    Always,
    Deny,
}

fn parse_confirm(line: &str) -> Confirm {
    match line.trim().to_ascii_lowercase().as_str() {
        "y" | "yes" | "是" | "好" | "执行" => Confirm::Once,
        "a" | "all" | "always" | "全部" | "都行" => Confirm::Always,
        _ => Confirm::Deny,
    }
}

fn confirm_on_tty(prompt: &str, ink: &Ink) -> Confirm {
    if io::stdin().is_terminal() && io::stderr().is_terminal() {
        {
            let mut err = io::stderr().lock();
            let _ = write!(err, "{}", prompt);
            let _ = err.flush();
        }
        if let Ok(_guard) = RawModeGuard::enter() {
            let decision = loop {
                match event::read() {
                    Ok(Event::Key(key)) => {
                        if key.kind != KeyEventKind::Press {
                            continue;
                        }
                        match key.code {
                            KeyCode::Char('y' | 'Y') => break Confirm::Once,
                            KeyCode::Char('a' | 'A') => break Confirm::Always,
                            KeyCode::Char('n' | 'N') | KeyCode::Esc | KeyCode::Enter => {
                                break Confirm::Deny;
                            }
                            KeyCode::Char('c' | 'C' | 'd' | 'D')
                                if key.modifiers.contains(KeyModifiers::CONTROL) =>
                            {
                                break Confirm::Deny;
                            }
                            _ => {}
                        }
                    }
                    Ok(_) => continue,
                    Err(_) => break Confirm::Deny,
                }
            };
            drop(_guard);
            let receipt = match decision {
                Confirm::Once => ink.ok("执行一次"),
                Confirm::Always => ink.warn("本次任务全放行"),
                Confirm::Deny => ink.muted("已拒绝"),
            };
            eprintln!("{}", receipt);
            return decision;
        }
    }

    #[cfg(unix)]
    {
        use std::fs::OpenOptions;
        if let Ok(file) = OpenOptions::new().read(true).write(true).open("/dev/tty") {
            let mut writer = match file.try_clone() {
                Ok(f) => f,
                Err(_) => return Confirm::Deny,
            };
            let _ = write!(writer, "{}", prompt);
            let _ = writer.flush();
            let mut reader = BufReader::new(file);
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() || line.is_empty() {
                return Confirm::Deny;
            }
            return parse_confirm(&line);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (prompt, ink);
    }
    Confirm::Deny
}

// ---------- Command execution ----------

struct ExecResult {
    exit_code: i32,
    output: String,
    cwd: Option<PathBuf>,
    timed_out: bool,
    needs_newline: bool,
}

fn stream_pipe<R: Read + Send + 'static>(
    mut r: R,
    mut out: Box<dyn Write + Send>,
    buf: Arc<Mutex<Vec<u8>>>,
    cap: usize,
    last_byte: Arc<AtomicU8>,
) {
    let mut chunk = [0u8; 4096];
    loop {
        match r.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                last_byte.store(chunk[n - 1], Ordering::Relaxed);
                let _ = out.write_all(&chunk[..n]);
                let _ = out.flush();
                if let Ok(mut b) = buf.lock() {
                    if b.len() < cap {
                        let room = cap - b.len();
                        let take = n.min(room);
                        b.extend_from_slice(&chunk[..take]);
                    }
                }
            }
            Err(_) => break,
        }
    }
}

fn cmd_timeout_secs() -> u64 {
    std::env::var("OC_NL_CMD_TIMEOUT")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|v| v.clamp(1, 3600))
        .unwrap_or(DEFAULT_CMD_TIMEOUT_SECS)
}

static PROBE_COUNTER: AtomicU64 = AtomicU64::new(0);

fn execute_command(command: &str, cwd: &Path, stream: bool) -> ExecResult {
    let timeout_secs = cmd_timeout_secs();
    let tmp_dir = config::state_dir().join("tmp");
    let _ = fs::create_dir_all(&tmp_dir);
    set_mode_600(&tmp_dir, true);
    let probe = tmp_dir.join(format!(
        "cwd-{}-{}-{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
        PROBE_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let script = "eval \"$1\"\n__ocnl_rc=$?\npwd > \"$2\" 2>/dev/null\nexit $__ocnl_rc";
    let script = script.to_string();
    let spawn_with = |prog: &str| -> io::Result<std::process::Child> {
        let mut cmd = Command::new(prog);
        cmd.arg("-c")
            .arg(&script)
            .arg("oc-nl-agent")
            .arg(command)
            .arg(&probe)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("OC_NL_AGENT", "1");
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        cmd.spawn()
    };
    let mut child = match spawn_with("zsh") {
        Ok(c) => c,
        Err(e) if e.kind() == io::ErrorKind::NotFound => match spawn_with("sh") {
            Ok(c) => c,
            Err(e2) => {
                return ExecResult {
                    exit_code: 127,
                    output: format!("无法启动 shell: {}", e2),
                    cwd: None,
                    timed_out: false,
                    needs_newline: false,
                }
            }
        },
        Err(e) => {
            return ExecResult {
                exit_code: 127,
                output: format!("无法启动 zsh: {}", e),
                cwd: None,
                timed_out: false,
                needs_newline: false,
            }
        }
    };

    #[cfg(unix)]
    let group_id = child.id() as i32;

    let out_buf = Arc::new(Mutex::new(Vec::new()));
    let err_buf = Arc::new(Mutex::new(Vec::new()));
    let last_byte = Arc::new(AtomicU8::new(0));
    let t_out = child.stdout.take().map(|p| {
        let b = out_buf.clone();
        let lb = last_byte.clone();
        let sink: Box<dyn Write + Send> = if stream {
            Box::new(io::stdout())
        } else {
            Box::new(io::sink())
        };
        thread::spawn(move || stream_pipe(p, sink, b, MAX_CAPTURE_BYTES, lb))
    });
    let t_err = child.stderr.take().map(|p| {
        let b = err_buf.clone();
        let lb = last_byte.clone();
        let sink: Box<dyn Write + Send> = if stream {
            Box::new(io::stderr())
        } else {
            Box::new(io::sink())
        };
        thread::spawn(move || stream_pipe(p, sink, b, MAX_CAPTURE_BYTES, lb))
    });

    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if started.elapsed() >= Duration::from_secs(timeout_secs) {
                    timed_out = true;
                    #[cfg(unix)]
                    unsafe {
                        // The command runs in its own process group (pgid == child pid);
                        // kill the whole group so grandchildren cannot hold pipes open.
                        libc::kill(-(child.id() as i32), libc::SIGKILL);
                    }
                    let _ = child.kill();
                    break child.wait().ok();
                }
                thread::sleep(Duration::from_millis(40));
            }
            Err(_) => {
                #[cfg(unix)]
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                let _ = child.kill();
                break child.wait().ok();
            }
        }
    };
    // Let the output readers drain what the command wrote. If the shell exited
    // but a background descendant still holds stdout/stderr open, stop waiting
    // after a short grace period and kill the whole process group; otherwise a
    // simple `cmd &` would hang the agent forever.
    let readers_done = |out: &Option<thread::JoinHandle<()>>,
                        err: &Option<thread::JoinHandle<()>>| {
        out.as_ref().map_or(true, |t| t.is_finished())
            && err.as_ref().map_or(true, |t| t.is_finished())
    };
    let grace = Instant::now() + Duration::from_millis(400);
    while !readers_done(&t_out, &t_err) && Instant::now() < grace {
        thread::sleep(Duration::from_millis(10));
    }
    #[cfg(unix)]
    unsafe {
        // Clean up any leftover background descendants in the command's
        // process group even if the shell itself already exited successfully.
        libc::kill(-group_id, libc::SIGKILL);
    }
    if let Some(t) = t_out {
        let _ = t.join();
    }
    if let Some(t) = t_err {
        let _ = t.join();
    }

    let new_cwd = fs::read_to_string(&probe)
        .ok()
        .map(|s| PathBuf::from(s.trim()))
        .filter(|p| p.is_dir());
    let _ = fs::remove_file(&probe);

    let stdout_s = out_buf
        .lock()
        .map(|b| String::from_utf8_lossy(&b).to_string())
        .unwrap_or_default();
    let stderr_s = err_buf
        .lock()
        .map(|b| String::from_utf8_lossy(&b).to_string())
        .unwrap_or_default();
    let mut combined = stdout_s;
    if !stderr_s.trim().is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str("[stderr]\n");
        combined.push_str(&stderr_s);
    }
    if timed_out {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str(&format!("[命令超时，已终止（{}s）]", timeout_secs));
    }
    let exit_code = if timed_out {
        124
    } else {
        status.and_then(|s| s.code()).unwrap_or(-1)
    };
    let lb = last_byte.load(Ordering::Relaxed);
    let needs_newline = lb != 0 && lb != b'\n';
    ExecResult {
        exit_code,
        output: combined,
        cwd: new_cwd,
        timed_out,
        needs_newline,
    }
}

// ---------- Agent orchestration ----------

#[derive(Debug)]
enum AgentAction {
    Run {
        command: String,
        reason: Option<String>,
    },
    Done {
        message: String,
        ok: bool,
    },
}

fn parse_agent_action(raw: &str) -> Result<AgentAction, String> {
    let value = engine::extract_json_object(raw)
        .ok_or_else(|| "模型未返回 JSON 对象".to_string())?;
    let action = value
        .get("action")
        .or_else(|| value.get("type"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let command = value
        .get("command")
        .or_else(|| value.get("cmd"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let reason = value
        .get("reason")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if action == "done" || action == "finish" || action == "complete" || action == "final" {
        let message = value
            .get("message")
            .or_else(|| value.get("summary"))
            .or_else(|| value.get("text"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "任务完成".to_string());
        let ok = value.get("ok").and_then(|v| v.as_bool()).unwrap_or(true);
        return Ok(AgentAction::Done { message, ok });
    }

    if action == "run" || action == "execute" || action == "shell" || action == "command" {
        if command.is_empty() {
            return Err("run 动作缺少 command".to_string());
        }
        if command.contains('\0') {
            return Err("命令包含非法 NUL 字符".to_string());
        }
        return Ok(AgentAction::Run { command, reason });
    }

    // Tolerate an omitted `action` when the intent is unambiguous.
    if action.is_empty() {
        if !command.is_empty() {
            if command.contains('\0') {
                return Err("命令包含非法 NUL 字符".to_string());
            }
            return Ok(AgentAction::Run { command, reason });
        }
        if value.get("message").is_some() || value.get("done").is_some() {
            let message = value
                .get("message")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "任务完成".to_string());
            let ok = value
                .get("ok")
                .or_else(|| value.get("done"))
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            return Ok(AgentAction::Done { message, ok });
        }
    }

    Err(format!("无法识别的动作类型: {}", if action.is_empty() { "（空）" } else { action.as_str() }))
}

fn resolve_session_id(arg: &Option<String>) -> String {
    if let Some(s) = arg {
        if !s.trim().is_empty() {
            return sanitize_session_id(s.trim());
        }
    }
    if let Ok(s) = std::env::var("OC_NL_SESSION_ID") {
        if !s.trim().is_empty() {
            return sanitize_session_id(s.trim());
        }
    }
    #[cfg(unix)]
    {
        let ppid = unsafe { libc::getppid() };
        if ppid > 1 {
            return sanitize_session_id(&format!("term-{}", ppid));
        }
    }
    "default".to_string()
}

fn build_agent_prompt(
    cfg: &Config,
    opts: &AgentOptions,
    cwd: &Path,
    session: &Session,
    transcript: &[String],
) -> String {
    let input = engine::QueryInput {
        mode: opts.mode.clone(),
        prompt: opts.prompt.clone(),
        cmd: opts.cmd.clone(),
        exit_code: opts.exit_code.clone(),
        note: opts.note.clone(),
        cwd: cwd.display().to_string(),
    };
    let base = engine::render_template(&cfg.prompt.agent_system, &input);
    let mut p = String::new();
    p.push_str(&base);
    p.push_str("\n\n---\n【终端会话上下文】\n");
    p.push_str(&format!("会话 ID: {}\n", session.id));
    p.push_str(&format!("当前工作目录: {}\n", cwd.display()));
    if opts.last_cmd.trim().is_empty() {
        p.push_str("用户上一条终端命令: （暂无）\n");
    } else {
        p.push_str(&format!("用户上一条终端命令: {}\n", opts.last_cmd.trim()));
    }
    if opts.last_exit.trim().is_empty() {
        p.push_str("上一条终端命令退出码: （未知）\n");
    } else {
        p.push_str(&format!("上一条终端命令退出码: {}\n", opts.last_exit.trim()));
    }
    p.push_str(&format!("本次模式: {}\n", if opts.mode == "fix" { "fix（排错并修复）" } else { "cmd（直接完成需求）" }));
    if !opts.note.trim().is_empty() {
        p.push_str(&format!("补充说明: {}\n", opts.note.trim()));
    }
    let history = session.context_text(SESSION_CONTEXT_CHARS);
    p.push_str("\n同一终端最近的对话与执行记忆（按时间顺序，较早在前）:\n");
    if history.trim().is_empty() {
        p.push_str("（这是该终端会话中的第一条自然语言任务）\n");
    } else {
        p.push_str(&history);
        p.push('\n');
    }
    if transcript.is_empty() {
        p.push_str("\n本次任务尚未执行任何动作。\n");
    } else {
        p.push_str("\n本次任务已执行的步骤与真实结果:\n");
        for item in transcript {
            p.push_str(item);
            p.push_str("\n\n");
        }
    }
    p.push_str(
        "请根据以上真实上下文决定下一步，只输出一个 JSON 对象：\n\
         {\"action\":\"run\",\"command\":\"单条可直接执行的 zsh 命令\",\"reason\":\"简短中文意图\"}\n\
         或 {\"action\":\"done\",\"message\":\"简短中文结果\",\"ok\":true}",
    );
    p
}

fn truncate_for_store(text: &str, max_chars: usize) -> String {
    let cleaned = engine::strip_ansi(text).replace('\r', "");
    truncate_mid(cleaned.trim(), max_chars)
}

fn confirm_danger(
    ink: &Ink,
    command: &str,
    reasons: &[&'static str],
    auto_approve: &mut bool,
    stream: bool,
) -> Confirm {
    if *auto_approve {
        if stream {
            eprintln!(
                "{} {} {}",
                ink.muted(ink.g_rail()),
                ink.warn(ink.g_warn()),
                ink.muted(&format!("已按 --yes 授权高风险命令: {}", command))
            );
        }
        return Confirm::Once;
    }
    let tty_ink = Ink::tty();
    let width = ui::term_width();
    let title = format!("{} 高风险命令需要确认", tty_ink.g_warn());
    let rule_len = width.saturating_sub(ui::display_width(&title) + 5).max(4);
    let mut prompt = String::new();
    prompt.push_str(&format!(
        "\n{} {} {}\n",
        tty_ink.warn(tty_ink.g_top()),
        tty_ink.warn_bold(&title),
        tty_ink.muted(&tty_ink.g_rule().repeat(rule_len))
    ));
    let cmd_lines = ui::wrap_width(command, width.saturating_sub(6));
    for (i, line) in cmd_lines.iter().enumerate() {
        let prefix = if i == 0 { "$ " } else { "  " };
        prompt.push_str(&format!(
            "{} {}{}\n",
            tty_ink.warn(tty_ink.g_rail()),
            tty_ink.muted(prefix),
            tty_ink.bold(line)
        ));
    }
    prompt.push_str(&format!(
        "{} {}\n",
        tty_ink.warn(tty_ink.g_rail()),
        tty_ink.muted("风险原因:")
    ));
    for r in reasons {
        prompt.push_str(&format!(
            "{}   {} {}\n",
            tty_ink.warn(tty_ink.g_rail()),
            tty_ink.warn(tty_ink.g_bullet()),
            r
        ));
    }
    prompt.push_str(&format!(
        "{} {} 执行一次 {} {} 本次全放行 {} {} 拒绝: ",
        tty_ink.warn(tty_ink.g_bot()),
        tty_ink.ok_bold("[y]"),
        tty_ink.muted(tty_ink.g_dot()),
        tty_ink.warn_bold("[a]"),
        tty_ink.muted(tty_ink.g_dot()),
        tty_ink.bold("[N]")
    ));
    let decision = confirm_on_tty(&prompt, &tty_ink);
    if matches!(decision, Confirm::Always) {
        *auto_approve = true;
    }
    decision
}

pub async fn run_agent(opts: AgentOptions) -> AgentOutcome {
    let started = Instant::now();
    let ink = Ink::stderr();
    let cfg = config::load();
    let max_steps = if opts.max_steps == 0 {
        DEFAULT_MAX_STEPS
    } else {
        opts.max_steps.clamp(1, 20)
    };
    let session_id = resolve_session_id(&opts.session);
    let mut session = load_session(&session_id);
    session.id = session_id.clone();

    let init_cwd = if opts.cwd.trim().is_empty() {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"))
    } else {
        PathBuf::from(opts.cwd.trim())
    };
    let mut working_cwd = if init_cwd.is_dir() {
        init_cwd
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"))
    };

    let mut auto_approve = opts.auto_approve;
    let mut model = String::new();
    let mut message: Option<String> = None;
    let mut error: Option<String> = None;
    let mut ok = false;
    let mut done = false;
    let mut steps_used = 0usize;
    let mut commands: Vec<SessionCommand> = Vec::new();
    let mut transcript: Vec<String> = Vec::new();

    for step in 1..=max_steps {
        steps_used = step;
        let prompt = build_agent_prompt(&cfg, &opts, &working_cwd, &session, &transcript);
        let spinner = Spinner::start(ink, step, max_steps, opts.stream);
        let generated = engine::generate_text(&cfg, &prompt, opts.model.as_deref(), 1536).await;
        spinner.finish();
        if !generated.model.is_empty() {
            model = generated.model.clone();
        }
        if !generated.ok {
            let err = generated
                .error
                .clone()
                .unwrap_or_else(|| "模型调用失败".to_string());
            error = Some(err);
            break;
        }
        let raw = generated.text.unwrap_or_default();
        match parse_agent_action(&raw) {
            Ok(AgentAction::Done {
                message: msg,
                ok: done_ok,
            }) => {
                ok = done_ok;
                message = Some(if msg.trim().is_empty() {
                    "任务完成".to_string()
                } else {
                    msg.trim().to_string()
                });
                if !ok && error.is_none() {
                    error = Some(message.clone().unwrap_or_else(|| "任务未完成".to_string()));
                }
                done = true;
                break;
            }
            Ok(AgentAction::Run { command, reason }) => {
                if opts.stream {
                    let width = ui::term_width();
                    let step_title = format!("步骤 {}/{}", step, max_steps);
                    let model_tag = if model.is_empty() {
                        String::new()
                    } else {
                        format!(" {} {}", ink.g_dot(), model)
                    };
                    let header_plain_w = 5 + ui::display_width(&step_title) + ui::display_width(&model_tag);
                    let rule_len = width.saturating_sub(header_plain_w + 1).max(3);
                    eprintln!(
                        "\n{} {} {}{} {}",
                        ink.muted(ink.g_top()),
                        ink.info(ink.g_step()),
                        ink.bold(&step_title),
                        ink.muted(&model_tag),
                        ink.muted(&ink.g_rule().repeat(rule_len))
                    );
                    if let Some(r) = &reason {
                        let r_lines = ui::wrap_width(r, width.saturating_sub(9));
                        for (i, line) in r_lines.iter().enumerate() {
                            if i == 0 {
                                eprintln!(
                                    "{} {}  {}",
                                    ink.muted(ink.g_rail()),
                                    ink.muted("意图"),
                                    line
                                );
                            } else {
                                eprintln!("{}       {}", ink.muted(ink.g_rail()), line);
                            }
                        }
                    }
                    let c_lines = ui::wrap_width(&command, width.saturating_sub(9));
                    for (i, line) in c_lines.iter().enumerate() {
                        if i == 0 {
                            eprintln!(
                                "{} {}  {}",
                                ink.muted(ink.g_rail()),
                                ink.muted("命令"),
                                ink.bold(line)
                            );
                        } else {
                            eprintln!("{}       {}", ink.muted(ink.g_rail()), ink.bold(line));
                        }
                    }
                }
                let reasons = danger_reasons(&command);
                let mut approved = true;
                if !reasons.is_empty() {
                    match confirm_danger(&ink, &command, &reasons, &mut auto_approve, opts.stream) {
                        Confirm::Once | Confirm::Always => approved = true,
                        Confirm::Deny => approved = false,
                    }
                }
                if !approved {
                    if opts.stream {
                        eprintln!(
                            "{} {} {}",
                            ink.muted(ink.g_bot()),
                            ink.warn("!"),
                            ink.muted("已跳过（未获授权）")
                        );
                    }
                    let record = SessionCommand {
                        command: command.clone(),
                        exit_code: 126,
                        output: "用户拒绝执行，未运行".to_string(),
                        reason: reason.clone(),
                        denied: true,
                        duration_ms: 0,
                    };
                    transcript.push(format!(
                        "第 {} 步 · run（用户拒绝）\n命令: {}\n结果: 用户拒绝执行，命令未运行。",
                        step, command
                    ));
                    commands.push(record);
                    continue;
                }

                if opts.stream {
                    let width = ui::term_width();
                    eprintln!(
                        "{}{}",
                        ink.muted(ink.g_mid()),
                        ink.muted(&ink.g_rule().repeat(width.saturating_sub(2).max(8)))
                    );
                }
                let cmd_started = Instant::now();
                let exec = execute_command(&command, &working_cwd, opts.stream);
                let duration_ms = cmd_started.elapsed().as_millis() as u64;
                if let Some(new_cwd) = &exec.cwd {
                    if new_cwd.is_dir() {
                        working_cwd = new_cwd.clone();
                    }
                }
                let stored_output = truncate_for_store(&exec.output, 6000);
                let transcript_output = compact_output(&exec.output, 1000);
                transcript.push(format!(
                    "第 {} 步 · run\n命令: {}\n退出码: {}\n耗时: {}ms\n输出:\n{}",
                    step, command, exec.exit_code, duration_ms, transcript_output
                ));
                if opts.stream {
                    if exec.needs_newline {
                        eprintln!();
                    }
                    let dur = ui::format_duration(duration_ms);
                    let status_badge = if exec.exit_code == 0 {
                        format!(
                            "{} {}",
                            ink.ok(ink.g_ok()),
                            ink.ok(&format!("退出码 {}", exec.exit_code))
                        )
                    } else {
                        format!(
                            "{} {}",
                            ink.err(ink.g_err()),
                            ink.err(&format!("退出码 {}", exec.exit_code))
                        )
                    };
                    let timeout_note = if exec.timed_out {
                        format!(" {} {}", ink.muted(ink.g_dot()), ink.warn_bold("已超时终止"))
                    } else {
                        String::new()
                    };
                    eprintln!(
                        "{} {} {} {}{}",
                        ink.muted(ink.g_bot()),
                        status_badge,
                        ink.muted(ink.g_dot()),
                        ink.muted(&dur),
                        timeout_note
                    );
                }
                commands.push(SessionCommand {
                    command,
                    exit_code: exec.exit_code,
                    output: stored_output,
                    reason,
                    denied: false,
                    duration_ms,
                });
            }
            Err(err) => {
                error = Some(format!(
                    "{}（模型输出: {}）",
                    err,
                    preview_raw(&raw)
                ));
                break;
            }
        }
    }

    if !done && error.is_none() {
        error = Some(format!(
            "已达到最大步数（{} 步），任务尚未确认完成",
            max_steps
        ));
    }

    let final_cwd = working_cwd.clone();
    session.cwd = final_cwd.display().to_string();
    session.updated_at = now_unix();
    session.turns.push(SessionTurn {
        ts: now_unix(),
        mode: if opts.mode == "fix" { "fix".to_string() } else { "cmd".to_string() },
        request: opts.prompt.trim().to_string(),
        commands: commands.clone(),
        message: message.clone(),
        error: error.clone(),
        ok,
    });
    trim_turns(&mut session);
    save_session(&session);

    let latency_ms = started.elapsed().as_millis() as u64;
    if opts.stream {
        let width = ui::term_width();
        let meta = format!(
            "{} {} {} 步 {} {}",
            if model.is_empty() { "?" } else { model.as_str() },
            ink.g_dot(),
            steps_used,
            ink.g_dot(),
            ui::format_duration(latency_ms)
        );
        if ok {
            let msg = message.as_deref().unwrap_or("任务完成");
            let lines = ui::wrap_width(msg, width.saturating_sub(3));
            for (i, line) in lines.iter().enumerate() {
                if i == 0 {
                    eprintln!("\n{} {}", ink.ok_bold(ink.g_ok()), ink.bold(line));
                } else {
                    eprintln!("  {}", ink.bold(line));
                }
            }
            eprintln!("  {}", ink.muted(&meta));
        } else if let Some(err) = &error {
            let lines = ui::wrap_width(err, width.saturating_sub(3));
            for (i, line) in lines.iter().enumerate() {
                if i == 0 {
                    eprintln!("\n{} {}", ink.err(ink.g_err()), line);
                } else {
                    eprintln!("  {}", line);
                }
            }
            eprintln!("  {}", ink.muted(&meta));
        }
    }

    let last_code = commands.last().map(|c| c.exit_code).unwrap_or(0);
    let exit_code = if ok {
        0
    } else if last_code != 0 {
        last_code
    } else {
        1
    };

    AgentOutcome {
        ok,
        exit_code,
        model,
        latency_ms,
        error,
        message,
        steps: steps_used,
        final_cwd,
        commands,
    }
}

pub fn run_blocking(opts: AgentOptions) -> AgentOutcome {
    let rt = engine::build_runtime();
    rt.block_on(run_agent(opts))
}
