use crate::config::TriggersConfig;
use serde::Serialize;
use std::path::Path;

#[derive(Clone, Debug, Serialize)]
pub struct Decision {
    pub intercept: bool,
    pub reason: String,
}

fn no(reason: impl Into<String>) -> Decision {
    Decision {
        intercept: false,
        reason: reason.into(),
    }
}

fn yes(reason: impl Into<String>) -> Decision {
    Decision {
        intercept: true,
        reason: reason.into(),
    }
}

const BUILTINS: &[&str] = &[
    "cd", "echo", "export", "alias", "unalias", "source", ".", "eval", "exec", "set", "unset",
    "local", "typeset", "declare", "readonly", "if", "then", "else", "elif", "fi", "for", "while",
    "until", "do", "done", "case", "esac", "function", "return", "exit", "break", "continue",
    "test", "[", "[[", "true", "false", "pwd", "read", "shift", "trap", "umask", "wait", "jobs",
    "fg", "bg", "kill", "printf", "type", "whence", "hash", "command", "builtin", "pushd", "popd",
    "dirs", "disown", "let", "emulate", "zmodload", "autoload", "noglob", "nocorrect", "time",
    "sudo", "nohup", "env", "which", "whereis", "man", "less", "more", "cat", "ls", "grep", "find",
    "vim", "nano", "git",
];

fn in_path(name: &str) -> bool {
    let path = match std::env::var_os("PATH") {
        Some(p) => p,
        None => return false,
    };
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(meta) = candidate.metadata() {
                    if meta.permissions().mode() & 0o111 != 0 {
                        return true;
                    }
                }
            }
            #[cfg(not(unix))]
            {
                return true;
            }
        }
    }
    false
}

fn is_known_command(first: &str) -> bool {
    if BUILTINS.contains(&first) {
        return true;
    }
    if Path::new(first).exists() {
        return true;
    }
    in_path(first)
}

fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| {
        ('\u{4e00}'..='\u{9fff}').contains(&c)
            || ('\u{3400}'..='\u{4dbf}').contains(&c)
            || ('\u{3040}'..='\u{30ff}').contains(&c)
            || ('\u{ac00}'..='\u{d7af}').contains(&c)
    })
}

/// Decide whether a line typed at the zsh prompt should be handed to the oc-nl agent.
/// Mirrors the zsh plugin logic; the web console uses it for the live trigger tester.
pub fn check(input: &str, tr: &TriggersConfig) -> Decision {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return no("空输入");
    }
    if trimmed.contains('\n') {
        return no("多行输入直接执行");
    }
    for p in &tr.ignore_prefixes {
        if !p.is_empty() && trimmed.starts_with(p.as_str()) {
            return no(format!("命中忽略前缀 “{}”", p));
        }
    }
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    let first = match words.first() {
        Some(w) => *w,
        None => return no("空输入"),
    };
    if first.contains('=')
        || first.starts_with('/')
        || first.starts_with("./")
        || first.starts_with("../")
        || first.starts_with('~')
        || first.contains("://")
    {
        return no("路径 / 赋值 / URL 直接执行");
    }
    if is_known_command(first) {
        return no(format!("“{}” 已是可执行命令", first));
    }
    if tr.chinese && has_cjk(trimmed) {
        return yes("中文自然语言");
    }
    let bad_meta = trimmed.contains(" -")
        || trimmed
            .chars()
            .any(|c| matches!(c, ';' | '&' | '|' | '>' | '<' | '`'))
        || trimmed.contains("$(")
        || trimmed.contains("${");
    if words.len() >= tr.english_min_words.max(1) as usize
        && first.chars().all(|c| c.is_ascii_alphabetic())
        && !bad_meta
    {
        return yes("英文自然语言短句");
    }
    no("不符合拦截条件（看起来像普通命令）")
}
