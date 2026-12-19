//! Adaptive layout, chrome (header / stepper / footer) for the OOBE TUI.

use super::canvas::{blank, char_w, dl, render_doc, sp, text_w, Canvas, DocLine, Palette, Style};

pub const STEP_LABELS: [&str; 5] = ["欢迎", "模型与网关", "连通性测试", "触发规则", "完成"];

pub const STEP_TITLES: [&str; 5] = [
    "欢迎 · 首次配置向导",
    "模型与网关 · 选好你的免费模型",
    "连通性测试 · 真实请求一次网关",
    "行为偏好 · 何时交给终端代理",
    "完成 · 配置已保存",
];

pub const SIDEBAR_TIPS: [&str; 5] = [
    "你好，我是墨团。接下来花一分钟，把 oc-nl 的模型、规则和偏好一次配好。所有设置都会保存在 ~/.config/oc-nl/config.toml，之后随时可以用 oc-nl setup 重新打开。",
    "主模型决定默认质量，备用模型会在遇到 429 限流或模型不可用时自动接管。OpenCode 免费模型不需要真实 API Key，保持 public 即可。",
    "这一步会真实请求一次推理网关。免费模型高峰期可能返回 429 限流，这是正常现象，稍后重试即可；正式使用时 oc-nl 会自动切换备用模型。",
    "在 zsh 里输入中文，或较长的英文短句，且首词不是已有命令时，插件会交给代理直接多步执行；高风险命令会先确认。以忽略前缀开头的内容直接交给 shell。",
    "配置已经落盘。日常使用不需要打开任何界面：在终端里直接输入自然语言，oc-nl 会在当前终端多步执行直到完成，同一终端保留会话记忆与 cwd；失败后输入 fix 或 fix 说明 让墨团直接排错修复。",
];

pub const EFFORTS: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];

#[derive(Clone, Copy)]
pub struct Layout {
    pub w: i32,
    pub h: i32,
    pub mx: i32,
    pub my: i32,
    pub header_y: i32,
    pub header_h: i32,
    pub px: i32,
    pub py: i32,
    pub pw: i32,
    pub ph: i32,
    pub shadow: bool,
    pub footer_y: i32,
    pub ix: i32,
    pub iy: i32,
    pub iw: i32,
    pub ih: i32,
    pub sidebar: bool,
    pub cx: i32,
    pub cy: i32,
    pub cw: i32,
    pub ch: i32,
}

impl Layout {
    pub fn compute(w: i32, h: i32) -> Self {
        let mx = if w >= 104 {
            6
        } else if w >= 84 {
            4
        } else if w >= 64 {
            2
        } else if w >= 40 {
            1
        } else {
            0
        };
        let my = if h >= 32 {
            2
        } else if h >= 21 {
            1
        } else {
            0
        };
        let header_h = if h >= 20 { 2 } else if h >= 14 { 1 } else { 0 };
        let footer_y = h - 1 - if my >= 1 { 1 } else { 0 };
        let px = mx;
        let py = my + header_h;
        let pw = (w - 2 * mx).max(10);
        let avail_ph = (footer_y - py).max(3);
        let ph = if avail_ph >= 7 { avail_ph - 1 } else { avail_ph };
        let shadow = mx >= 1 && py + ph < footer_y && px + pw < w;
        let pad = if pw >= 62 {
            2
        } else if pw >= 38 {
            1
        } else {
            0
        };
        let ix = px + 1 + pad;
        let iy = py + 1;
        let iw = (pw - 2 - 2 * pad).max(4);
        let ih = (ph - 2).max(1);
        let sidebar = iw >= 84 && ih >= 13;
        let (cx, cw) = if sidebar {
            (ix + 30, iw - 30)
        } else {
            (ix, iw)
        };
        Layout {
            w,
            h,
            mx,
            my,
            header_y: my,
            header_h,
            px,
            py,
            pw,
            ph,
            shadow,
            footer_y,
            ix,
            iy,
            iw,
            ih,
            sidebar,
            cx,
            cy: iy,
            cw,
            ch: ih,
        }
    }
}

