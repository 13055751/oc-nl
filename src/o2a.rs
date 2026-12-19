//! Embedded OFM (dsh-our-free-model) OpenCode v2.2.3 free-lane wire shaping core.
//!
//! Handles:
//! - Exact v2.2.3 `User-Agent` and required session/project/trace headers (no v1 `x-opencode-request`, no `accept`)
//! - Slow-clock complemented 48-bit + base62 session ID minting (`ses_<12hex><14base62>`)
//! - 40-hex `x-opencode-project` derivation
//! - Verbatim official v2.2.3 system prompt (`assets/o2a/ofm-agent-context.txt`) + `<env>` + skills
//! - Verbatim official 13 tool definitions (`assets/o2a/ofm-tool-contracts.json`) with platform shell rendering

use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use serde_json::{json, Map, Value};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub const V2_CLIENT_VERSION: &str = "2.2.3";
pub const CLIENT_UA: &str = "opencode/latest/2.2.3/cli";
pub const V2_COMPLETION_LIMIT: u64 = 32_000;

const OFFICIAL_AGENT_CONTEXT: &str = include_str!("../assets/o2a/ofm-agent-context.txt");
const OFFICIAL_TOOL_CONTRACTS_JSON: &str = include_str!("../assets/o2a/ofm-tool-contracts.json");

const OFFICIAL_SKILLS: &str =
    "Use only skills explicitly provided by the host; do not assume built-in skills are available.";

const TOOL_GUIDANCE_BLOCK: &str = concat!(
    "- Prefer dedicated tools over shell commands; fall back to the shell when a tool cannot do what you need.\n",
    "- Do not chain shell commands with separators like `echo \"====\";` or `printf '---'`; the output becomes noisy in a way that makes the user's side of the conversation worse.\n",
    "- Use the write tool to create files or completely replace their content. Prefer using the edit tool for targeted changes.\n",
    "- Use the edit tool for targeted changes to existing text files. It replaces the exact text in `oldString` with `newString`, and the values must differ. By default, `oldString` must occur exactly once. If it occurs multiple times, include more surrounding context to make it unique or set `replaceAll` to true to replace every occurrence."
);

const V2_OFFICIAL_TOOL_ORDER: [&str; 13] = [
    "edit",
    "glob",
    "grep",
    "patch",
    "question",
    "read",
    "shell",
    "skill",
    "subagent",
    "todowrite",
    "webfetch",
    "websearch",
    "write",
];

const BASE62_ALPHABET: &[u8; 62] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const FIELD_MASK: u64 = 0xffff_ffff_ffff;
const COUNTER_ONE: u64 = 1;
const MS_PER_DAY: u64 = 86_400_000;
const SESSION_TIMESTAMP_WINDOW_MS: u64 = 30 * MS_PER_DAY;

static ENTROPY_SEQ: AtomicU64 = AtomicU64::new(1);
static PROCESS_SALT: OnceLock<[u8; 16]> = OnceLock::new();
static OFFICIAL_TOOLS_CACHE: OnceLock<Value> = OnceLock::new();

/// Returns true if `base_url` targets OpenCode's hosted free-tier inference endpoints.
pub fn is_opencode_free_lane(base_url: &str) -> bool {
    let lower = base_url.trim().to_ascii_lowercase();
    lower.contains("://opencode.ai/") || lower.ends_with("://opencode.ai")
}

/// Normalize chat completions endpoint URL for OpenCode or generic OpenAI-compatible hosts.
pub fn chat_completions_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/chat/completions") {
        trimmed.to_string()
    } else {
        format!("{}/chat/completions", trimmed)
    }
}

fn fill_random_bytes(buf: &mut [u8]) {
    #[cfg(unix)]
    {
        use std::io::Read;
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            if f.read_exact(buf).is_ok() {
                return;
            }
        }
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    let seq = ENTROPY_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut state = Vec::with_capacity(64);
    state.extend_from_slice(&now.to_be_bytes());
    state.extend_from_slice(&pid.to_be_bytes());
    state.extend_from_slice(&seq.to_be_bytes());
    let mut h = RandomState::new().build_hasher();
    h.write_u64(seq);
    state.extend_from_slice(&h.finish().to_be_bytes());
    let mut digest = sha256(&state);
    let mut idx = 0;
    for b in buf.iter_mut() {
        if idx == digest.len() {
            digest = sha256(&digest);
            idx = 0;
        }
        *b = digest[idx];
        idx += 1;
    }
}

