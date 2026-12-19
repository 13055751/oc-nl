//! Terminal canvas, palette and styled-text primitives for the OOBE TUI.

use std::io::{self, Write};
use unicode_width::UnicodeWidthChar;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    TrueColor,
    Ansi256,
    Basic,
    Mono,
}

impl ColorMode {
    pub fn label(self) -> &'static str {
        match self {
            ColorMode::TrueColor => "真彩 24-bit",
            ColorMode::Ansi256 => "256 色",
            ColorMode::Basic => "基础色",
            ColorMode::Mono => "无色",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Col {
    Rgb(u8, u8, u8),
    Idx(u8),
    Basic(u8),
    None,
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub paper: Col,
    pub card: Col,
    pub alt: Col,
    pub ink: Col,
    pub muted: Col,
    pub crimson: Col,
    pub crimson_bg: Col,
    pub green: Col,
    pub green_bg: Col,
    pub gold: Col,
    pub amber: Col,
    pub amber_bg: Col,
    pub sky: Col,
    pub mode: ColorMode,
}

fn env_nonempty(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.trim().is_empty())
}

pub fn detect_color_mode() -> ColorMode {
    if let Some(v) = env_nonempty("OC_NL_TUI_COLOR") {
        match v.trim().to_ascii_lowercase().as_str() {
            "truecolor" | "true" | "24bit" | "rgb" => return ColorMode::TrueColor,
            "256" | "ansi256" => return ColorMode::Ansi256,
            "basic" | "16" => return ColorMode::Basic,
            "mono" | "none" => return ColorMode::Mono,
            _ => {}
        }
    }
    if env_nonempty("NO_COLOR").is_some() || env_nonempty("TERM").as_deref() == Some("dumb") {
        return ColorMode::Mono;
    }
    let colorterm = env_nonempty("COLORTERM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let term = env_nonempty("TERM").unwrap_or_default().to_ascii_lowercase();
    if colorterm.contains("truecolor") || colorterm.contains("24bit") {
        return ColorMode::TrueColor;
    }
    for marker in [
        "direct", "truecolor", "kitty", "alacritty", "wezterm", "ghostty", "foot", "contour",
        "rio",
    ] {
        if term.contains(marker) {
            return ColorMode::TrueColor;
        }
    }
    if term.contains("256") {
        return ColorMode::Ansi256;
    }
    ColorMode::Basic
}

pub fn palette() -> Palette {
    let mode = detect_color_mode();
    match mode {
        ColorMode::TrueColor => Palette {
            paper: Col::Rgb(251, 247, 238),
            card: Col::Rgb(255, 253, 248),
            alt: Col::Rgb(244, 236, 218),
            ink: Col::Rgb(24, 24, 27),
            muted: Col::Rgb(82, 82, 91),
            crimson: Col::Rgb(185, 28, 28),
            crimson_bg: Col::Rgb(254, 226, 226),
            green: Col::Rgb(21, 128, 61),
            green_bg: Col::Rgb(220, 252, 231),
            gold: Col::Rgb(250, 204, 21),
            amber: Col::Rgb(217, 119, 6),
            amber_bg: Col::Rgb(254, 243, 199),
            sky: Col::Rgb(224, 242, 254),
            mode,
        },
        ColorMode::Ansi256 => Palette {
            paper: Col::Idx(230),
            card: Col::Idx(231),
            alt: Col::Idx(223),
            ink: Col::Idx(233),
            muted: Col::Idx(240),
            crimson: Col::Idx(160),
            crimson_bg: Col::Idx(224),
            green: Col::Idx(28),
            green_bg: Col::Idx(157),
            gold: Col::Idx(220),
            amber: Col::Idx(172),
            amber_bg: Col::Idx(223),
            sky: Col::Idx(195),
            mode,
        },
        ColorMode::Basic => Palette {
            paper: Col::Basic(37),
            card: Col::Basic(37),
            alt: Col::Basic(37),
            ink: Col::Basic(30),
            muted: Col::Basic(90),
            crimson: Col::Basic(31),
            crimson_bg: Col::Basic(37),
            green: Col::Basic(32),
            green_bg: Col::Basic(32),
            gold: Col::Basic(33),
            amber: Col::Basic(33),
            amber_bg: Col::Basic(37),
            sky: Col::Basic(36),
            mode,
        },
        ColorMode::Mono => Palette {
            paper: Col::None,
            card: Col::None,
            alt: Col::None,
            ink: Col::None,
            muted: Col::None,
            crimson: Col::None,
            crimson_bg: Col::None,
            green: Col::None,
            green_bg: Col::None,
            gold: Col::None,
            amber: Col::None,
            amber_bg: Col::None,
            sky: Col::None,
            mode,
        },
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Style {
    pub fg: Col,
    pub bg: Col,
    pub bold: bool,
    pub dim: bool,
    pub underline: bool,
}

impl Style {
    pub fn new(fg: Col, bg: Col) -> Self {
        Self {
            fg,
            bg,
            bold: false,
            dim: false,
            underline: false,
        }
    }
    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }
    pub fn dim(mut self) -> Self {
        self.dim = true;
        self
    }
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }
}

#[derive(Clone, Copy)]
pub struct Cell {
    pub ch: char,
    pub style: Style,
    pub cont: bool,
}

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    cells: Vec<Cell>,
}

pub fn char_w(ch: char) -> i32 {
    UnicodeWidthChar::width(ch).unwrap_or(0) as i32
}

pub fn text_w(s: &str) -> i32 {
    s.chars().map(|c| char_w(c).max(0)).sum()
}

/// Truncate a string to at most `max_w` display cells, appending `…` when clipped.
pub fn fit_text(s: &str, max_w: i32) -> String {
    if max_w <= 0 {
        return String::new();
    }
    if text_w(s) <= max_w {
        return s.to_string();
    }
    let budget = (max_w - 1).max(0);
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
    if max_w >= 1 {
        out.push('…');
    }
    out
}

/// Pad (or clip) a string to an exact display width.
pub fn pad_text(s: &str, width: i32) -> String {
    if width <= 0 {
        return String::new();
    }
    let mut out = fit_text(s, width);
    let w = text_w(&out);
    if w < width {
        out.push_str(&" ".repeat((width - w) as usize));
    }
    out
}

fn push_color(out: &mut String, c: Col, bg: bool) {
    match c {
        Col::Rgb(r, g, b) => {
            out.push_str(if bg { ";48;2;" } else { ";38;2;" });
            out.push_str(&r.to_string());
            out.push(';');
            out.push_str(&g.to_string());
            out.push(';');
            out.push_str(&b.to_string());
        }
        Col::Idx(n) => {
            out.push_str(if bg { ";48;5;" } else { ";38;5;" });
            out.push_str(&n.to_string());
        }
        Col::Basic(code) => {
            out.push(';');
            out.push_str(&(code as u16 + if bg { 10 } else { 0 }).to_string());
        }
        Col::None => {}
    }
}

fn write_sgr(out: &mut String, style: &Style, last: &mut Option<Style>) {
    if *last == Some(*style) {
        return;
    }
    out.push_str("\x1b[0");
    if style.bold {
        out.push_str(";1");
    }
    if style.dim {
        out.push_str(";2");
    }
    if style.underline {
        out.push_str(";4");
    }
    push_color(out, style.fg, false);
    push_color(out, style.bg, true);
    out.push('m');
    *last = Some(*style);
}

impl Canvas {
    pub fn new(w: i32, h: i32, style: Style) -> Self {
        let w = w.max(1);
        let h = h.max(1);
        let cells = vec![
            Cell {
                ch: ' ',
                style,
                cont: false,
            };
            (w * h) as usize
        ];
        Self { w, h, cells }
    }

