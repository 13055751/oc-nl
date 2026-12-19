use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogEntry {
    pub ts: i64,
    pub time: String,
    pub mode: String,
    pub model: String,
    pub latency_ms: u64,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub preview: String,
}

pub fn now_unix() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn now_string() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn truncate_chars(s: &str, max: usize) -> String {
    let cleaned: String = s
        .replace('\n', " ")
        .replace('\r', " ")
        .chars()
        .collect();
    if cleaned.chars().count() <= max {
        cleaned
    } else {
        let mut out: String = cleaned.chars().take(max).collect();
        out.push('…');
        out
    }
}

pub fn make_entry(
    mode: &str,
    model: &str,
    latency_ms: u64,
    ok: bool,
    error: Option<String>,
    preview: &str,
) -> LogEntry {
    LogEntry {
        ts: now_unix(),
        time: now_string(),
        mode: mode.to_string(),
        model: model.to_string(),
        latency_ms,
        ok,
        error: error.map(|e| truncate_chars(&e, 200)),
        preview: truncate_chars(preview, 120),
    }
}

const MAX_LINES: usize = 400;
const KEEP_LINES: usize = 300;

pub fn append(entry: &LogEntry) {
    let path = crate::config::history_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let line = match serde_json::to_string(entry) {
        Ok(l) => l,
        Err(_) => return,
    };
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{}", line);
    }
    // Trim if the file grows too large (cheap line count check).
    if let Ok(text) = fs::read_to_string(&path) {
        let lines: Vec<&str> = text.lines().collect();
        if lines.len() > MAX_LINES {
            let keep = &lines[lines.len() - KEEP_LINES..];
            let trimmed = format!("{}\n", keep.join("\n"));
            let _ = fs::write(&path, trimmed);
        }
    }
}

/// Load log entries newest first.
pub fn load(limit: usize) -> Vec<LogEntry> {
    let path = crate::config::history_path();
    let file = match fs::File::open(&path) {
        Ok(f) => f,
        Err(_) => return Vec::new(),
    };
    let reader = BufReader::new(file);
    let mut entries: Vec<LogEntry> = Vec::new();
    for line in reader.lines().map_while(Result::ok) {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Ok(e) = serde_json::from_str::<LogEntry>(t) {
            entries.push(e);
        }
    }
    entries.reverse();
    entries.truncate(limit);
    entries
}

pub fn clear() -> Result<(), String> {
    let path = crate::config::history_path();
    if path.exists() {
        fs::write(&path, "").map_err(|e| format!("清空日志失败: {}", e))?;
    }
    Ok(())
}
