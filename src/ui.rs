#![allow(dead_code)]
//! Shared inline terminal design system for oc-nl ("墨线左轨 · 终端任务手账").
//!
//! Uses only `std`, `crossterm`, and `unicode-width` (zero extra crates):
//! - Background-transparent adaptive palette that stays legible on both dark & light terminals
//! - Strict `NO_COLOR` (non-empty) + `TERM=dumb` + per-stream TTY detection (`stdout`, `stderr`, `/dev/tty`)
//! - Exact CJK display-width padding, truncation, and wrapping via `unicode-width`
//! - Dynamic terminal width via `crossterm::terminal::size()` with `$COLUMNS` / 80 fallback

use std::io::{self, IsTerminal};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorLevel {
    None,
    Basic,
    Ansi256,
    TrueColor,
}

#[derive(Clone, Copy, Debug)]
pub struct Ink {
    pub level: ColorLevel,
    pub unicode: bool,
}

fn env_nonempty(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

fn detect_unicode() -> bool {
    if let Some(v) = env_nonempty("OC_NL_ASCII") {
        if matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes") {
            return false;
        }
    }
    if env_nonempty("TERM").as_deref() == Some("dumb") {
        return false;
    }
    for key in ["LC_ALL", "LC_CTYPE", "LANG"] {
        if let Some(v) = env_nonempty(key) {
            let up = v.to_ascii_uppercase();
            return up.contains("UTF-8") || up.contains("UTF8");
        }
    }
    true
}

fn detect_level(is_tty: bool) -> ColorLevel {
    if let Some(v) = env_nonempty("OC_NL_COLOR") {
        match v.trim().to_ascii_lowercase().as_str() {
            "none" | "never" | "off" | "0" => return ColorLevel::None,
            "basic" | "16" => return ColorLevel::Basic,
            "256" | "ansi256" => return ColorLevel::Ansi256,
            "truecolor" | "24bit" | "always" => return ColorLevel::TrueColor,
            _ => {}
        }
    }
    if env_nonempty("NO_COLOR").is_some() {
        return ColorLevel::None;
    }
    let force = env_nonempty("CLICOLOR_FORCE")
        .map(|v| v != "0")
        .unwrap_or(false);
    if !is_tty && !force {
        return ColorLevel::None;
    }
    let term = env_nonempty("TERM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if term == "dumb" {
        return ColorLevel::None;
    }
    let colorterm = env_nonempty("COLORTERM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if colorterm.contains("truecolor") || colorterm.contains("24bit") {
        return ColorLevel::TrueColor;
    }
    for marker in [
        "direct", "truecolor", "kitty", "alacritty", "wezterm", "ghostty", "foot", "contour",
        "rio",
    ] {
        if term.contains(marker) {
            return ColorLevel::TrueColor;
        }
    }
    if term.contains("256") {
        return ColorLevel::Ansi256;
    }
    ColorLevel::Basic
}

impl Ink {
    pub fn stdout() -> Self {
        Self {
            level: detect_level(io::stdout().is_terminal()),
            unicode: detect_unicode(),
        }
    }

    pub fn stderr() -> Self {
        Self {
            level: detect_level(io::stderr().is_terminal()),
            unicode: detect_unicode(),
        }
    }

    pub fn tty() -> Self {
        #[cfg(unix)]
        let is_tty = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/tty")
            .is_ok();
        #[cfg(not(unix))]
        let is_tty = io::stderr().is_terminal();
        Self {
            level: detect_level(is_tty),
            unicode: detect_unicode(),
        }
    }

    pub fn is_styled(&self) -> bool {
        self.level != ColorLevel::None
    }

    fn paint(&self, sgr: &str, text: &str) -> String {
        if self.level == ColorLevel::None || text.is_empty() {
            text.to_string()
        } else {
            format!("\x1b[{}m{}\x1b[0m", sgr, text)
        }
    }

    /// Primary text emphasis (terminal default foreground, bold).
    pub fn bold(&self, s: &str) -> String {
        self.paint("1", s)
    }

    /// Secondary / chrome / rail text (dim/muted, readable on both light and dark).
    pub fn muted(&self, s: &str) -> String {
        match self.level {
            ColorLevel::None => s.to_string(),
            ColorLevel::TrueColor => self.paint("38;2;113;113;122", s),
            ColorLevel::Ansi256 => self.paint("38;5;244", s),
            ColorLevel::Basic => self.paint("2", s),
        }
    }