    fn idx(&self, x: i32, y: i32) -> usize {
        (y * self.w + x) as usize
    }

    fn clear_at(&mut self, x: i32, y: i32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let i = self.idx(x, y);
        if self.cells[i].cont {
            self.cells[i].cont = false;
            self.cells[i].ch = ' ';
            if x > 0 {
                let pi = self.idx(x - 1, y);
                self.cells[pi].ch = ' ';
            }
        } else {
            let old = self.cells[i].ch;
            if char_w(old) == 2 && x + 1 < self.w {
                let ni = self.idx(x + 1, y);
                if self.cells[ni].cont {
                    self.cells[ni].cont = false;
                    self.cells[ni].ch = ' ';
                }
            }
            self.cells[i].ch = ' ';
        }
    }

    pub fn put_char(&mut self, x: i32, y: i32, ch: char, style: Style) {
        if y < 0 || y >= self.h || x >= self.w {
            return;
        }
        let cw = char_w(ch);
        if cw <= 0 {
            return;
        }
        if cw == 1 {
            if x < 0 {
                return;
            }
            self.clear_at(x, y);
            let i = self.idx(x, y);
            self.cells[i] = Cell {
                ch,
                style,
                cont: false,
            };
            return;
        }
        // Wide character: needs two cells.
        if x + cw > self.w {
            return;
        }
        if x < 0 {
            return;
        }
        for k in 0..cw {
            self.clear_at(x + k, y);
        }
        for k in 0..cw {
            let i = self.idx(x + k, y);
            self.cells[i] = Cell {
                ch: if k == 0 { ch } else { ' ' },
                style,
                cont: k > 0,
            };
        }
    }