fn process_salt() -> &'static [u8; 16] {
    PROCESS_SALT.get_or_init(|| {
        let mut salt = [0u8; 16];
        fill_random_bytes(&mut salt);
        salt
    })
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Pure-Rust SHA-256 (FIPS 180-4) — avoids adding external crypto crates.
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9 + 63) & !63);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn is_lower_hex(s: &str) -> bool {
    s.bytes()
        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Checks `^ses_[0-9a-f]{12}[0-9A-Za-z]{14}$` and descending time shape `^[0-9a-f]{9}f[c-f][0-9a-f]$`.
pub fn is_official_session_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 30 || !value.starts_with("ses_") {
        return false;
    }
    let phase = &value[4..16];
    if !is_lower_hex(phase) {
        return false;
    }
    let pb = phase.as_bytes();
    if pb[9] != b'f' || !matches!(pb[10], b'c'..=b'f') {
        return false;
    }
    bytes[16..30].iter().all(|b| b.is_ascii_alphanumeric())
}

fn encode_fixed_base62(bytes: &[u8], width: usize) -> String {
    let mut value: u128 = 0;
    for &b in bytes {
        value = (value << 8) | (b as u128);
    }
    let mut chars = vec![b'0'; width];
    for i in (0..width).rev() {
        chars[i] = BASE62_ALPHABET[(value % 62) as usize];
        value /= 62;
    }
    String::from_utf8(chars).unwrap_or_default()
}

/// Mint a gate-acceptable slow-clock session ID (`ses_<12hex><14base62>`).
pub fn mint_session_id(signal: &str) -> String {
    let trimmed = signal.trim();
    if is_official_session_id(trimmed) {
        return trimmed.to_string();
    }
    let mut input = Vec::with_capacity(4 + 16 + 1 + trimmed.len());
    input.extend_from_slice(b"ses\0");
    input.extend_from_slice(process_salt());
    input.push(0);
    input.extend_from_slice(trimmed.as_bytes());
    let digest = sha256(&input);

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let offset = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) as u64;
    let midnight = (now_ms / MS_PER_DAY) * MS_PER_DAY;
    let stamp = midnight.saturating_sub(offset % SESSION_TIMESTAMP_WINDOW_MS);
    let field = ((stamp << 12) | COUNTER_ONE) & FIELD_MASK;
    let phase = format!("{:012x}", FIELD_MASK - field);
    let payload = encode_fixed_base62(&digest[6..16], 14);
    format!("ses_{}{}", phase, payload)
}

/// Derive a 40-hex `x-opencode-project` header value.
pub fn project_id(project: &str) -> String {
    if project == "global" || (project.len() == 40 && is_lower_hex(project)) {
        return project.to_string();
    }
    let mut input = Vec::with_capacity(17 + project.len());
    input.extend_from_slice(b"opencode-project\0");
    input.extend_from_slice(project.as_bytes());
    let digest = sha256(&input);
    hex_encode(&digest[..20])
}

fn current_session_signal() -> String {
    std::env::var("OC_NL_SESSION_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "oc-nl-default".to_string())
}

/// Build exact v2.2.3 OpenCode free-lane HTTP headers (omits `x-opencode-request` and `accept`).
pub fn build_opencode_headers(api_key: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    let token = if api_key.trim().is_empty() {
        "public"
    } else {
        api_key.trim()
    };
    let session = mint_session_id(&current_session_signal());
    let proj = project_id(&session);

    let mut entropy = [0u8; 32];
    fill_random_bytes(&mut entropy);
    let hex = hex_encode(&entropy);
    let trace = &hex[0..32];
    let span = &hex[32..48];
    let parent = &hex[48..64];
    let traceparent = format!("00-{}-{}-01", trace, span);
    let b3 = format!("{}-{}-1-{}", trace, span, parent);

    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    if let Ok(v) = HeaderValue::from_str(&format!("Bearer {}", token)) {
        headers.insert(AUTHORIZATION, v);
    }
    headers.insert(USER_AGENT, HeaderValue::from_static(CLIENT_UA));
    headers.insert(
        HeaderName::from_static("x-opencode-client"),
        HeaderValue::from_static("cli"),
    );
    for name in [
        "x-opencode-session",
        "x-opencode-session-id",
        "x-session-affinity",
        "x-session-id",
    ] {
        if let Ok(v) = HeaderValue::from_str(&session) {
            headers.insert(HeaderName::from_static(name), v);
        }
    }
    if let Ok(v) = HeaderValue::from_str(&proj) {
        headers.insert(HeaderName::from_static("x-opencode-project"), v);
    }
    if let Ok(v) = HeaderValue::from_str(&traceparent) {
        headers.insert(HeaderName::from_static("traceparent"), v);
    }
    if let Ok(v) = HeaderValue::from_str(&b3) {
        headers.insert(HeaderName::from_static("b3"), v);
    }
    headers
}

fn platform_node_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "windows") {
        "win32"
    } else {
        "linux"
    }
}

