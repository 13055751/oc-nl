//! Screen composition for the OOBE TUI.

use super::app::{display_path, App, CheckRow};
use super::canvas::{
    blank, char_w, dc, dl, doc_height, fit_text, pad_text, render_doc, sp, text_w, Canvas, Col,
    DocLine, Palette, Style,
};
use super::layout::{
    centered_notice, draw_footer, draw_header, draw_panel_chrome, draw_sidebar, Layout,
};
use crate::config::config_path;
use crate::models;
use crate::triggers;

pub fn render(app: &App, w: u16, h: u16) -> Canvas {
    let w = w as i32;
    let h = h as i32;
    let pal = app.pal;
    let mut c = Canvas::new(w, h, Style::new(pal.ink, pal.paper));
    if w < 30 || h < 9 {
        centered_notice(
            &mut c,
            w,
            h,
            &pal,
            &[
                "oc-nl 配置向导",
                "终端窗口太小",
                "请放大到至少 30×9",
                "或按 Ctrl+C 退出",
            ],
        );
        return c;
    }
    let lay = Layout::compute(w, h);
    draw_header(&mut c, &lay, app.step, &app.cfg.model.model, &pal);
    draw_panel_chrome(&mut c, &lay, app.step, &pal);
    draw_sidebar(&mut c, &lay, app.step, &pal);

    match app.step {
        0 => draw_welcome(&mut c, &lay, app),
        1 => draw_model(&mut c, &lay, app),
        2 => draw_ping(&mut c, &lay, app),
        3 => draw_triggers(&mut c, &lay, app),
        _ => draw_done(&mut c, &lay, app),
    }
    draw_footer(&mut c, &lay, &app.hints(), &pal);
    c
}

fn in_view(y: i32, top: i32, height: i32) -> bool {
    y >= top && y < top + height
}

fn error_line(c: &mut Canvas, x: i32, y: i32, w: i32, err: &str, pal: &Palette) {
    let bg = pal.card;
    let mut cx = c.chip(x, y, "!", pal.paper, pal.crimson, true, x + w);
    cx = c.put_str(cx, y, " ", Style::new(pal.ink, bg), 1);
    let fit = fit_text(err, (x + w - cx).max(0));
    c.put_str(cx, y, &fit, Style::new(pal.crimson, bg).bold(), x + w - cx);
}

// ---------- Step 0: Welcome ----------

fn check_doc_lines(checks: &[CheckRow], pal: &Palette, width: i32) -> Vec<DocLine> {
    let mut out = Vec::new();
    let bg = pal.card;
    for chk in checks {
        let (badge, bfg, bbg) = if chk.ok {
            (" 通过 ", pal.ink, pal.green_bg)
        } else {
            (" 提示 ", pal.ink, pal.amber_bg)
        };
        let label_w = if width >= 44 { 10 } else { 0 };
        let mut spans = vec![sp(badge, Style::new(bfg, bbg).bold())];
        if label_w > 0 {
            spans.push(sp(
                format!(" {}", pad_text(&chk.label, label_w)),
                Style::new(pal.ink, bg).bold(),
            ));
            spans.push(sp(" ", Style::new(pal.ink, bg)));
            spans.push(sp(chk.value.clone(), Style::new(pal.muted, bg)));
        } else {
            spans.push(sp(
                format!(" {}", chk.label),
                Style::new(pal.ink, bg).bold(),
            ));
            spans.push(sp(format!(" · {}", chk.value), Style::new(pal.muted, bg)));
        }
        out.push(dl(spans));
    }
    out
}

fn section_bar(text: &str, width: i32, pal: &Palette, bg: Col) -> DocLine {
    let mut bar = format!(" {} ", text);
    let tw = text_w(&bar);
    if width > tw + 1 {
        bar.push_str(&" ".repeat((width - tw) as usize));
    }
    dl(vec![sp(bar, Style::new(pal.ink, bg).bold())])
}