    /// Draw text starting at (x, y), clipped to `max_w` cells. Returns the next x.
    pub fn put_str(&mut self, mut x: i32, y: i32, s: &str, style: Style, max_w: i32) -> i32 {
        if max_w <= 0 {
            return x;
        }
        let limit = x + max_w;
        for ch in s.chars() {
            if ch == '\n' || ch == '\r' {
                continue;
            }
            if ch == '\t' {
                for _ in 0..4 {
                    if x + 1 > limit {
                        return x;
                    }
                    self.put_char(x, y, ' ', style);
                    x += 1;
                }
                continue;
            }
            let cw = char_w(ch);
            if cw <= 0 {
                continue;
            }
            if x + cw > limit {
                break;
            }
            if x >= 0 {
                self.put_char(x, y, ch, style);
            }
            x += cw;
        }
        x
    }

    pub fn center_str(&mut self, x: i32, y: i32, w: i32, s: &str, style: Style) -> i32 {
        let sw = text_w(s);
        let start = x + ((w - sw) / 2).max(0);
        self.put_str(start, y, s, style, w)
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, style: Style, ch: char) {
        if w <= 0 || h <= 0 {
            return;
        }
        let fill_ch = if char_w(ch) == 1 { ch } else { ' ' };
        for yy in y..y + h {
            for xx in x..x + w {
                if xx >= 0 && yy >= 0 && xx < self.w && yy < self.h {
                    self.put_char(xx, yy, fill_ch, style);
                }
            }
        }
    }

    /// Heavy-ink manga panel with optional 1-cell hard offset shadow.
    pub fn panel(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        fill: Style,
        border: Style,
        pal: &Palette,
        shadow: bool,
    ) {
        if w < 2 || h < 2 {
            self.fill_rect(x, y, w, h, fill, ' ');
            return;
        }
        if shadow && x + w < self.w && y + h < self.h {
            let shadow_style = Style::new(pal.ink, pal.ink);
            self.fill_rect(x + 1, y + 1, w, h, shadow_style, ' ');
        }
        self.fill_rect(x, y, w, h, fill, ' ');
        for xx in x + 1..x + w - 1 {
            self.put_char(xx, y, '━', border);
            self.put_char(xx, y + h - 1, '━', border);
        }
        for yy in y + 1..y + h - 1 {
            self.put_char(x, yy, '┃', border);
            self.put_char(x + w - 1, yy, '┃', border);
        }
        self.put_char(x, y, '┏', border);
        self.put_char(x + w - 1, y, '┓', border);
        self.put_char(x, y + h - 1, '┗', border);
        self.put_char(x + w - 1, y + h - 1, '┛', border);
    }