pub fn draw_header(c: &mut Canvas, lay: &Layout, step: usize, model: &str, pal: &Palette) {
    if lay.header_h == 0 {
        return;
    }
    let base_y = lay.header_y;
    let x0 = lay.mx;
    let x1 = lay.w - lay.mx;
    c.fill_rect(x0, base_y, x1 - x0, lay.header_h, Style::new(pal.ink, pal.paper), ' ');
    let mut x = c.put_str(x0, base_y, "▌", Style::new(pal.crimson, pal.paper).bold(), x1 - x0);
    x = c.put_str(x, base_y, " oc-nl", Style::new(pal.ink, pal.paper).bold(), x1 - x);
    x = c.put_str(
        x,
        base_y,
        "  ·  墨线终端任务手账",
        Style::new(pal.muted, pal.paper),
        x1 - x,
    );

    if lay.header_h == 1 {
        let tag = format!("{}/5 {} ", step + 1, STEP_LABELS[step]);
        let tw = text_w(&tag) + 1;
        if x + 3 < x1 - tw {
            c.chip(x1 - tw, base_y, &tag, pal.ink, pal.gold, true, x1);
        }
        return;
    }

    // Row 2: progress stepper on the left, model chip on the right of row 1.
    let row2 = base_y + 1;
    let model_line = format!("模型 {} ", model);
    let model_w = (x1 - x0) / 2;
    if x + 2 < x1 - 8 {
        let chip_text = trim_to(&model_line, model_w.min(46));
        let cw = text_w(&chip_text) + 2;
        if cw < (x1 - x - 2) {
            c.chip(x1 - cw, base_y, &chip_text, pal.ink, pal.alt, false, x1);
        }
    }
    draw_stepper(c, x0, row2, x1 - x0, step, pal);
}

fn trim_to(s: &str, max_w: i32) -> String {
    if text_w(s) <= max_w {
        return s.to_string();
    }
    let budget = (max_w - 1).max(4);
    let mut out = String::new();
    let mut used = 0;
    for ch in s.chars() {
        let cw = char_w(ch).max(0);
        if used + cw > budget {
            break;
        }
        out.push(ch);
        used += cw;
    }
    out.push('…');
    out
}

pub fn draw_stepper(c: &mut Canvas, x: i32, y: i32, w: i32, step: usize, pal: &Palette) {
    let limit = x + w;
    // Full labels first.
    let labels: Vec<String> = (0..5)
        .map(|i| {
            let mark = if i < step {
                "✓"
            } else if i == step {
                "●"
            } else {
                "○"
            };
            format!("{} {}", mark, STEP_LABELS[i])
        })
        .collect();
    let mut total = 0;
    for (i, l) in labels.iter().enumerate() {
        total += text_w(l) + 2;
        if i > 0 {
            total += 3;
        }
    }
    if total <= w {
        let mut cx = x;
        for (i, l) in labels.iter().enumerate() {
            if i > 0 {
                cx = c.put_str(cx, y, " ─ ", Style::new(pal.muted, pal.paper), 3);
            }
            if i < step {
                cx = c.chip(cx, y, l, pal.ink, pal.green_bg, true, limit);
            } else if i == step {
                cx = c.chip(cx, y, l, pal.ink, pal.gold, true, limit);
            } else {
                cx = c.chip(cx, y, l, pal.muted, pal.alt, false, limit);
            }
        }
        return;
    }
    // Compact numbered chips.
    let current = format!("{} {}", step + 1, STEP_LABELS[step]);
    let tail_w = if step > 0 && step < 4 { text_w(&current) + 2 } else { 0 };
    let reserve = if step > 0 && step < 4 { tail_w + 1 } else { 0 };
    let mut cx = x;
    for i in 0..5 {
        let txt = if i < step {
            "✓".to_string()
        } else {
            format!("{}", i + 1)
        };
        let need = text_w(&txt) + 2;
        if cx + need > limit - reserve {
            break;
        }
        if i < step {
            cx = c.chip(cx, y, &txt, pal.ink, pal.green_bg, true, limit);
        } else if i == step {
            cx = c.chip(cx, y, &txt, pal.ink, pal.gold, true, limit);
        } else {
            cx = c.chip(cx, y, &txt, pal.muted, pal.alt, false, limit);
        }
        cx += 1;
    }
    if step > 0 && step < 4 && limit - cx >= tail_w {
        c.chip(cx, y, &current, pal.ink, pal.gold, true, limit);
    }
}