    /// Brand seal / error crimson (`#DC2626` / 256:160 / ANSI 31).
    pub fn brand(&self, s: &str) -> String {
        match self.level {
            ColorLevel::None => s.to_string(),
            ColorLevel::TrueColor => self.paint("38;2;220;38;38", s),
            ColorLevel::Ansi256 => self.paint("38;5;160", s),
            ColorLevel::Basic => self.paint("31", s),
        }
    }

    /// Bold brand/error emphasis.
    pub fn err(&self, s: &str) -> String {
        match self.level {
            ColorLevel::None => s.to_string(),
            ColorLevel::TrueColor => self.paint("1;38;2;220;38;38", s),
            ColorLevel::Ansi256 => self.paint("1;38;5;160", s),
            ColorLevel::Basic => self.paint("1;31", s),
        }
    }

    /// Success green (`#15803D` / 256:28 / ANSI 32).
    pub fn ok(&self, s: &str) -> String {
        match self.level {
            ColorLevel::None => s.to_string(),
            ColorLevel::TrueColor => self.paint("38;2;21;128;61", s),
            ColorLevel::Ansi256 => self.paint("38;5;28", s),
            ColorLevel::Basic => self.paint("32", s),
        }
    }

    /// Bold success emphasis.
    pub fn ok_bold(&self, s: &str) -> String {
        match self.level {
            ColorLevel::None => s.to_string(),
            ColorLevel::TrueColor => self.paint("1;38;2;21;128;61", s),
            ColorLevel::Ansi256 => self.paint("1;38;5;28", s),
            ColorLevel::Basic => self.paint("1;32", s),
        }
    }

    /// Warning / risk amber (`#D97706` / 256:172 / ANSI 33 — high contrast on both light & dark).
    pub fn warn(&self, s: &str) -> String {
        match self.level {
            ColorLevel::None => s.to_string(),
            ColorLevel::TrueColor => self.paint("38;2;217;119;6", s),
            ColorLevel::Ansi256 => self.paint("38;5;172", s),
            ColorLevel::Basic => self.paint("33", s),
        }
    }

    /// Bold warning emphasis.
    pub fn warn_bold(&self, s: &str) -> String {
        match self.level {
            ColorLevel::None => s.to_string(),
            ColorLevel::TrueColor => self.paint("1;38;2;217;119;6", s),
            ColorLevel::Ansi256 => self.paint("1;38;5;172", s),
            ColorLevel::Basic => self.paint("1;33", s),
        }
    }

    /// Info / active step sky-cyan (`#0284C7` / 256:38 / ANSI 36 — crisp on both light & dark).
    pub fn info(&self, s: &str) -> String {
        match self.level {
            ColorLevel::None => s.to_string(),
            ColorLevel::TrueColor => self.paint("38;2;2;132;199", s),
            ColorLevel::Ansi256 => self.paint("38;5;38", s),
            ColorLevel::Basic => self.paint("36", s),
        }
    }

    // ---------- Unified glyph set (Unicode with ASCII fallback) ----------

    pub fn g_brand(&self) -> &'static str {
        if self.unicode { "▌" } else { "|" }
    }
    pub fn g_rail(&self) -> &'static str {
        if self.unicode { "│" } else { "|" }
    }
    pub fn g_top(&self) -> &'static str {
        if self.unicode { "╭─" } else { "+-" }
    }
    pub fn g_mid(&self) -> &'static str {
        if self.unicode { "├─" } else { "|-" }
    }
    pub fn g_bot(&self) -> &'static str {
        if self.unicode { "╰─" } else { "+-" }
    }
    pub fn g_rule(&self) -> &'static str {
        if self.unicode { "─" } else { "-" }
    }
    pub fn g_step(&self) -> &'static str {
        if self.unicode { "▶" } else { ">" }
    }
    pub fn g_ok(&self) -> &'static str {
        if self.unicode { "✓" } else { "ok" }
    }
    pub fn g_err(&self) -> &'static str {
        if self.unicode { "✗" } else { "x" }
    }
    pub fn g_warn(&self) -> &'static str {
        if self.unicode { "⚠" } else { "!" }
    }
    pub fn g_dot(&self) -> &'static str {
        if self.unicode { "·" } else { "-" }
    }
    pub fn g_bullet(&self) -> &'static str {
        if self.unicode { "•" } else { "*" }
    }
    pub fn g_arrow(&self) -> &'static str {
        if self.unicode { "→" } else { "->" }
    }

    /// Brand header line: `▌ oc-nl · <subtitle>`
    pub fn header(&self, title: &str, subtitle: &str) -> String {
        if subtitle.is_empty() {
            format!("{} {}", self.brand(self.g_brand()), self.bold(title))
        } else {
            format!(
                "{} {} {} {}",
                self.brand(self.g_brand()),
                self.bold(title),
                self.muted(self.g_dot()),
                self.muted(subtitle)
            )
        }
    }

    /// Subtle horizontal rule fitting `width` display columns.
    pub fn rule(&self, width: usize) -> String {
        self.muted(&self.g_rule().repeat(width.max(1)))
    }
}