    pub fn chip(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        fg: Col,
        bg: Col,
        bold: bool,
        max_x: i32,
    ) -> i32 {
        let w = text_w(text) + 2;
        if x + w > max_x {
            return x;
        }
        let mut st = Style::new(fg, bg);
        if bold {
            st = st.bold();
        }
        self.fill_rect(x, y, w, 1, st, ' ');
        self.put_str(x + 1, y, text, st, w - 2);
        x + w
    }

    pub fn flush<W: Write>(&self, out: &mut W) -> io::Result<()> {
        let mut buf = String::with_capacity((self.w * self.h * 2 + 64) as usize);
        let mut last: Option<Style> = None;
        for y in 0..self.h {
            buf.push_str(&format!("\x1b[{};1H", y + 1));
            let mut x = 0;
            while x < self.w {
                let i = (y * self.w + x) as usize;
                let cell = self.cells[i];
                if cell.cont {
                    x += 1;
                    continue;
                }
                let cw = char_w(cell.ch).max(1);
                write_sgr(&mut buf, &cell.style, &mut last);
                buf.push(cell.ch);
                // A wide char already filled the following continuation cell(s).
                if cw >= 2 {
                    for _ in 1..cw {
                        x += 1;
                    }
                }
                x += 1;
            }
        }
        buf.push_str("\x1b[0m");
        out.write_all(buf.as_bytes())?;
        out.flush()
    }
}

// ---------- Styled documents (for flowing text panels) ----------

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
}

#[derive(Clone)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

pub fn sp(text: impl Into<String>, style: Style) -> Span {
    Span {
        text: text.into(),
        style,
    }
}

#[derive(Clone)]
pub struct DocLine {
    pub spans: Vec<Span>,
    pub align: Align,
    pub indent: i32,
}

pub fn dl(spans: Vec<Span>) -> DocLine {
    DocLine {
        spans,
        align: Align::Left,
        indent: 0,
    }
}

pub fn dc(spans: Vec<Span>) -> DocLine {
    DocLine {
        spans,
        align: Align::Center,
        indent: 0,
    }
}

pub fn blank() -> DocLine {
    dl(Vec::new())
}

fn line_width(line: &DocLine) -> i32 {
    line.spans.iter().map(|s| text_w(&s.text)).sum()
}

struct Atom {
    chars: Vec<(char, Style)>,
    w: i32,
    space: bool,
}

fn push_char(spans: &mut Vec<Span>, ch: char, style: Style) {
    if let Some(last) = spans.last_mut() {
        if last.style == style {
            last.text.push(ch);
            return;
        }
    }
    let mut text = String::new();
    text.push(ch);
    spans.push(Span { text, style });
}

fn finish_line(
    out: &mut Vec<DocLine>,
    cur: &mut Vec<Span>,
    align: Align,
    indent: i32,
) {
    out.push(DocLine {
        spans: std::mem::take(cur),
        align,
        indent,
    });
}