fn draw_welcome(c: &mut Canvas, lay: &Layout, app: &App) {
    let pal = &app.pal;
    let (x, y, w, h) = (lay.cx, lay.cy, lay.cw, lay.ch);
    let bg = pal.card;
    let checks = app.checks(w, h);
    let ink = Style::new(pal.ink, bg);

    let mut full: Vec<DocLine> = Vec::new();
    full.push(dc(vec![sp(
        " 首次配置向导 · OOBE ",
        Style::new(pal.crimson, pal.crimson_bg).bold(),
    )]));
    if h >= 15 {
        full.push(dc(vec![
            sp("  oc-nl  ", Style::new(pal.card, pal.ink).bold()),
            sp("  欢迎使用", Style::new(pal.ink, pal.card).bold().underline()),
        ]));
        full.push(dc(vec![sp(
            "自然语言直接多步执行 · 同一终端记住上下文",
            Style::new(pal.muted, bg),
        )]));
        full.push(blank());
    } else {
        full.push(dc(vec![
            sp("  oc-nl  ", Style::new(pal.card, pal.ink).bold()),
            sp("  欢迎使用", Style::new(pal.ink, bg).bold()),
        ]));
    }
    if h >= 25 {
        let rule_w = w.min(48).max(8) as usize;
        full.push(dc(vec![sp(
            "━".repeat(rule_w),
            Style::new(pal.crimson, bg).bold(),
        )]));
        full.push(blank());
    }
    if h >= 13 {
        let bar_text = if w >= 34 {
            "环境自检 · 以下项目已自动检测"
        } else {
            "环境自检"
        };
        full.push(section_bar(bar_text, w, pal, pal.alt));
        full.push(blank());
    }
    full.extend(check_doc_lines(&checks, pal, w));
    full.push(blank());
    full.push(dc(vec![sp(
        " 按 Enter 开始配置 → ",
        Style::new(pal.ink, pal.gold).bold(),
    )]));
    if h >= 18 {
        full.push(blank());
        full.push(dc(vec![sp(
            "所有设置保存在 ~/.config/oc-nl/config.toml，随时可用 oc-nl setup 重新打开。",
            Style::new(pal.muted, bg),
        )]));
    }

    if doc_height(&full, w) <= h {
        render_doc(c, &full, x, y, w, h);
        return;
    }

    // Compact fallback: title, as many checks as fit, then the call-to-action.
    let mut doc: Vec<DocLine> = Vec::new();
    doc.push(dl(vec![
        sp(" 首次配置向导 ", Style::new(pal.crimson, pal.crimson_bg).bold()),
        sp(" ", ink),
        sp(" oc-nl ", Style::new(pal.card, pal.ink).bold()),
    ]));
    let cta = dc(vec![sp(
        " 按 Enter 开始配置 → ",
        Style::new(pal.ink, pal.gold).bold(),
    )]);
    let reserved = doc_height(&[cta.clone()], w) + 1;
    let budget = (h - doc_height(&doc, w) - reserved).max(0);
    let mut used = 0;
    for chk in &checks {
        let line = check_doc_lines(std::slice::from_ref(chk), pal, w);
        let lh = doc_height(&line, w);
        if used + lh > budget {
            break;
        }
        used += lh;
        doc.extend(line);
    }
    doc.push(blank());
    doc.push(cta);
    render_doc(c, &doc, x, y, w, h);
}

// ---------- Shared bar control ----------

#[allow(clippy::too_many_arguments)]
fn draw_bar(
    c: &mut Canvas,
    x: i32,
    y: i32,
    w: i32,
    text: &str,
    focused: bool,
    pal: &Palette,
    cursor: Option<usize>,
    mask: bool,
) {
    let bg = if focused { pal.gold } else { pal.alt };
    let style = if focused {
        Style::new(pal.ink, bg).bold()
    } else {
        Style::new(pal.ink, bg)
    };
    c.fill_rect(x, y, w, 1, Style::new(pal.ink, bg), ' ');
    if w <= 2 {
        return;
    }
    let inner = w - 2;
    let raw: Vec<char> = text.chars().collect();
    let shown: Vec<char> = if mask {
        raw.iter()
            .map(|ch| if *ch == ' ' { ' ' } else { '*' })
            .collect()
    } else {
        raw.clone()
    };
    if let Some(cur) = cursor {
        let cur = cur.min(shown.len());
        let mut left = 0usize;
        loop {
            let wl: i32 = shown[left..cur]
                .iter()
                .map(|ch| char_w(*ch).max(0))
                .sum();
            if wl <= inner - 1 || left >= cur {
                break;
            }
            left += 1;
        }
        let mut cx = x + 1;
        let limit = x + w - 1;
        let mut i = left;
        while i < shown.len() {
            let ch = shown[i];
            let cw = char_w(ch).max(1);
            if cx + cw > limit {
                break;
            }
            if i == cur {
                let cst = Style::new(bg, pal.ink).bold();
                c.put_char(cx, y, ch, cst);
            } else {
                c.put_char(cx, y, ch, style);
            }
            cx += cw;
            i += 1;
        }
        if cur >= shown.len() && cx < limit {
            c.put_char(cx, y, ' ', Style::new(pal.gold, pal.ink));
        }
    } else {
        let s: String = shown.into_iter().collect();
        let fit = fit_text(&s, inner);
        c.put_str(x + 1, y, &fit, style, inner);
    }
}

fn mouse_hint_line(c: &mut Canvas, x: i32, y: i32, w: i32, text: &str, pal: &Palette) {
    let fit = fit_text(text, w);
    c.put_str(x, y, &fit, Style::new(pal.muted, pal.card), w);
}

// ---------- Step 1: Model & gateway ----------

fn model_form_labels() -> [&'static str; 6] {
    [
        "基础地址  Base URL",
        "API Key",
        "主模型  Primary",
        "备用模型  Fallback",
        "推理强度  Effort",
        "超时秒数  Timeout",
    ]
}

fn model_value_strings(app: &App) -> [String; 6] {
    let m = &app.cfg.model;
    let key_shown = if m.api_key == "public" {
        "public".to_string()
    } else {
        format!("{}（已隐藏）", "*".repeat(m.api_key.chars().count().min(12)))
    };
    let primary = format!("{}  ·  {}", models::display_name(&m.model), m.model);
    let fallback = if m.fallback.is_empty() {
        "（无备用模型）按 Enter 选择".to_string()
    } else {
        m.fallback.join(" → ")
    };
    let effort = format!("< {} >   Enter / ← → 切换", m.effort);
    [
        m.base_url.clone(),
        key_shown,
        primary,
        fallback,
        effort,
        format!("{} 秒", m.timeout_secs),
    ]
}