pub fn draw_footer(c: &mut Canvas, lay: &Layout, hints: &[(&str, &str)], pal: &Palette) {
    let y = lay.footer_y;
    let x0 = lay.mx;
    let w = lay.w - 2 * lay.mx;
    c.fill_rect(x0, y, w, 1, Style::new(pal.muted, pal.paper), ' ');
    let mut x = x0;
    let limit = x0 + w;
    for (i, (key, desc)) in hints.iter().enumerate() {
        let kw = text_w(key) + 2;
        let dw = text_w(desc);
        let need = kw + 1 + dw + if i > 0 { 2 } else { 0 };
        if x + need > limit {
            break;
        }
        if i > 0 {
            x += 2;
        }
        x = c.chip(x, y, key, pal.paper, pal.ink, true, limit);
        x = c.put_str(x, y, " ", Style::new(pal.muted, pal.paper), 1);
        x = c.put_str(x, y, desc, Style::new(pal.muted, pal.paper), limit - x);
    }
}

/// Draw the big content panel with inked title tab and red OOBE stamp.
pub fn draw_panel_chrome(c: &mut Canvas, lay: &Layout, step: usize, pal: &Palette) {
    c.panel(
        lay.px,
        lay.py,
        lay.pw,
        lay.ph,
        Style::new(pal.ink, pal.card),
        Style::new(pal.ink, pal.card),
        pal,
        lay.shadow,
    );
    // Title tab over the top border.
    let title = format!(" {} / 5 · {} ", step + 1, STEP_TITLES[step]);
    let title_fit = trim_to(&title, lay.pw - 14);
    let title_style = Style::new(pal.ink, pal.card).bold();
    c.put_char(lay.px + 1, lay.py, '▌', Style::new(pal.gold, pal.card).bold());
    c.put_str(lay.px + 2, lay.py, &title_fit, title_style, lay.pw - 4);
    let tx = lay.px + 2 + text_w(&title_fit);
    // Top-right stamp.
    let stamp = " OOBE ";
    let sw = text_w(stamp) + 1;
    if lay.pw >= 46 {
        let sx = lay.px + lay.pw - 2 - sw;
        if sx > tx + 2 {
            c.fill_rect(sx, lay.py, sw, 1, Style::new(pal.crimson, pal.crimson_bg), ' ');
            c.put_str(sx + 1, lay.py, "OOBE", Style::new(pal.crimson, pal.crimson_bg).bold(), sw - 1);
            c.put_char(sx - 1, lay.py, '━', Style::new(pal.crimson, pal.card).bold());
        }
    }
}

pub fn draw_sidebar(c: &mut Canvas, lay: &Layout, step: usize, pal: &Palette) {
    if !lay.sidebar {
        return;
    }
    let x = lay.ix;
    let y = lay.iy;
    let w = 28;
    let h = lay.ih;
    c.panel(
        x,
        y,
        w,
        h,
        Style::new(pal.ink, pal.alt),
        Style::new(pal.ink, pal.alt),
        pal,
        false,
    );
    let ix = x + 2;
    let iw = w - 4;
    let mut doc: Vec<DocLine> = Vec::new();
    doc.push(dl(vec![sp(
        " 墨团提示 ",
        Style::new(pal.crimson, pal.crimson_bg).bold(),
    )]));
    doc.push(blank());
    doc.push(dl(vec![sp(
        SIDEBAR_TIPS[step.min(4)],
        Style::new(pal.ink, pal.alt),
    )]));
    doc.push(blank());
    let rule = "━".repeat(iw.max(1) as usize);
    doc.push(dl(vec![sp(rule, Style::new(pal.gold, pal.alt).bold())]));
    doc.push(blank());
    doc.push(dl(vec![
        sp("当前进度 ", Style::new(pal.muted, pal.alt)),
        sp(
            format!("{}/5", step + 1),
            Style::new(pal.ink, pal.alt).bold(),
        ),
    ]));
    doc.push(dl(vec![sp(
        STEP_LABELS[step.min(4)],
        Style::new(pal.crimson, pal.alt).bold(),
    )]));
    render_doc(c, &doc, ix, y + 1, iw, h - 2);
}

pub fn centered_notice(c: &mut Canvas, w: i32, h: i32, pal: &Palette, lines: &[&str]) {
    let style = Style::new(pal.ink, pal.paper);
    c.fill_rect(0, 0, c.w, c.h, style, ' ');
    let top = ((h - lines.len() as i32) / 2).max(0);
    for (i, l) in lines.iter().enumerate() {
        let fit = trim_to(l, (w - 2).max(1));
        let x = ((w - text_w(&fit)) / 2).max(0);
        c.put_str(x, top + i as i32, &fit, style.bold(), w);
    }
    let _ = (w, h);
}