fn wrap_doc_line(line: &DocLine, max_w: i32) -> Vec<DocLine> {
    if line.spans.is_empty() {
        return vec![DocLine {
            spans: Vec::new(),
            align: line.align,
            indent: line.indent,
        }];
    }
    let avail = (max_w - line.indent.max(0)).max(1);
    let mut atoms: Vec<Atom> = Vec::new();
    let mut word: Option<Atom> = None;

    let flush_word = |atoms: &mut Vec<Atom>, word: &mut Option<Atom>| {
        if let Some(a) = word.take() {
            atoms.push(a);
        }
    };

    for span in &line.spans {
        for ch in span.text.chars() {
            if ch == '\n' || ch == '\r' {
                continue;
            }
            let cw = char_w(ch);
            if cw <= 0 {
                continue;
            }
            if ch == ' ' {
                flush_word(&mut atoms, &mut word);
                if let Some(last) = atoms.last_mut() {
                    if last.space {
                        last.chars.push((ch, span.style));
                        last.w += cw;
                        continue;
                    }
                }
                atoms.push(Atom {
                    chars: vec![(ch, span.style)],
                    w: cw,
                    space: true,
                });
            } else if cw >= 2 {
                flush_word(&mut atoms, &mut word);
                atoms.push(Atom {
                    chars: vec![(ch, span.style)],
                    w: cw,
                    space: false,
                });
            } else {
                match word.as_mut() {
                    Some(a) => {
                        a.chars.push((ch, span.style));
                        a.w += cw;
                    }
                    None => {
                        word = Some(Atom {
                            chars: vec![(ch, span.style)],
                            w: cw,
                            space: false,
                        });
                    }
                }
                if ch == '/' || ch == '-' || ch == ',' || ch == ';' || ch == ':' {
                    flush_word(&mut atoms, &mut word);
                }
            }
        }
    }
    flush_word(&mut atoms, &mut word);

    let mut out: Vec<DocLine> = Vec::new();
    let mut cur: Vec<Span> = Vec::new();
    let mut cur_w = 0i32;
    let mut wrapped = false;
    let mut i = 0usize;
    while i < atoms.len() {
        let atom = &atoms[i];
        if atom.space {
            if cur_w == 0 {
                if !wrapped {
                    for &(ch, st) in &atom.chars {
                        if cur_w + 1 > avail {
                            break;
                        }
                        push_char(&mut cur, ch, st);
                        cur_w += 1;
                    }
                }
                i += 1;
                continue;
            }
            if cur_w + atom.w <= avail {
                for &(ch, st) in &atom.chars {
                    push_char(&mut cur, ch, st);
                }
                cur_w += atom.w;
            } else {
                finish_line(&mut out, &mut cur, line.align, line.indent);
                cur_w = 0;
                wrapped = true;
            }
            i += 1;
            continue;
        }
        if cur_w + atom.w <= avail {
            for &(ch, st) in &atom.chars {
                push_char(&mut cur, ch, st);
            }
            cur_w += atom.w;
            i += 1;
            continue;
        }
        if cur_w > 0 {
            finish_line(&mut out, &mut cur, line.align, line.indent);
            cur_w = 0;
            wrapped = true;
            continue;
        }
        // A single word wider than the line: split it character by character.
        for &(ch, st) in &atom.chars {
            let cw = char_w(ch).max(0);
            if cw > avail {
                continue;
            }
            if cur_w + cw > avail && cur_w > 0 {
                finish_line(&mut out, &mut cur, line.align, line.indent);
                cur_w = 0;
                wrapped = true;
            }
            push_char(&mut cur, ch, st);
            cur_w += cw;
        }
        i += 1;
    }
    if !cur.is_empty() || out.is_empty() {
        finish_line(&mut out, &mut cur, line.align, line.indent);
    }
    out
}

/// Render a styled document into the rectangle (x, y, w, h). Returns rows used.
pub fn render_doc(c: &mut Canvas, doc: &[DocLine], x: i32, y: i32, w: i32, h: i32) -> i32 {
    if w <= 0 || h <= 0 {
        return 0;
    }
    let mut cy = y;
    let bottom = y + h;
    for line in doc {
        if cy >= bottom {
            break;
        }
        for vl in wrap_doc_line(line, w) {
            if cy >= bottom {
                break;
            }
            let lw = line_width(&vl);
            let start = match vl.align {
                Align::Left => x + vl.indent.max(0),
                Align::Center => x + ((w - lw) / 2).max(0) + vl.indent,
            };
            let mut cx = start;
            let limit = x + w;
            for s in &vl.spans {
                if cx >= limit {
                    break;
                }
                cx = c.put_str(cx, cy, &s.text, s.style, limit - cx);
            }
            cy += 1;
        }
    }
    cy - y
}

/// Number of visual rows a document will occupy at width `w`.
pub fn doc_height(doc: &[DocLine], w: i32) -> i32 {
    doc.iter().map(|l| wrap_doc_line(l, w).len() as i32).sum()
}