fn draw_model(c: &mut Canvas, lay: &Layout, app: &App) {
    if app.picker.is_some() {
        draw_picker(c, lay, app);
        return;
    }
    let pal = &app.pal;
    let (x, y, w, h) = (lay.cx, lay.cy, lay.cw, lay.ch);
    let bg = pal.card;
    let narrow = w < 56;
    let labels = model_form_labels();
    let values = model_value_strings(app);
    let err_h = if app.error.is_some() { 1 } else { 0 };
    let view_h = (h - err_h).max(1);
    let block_h = if narrow { 2 } else { 1 };
    let gap = if !narrow && view_h >= 16 { 1 } else { 0 };
    let row_h = block_h + gap;
    let total_h = 6 * row_h - gap;

    let focus = app.field.min(5);
    let f_start = focus as i32 * row_h;
    let f_end = f_start + block_h;
    let mut offset = 0;
    if f_end > view_h {
        offset = f_end - view_h;
    }
    if offset > f_start {
        offset = f_start;
    }
    if total_h <= view_h {
        offset = 0;
    }

    let label_w = if narrow { 0 } else { 24.min(w / 2) };
    for i in 0..6 {
        let fy = y + i as i32 * row_h - offset;
        let focused = i == focus;
        let label_style = if focused {
            Style::new(pal.crimson, bg).bold()
        } else {
            Style::new(pal.ink, bg)
        };
        if narrow {
            if in_view(fy, y, view_h) {
                c.fill_rect(x, fy, w, 1, Style::new(pal.ink, bg), ' ');
                let marker = if focused { "▸ " } else { "  " };
                let mut cx = c.put_str(
                    x,
                    fy,
                    marker,
                    Style::new(pal.crimson, bg).bold(),
                    w,
                );
                cx = c.put_str(cx, fy, labels[i], label_style, x + w - cx);
                let _ = cx;
            }
            let by = fy + 1;
            if in_view(by, y, view_h) {
                let bx = x + 2;
                let bw = (w - 2).max(4);
                if focused {
                    if let Some(target) = app.editing {
                        if edit_matches(target, i) {
                            let mask = matches!(target, super::app::EditTarget::ApiKey)
                                && app.cfg.model.api_key != "public";
                            draw_bar(
                                c,
                                bx,
                                by,
                                bw,
                                &app.input.value(),
                                true,
                                pal,
                                Some(app.input.cursor),
                                mask,
                            );
                            continue;
                        }
                    }
                }
                draw_bar(c, bx, by, bw, &values[i], focused, pal, None, false);
            }
        } else {
            if !in_view(fy, y, view_h) {
                continue;
            }
            c.fill_rect(x, fy, w, 1, Style::new(pal.ink, bg), ' ');
            let mut cx = x;
            let marker = if focused { "▸ " } else { "  " };
            cx = c.put_str(
                cx,
                fy,
                marker,
                Style::new(pal.crimson, bg).bold(),
                label_w,
            );
            let lab = fit_text(labels[i], (label_w - 2).max(0));
            c.put_str(x + 2, fy, &lab, label_style, (label_w - 2).max(0));
            let bx = x + label_w;
            let bw = (w - label_w).max(8);
            if focused {
                if let Some(target) = app.editing {
                    if edit_matches(target, i) {
                        let mask = matches!(target, super::app::EditTarget::ApiKey)
                            && app.cfg.model.api_key != "public";
                        draw_bar(
                            c,
                            bx,
                            fy,
                            bw,
                            &app.input.value(),
                            true,
                            pal,
                            Some(app.input.cursor),
                            mask,
                        );
                        continue;
                    }
                }
            }
            draw_bar(c, bx, fy, bw, &values[i], focused, pal, None, false);
        }
    }

    let bottom_hint_y = y + view_h;
    if let Some(err) = &app.error {
        error_line(c, x, y + h - 1, w, err, pal);
    } else if total_h < view_h && y + view_h - 1 > y + total_h - offset {
        mouse_hint_line(
            c,
            x,
            y + view_h - 1,
            w,
            "提示：免费模型无需真实 Key，保持 public 即可 · 备用模型按顺序自动接管",
            pal,
        );
    }
    let _ = bottom_hint_y;
}

fn edit_matches(target: super::app::EditTarget, field: usize) -> bool {
    use super::app::EditTarget::*;
    matches!(
        (target, field),
        (BaseUrl, 0) | (ApiKey, 1) | (Timeout, 5)
    )
}