/// Detect current terminal column width, clamped to a readable range (44..=104).
pub fn term_width() -> usize {
    let raw = crossterm::terminal::size()
        .map(|(cols, _)| cols as usize)
        .ok()
        .filter(|&c| c > 0)
        .or_else(|| {
            std::env::var("COLUMNS")
                .ok()
                .and_then(|v| v.trim().parse::<usize>().ok())
                .filter(|&c| c > 0)
        })
        .unwrap_or(80);
    raw.clamp(44, 104)
}

/// Exact terminal display width of a plain string (no ANSI escapes).
pub fn display_width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// Pad a plain string on the right to `target` display columns (CJK-aware).
pub fn pad_right(s: &str, target: usize) -> String {
    let w = display_width(s);
    if w >= target {
        s.to_string()
    } else {
        format!("{}{}", s, " ".repeat(target - w))
    }
}

/// Pad a plain string on the left to `target` display columns (CJK-aware).
pub fn pad_left(s: &str, target: usize) -> String {
    let w = display_width(s);
    if w >= target {
        s.to_string()
    } else {
        format!("{}{}", " ".repeat(target - w), s)
    }
}

/// Truncate a plain string to at most `max_cols` display columns with `…`.
pub fn truncate_width(s: &str, max_cols: usize) -> String {
    if max_cols == 0 {
        return String::new();
    }
    if display_width(s) <= max_cols {
        return s.to_string();
    }
    let ellipsis = "…";
    let ell_w = 1;
    let budget = max_cols.saturating_sub(ell_w);
    let mut out = String::new();
    let mut used = 0usize;
    for ch in s.chars() {
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + cw > budget {
            break;
        }
        out.push(ch);
        used += cw;
    }
    out.push_str(ellipsis);
    out
}

/// Wrap text into lines each fitting within `max_cols` display columns (CJK-aware).
pub fn wrap_width(text: &str, max_cols: usize) -> Vec<String> {
    let limit = max_cols.max(12);
    let mut out = Vec::new();
    for raw_line in text.replace('\r', "").split('\n') {
        if raw_line.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut cur = String::new();
        let mut used = 0usize;
        for ch in raw_line.chars() {
            let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
            if used + cw > limit && !cur.is_empty() {
                out.push(cur);
                cur = String::new();
                used = 0;
            }
            cur.push(ch);
            used += cw;
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Human-friendly duration formatting (`42ms`, `1.8s`, `2m05s`).
pub fn format_duration(ms: u64) -> String {
    if ms < 1_000 {
        format!("{}ms", ms)
    } else if ms < 60_000 {
        format!("{:.1}s", ms as f64 / 1000.0)
    } else {
        let total_secs = ms / 1000;
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        format!("{}m{:02}s", mins, secs)
    }
}

/// Compact `$HOME` prefix to `~` for cleaner terminal headers.
pub fn shorten_home(path: &str) -> String {
    if let Ok(home) = std::env::var("HOME") {
        let h = home.trim_end_matches('/');
        if !h.is_empty() {
            if path == h {
                return "~".to_string();
            }
            if let Some(rest) = path.strip_prefix(&format!("{}/", h)) {
                return format!("~/{}", rest);
            }
        }
    }
    path.to_string()
}
