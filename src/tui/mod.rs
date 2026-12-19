//! OOBE (out-of-box experience) TUI wizard for `oc-nl setup`.

pub mod app;
pub mod canvas;
pub mod layout;
pub mod render;

use app::App;
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{cursor, execute};
use std::io::{self, IsTerminal, Write};
use std::time::Duration;

struct TermGuard {
    active: bool,
}

impl TermGuard {
    fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let mut out = io::stdout();
        execute!(&mut out, EnterAlternateScreen, cursor::Hide)?;
        write!(out, "\x1b[?7l\x1b[2J")?;
        out.flush()?;
        Ok(Self { active: true })
    }

    fn leave(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        let mut out = io::stdout();
        let _ = write!(out, "\x1b[0m\x1b[?7h\x1b[?25h\x1b[2J");
        let _ = out.flush();
        let _ = execute!(&mut out, cursor::Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

impl Drop for TermGuard {
    fn drop(&mut self) {
        self.leave();
    }
}

fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let mut out = io::stdout();
        let _ = write!(out, "\x1b[0m\x1b[?7h\x1b[?25h");
        let _ = out.flush();
        let _ = execute!(&mut out, cursor::Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
        prev(info);
    }));
}

fn event_loop() -> io::Result<()> {
    let mut app = App::new();
    let mut guard = TermGuard::enter()?;
    let result = (|| -> io::Result<()> {
        loop {
            app.next_tick();
            app.poll_ping();
            let (w, h) = terminal::size()?;
            let frame = render::render(&app, w, h);
            {
                let stdout = io::stdout();
                let mut out = stdout.lock();
                frame.flush(&mut out)?;
            }
            let wait = if app.ping_pending() {
                Duration::from_millis(90)
            } else {
                Duration::from_millis(350)
            };
            if event::poll(wait)? {
                match event::read()? {
                    Event::Key(key) => {
                        if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                            app.on_key(key);
                        }
                    }
                    Event::Resize(_, _) => {}
                    _ => {}
                }
            }
            if app.quit {
                break;
            }
        }
        Ok(())
    })();
    guard.leave();
    drop(guard);
    if result.is_ok() && app.saved {
        println!(
            "oc-nl 配置已保存 → {}",
            self::app::display_path(&crate::config::config_path())
        );
        println!("提示：在新终端或执行 exec zsh 后，直接输入自然语言即可使用。");
    }
    result
}

pub fn run_setup() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let yes = args.iter().any(|a| a == "--yes" || a == "-y");
    if yes {
        let (cfg, existed) = crate::config::load_with_exists();
        if existed {
            println!("配置文件已存在，保持不变 → {}", crate::config::config_path().display());
            return 0;
        }
        if let Err(e) = crate::config::save(&cfg) {
            eprintln!("写入默认配置失败: {}", e);
            return 1;
        }
        println!("已写入默认配置 → {}", crate::config::config_path().display());
        return 0;
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        eprintln!("oc-nl setup 需要交互式终端 (TTY)。");
        eprintln!("非交互环境可运行 `oc-nl setup --yes` 写入默认配置，或直接使用 `oc-nl web`。");
        return 2;
    }
    install_panic_hook();
    match event_loop() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("oc-nl setup 异常退出: {}", e);
            1
        }
    }
}