fn draw_picker(c: &mut Canvas, lay: &Layout, app: &App) {
    let pal = &app.pal;
    let (x, y, w, h) = (lay.cx, lay.cy, lay.cw, lay.ch);
    let bg = pal.card;
    let picker = match app.picker.as_ref() {
        Some(p) => p,
        None => return,
    };
    let list = models::builtin_models();
    if list.is_empty() {
        return;
    }
    let title = if picker.multi {
        "选择备用模型 · 按数字顺序依次接管"
    } else {
        "选择主模型 · Primary Model"
    };
    let header = if picker.multi {
        format!(
            "{}  ·  已选 {} 个  ·  {}/{}",
            title,
            app.cfg.model.fallback.len(),
            picker.cursor.min(list.len() - 1) + 1,
            list.len()
        )
    } else {
        format!(
            "{}  ·  {}/{}",
            title,
            picker.cursor.min(list.len() - 1) + 1,
            list.len()
        )
    };
    c.put_str(x, y, &fit_text(&header, w), Style::new(pal.ink, bg).bold(), w);
    if h >= 2 {
        let sep: String = "━".repeat(w.max(1).min(200) as usize);
        c.put_str(x, y + 1, &fit_text(&sep, w), Style::new(pal.gold, bg).bold(), w);
    }
    let list_top = y + 2;
    let list_h = (h - 2).max(1);
    let row_h = if list_h >= 14 && w >= 72 { 2 } else { 1 };
    let visible = ((list_h / row_h) as usize).max(1);
    let cursor = picker.cursor.min(list.len() - 1);
    let first = if cursor >= visible {
        cursor + 1 - visible
    } else {
        0
    };
    for (vi, idx) in (first..list.len()).enumerate() {
        let row_y = list_top + vi as i32 * row_h;
        if row_y + row_h > list_top + list_h {
            break;
        }
        let m = &list[idx];
        let focused = idx == cursor;
        let sel_pos = if picker.multi {
            app.cfg.model.fallback.iter().position(|mid| mid == &m.id)
        } else if app.cfg.model.model == m.id {
            Some(0)
        } else {
            None
        };
        let row_bg = if focused {
            pal.gold
        } else if sel_pos.is_some() {
            pal.green_bg
        } else if idx % 2 == 1 {
            pal.alt
        } else {
            pal.card
        };
        c.fill_rect(x, row_y, w, row_h, Style::new(pal.ink, row_bg), ' ');
        let text_style = if focused {
            Style::new(pal.ink, row_bg).bold()
        } else {
            Style::new(pal.ink, row_bg)
        };
        let sub_style = if focused {
            Style::new(pal.ink, row_bg)
        } else {
            Style::new(pal.muted, row_bg)
        };
        let marker = if picker.multi {
            match sel_pos {
                Some(p) => format!("[{}]", p + 1),
                None => "[ ]".to_string(),
            }
        } else if sel_pos.is_some() {
            "(*)".to_string()
        } else {
            "( )".to_string()
        };
        let mut cx = c.put_str(x, row_y, &marker, text_style, w);
        cx = c.put_str(cx, row_y, " ", text_style, x + w - cx);
        let name = fit_text(&m.name, (w - (cx - x) - if row_h == 1 { 24 } else { 12 }).max(8));
        cx = c.put_str(cx, row_y, &name, text_style, x + w - cx);
        let free = " FREE ";
        if cx + text_w(free) + 1 <= x + w {
            cx = c.chip(cx, row_y, "FREE", pal.ink, pal.green_bg, true, x + w);
        }
        if row_h == 2 || w >= 64 {
            let note = fit_text(&format!("  {}", m.note), x + w - cx);
            if !note.is_empty() {
                let _ = c.put_str(cx, row_y, &note, sub_style, x + w - cx);
            }
        }
        if row_h == 2 {
            let line2 = format!(
                "    {}  ·  上下文 {} / 输出 {}  ·  {}",
                m.id,
                models::format_context(m.context),
                models::format_context(m.output),
                if m.capabilities.is_empty() {
                    "基础对话".to_string()
                } else {
                    m.capabilities.join(" / ")
                }
            );
            let fit = fit_text(&line2, w);
            c.put_str(x, row_y + 1, &fit, sub_style, w);
        } else if w >= 48 {
            let line2 = format!("  {}", m.id);
            // On single-line rows show the id right after the name when there is room.
            let name_end = cx;
            let id_w = text_w(&line2);
            if name_end + id_w + 1 <= x + w {
                let _ = c.put_str(name_end, row_y, &line2, sub_style, x + w - name_end);
            }
        }
    }
}

// ---------- Step 2: Connectivity test ----------

