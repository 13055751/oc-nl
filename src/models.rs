use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub free: bool,
    pub context: u64,
    pub output: u64,
    pub capabilities: Vec<String>,
    pub note: String,
}

fn m(
    id: &str,
    name: &str,
    context: u64,
    output: u64,
    caps: &[&str],
    note: &str,
) -> ModelInfo {
    ModelInfo {
        id: id.to_string(),
        name: name.to_string(),
        free: true,
        context,
        output,
        capabilities: caps.iter().map(|s| s.to_string()).collect(),
        note: note.to_string(),
    }
}

/// Built-in catalog of OpenCode free-tier models (embedded so the tool works offline).
pub fn builtin_models() -> Vec<ModelInfo> {
    vec![
        m(
            "deepseek-v4.1-flash-free",
            "DeepSeek V4.1 Flash 1214 Free",
            200_000,
            32_000,
            &["tools", "structured_output", "reasoning"],
            "通用推荐 · 中文与终端任务执行强",
        ),
        m(
            "big-pickle",
            "Big Pickle",
            200_000,
            32_000,
            &["tools", "structured_output", "reasoning"],
            "推理型 · 适合复杂多步问题",
        ),
        m(
            "muse-ember-1.1-free",
            "Muse Ember 1.1 Free",
            1_048_576,
            270_000,
            &["tools", "reasoning"],
            "百万上下文 · 多模态输入",
        ),
        m(
            "subq-savant-1.4-free",
            "SubQ Savant 1.4 Free",
            4_194_304,
            4_194_304,
            &["tools", "reasoning"],
            "超长上下文实验模型",
        ),
        m(
            "flint-v1.1-free",
            "Flint 1.1 Free",
            200_000,
            32_000,
            &["tools", "reasoning"],
            "轻快通用 · 备用顺手",
        ),
        m(
            "mimo-v2.6-flash-free",
            "MiMo v2.6 Flash Free",
            200_000,
            32_000,
            &["tools"],
            "轻量快速",
        ),
        m(
            "hy4-flash-free",
            "HY4 Flash Free",
            200_000,
            32_000,
            &[],
            "快速响应备用",
        ),
        m(
            "iceman-free",
            "Iceman Free",
            200_000,
            32_000,
            &[],
            "稳定备用",
        ),
        m(
            "nemotron-3.5-lightning-free",
            "Nemotron 3.5 Lightning Free",
            200_000,
            32_000,
            &[],
            "极速响应",
        ),
        m(
            "nemotron-3.5-super-vl-free",
            "Nemotron 3.5 Super VL Free",
            200_000,
            32_000,
            &[],
            "视觉语言模型",
        ),
    ]
}

pub fn model_exists(id: &str) -> bool {
    builtin_models().iter().any(|x| x.id == id)
}

pub fn display_name(id: &str) -> String {
    builtin_models()
        .into_iter()
        .find(|x| x.id == id)
        .map(|x| x.name)
        .unwrap_or_else(|| id.to_string())
}

pub fn format_context(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{}K", n / 1000)
    } else {
        n.to_string()
    }
}
