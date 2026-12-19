//! TUI application state and input handling.

use super::canvas::{palette, Palette};
use super::layout::{EFFORTS, STEP_LABELS};
use crate::config::{self, Config, TriggersConfig};
use crate::engine::{self, PingResult};
use crate::models;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

#[derive(Clone)]
pub struct TextInput {
    pub chars: Vec<char>,
    pub cursor: usize,
}

impl TextInput {
    pub fn new(s: &str) -> Self {
        let chars: Vec<char> = s.chars().collect();
        let cursor = chars.len();
        Self { chars, cursor }
    }
    pub fn value(&self) -> String {
        self.chars.iter().collect()
    }
    pub fn insert(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        self.chars.insert(self.cursor, c);
        self.cursor += 1;
    }
    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.chars.remove(self.cursor);
        }
    }
    pub fn delete(&mut self) {
        if self.cursor < self.chars.len() {
            self.chars.remove(self.cursor);
        }
    }
    pub fn left(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
        }
    }
    pub fn right(&mut self) {
        if self.cursor < self.chars.len() {
            self.cursor += 1;
        }
    }
    pub fn home(&mut self) {
        self.cursor = 0;
    }
    pub fn end(&mut self) {
        self.cursor = self.chars.len();
    }
    pub fn kill(&mut self) {
        self.chars.clear();
        self.cursor = 0;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditTarget {
    BaseUrl,
    ApiKey,
    Timeout,
    NewPrefix,
    ExistingPrefix(usize),
}

pub struct Picker {
    pub multi: bool,
    pub cursor: usize,
    pub backup: Vec<String>,
}

pub struct PingUi {
    pub rx: Receiver<PingResult>,
    pub started: Instant,
    pub model: String,
    pub done: Option<PingResult>,
}

pub struct CheckRow {
    pub ok: bool,
    pub label: String,
    pub value: String,
}

pub struct App {
    pub cfg: Config,
    pub existed: bool,
    pub pal: Palette,
    pub step: usize,
    pub field: usize,
    pub picker: Option<Picker>,
    pub editing: Option<EditTarget>,
    pub input: TextInput,
    pub prefix_mode: bool,
    pub prefix_sel: usize,
    pub error: Option<String>,
    pub ping: Option<PingUi>,
    pub saved: bool,
    pub save_error: Option<String>,
    pub quit: bool,
    pub frame: usize,
}

pub fn display_path(p: &std::path::Path) -> String {
    let home = config::home_dir();
    let s = p.display().to_string();
    let hs = home.display().to_string();
    if !hs.is_empty() && s.starts_with(&hs) {
        format!("~{}", &s[hs.len()..])
    } else {
        s
    }
}

impl App {
    pub fn new() -> Self {
        let (cfg, existed) = config::load_with_exists();
        Self {
            cfg,
            existed,
            pal: palette(),
            step: 0,
            field: 0,
            picker: None,
            editing: None,
            input: TextInput::new(""),
            prefix_mode: false,
            prefix_sel: 0,
            error: None,
            ping: None,
            saved: false,
            save_error: None,
            quit: false,
            frame: 0,
        }
    }

    pub fn checks(&self, w: i32, h: i32) -> Vec<CheckRow> {
        let cfg_path = config::config_path();
        let parent = cfg_path.parent().map(|p| p.to_path_buf());
        let dir_ok = parent
            .as_ref()
            .map(|p| std::fs::create_dir_all(p).is_ok())
            .unwrap_or(false);
        let zshrc_enabled = config::zshrc_has_plugin();
        let plugin_file = config::home_dir().join(".oh-my-zsh/custom/plugins/oc-nl/oc-nl.plugin.zsh");
        let zsh_value = if zshrc_enabled {
            "已启用 oc-nl".to_string()
        } else if plugin_file.exists() {
            "插件已安装，但 ~/.zshrc 的 plugins=() 中还没有 oc-nl".to_string()
        } else {
            "尚未安装 OMZ 插件（可稍后安装）".to_string()
        };
        vec![
            CheckRow {
                ok: true,
                label: "配置文件".into(),
                value: format!(
                    "{}（{}）",
                    display_path(&cfg_path),
                    if self.existed { "已存在，将在此基础上修改" } else { "新建" }
                ),
            },
            CheckRow {
                ok: dir_ok,
                label: "配置目录".into(),
                value: if dir_ok {
                    format!("{} 可写", display_path(parent.as_deref().unwrap_or(&cfg_path)))
                } else {
                    "无法创建或写入配置目录，请检查权限".into()
                },
            },
            CheckRow {
                ok: true,
                label: "推理网关".into(),
                value: format!("{}（直连，无需本地 opencode 服务）", self.cfg.model.base_url),
            },
            CheckRow {
                ok: true,
                label: "模型链".into(),
                value: self.cfg.model_chain().join(" → "),
            },
            CheckRow {
                ok: zshrc_enabled,
                label: "zsh 集成".into(),
                value: zsh_value,
            },
            CheckRow {
                ok: true,
                label: "终端环境".into(),
                value: format!("{} · {}×{}", self.pal.mode.label(), w, h),
            },
        ]
    }

    pub fn start_ping(&mut self) {
        let cfg = self.cfg.clone();
        let model = cfg.model.model.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = engine::ping_blocking(&cfg, None);
            let _ = tx.send(res);
        });
        self.ping = Some(PingUi {
            rx,
            started: Instant::now(),
            model,
            done: None,
        });
    }

    pub fn poll_ping(&mut self) -> bool {
        let mut finished = false;
        if let Some(p) = &mut self.ping {
            if p.done.is_none() {
                match p.rx.try_recv() {
                    Ok(res) => {
                        p.done = Some(res);
                        finished = true;
                    }
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => {
                        p.done = Some(PingResult {
                            ok: false,
                            model: p.model.clone(),
                            latency_ms: p.started.elapsed().as_millis() as u64,
                            error: Some("连通性测试线程意外退出".into()),
                        });
                        finished = true;
                    }
                }
            }
        }
        finished
    }

    pub fn ping_pending(&self) -> bool {
        matches!(&self.ping, Some(p) if p.done.is_none())
    }

    pub fn next_tick(&mut self) {
        self.frame = self.frame.wrapping_add(1);
    }

    fn validate_model_form(&self) -> Result<(), String> {
        let url = self.cfg.model.base_url.trim();
        if url.is_empty() || !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err("Base URL 需以 http:// 或 https:// 开头".into());
        }
        if self.cfg.model.model.trim().is_empty() {
            return Err("请选择一个主模型".into());
        }
        if self.cfg.model.timeout_secs < 3 || self.cfg.model.timeout_secs > 300 {
            return Err("超时需为 3–300 秒之间".into());
        }
        Ok(())
    }

    fn attempt_save(&mut self) {
        if let Err(e) = self.cfg.validate() {
            self.saved = false;
            self.save_error = Some(e);
            return;
        }
        match config::save(&self.cfg) {
            Ok(()) => {
                self.saved = true;
                self.save_error = None;
            }
            Err(e) => {
                self.saved = false;
                self.save_error = Some(e);
            }
        }
    }

    fn goto_next(&mut self) {
        match self.step {
            0 => {
                self.error = None;
                self.step = 1;
                self.field = 0;
            }
            1 => {
                if let Err(e) = self.validate_model_form() {
                    self.error = Some(e);
                    return;
                }
                self.error = None;
                self.step = 2;
                self.field = 0;
                self.start_ping();
            }
            2 => {
                self.error = None;
                self.step = 3;
                self.field = 0;
            }
            3 => {
                self.error = None;
                self.attempt_save();
                self.step = 4;
                self.field = 0;
            }
            _ => {
                if self.save_error.is_some() {
                    self.attempt_save();
                } else {
                    self.quit = true;
                }
            }
        }
    }

    fn goto_prev(&mut self) {
        self.error = None;
        match self.step {
            0 => self.quit = true,
            1 => {
                self.step = 0;
                self.field = 0;
            }
            2 => {
                self.ping = None;
                self.step = 1;
                self.field = 0;
            }
            3 => {
                self.prefix_mode = false;
                self.step = 2;
                self.field = 0;
            }
            _ => {
                self.step = 3;
                self.field = 0;
            }
        }
    }

    fn adjust_effort(&mut self, delta: i32) {
        let cur = self.cfg.model.effort.to_ascii_lowercase();
        let idx = EFFORTS.iter().position(|e| *e == cur).unwrap_or(2) as i32;
        let n = EFFORTS.len() as i32;
        let next = (idx + delta).rem_euclid(n) as usize;
        self.cfg.model.effort = EFFORTS[next].to_string();
    }

    fn adjust_min_words(&mut self, delta: i32) {
        let cur = self.cfg.triggers.english_min_words as i32;
        let next = (cur + delta).clamp(1, 8);
        self.cfg.triggers.english_min_words = next as u32;
    }

    fn toggle_fallback(&mut self, id: &str) {
        if let Some(pos) = self.cfg.model.fallback.iter().position(|m| m == id) {
            self.cfg.model.fallback.remove(pos);
        } else {
            self.cfg.model.fallback.push(id.to_string());
        }
    }

    fn activate_model_field(&mut self) {
        match self.field {
            0 => self.start_edit(EditTarget::BaseUrl, self.cfg.model.base_url.clone()),
            1 => self.start_edit(EditTarget::ApiKey, self.cfg.model.api_key.clone()),
            2 => {
                let list = models::builtin_models();
                let cursor = list
                    .iter()
                    .position(|m| m.id == self.cfg.model.model)
                    .unwrap_or(0);
                self.picker = Some(Picker {
                    multi: false,
                    cursor,
                    backup: self.cfg.model.fallback.clone(),
                });
            }
            3 => {
                self.picker = Some(Picker {
                    multi: true,
                    cursor: 0,
                    backup: self.cfg.model.fallback.clone(),
                });
            }
            4 => self.adjust_effort(1),
            5 => self.start_edit(EditTarget::Timeout, self.cfg.model.timeout_secs.to_string()),
            _ => {}
        }
    }

    fn start_edit(&mut self, target: EditTarget, initial: String) {
        self.editing = Some(target);
        self.input = TextInput::new(&initial);
        self.error = None;
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')) {
            self.quit = true;
            return;
        }
        if self.editing.is_some() {
            self.handle_edit_key(key, ctrl, alt);
            return;
        }
        if self.picker.is_some() {
            self.handle_picker_key(key);
            return;
        }
        if self.prefix_mode {
            self.handle_prefix_key(key);
            return;
        }
        match key.code {
            KeyCode::Tab => {
                self.goto_next();
                return;
            }
            KeyCode::BackTab => {
                self.goto_prev();
                return;
            }
            _ => {}
        }
        match self.step {
            0 => self.key_step_welcome(key),
            1 => self.key_step_model(key),
            2 => self.key_step_ping(key),
            3 => self.key_step_triggers(key),
            _ => self.key_step_done(key),
        }
    }

    fn key_step_welcome(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ') => self.goto_next(),
            KeyCode::Esc => self.quit = true,
            _ => {}
        }
    }

    fn key_step_model(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.field = (self.field + 5) % 6;
                self.error = None;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.field = (self.field + 1) % 6;
                self.error = None;
            }
            KeyCode::Enter | KeyCode::Char(' ') => self.activate_model_field(),
            KeyCode::Left => {
                if self.field == 4 {
                    self.adjust_effort(-1);
                } else {
                    self.goto_prev();
                }
            }
            KeyCode::Right => {
                if self.field == 4 {
                    self.adjust_effort(1);
                } else {
                    self.goto_next();
                }
            }
            KeyCode::Esc => self.goto_prev(),
            _ => {}
        }
    }

    fn key_step_ping(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('r') | KeyCode::Char('R') => self.start_ping(),
            KeyCode::Enter | KeyCode::Right => self.goto_next(),
            KeyCode::Left => {
                self.ping = None;
                self.goto_prev();
            }
            KeyCode::Esc => {
                if self.ping_pending() {
                    self.ping = None;
                } else {
                    self.ping = None;
                    self.goto_prev();
                }
            }
            _ => {}
        }
    }

    fn key_step_triggers(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.field = (self.field + 4) % 5;
                self.error = None;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.field = (self.field + 1) % 5;
                self.error = None;
            }
            KeyCode::Char(' ') => match self.field {
                0 => self.cfg.enabled = !self.cfg.enabled,
                1 => self.cfg.triggers.chinese = !self.cfg.triggers.chinese,
                2 => self.adjust_min_words(1),
                3 => {
                    self.prefix_mode = true;
                    self.prefix_sel = 0;
                }
                _ => {}
            },
            KeyCode::Enter => match self.field {
                0 => self.cfg.enabled = !self.cfg.enabled,
                1 => self.cfg.triggers.chinese = !self.cfg.triggers.chinese,
                2 => self.adjust_min_words(1),
                3 => {
                    self.prefix_mode = true;
                    self.prefix_sel = 0;
                }
                _ => {
                    self.cfg.triggers = TriggersConfig::default();
                }
            },
            KeyCode::Left => {
                if self.field == 2 {
                    self.adjust_min_words(-1);
                } else {
                    self.goto_prev();
                }
            }
            KeyCode::Right => {
                if self.field == 2 {
                    self.adjust_min_words(1);
                } else {
                    self.goto_next();
                }
            }
            KeyCode::Esc => self.goto_prev(),
            _ => {}
        }
    }

    fn key_step_done(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('r') | KeyCode::Char('R') => self.attempt_save(),
            KeyCode::Enter => {
                if self.save_error.is_some() {
                    self.attempt_save();
                } else {
                    self.quit = true;
                }
            }
            KeyCode::Left => self.goto_prev(),
            KeyCode::Esc => self.goto_prev(),
            _ => {}
        }
    }

    fn handle_edit_key(&mut self, key: KeyEvent, ctrl: bool, alt: bool) {
        match key.code {
            KeyCode::Enter => self.commit_edit(),
            KeyCode::Esc => {
                self.editing = None;
                self.error = None;
            }
            KeyCode::Backspace => self.input.backspace(),
            KeyCode::Delete => self.input.delete(),
            KeyCode::Left => self.input.left(),
            KeyCode::Right => self.input.right(),
            KeyCode::Home => self.input.home(),
            KeyCode::End => self.input.end(),
            KeyCode::Char(c) => {
                if ctrl {
                    match c.to_ascii_lowercase() {
                        'u' => self.input.kill(),
                        'a' => self.input.home(),
                        'e' => self.input.end(),
                        'h' => self.input.backspace(),
                        'w' => {
                            while self.input.cursor > 0 {
                                let prev = self.input.chars[self.input.cursor - 1];
                                self.input.backspace();
                                if prev == ' ' {
                                    break;
                                }
                            }
                        }
                        _ => {}
                    }
                } else if !alt {
                    self.input.insert(c);
                }
            }
            _ => {}
        }
    }

    fn commit_edit(&mut self) {
        let target = match self.editing {
            Some(t) => t,
            None => return,
        };
        let val = self.input.value();
        match target {
            EditTarget::BaseUrl => {
                let v = val.trim().to_string();
                if v.is_empty() || !(v.starts_with("http://") || v.starts_with("https://")) {
                    self.error = Some("Base URL 需以 http:// 或 https:// 开头".into());
                    return;
                }
                self.cfg.model.base_url = v;
            }
            EditTarget::ApiKey => {
                let v = val.trim().to_string();
                self.cfg.model.api_key = if v.is_empty() { "public".into() } else { v };
            }
            EditTarget::Timeout => match val.trim().parse::<u64>() {
                Ok(n) if (3..=300).contains(&n) => {
                    self.cfg.model.timeout_secs = n;
                }
                _ => {
                    self.error = Some("超时需为 3–300 之间的整数秒".into());
                    return;
                }
            },
            EditTarget::NewPrefix => {
                let v = val.trim_start().to_string();
                if !v.is_empty() && !self.cfg.triggers.ignore_prefixes.iter().any(|p| *p == v) {
                    self.cfg.triggers.ignore_prefixes.push(v);
                    self.prefix_sel = self.cfg.triggers.ignore_prefixes.len().saturating_sub(1);
                }
            }
            EditTarget::ExistingPrefix(idx) => {
                let v = val.trim_start().to_string();
                if v.is_empty() {
                    self.error = Some("前缀不能为空（按 Esc 取消）".into());
                    return;
                }
                if idx < self.cfg.triggers.ignore_prefixes.len() {
                    let dup = self
                        .cfg
                        .triggers
                        .ignore_prefixes
                        .iter()
                        .enumerate()
                        .any(|(i, p)| i != idx && *p == v);
                    if !dup {
                        self.cfg.triggers.ignore_prefixes[idx] = v;
                    }
                }
            }
        }
        self.editing = None;
        self.error = None;
    }

    fn handle_picker_key(&mut self, key: KeyEvent) {
        let list = models::builtin_models();
        if list.is_empty() {
            self.picker = None;
            return;
        }
        let len = list.len();
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                if let Some(p) = &mut self.picker {
                    p.cursor = if p.cursor == 0 { len - 1 } else { p.cursor - 1 };
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let Some(p) = &mut self.picker {
                    p.cursor = (p.cursor + 1) % len;
                }
            }
            KeyCode::Esc => {
                if let Some(p) = self.picker.take() {
                    if p.multi {
                        self.cfg.model.fallback = p.backup;
                    }
                }
                self.error = None;
            }
            KeyCode::Char(' ') => {
                let multi = self.picker.as_ref().map(|p| p.multi).unwrap_or(false);
                let cursor = self.picker.as_ref().map(|p| p.cursor).unwrap_or(0);
                let id = list[cursor.min(len - 1)].id.clone();
                if multi {
                    self.toggle_fallback(&id);
                } else {
                    self.select_primary(&id);
                }
            }
            KeyCode::Enter => {
                let multi = self.picker.as_ref().map(|p| p.multi).unwrap_or(false);
                let cursor = self.picker.as_ref().map(|p| p.cursor).unwrap_or(0);
                if multi {
                    self.picker = None;
                } else {
                    let id = list[cursor.min(len - 1)].id.clone();
                    self.select_primary(&id);
                }
            }
            _ => {}
        }
    }

    fn select_primary(&mut self, id: &str) {
        self.cfg.model.model = id.to_string();
        self.ping = None;
        self.picker = None;
        self.error = None;
    }

    fn handle_prefix_key(&mut self, key: KeyEvent) {
        let len = self.cfg.triggers.ignore_prefixes.len();
        let total = len + 1;
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.prefix_sel = if self.prefix_sel == 0 {
                    total - 1
                } else {
                    self.prefix_sel - 1
                };
                self.error = None;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.prefix_sel = (self.prefix_sel + 1) % total;
                self.error = None;
            }
            KeyCode::Char('a') | KeyCode::Char('A') | KeyCode::Insert => {
                self.start_edit(EditTarget::NewPrefix, String::new());
            }
            KeyCode::Enter => {
                if self.prefix_sel >= len {
                    self.start_edit(EditTarget::NewPrefix, String::new());
                } else {
                    let cur = self.cfg.triggers.ignore_prefixes[self.prefix_sel].clone();
                    self.start_edit(EditTarget::ExistingPrefix(self.prefix_sel), cur);
                }
            }
            KeyCode::Char('d') | KeyCode::Char('D') | KeyCode::Delete | KeyCode::Backspace => {
                if self.prefix_sel < len {
                    self.cfg.triggers.ignore_prefixes.remove(self.prefix_sel);
                    let new_len = self.cfg.triggers.ignore_prefixes.len();
                    if self.prefix_sel >= new_len {
                        self.prefix_sel = new_len;
                    }
                }
            }
            KeyCode::Esc => {
                self.prefix_mode = false;
                self.prefix_sel = 0;
                self.error = None;
            }
            _ => {}
        }
    }

    /// Footer hints for the current mode / step.
    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.editing.is_some() {
            return vec![
                ("Enter", "保存"),
                ("Esc", "取消"),
                ("←/→", "移动"),
                ("Ctrl+U", "清空"),
            ];
        }
        if let Some(p) = &self.picker {
            if p.multi {
                return vec![
                    ("↑/↓", "移动"),
                    ("Space", "勾选"),
                    ("Enter", "完成"),
                    ("Esc", "取消"),
                ];
            }
            return vec![("↑/↓", "选择"), ("Enter", "确认"), ("Esc", "取消")];
        }
        if self.prefix_mode {
            return vec![
                ("↑/↓", "选择"),
                ("Enter", "编辑/添加"),
                ("d", "删除"),
                ("Esc", "返回"),
            ];
        }
        match self.step {
            0 => vec![
                ("Enter", "开始配置"),
                ("Tab", "下一步"),
                ("Esc", "退出"),
            ],
            1 => vec![
                ("↑/↓", "选择字段"),
                ("Enter", "编辑/打开"),
                ("←/→", "调整"),
                ("Tab", "下一步"),
                ("Esc", "上一步"),
            ],
            2 => {
                if self.ping_pending() {
                    vec![("Esc", "取消测试"), ("Tab", "跳过"), ("r", "重新测试")]
                } else {
                    vec![
                        ("r", "重新测试"),
                        ("Tab", "下一步"),
                        ("Esc", "上一步"),
                    ]
                }
            }
            3 => vec![
                ("↑/↓", "选择"),
                ("Space", "切换"),
                ("←/→", "调整"),
                ("Enter", "打开/编辑"),
                ("Tab", "下一步"),
                ("Esc", "上一步"),
            ],
            _ => {
                if self.save_error.is_some() {
                    vec![("r", "重试保存"), ("Esc", "返回修改")]
                } else {
                    vec![("Enter", "完成并退出"), ("Esc", "返回修改")]
                }
            }
        }
    }

    pub fn step_name(&self) -> &'static str {
        STEP_LABELS[self.step.min(4)]
    }
}