fn draw_ping(c: &mut Canvas, lay: &Layout, app: &App) {
    let pal = &app.pal;
    let (x, y, w, h) = (lay.cx, lay.cy, lay.cw, lay.ch);
    let bg = pal.card;
    let mut top: Vec<DocLine> = Vec::new();
    top.push(dl(vec![sp(
        "真实请求一次推理网关",
        Style::new(pal.ink, bg).bold(),
    )]));
    top.push(dl(vec![sp(
        "发送一句极短的测试消息，确认网关、API Key、所选模型与网络都可用。",
        Style::new(pal.muted, bg),
    )]));
    top.push(blank());
    top.push(dl(vec![
        sp("主模型  ", Style::new(pal.muted, bg)),
        sp(format!(" {} ", app.cfg.model.model), Style::new(pal.ink, pal.alt).bold()),
        sp("   ", Style::new(pal.ink, bg)),
        sp(
            format!("超时 {}s", app.cfg.model.timeout_secs),
            Style::new(pal.muted, bg),
        ),
    ]));
    top.push(dl(vec![sp(
        format!("网关    {}", app.cfg.model.base_url),
        Style::new(pal.muted, bg).dim(),
    )]));
    let top_h = render_doc(c, &top, x, y, w, h);
    let card_y = y + top_h + 1;
    let avail = y + h - card_y;
    if avail < 4 {
        return;
    }

    let (fill, body): (Col, Vec<DocLine>) = if app.ping_pending() {
        let spinner = if pal.mode == super::canvas::ColorMode::Basic {
            let frames = ['|', '/', '-', '\\'];
            frames[(app.frame as usize) % frames.len()].to_string()
        } else {
            let frames = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
            frames[(app.frame as usize) % frames.len()].to_string()
        };
        let elapsed = app
            .ping
            .as_ref()
            .map(|p| p.started.elapsed().as_secs())
            .unwrap_or(0);
        let body = vec![
            dl(vec![sp(
                format!("{}  正在请求网关…  已等待 {}s", spinner, elapsed),
                Style::new(pal.ink, pal.sky).bold(),
            )]),
            dl(vec![sp(
                "收到响应后会自动显示结果；按 Esc 可取消测试，按 Tab 可跳过。",
                Style::new(pal.muted, pal.sky),
            )]),
        ];
        (pal.sky, body)
    } else if let Some(p) = &app.ping {
        match &p.done {
            Some(res) if res.ok => {
                let body = vec![
                    dl(vec![
                        sp(" 通过 ", Style::new(pal.card, pal.green).bold()),
                        sp(
                            format!("  连接成功 · 延迟 {} ms", res.latency_ms),
                            Style::new(pal.ink, pal.green_bg).bold(),
                        ),
                    ]),
                    dl(vec![sp(
                        format!("模型 {} 已就绪。按 Tab 或 → 继续下一步。", res.model),
                        Style::new(pal.muted, pal.green_bg),
                    )]),
                ];
                (pal.green_bg, body)
            }
            Some(res) => {
                let err = res
                    .error
                    .clone()
                    .unwrap_or_else(|| "未知错误".to_string());
                let mut body = vec![
                    dl(vec![
                        sp(" 未通过 ", Style::new(pal.card, pal.crimson).bold()),
                        sp(
                            format!("  连通性测试失败 · {} ms", res.latency_ms),
                            Style::new(pal.ink, pal.amber_bg).bold(),
                        ),
                    ]),
                    dl(vec![sp(err, Style::new(pal.ink, pal.amber_bg))]),
                    blank(),
                ];
                body.push(dl(vec![sp(
                    "免费模型高峰期可能返回 429 限流，这是正常现象；正式使用时 oc-nl 会自动切换备用模型。",
                    Style::new(pal.muted, pal.amber_bg),
                )]));
                if !app.cfg.model.fallback.is_empty() {
                    body.push(dl(vec![sp(
                        format!("备用顺序：{}", app.cfg.model.fallback.join(" → ")),
                        Style::new(pal.muted, pal.amber_bg),
                    )]));
                }
                body.push(dl(vec![sp(
                    "可按 r 重新测试，或按 Tab 跳过，稍后在配置台里再测。",
                    Style::new(pal.ink, pal.amber_bg).bold(),
                )]));
                (pal.amber_bg, body)
            }
            None => {
                let body = vec![dl(vec![sp(
                    "尚未得到测试结果。",
                    Style::new(pal.ink, pal.alt),
                )])];
                (pal.alt, body)
            }
        }
    } else {
        let body = vec![
            dl(vec![sp(
                "已取消或尚未测试。",
                Style::new(pal.ink, pal.alt).bold(),
            )]),
            dl(vec![sp(
                "按 r 开始连通性测试，或按 Tab 直接跳过。",
                Style::new(pal.muted, pal.alt),
            )]),
        ];
        (pal.alt, body)
    };
    let inner_w = (w - 4).max(6);
    let need = doc_height(&body, inner_w) + 2;
    let bh = need.min(avail).max(3);
    c.panel(x, card_y, w, bh, Style::new(pal.ink, fill), Style::new(pal.ink, fill), pal, false);
    render_doc(c, &body, x + 2, card_y + 1, inner_w, bh - 2);

    // Fallback chain summary underneath when there is room.
    let below = card_y + bh + 1;
    if below < y + h && !app.cfg.model.fallback.is_empty() {
        let chain = format!(
            "请求顺序：{} → {}",
            app.cfg.model.model,
            app.cfg.model.fallback.join(" → ")
        );
        let fit = fit_text(&chain, w);
        c.put_str(x, below, &fit, Style::new(pal.muted, bg), w);
    }
}

// ---------- Step 3: Triggers ----------