fn shell_os_and_name() -> (&'static str, &'static str) {
    if cfg!(target_os = "macos") {
        ("macOS", "bash")
    } else if cfg!(target_os = "windows") {
        ("Windows", "powershell")
    } else {
        ("Linux", "bash")
    }
}

/// Render the verbatim v2.2.3 official OpenCode system prompt + `<env>` + skills + no-tool-call note.
pub fn build_official_system_prompt(model_id: &str) -> String {
    let base = OFFICIAL_AGENT_CONTEXT.replace("${OPENCODE_TOOL_GUIDANCE}", TOOL_GUIDANCE_BLOCK);
    let clean_model = model_id
        .trim()
        .strip_prefix("opencode/")
        .unwrap_or(model_id.trim());
    let id = if clean_model.is_empty() {
        "unknown"
    } else {
        clean_model
    };
    let directory = std::env::current_dir()
        .ok()
        .map(|p| p.display().to_string())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "/workspace".to_string());
    let date = Utc::now().format("%a %d %b %Y").to_string();

    format!(
        "{base}Model: {id}\n<env>\n  Working directory: {directory}\n  Workspace root folder: {directory}\n  Platform: {platform}\n  Today's date: {date}\n</env>\n{skills}\n\nDo not call `edit`, `glob`, `grep`, `patch`, `question`, `read`, `shell`, `skill`, `subagent`, `todowrite`, `webfetch`, `websearch`, `write` in this session. Use the other tools declared for this request. If there are no others, respond directly.",
        base = base,
        id = id,
        directory = directory,
        platform = platform_node_name(),
        date = date,
        skills = OFFICIAL_SKILLS,
    )
}

/// Build the exact 13 official OpenCode v2.2.3 tool declarations in alphabetical order.
pub fn official_toolset_chat() -> Value {
    OFFICIAL_TOOLS_CACHE
        .get_or_init(|| {
            let parsed: Map<String, Value> =
                serde_json::from_str(OFFICIAL_TOOL_CONTRACTS_JSON).unwrap_or_default();
            let (shell_os, shell_name) = shell_os_and_name();
            let mut tools = Vec::with_capacity(V2_OFFICIAL_TOOL_ORDER.len());
            for name in V2_OFFICIAL_TOOL_ORDER {
                let def = parsed.get(name);
                let mut description = def
                    .and_then(|d| d.get("description"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("Agent tool {}", name));
                if name == "shell" {
                    description = description
                        .replace("${OS}", shell_os)
                        .replace("${shell}", shell_name);
                }
                let parameters = def
                    .and_then(|d| d.get("parameters"))
                    .cloned()
                    .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
                tools.push(json!({
                    "type": "function",
                    "function": {
                        "name": name,
                        "description": description,
                        "parameters": parameters,
                        "strict": false
                    }
                }));
            }
            Value::Array(tools)
        })
        .clone()
}

/// Build an OpenCode v2.2.3 free-lane Chat Completions JSON body.
pub fn build_opencode_chat_body(
    model_id: &str,
    user_prompt: &str,
    max_tokens: u64,
    effort: Option<&str>,
) -> Value {
    let sys_prompt = build_official_system_prompt(model_id);
    let limit = max_tokens.max(256).min(V2_COMPLETION_LIMIT);
    let mut body = json!({
        "model": model_id,
        "messages": [
            { "role": "system", "content": sys_prompt },
            { "role": "user", "content": user_prompt }
        ],
        "tools": official_toolset_chat(),
        "temperature": 0.0,
        "max_completion_tokens": limit
    });
    if let Some(e) = effort {
        if let Some(obj) = body.as_object_mut() {
            obj.insert("reasoning_effort".to_string(), Value::String(e.to_string()));
        }
    }
    body
}