fn draw_triggers(c: &mut Canvas, lay: &Layout, app: &App) {
    if app.prefix_mode {
        draw_prefix_editor(c, lay, app);
        return;
    }
    let pal = &app.pal;
    let (x, y, w, h) = (lay.cx, lay.cy, lay.cw, lay.ch);
    let bg = pal.card;
    let narrow = w < 58;
    let err_h = if app.error.is_some() { 1 } else { 0 };
    let view_h = (h - err_h).max(1);
    let block_h = if narrow { 2 } else { 1 };
    let row_h = block_h;
    let items: [&str; 5] = [
        "插件总开关  Enabled",
        "中文自然语言识别",
        "英文最少词数",
        "忽略前缀  Ignore Prefixes",
        "恢复默认触发规则",
    ];
    let focus = app.field.min(4);
    let total_h = 5 * row_h;
    let mut offset = 0;
    let f_start = focus as i32 * row_h;
    let f_end = f_start + block_h;
    if f_end > view_h {
        offset = f_end - view_h;
    }
    if offset > f_start {
        offset = f_start;
    }
    if total_h <= view_h {
        offset = 0;
    }
    let label_w = if narrow { 0 } else { 26.min(w / 2) };

    for i in 0..5 {
        let fy = y + i as i32 * row_h - offset;
        let focused = i == focus;
        let row_bg = if focused { pal.alt } else { bg };
        let label_style = if focused {
            Style::new(pal.crimson, row_bg).bold()
        } else {
            Style::new(pal.ink, row_bg)
        };
        let muted_style = Style::new(pal.muted, row_bg);
        if narrow {
            if in_view(fy, y, view_h) {
                c.fill_rect(x, fy, w, 1, Style::new(pal.ink, row_bg), ' ');
                let marker = if focused { "▸ " } else { "  " };
                let cx = c.put_str(x, fy, marker, Style::new(pal.crimson, row_bg).bold(), w);
                c.put_str(cx, fy, items[i], label_style, x + w - cx);
            }
            let cy = fy + 1;
            if in_view(cy, y, view_h) {
                c.fill_rect(x + 2, cy, (w - 2).max(4), 1, Style::new(pal.ink, row_bg), ' ');
                draw_trigger_control(c, app, i, x + 2, cy, (w - 2).max(4), pal, row_bg, focused);
            }
        } else {
            if !in_view(fy, y, view_h) {
                continue;
            }
            c.fill_rect(x, fy, w, 1, Style::new(pal.ink, row_bg), ' ');
            let marker = if focused { "▸ " } else { "  " };
            let mut cx = c.put_str(x, fy, marker, Style::new(pal.crimson, row_bg).bold(), label_w);
            let lab = fit_text(items[i], (label_w - 2).max(0));
            cx = c.put_str(x + 2, fy, &lab, label_style, (label_w - 2).max(0));
            let _ = cx;
            let bx = x + label_w;
            let bw = (w - label_w).max(8);
            draw_trigger_control(c, app, i, bx, fy, bw, pal, row_bg, focused);
            let _ = muted_style;
        }
    }

    // Preview box below items if there is room.
    let after = y + total_h - offset + 1;
    if after + 4 <= y + view_h {
        let samples = [
            "查看占用 8080 端口的进程",
            "git status",
            "please list all files here",
        ];
        let box_w = w;
        let inner_w = (box_w - 4).max(6);
        let mut doc: Vec<DocLine> = Vec::new();
        doc.push(dl(vec![sp(
            "触发预示  Triggers Preview",
            Style::new(pal.ink, pal.alt).bold(),
        )]));
        for sample in samples {
            let d = triggers::check(sample, &app.cfg.triggers);
            let verdict = if d.intercept {
                " 交给 oc-nl 代理 "
            } else {
                " 直接放行 "
            };
            let (vfg, vbg) = if d.intercept {
                (pal.ink, pal.gold)
            } else {
                (pal.ink, pal.sky)
            };
            doc.push(dl(vec![
                sp(format!(" {} ", sample), Style::new(pal.ink, pal.alt)),
                sp("  →  ", Style::new(pal.muted, pal.alt)),
                sp(verdict, Style::new(vfg, vbg).bold()),
                sp(format!("  {}", d.reason), Style::new(pal.muted, pal.alt)),
            ]));
        }
        let need = doc_height(&doc, inner_w) + 2;
        let rem = y + view_h - after;
        if rem >= need.min(5) {
            let bh = need.min(rem);
            c.panel(x, after, box_w, bh, Style::new(pal.ink, pal.alt), Style::new(pal.ink, pal.alt), pal, false);
            render_doc(c, &doc, x + 2, after + 1, inner_w, bh - 2);
        }
    }

    if let Some(err) = &app.error {
        error_line(c, x, y + h - 1, w, err, pal);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_trigger_control(
    c: &mut Canvas,
    app: &App,
    i: usize,
    x: i32,
    y: i32,
    w: i32,
    pal: &Palette,
    row_bg: Col,
    focused: bool,
) {
    let limit = x + w;
    let muted = Style::new(pal.muted, row_bg);
    let ink = Style::new(pal.ink, row_bg);
    match i {
        0 | 1 => {
            let on = if i == 0 {
                app.cfg.enabled
            } else {
                app.cfg.triggers.chinese
            };
            let (txt, bg, fg) = if on {
                (" 已开启 ", pal.green_bg, pal.ink)
            } else {
                (" 已关闭 ", pal.crimson_bg, pal.crimson)
            };
            let mut cx = c.chip(x, y, txt.trim(), fg, bg, true, limit);
            let desc = if i == 0 {
                "总开关；关闭后所有输入直接执行"
            } else {
                "含汉字的输入会交给代理多步执行"
            };
            if w > 34 {
                cx = c.put_str(cx, y, "  ", muted, limit - cx);
                c.put_str(cx, y, &fit_text(desc, limit - cx), muted, limit - cx);
            }
        }
        2 => {
            let cur = app.cfg.triggers.english_min_words;
            let mut cx = c.chip(x, y, "-", pal.ink, pal.alt, true, limit);
            let num = format!(" {} ", cur);
            let nbg = if focused { pal.gold } else { pal.alt };
            let nst = Style::new(pal.ink, nbg).bold();
            let mut nx = cx;
            let nw = text_w(&num);
            if nx + nw <= limit {
                c.fill_rect(nx, y, nw, 1, nst, ' ');
                c.put_str(nx, y, &num, nst, nw);
                nx += nw;
            }
            cx = c.chip(nx, y, "+", pal.ink, pal.alt, true, limit);
            if focused {
                cx = c.put_str(cx, y, " ", muted, 1);
                c.put_str(cx, y, &fit_text("←/→ 调整 · 1–8 词", limit - cx), muted, limit - cx);
            }
        }
        3 => {
            let n = app.cfg.triggers.ignore_prefixes.len();
            let mut cx = c.put_str(x, y, &format!("{} 项", n), ink.bold(), w);
            if focused || w > 36 {
                cx = c.put_str(cx, y, "  ", muted, limit - cx);
                let tip = if focused {
                    "按 Enter 编辑列表（添加 / 删除 / 修改）"
                } else {
                    "这些前缀开头的输入直接执行"
                };
                c.put_str(cx, y, &fit_text(tip, limit - cx), muted, limit - cx);
            }
        }
        _ => {
            let st = if focused {
                Style::new(pal.crimson, row_bg).bold()
            } else {
                Style::new(pal.ink, row_bg)
            };
            let cx = c.put_str(x, y, "恢复默认", st, w);
            if w > 24 {
                c.put_str(
                    cx,
                    y,
                    &fit_text("  按 Enter 重置中文/英文/前缀规则", limit - cx),
                    muted,
                    limit - cx,
                );
            }
        }
    }
    let _ = (pal, row_bg);
}

fn draw_prefix_editor(c: &mut Canvas, lay: &Layout, app: &App) {
    let pal = &app.pal;
    let (x, y, w, h) = (lay.cx, lay.cy, lay.cw, lay.ch);
    let bg = pal.card;
    let prefixes = &app.cfg.triggers.ignore_prefixes;
    let len = prefixes.len();
    let total = len + 1;
    let editing = app.editing.is_some();
    let bottom_rows = (if editing { 2 } else { 1 }) + (if app.error.is_some() { 1 } else { 0 });
    let tail = bottom_rows.min((h - 2).max(0));
    let list_h = (h - 2 - tail).max(1);

    c.fill_rect(x, y, w, 1, Style::new(pal.ink, bg), ' ');
    let head = format!(
        "编辑忽略前缀  ·  共 {} 项  ·  Esc 返回",
        len
    );
    c.put_str(x, y, &fit_text(&head, w), Style::new(pal.ink, bg).bold(), w);
    if h >= 2 {
        mouse_hint_line(
            c,
            x,
            y + 1,
            w,
            "前缀开头的输入会直接执行；空格在列表里显示为 ·",
            pal,
        );
    }
    let list_top = y + 2;
    let sel = app.prefix_sel.min(total - 1);
    let visible = list_h as usize;
    let first = if sel >= visible { sel + 1 - visible } else { 0 };
    for (vi, idx) in (first..total).enumerate() {
        let ry = list_top + vi as i32;
        if vi as i32 >= list_h {
            break;
        }
        let focused = idx == sel;
        let row_bg = if focused { pal.gold } else if idx % 2 == 1 { pal.alt } else { bg };
        c.fill_rect(x, ry, w, 1, Style::new(pal.ink, row_bg), ' ');
        let marker = if focused { "▸ " } else { "  " };
        let mst = if focused {
            Style::new(pal.ink, row_bg).bold()
        } else {
            Style::new(pal.crimson, row_bg).bold()
        };
        let mut cx = c.put_str(x, ry, marker, mst, w);
        if idx < len {
            let raw = &prefixes[idx];
            let visible_p = raw.replace(' ', "·");
            let text = format!("\"{}\"", visible_p);
            let st = if focused {
                Style::new(pal.ink, row_bg).bold()
            } else {
                Style::new(pal.ink, row_bg)
            };
            cx = c.put_str(cx, ry, &text, st, x + w - cx);
            if focused && x + w - cx > 12 {
                let n = raw.chars().count();
                let tip = format!("  {} 个字符", n);
                let _ = c.put_str(cx, ry, &fit_text(&tip, x + w - cx), Style::new(pal.ink, row_bg), x + w - cx);
            }
        } else {
            let st = if focused {
                Style::new(pal.ink, row_bg).bold()
            } else {
                Style::new(pal.muted, row_bg).bold()
            };
            c.put_str(cx, ry, "+ 添加前缀…", st, x + w - cx);
        }
    }

    let mut bottom = list_top + list_h;
    if let Some(target) = app.editing {
        if bottom < y + h {
            let label = match target {
                super::app::EditTarget::ExistingPrefix(_) => "修改前缀",
                _ => "新增前缀",
            };
            let lw = 10;
            c.put_str(x, bottom, label, Style::new(pal.crimson, bg).bold(), lw);
            draw_bar(
                c,
                x + lw,
                bottom,
                (w - lw).max(6),
                &app.input.value(),
                true,
                pal,
                Some(app.input.cursor),
                false,
            );
            bottom += 1;
        }
    }
    if let Some(err) = &app.error {
        if bottom < y + h {
            error_line(c, x, bottom, w, err, pal);
        }
    }
}

// ---------- Step 4: Done ----------

fn draw_done(c: &mut Canvas, lay: &Layout, app: &App) {
    let pal = &app.pal;
    let (x, y, w, h) = (lay.cx, lay.cy, lay.cw, lay.ch);
    let bg = pal.card;
    if let Some(err) = &app.save_error {
        let mut doc: Vec<DocLine> = Vec::new();
        doc.push(dc(vec![sp(
            " 保存失败 ",
            Style::new(pal.paper, pal.crimson).bold(),
        )]));
        doc.push(blank());
        doc.push(dl(vec![sp(err.clone(), Style::new(pal.crimson, bg))]));
        doc.push(blank());
        doc.push(dl(vec![sp(
            "请检查配置目录权限或磁盘空间，然后按 r 重试，或按 Esc 返回修改。",
            Style::new(pal.muted, bg),
        )]));
        render_doc(c, &doc, x, y, w, h);
        return;
    }
    let cfg_path = display_path(&config_path());
    let m = &app.cfg.model;
    let chain = m.fallback.join(" → ");
    let tr = &app.cfg.triggers;
    let trigger_summary = format!(
        "{} · 中文识别 {} · 英文 ≥ {} 词 · 忽略前缀 {} 项",
        if app.cfg.enabled { "已开启" } else { "已关闭" },
        if tr.chinese { "开" } else { "关" },
        tr.english_min_words,
        tr.ignore_prefixes.len()
    );
    let key_state = if m.api_key == "public" {
        "public（默认免费通道）"
    } else {
        "已自定义（隐藏）"
    };

    let cta = dc(vec![sp(
        " 按 Enter 完成并退出 · Esc 返回修改 ",
        Style::new(pal.ink, pal.gold).bold(),
    )]);

    let mut full: Vec<DocLine> = Vec::new();
    full.push(dc(vec![
        sp(" 保存成功 ", Style::new(pal.ink, pal.green_bg).bold()),
        sp("  ", Style::new(pal.ink, bg)),
        sp(" 配置已写入磁盘 ", Style::new(pal.card, pal.ink).bold()),
    ]));
    full.push(dc(vec![sp(
        format!("{}", cfg_path),
        Style::new(pal.muted, bg),
    )]));
    full.push(blank());
    full.push(section_bar("配置摘要", w, pal, pal.alt));
    let rows: Vec<(&str, String)> = vec![
        ("主模型", format!("{}  ·  {}", models::display_name(&m.model), m.model)),
        (
            "备用链",
            if chain.is_empty() {
                "（未设置备用模型）".to_string()
            } else {
                chain.clone()
            },
        ),
        (
            "网关",
            format!(
                "{}  ·  Key {}  ·  effort {} / 超时 {}s",
                m.base_url, key_state, m.effort, m.timeout_secs
            ),
        ),
        ("触发规则", trigger_summary.clone()),
    ];
    let label_w = if w >= 44 { 10 } else { 0 };
    for (label, value) in &rows {
        if label_w > 0 {
            full.push(dl(vec![
                sp(format!(" {}", pad_text(label, label_w)), Style::new(pal.muted, bg).bold()),
                sp(value.clone(), Style::new(pal.ink, bg)),
            ]));
        } else {
            full.push(dl(vec![
                sp(format!(" {}: ", label), Style::new(pal.muted, bg).bold()),
                sp(value.clone(), Style::new(pal.ink, bg)),
            ]));
        }
    }
    full.push(blank());
    full.push(section_bar("下一步", w, pal, pal.alt));
    full.push(dl(vec![sp(
        " 1. 确认 ~/.zshrc 的 plugins=(...) 中有 oc-nl，然后执行 exec zsh 或重开终端。",
        Style::new(pal.ink, bg),
    )]));
    full.push(dl(vec![sp(
        " 2. 直接输入自然语言，例如：查看占用 8080 端口的进程，oc-nl 会在当前终端直接多步执行直到完成。",
        Style::new(pal.ink, bg),
    )]));
    full.push(dl(vec![sp(
        " 3. 同一终端自动保留会话记忆与 cwd；高风险命令会先确认，行首加 \\ 可跳过本次拦截。",
        Style::new(pal.ink, bg),
    )]));
    full.push(dl(vec![sp(
        " 4. 上一条命令失败后输入 fix 或 fix 说明，代理会直接排查并修复。",
        Style::new(pal.ink, bg),
    )]));
    full.push(dl(vec![sp(
        " 5. 随时运行 oc-nl web 打开本地配置台，调整模型、提示词与触发规则。",
        Style::new(pal.ink, bg),
    )]));
    full.push(blank());
    full.push(cta.clone());

    if doc_height(&full, w) <= h {
        render_doc(c, &full, x, y, w, h);
        return;
    }
    let mut compact: Vec<DocLine> = Vec::new();
    compact.push(dc(vec![
        sp(" 保存成功 ", Style::new(pal.ink, pal.green_bg).bold()),
        sp(" 配置已保存 ", Style::new(pal.card, pal.ink).bold()),
    ]));
    compact.push(dl(vec![
        sp(" 主模型  ", Style::new(pal.muted, bg).bold()),
        sp(m.model.clone(), Style::new(pal.ink, bg).bold()),
    ]));
    compact.push(dl(vec![
        sp(" 触发    ", Style::new(pal.muted, bg).bold()),
        sp(trigger_summary, Style::new(pal.ink, bg)),
    ]));
    compact.push(dl(vec![
        sp(" 配置    ", Style::new(pal.muted, bg).bold()),
        sp(cfg_path, Style::new(pal.muted, bg)),
    ]));
    compact.push(blank());
    compact.push(cta);
    render_doc(c, &compact, x, y, w, h);
}
