# oc-nl · 墨线手账 — 终端自然语言任务代理

> 说一句自然语言，oc-nl 让免费模型在当前终端直接多步执行命令、读取真实输出直到完成；同一终端保留会话记忆与 cwd；`rm`、`sudo` 等高风险操作先确认；命令翻车时输入 `fix` 直接排错修复。

**oc-nl** 是一个由 **OpenCode 推理网关** 驱动的 zsh 插件与命令行工具，核心使用 **Rust** 编写，附带 **Oh My Zsh 插件**、**OOBE 首次配置 TUI** 和 **本地 Web 配置台**。

- 直连推理网关：默认 `https://opencode.ai/inference/openai/v1`
- 免费模型、零登录：默认 API Key 为 `public`，**不需要**真实 API Key
- **不需要**在本地运行 `opencode` 服务
- 自然语言直接作为任务需求交给 agent：模型按步骤规划动作，oc-nl 在**当前终端**执行命令并把真实输出反馈给模型，直到任务完成或达到步数上限
- 每个交互终端有独立会话记忆，cwd 变更会跨步骤、跨调用同步回当前 zsh；高风险命令在执行前通过 `/dev/tty` 交互确认

---

## 功能特性

- **自然语言直接多步执行（agent 模式）**：输入中文或英文需求，模型逐步返回 `run` / `done` 动作，oc-nl 在当前终端执行命令、实时输出并回传结果，循环推进直到完成；默认最多 8 步，可用 `--max-steps` 或 `OC_NL_MAX_STEPS` 调整（限制在 1–20）。
- **同一终端会话记忆**：每个终端默认独立会话 ID（`OC_NL_SESSION_ID=ocnl-$$`），会话保存在 `~/.local/state/oc-nl/sessions/<id>.json`（目录 `0700`、文件 `0600`）；单会话保留最近 30 轮，全局保留最近 80 个会话文件，模型会拿到最近对话、命令与真实输出作为上下文。
- **cwd 跨步与跨调用同步**：每条执行命令结束后记录新的 `pwd`，后续步骤在该目录执行；任务结束时通过 `--cwd-file` 把最终目录交回 zsh 插件，插件自动 `cd` 到该目录并打印切换提示。
- **高风险命令确认**：agent 执行命令前会检测 `sudo`、`rm`、磁盘操作、关机重启、危险权限、强制 Git 操作、`kill -9`、`systemctl`、防火墙、用户管理、管道执行下载内容、写入系统关键路径、Docker/K8s 删除、发布/删除版本、下载即执行等高风险模式；交互提示 `y` 仅本次执行 / `a` 本任务后续高风险都执行 / `n` 拒绝，非 TTY 默认拒绝，`--yes` 可跳过确认。
- **`fix` 直接排查修复**：上一条命令失败后输入 `fix [补充说明]`，直接以 `fix` 模式启动 agent，携带上一条命令、退出码、cwd 与说明，在当前终端排查、修复并执行后续步骤，而不是只给出一条修复命令。
- **智能触发判定**：行首单行输入只有在符合中文、英文词数等条件且首词不是已知命令/路径时才拦截；可用忽略前缀、行首反斜杠跳过。
- **主模型 + 替补队列与 429 自动切换**：默认 DeepSeek V4.1 Flash Free，遇到 429 限流、额度不足、模型不可用、空响应或 `query` 输出无法解析时自动按 `fallback` 顺序切换下一个模型，并给出中文错误提示。
- **免费模型目录**：内置 10 个 OpenCode 免费模型，可离线查看与切换。
- **OOBE 首次配置 TUI**：交互式终端首次加载且无配置文件时自动拉起，也可随时运行 `oc-nl setup`。
- **本地 Web 配置台**：墨线手账风格的图形界面，可视化编辑模型、提示词、触发规则，带测试台、触发试算、请求日志、配置导出/导入与重置。
- **请求日志**：本地记录每次调用的时间、模式、模型、耗时、成功与否和请求预览。
- **灵活配置**：支持 TOML 配置文件、环境变量覆盖、旧 `agy-nl` 名称与 `AGY_NL_*` 环境变量兼容。

---

## 快速安装

支持 **Linux**，架构为 `x86_64` / `amd64` 或 `aarch64` / `arm64`（使用 musl 静态构建）。

### 方式一：一键安装脚本

```bash
curl -fsSL https://raw.githubusercontent.com/13055751/oc-nl/main/install.sh | bash
```

脚本会：

1. 识别系统与架构，下载对应的 Release 压缩包（`oc-nl-x86_64-unknown-linux-musl.tar.gz` 或 `oc-nl-aarch64-unknown-linux-musl.tar.gz`）。
2. 校验压缩包中包含 `oc-nl`，安装到 `~/.local/bin/oc-nl` 并赋予可执行权限。
3. 运行 `oc-nl version` 做一次版本检查。
4. 如果存在 `~/.oh-my-zsh`，安装 OMZ 插件到 `~/.oh-my-zsh/custom/plugins/oc-nl/oc-nl.plugin.zsh`（本地仓库运行脚本时优先复制本地 `plugin/oc-nl.plugin.zsh`，通过管道运行时从 GitHub 下载）。
5. 检查 `~/.zshrc` 是否已启用 `oc-nl`；默认只给出提示，不自动改文件。设置 `OC_NL_PATCH_ZSHRC=1` 时会用 `python3` 安全地修改 `plugins=(...)` 并先备份为 `~/.zshrc.oc-nl.bak`。

安装脚本支持以下环境变量：

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `OC_NL_VERSION` | `latest` | 要安装的 Release 版本，例如 `v0.1.0` |
| `OC_NL_INSTALL_DIR` | `$HOME/.local/bin` | 二进制安装目录 |
| `OC_NL_REPO` | `13055751/oc-nl` | GitHub 仓库（`owner/repo`） |
| `OC_NL_PATCH_ZSHRC` | `0`（未设置） | 设为 `1` 时，用 `python3` 把 `oc-nl` 加入 `~/.zshrc` 的 `plugins=(...)`，并先备份为 `~/.zshrc.oc-nl.bak` |

示例：安装指定版本并自动修改 `.zshrc`：

```bash
curl -fsSL https://raw.githubusercontent.com/13055751/oc-nl/main/install.sh \
  | OC_NL_VERSION=v0.1.0 OC_NL_PATCH_ZSHRC=1 bash
```

### 方式二：手动下载 Release 资产

```bash
# x86_64 机器；aarch64 请把文件名换成 oc-nl-aarch64-unknown-linux-musl.tar.gz
curl -fL -o oc-nl.tar.gz \
  https://github.com/13055751/oc-nl/releases/latest/download/oc-nl-x86_64-unknown-linux-musl.tar.gz
tar -xzf oc-nl.tar.gz
mkdir -p ~/.local/bin
install -m 0755 oc-nl ~/.local/bin/oc-nl
oc-nl version
```

请确保 `~/.local/bin` 在 `PATH` 中。

### 配置 Oh My Zsh 插件

一键安装脚本在检测到 `~/.oh-my-zsh` 时已经复制好插件。手动安装时：

```bash
mkdir -p ~/.oh-my-zsh/custom/plugins/oc-nl
cp plugin/oc-nl.plugin.zsh ~/.oh-my-zsh/custom/plugins/oc-nl/oc-nl.plugin.zsh
```

然后在 `~/.zshrc` 的 `plugins=(...)` 中加入 `oc-nl`：

```zsh
plugins=(git oc-nl)
```

重新加载 zsh：

```zsh
exec zsh
```

> 插件会优先使用 `OC_NL_BIN`，否则依次尝试 `$HOME/.local/bin/oc-nl` 与 `PATH` 中的 `oc-nl`。如果找不到二进制，插件会尝试用 `curl` 自动下载当前架构的 Release 到目标路径；设置 `OC_NL_NO_DOWNLOAD=1` 可禁用自动下载，`OC_NL_BIN` 可显式指定二进制路径，`OC_NL_DOWNLOAD_BASE` 可覆盖下载基准地址。

### 首次使用：自动 OOBE

当插件在**交互式 TTY** 中加载，且 `oc-nl setup-status` 判定尚未创建配置文件时，会自动启动 `oc-nl setup` 的 OOBE 配置向导（全屏 TUI）。向导共 5 步：

1. 欢迎与检查（配置路径、目录权限、网关、模型链、zsh 集成）
2. 模型与网关（主模型、备用模型队列、Base URL、API Key、effort、超时）
3. 连通性测试（向主模型发送极短测试消息）
4. 触发规则（中文拦截、英文最小词数、忽略前缀）
5. 完成（保存配置并显示摘要）

- 手动启动向导：`oc-nl setup`
- 非交互环境写入默认配置：`oc-nl setup --yes`（若配置已存在则保持不变）
- 跳过自动 OOBE：设置 `OC_NL_NO_OOBE=1`
- 检查是否已配置：`command oc-nl setup-status`（或直接运行二进制；退出码 `0` 表示配置文件已存在，`1` 表示尚未配置）

配置文件默认保存在 `~/.config/oc-nl/config.toml`（权限 `0600`）。

### 从旧内联实现迁移

如果你曾在 `~/.zshrc` 中直接粘贴过旧版内联实现（旧函数、旧 ZLE 钩子或旧的“自然语言→命令”块），请：

1. 删除 `~/.zshrc` 中那一整段旧内联实现，只保留 `plugins=(... oc-nl)` 加载本仓库的 OMZ 插件；
2. 本仓库的 `install.sh` **不会自动删除**旧内联块，且因为旧块中也可能出现 `oc-nl` 字样，脚本可能误判“已启用”而跳过自动修补，请人工确认；
3. 执行 `exec zsh`，再运行 `oc-nl doctor` 检查插件文件、`zshrc` 集成与会话目录。

---

## 日常使用

### 直接输入自然语言：多步执行任务

在交互式 zsh 提示符**行首**直接输入一句需求并回车：

```text
查看占用 8080 端口的进程
把当前目录切到 /tmp 并列出文件
统计 src 目录下每个 .rs 文件的行数
```

流程如下：

1. 插件判定为自然语言并拦截本次回车；
2. 终端打印需求、会话 ID 与当前目录，调用 `oc-nl agent`；
3. 模型返回下一步动作，oc-nl 直接在当前终端执行命令，命令的 stdout/stderr 实时显示，退出码与真实输出回传给模型；
4. 模型继续下一步或给出最终结果，直到任务完成或达到最大步数；
5. 如果执行过程中 `cd` 到了其他目录，任务结束后当前终端会自动切到最终目录并打印 `oc-nl: 当前目录已切换 → ...`。

英文短句同样可以，例如 `please list files in this directory`（首词 `please` 不是已知命令，满足英文词数与字符规则；像 `find large files` 这种首词是真实命令的输入会直接交给 shell 执行）。

同一终端里继续输入追问即可延续上下文，例如“只看 LISTEN 状态的”“把刚才的结果保存到文件”，agent 会带着本终端最近会话记忆继续执行；新开终端默认获得新的 `OC_NL_SESSION_ID=ocnl-$$`，会话互不串话。

多步任务运行中：

- 进度、意图、命令和退出码会实时输出；任务结束时打印 `✓` 或 `✗` 及模型/步数/耗时；
- 已执行步骤的副作用不会因为后续失败而回滚；
- 按 `Ctrl+C` 可中断当前前台 `oc-nl` 进程并回到提示符；单条命令还受独立超时保护（默认 180 秒，可用 `OC_NL_CMD_TIMEOUT` 调整，超时会终止该命令的整个进程组）；
- 被拦截的自然语言原句会进入 zsh 历史记录，内部执行函数名不会污染历史。

### 上一条命令排错：`fix`

上一条命令失败后，在提示符输入：

```zsh
fix
fix 提示 ModuleNotFoundError，先检查虚拟环境和依赖
```

新的 `fix` 行为：

- 直接在当前终端启动 agent（`--mode=fix`）排查、修复并执行后续步骤，而不是只生成一条修复命令；
- 自动携带上一条命令、退出码、当时的 cwd 以及你输入的补充说明；
- 同样受高风险命令确认、步数上限与命令超时约束；
- 插件通过 `preexec`/`precmd` 记录上一条用户命令，但会排除 `fix`、`oc-nl`、`agy-nl`、`_oc_nl_inline_agent`、`clear`、`cls`、`exit`、`history`，因此连续执行 `fix` 不会把 `fix` 自身当成上一条命令；没有记录到上一条命令时会提示错误。

### 单次跳过拦截

在行首加一个反斜杠 `\`（默认忽略前缀之一），可跳过本次拦截，整行按原样交给 Shell：

```zsh
\echo 这次不会被 oc-nl 拦截
```

也可以把某类前缀加入配置项 `triggers.ignore_prefixes`，或临时执行 `oc-nl off` 关闭插件。

### 开关与状态

```zsh
oc-nl on        # 开启插件（写入配置 enabled=true 并立即生效）
oc-nl off       # 关闭插件（写入配置 enabled=false 并立即生效）
oc-nl status    # 查看开关、模型、fallback、超时、触发规则与配置路径
```

插件启动时以及每次提示符刷新时（检测到配置文件 mtime 变化后）会重新执行 `oc-nl config shell` 同步运行时变量，因此在 Web 配置台、TUI 或 `oc-nl config set` 中保存的修改会自动生效。

### 兼容旧名称 `agy-nl`

- 命令别名：`agy-nl` 等价于 `oc-nl`（例如 `agy-nl status`、`agy-nl web`、`agy-nl agent "..."`）。
- 旧环境变量兼容：当新的 `OC_NL_*` 变量未设置时，插件启动时会把以下旧变量复制到对应新变量；Rust 核心的 `Config::effective` 也会直接读取这些旧变量：

| 旧变量 | 对应新变量 |
| --- | --- |
| `AGY_NL_MODEL` | `OC_NL_MODEL` |
| `AGY_NL_EFFORT` | `OC_NL_EFFORT` |
| `AGY_NL_TIMEOUT` | `OC_NL_TIMEOUT` |
| `AGY_NL_API_KEY` | `OC_NL_API_KEY` |

### 使用命令行直接运行 agent

不依赖交互式拦截时，也可以显式调用：

```bash
oc-nl agent "把当前目录切到 /tmp 并列出文件"
oc-nl agent "排查并修复测试失败" --max-steps 12
oc-nl agent "统计并汇总当前目录的文件大小" --format json
oc-nl run "清理 __pycache__ 目录"          # agent 别名
oc-nl agent-run "..."                      # 直接调用二进制时可用；插件函数未转发此别名
oc-nl agent --mode fix --cmd "cargo test" --exit-code 101 --note "编译失败" --cwd "$PWD"
```

---

## 触发规则

只有**交互式 zsh 行首**（ZLE `accept-line`，`CONTEXT=start`）且为**单行**的输入才会参与拦截判定。判定顺序与插件 `_oc_nl_should_intercept` 一致：

1. **插件总开关**：`enabled=false`（`OC_NL_ENABLED=0`）时一律放行。
2. **空输入 / 多行输入**：直接交给 Shell。
3. **忽略前缀 `ignore_prefixes`**：去掉首尾空白后的输入若以任一项开头，直接放行。默认列表（尾部空格会保留）：
   `#`、`!`、`\`、`sudo `、`export `、`local `、`typeset `、`alias `、`unalias `、`cd `、`source `、`. `、`eval `、`exec `。
4. **路径 / 赋值 / URL**：首词包含 `=`，或以 `/`、`./`、`../`、`~` 开头，或包含 `://`，直接放行。
5. **首词必须是未知命令**：如果第一个词是 Shell 内建命令或 `PATH` 中的可执行命令（插件用 `whence --` 判断），或当前目录存在同名文件（`-e`），直接放行。**只有首词不是已知命令时才会进入后续判断。**
6. **中文触发 `triggers.chinese`**：开启时，输入包含中文字符 → **拦截**，原因“中文自然语言”。
7. **英文最小词数 `triggers.english_min_words`**：默认 `3`，配置校验范围 `1–12`（Web 配置台滑杆为 `1–8`）。英文输入需要同时满足：
   - 按空白分词后的词数 ≥ `english_min_words`；
   - 首词只包含 ASCII 字母；
   - 不包含 `" -"`（避免把带选项的命令当成自然语言）；
   - 不包含 Shell 元字符 `;`、`&`、`|`、`>`、`<`、反引号，也不包含 `$(` 或 `${`。

   命中则**拦截**，原因“英文自然语言短句”；否则放行（“看起来像普通命令”）。
8. 其余情况放行，交给 Shell。

> 提示：英文命令若想避免误拦截，可以正常带上选项、使用已知命令开头，或者把 `english_min_words` 调大，或使用 `\` 跳过单次拦截。Rust 侧的 `src/triggers.rs` 与插件语义对应，供 `trigger-check`、Web 触发试算器与 `/api/triggers/check` 使用。

---

## 命令行接口（CLI）

直接运行 Rust 二进制 `oc-nl`（无参数）或 `oc-nl help` 可查看用法。通过 OMZ 插件调用时，`oc-nl` 是封装了 `on/off/status/setup/web/ui` 等逻辑的 zsh 函数；`agent`、`run`、`query`、`ping`、`config`、`models`、`doctor`、`version`、`help` 会转发给 Rust 二进制，其他子命令与二进制别名（如 `agent-run`、`q`、`cfg`、`init`、`oobe`、`setup-status`、`trigger-check`）请用 `command oc-nl <子命令>` 或 `~/.local/bin/oc-nl <子命令>` 直接调用。

### 子命令表

| 命令 | 说明 |
| --- | --- |
| `oc-nl agent <需求> [选项]` | 在当前终端多步执行自然语言任务并保留会话记忆。`<需求>` 可由多个位置参数拼接，也可用 `--request <需求>` 传入。别名 `run`、`agent-run`（`agent-run` 仅二进制支持）。 |
| `oc-nl run <需求> [选项]` | `agent` 的别名。 |
| `oc-nl agent-run <需求> [选项]` | `agent` 的别名（直接调用二进制时可用）。 |
| `oc-nl query --mode cmd / fix --prompt ... [--cmd ...] [--exit-code ...] [--note ...] [--cwd ...] [--model ...] [--format zsh]` | **低层接口**：调用模型生成或修复单条命令，默认输出 JSON，不执行命令。`--format zsh` 输出供插件 `eval` 的 `OCNL_*` 变量。别名 `q`。 |
| `oc-nl ping [--model ID]` | 测试当前主模型或指定模型的连通性，输出 JSON（`ok`、`model`、`latency_ms`、`error`）；成功退出码 `0`，失败 `1`。 |
| `oc-nl config get <key>` | 读取配置项（包括 `prompt.agent_system`）。 |
| `oc-nl config set <key> <value>` | 修改并保存配置项（保存前校验）。 |
| `oc-nl config shell` | 输出供 zsh 插件 `eval` 的运行时变量：`OC_NL_ENABLED`、`OC_NL_CHINESE`、`OC_NL_ENGLISH_MIN_WORDS`、`OC_NL_IGNORE_PREFIXES`。 |
| `oc-nl config show` | 以 TOML 形式打印当前配置。 |
| `oc-nl config path` | 打印配置文件路径。 |
| `oc-nl config reset` | 恢复默认配置并写入配置文件（`config` 子命令可写作 `cfg`）。 |
| `oc-nl models [--json]` | 列出内置免费模型目录（默认表格，`--json` 输出 JSON）。 |
| `oc-nl setup [--yes\|-y]` | 启动 OOBE 首次配置向导（TUI）。别名 `init`、`oobe`。`--yes` 在非交互环境写入默认配置（若已存在则保持不变）。 |
| `oc-nl setup-status` | 检查是否已完成首次配置（配置文件是否存在）：已配置退出码 `0` 并打印 `configured`，否则 `1` 并打印 `not-configured`。插件函数未转发，请用 `command oc-nl setup-status` 或直接调用二进制。 |
| `oc-nl web [--port N] [--no-open]` | 启动本地 Web 配置台。别名 `ui`。`--port N` 指定端口；`--no-open`（或 `--open=false`）不自动打开浏览器。 |
| `oc-nl on` / `oc-nl off` | 开启 / 关闭插件（写入 `enabled` 并立即生效；由 zsh 插件函数提供）。 |
| `oc-nl status` | 查看开关、主模型、fallback、超时、触发规则与配置路径（由 zsh 插件函数提供；已加载插件时直接运行 `oc-nl` 默认等价于 `status`）。 |
| `oc-nl doctor` | 环境与集成自检：二进制、配置文件、开关、模型、fallback、Base URL、超时、zshrc、插件文件、日志路径与条数、会话目录与会话文件数。 |
| `oc-nl trigger-check --input <文本>` | 输出触发判定 JSON（`intercept`、`reason`），不传 `--input` 时为空串。插件函数未转发，请用 `command oc-nl trigger-check ...`。 |
| `oc-nl version` | 打印版本号（当前为 `0.1.0`）。也支持 `--version`、`-v`、`-V`。 |
| `oc-nl help` | 打印用法。也支持 `--help`、`-h`；二进制无参数时同样打印用法。 |

### `agent` 参数

| 参数 | 说明 |
| --- | --- |
| 位置参数 / `--request <需求>` | 任务需求；多个位置参数以空格拼接。`--mode fix` 且需求为空时，会自动使用“修复上一条失败命令”或加上 `--note` 的默认需求。 |
| `--mode cmd / fix` | 模式，默认 `cmd`；`fix` 用于排错修复语境。 |
| `--cmd <上一条命令>`、`--exit-code <退出码>`、`--note <说明>` | 传给提示词与 `fix` 上下文。 |
| `--cwd <目录>` | 初始工作目录；默认当前进程工作目录，若指定路径不是目录则回退到当前进程工作目录。 |
| `--last-cmd <命令>`、`--last-exit <退出码>` | 上一条交互终端命令与退出码（插件自动传入）。 |
| `--session <ID>` | 会话 ID 覆盖；未传时取 `OC_NL_SESSION_ID`，再回退 `term-<ppid>` / `default`。ID 会清洗为字母数字、`-`、`_`，最长 64 字符。 |
| `--max-steps <N>` | 最大模型步数，默认 `8`（也可由 `OC_NL_MAX_STEPS` 提供），最终限制在 `1–20`。 |
| `--model <ID>` | 本次调用只尝试指定模型，不走 fallback 队列（也不写回配置）。 |
| `--cwd-file <路径>` | 任务结束后把最终 cwd 写入该文件；zsh 插件用它同步当前终端目录。 |
| `--format human / json` | 默认 `human`；`json` 关闭实时流式输出，只在标准输出打印最终 JSON。 |
| `--yes` | 自动批准本次任务中的高风险命令（会打印警告），不写入配置；仅建议在可信任务/非交互环境使用。 |

### `agent` 的 human 与 JSON 输出

`human` 模式（默认）下：

- 标准输出/标准错误实时显示每一步执行的命令输出；
- 进度信息打印到 stderr，例如 `▶ 步骤 1/8`、意图、命令、`↳ 退出码 0 · 25ms`；
- 高风险命令会在 `/dev/tty` 弹出确认提示；
- 结束时报 `✓ <结果说明>` 及模型、步数、耗时，失败时报 `✗ <错误>`；
- 进程退出码：任务 `ok=true` 为 `0`，否则为 `1`。

`--format json` 示例：

```json
{
  "ok": true,
  "exit_code": 0,
  "model": "deepseek-v4.1-flash-free",
  "latency_ms": 5120,
  "error": null,
  "message": "已切换到 /tmp 并列出文件",
  "steps": 2,
  "final_cwd": "/tmp",
  "commands": [
    {
      "command": "cd /tmp && ls",
      "exit_code": 0,
      "output": "…输出内容（过长时中间截断，约 6000 字符）…",
      "reason": "切换目录并列出文件",
      "denied": false,
      "duration_ms": 25
    }
  ]
}
```

字段说明：

- `ok`：模型最终是否以 `{"action":"done","ok":true}` 确认任务完成；
- `exit_code`：成功为 `0`；失败时取最后一条命令的非零退出码，否则为 `1`（注意子命令进程本身失败时仍返回 `1`）；
- `model`：最后实际使用/尝试的模型；
- `latency_ms`：整个任务耗时；
- `error` / `message`：错误信息与模型最终结论，可为 `null`；
- `steps`：模型调用步数（达到上限时等于上限）；
- `final_cwd`：任务结束时的最终工作目录，也写入 `--cwd-file`；
- `commands`：本次任务计划并处理的命令记录，包含被用户拒绝的命令（`denied: true`、`exit_code: 126`、输出为未运行说明）；每条含 `command`、`exit_code`、`output`、`reason`（可能省略）、`denied`、`duration_ms`。

### `query` 低层接口

`query` 保留给脚本、调试与 Web 测试台使用：它只调用模型返回建议命令/修复命令，**不会执行命令**。默认使用 `prompt.cmd_system`（`cmd` 模式）或 `prompt.fix_system`（`fix` 模式）渲染模板，输出 JSON：

```json
{
  "ok": true,
  "command": "ls -la",
  "model": "deepseek-v4.1-flash-free",
  "latency_ms": 1200,
  "attempts": [
    { "model": "deepseek-v4.1-flash-free", "ok": true, "latency_ms": 1200 }
  ],
  "raw": "…模型原始输出预览（最多 600 字符）…"
}
```

- `ok`、`command?`、`reason?`（fix 模式可能返回）、`error?`、`model`、`latency_ms`、`attempts`（每个模型的耗时/错误）、`raw?`；
- `--format zsh` 输出可 `eval` 的变量：`OCNL_QUERY_OK`、`OCNL_CMD`、`OCNL_REASON`、`OCNL_ERR`、`OCNL_MODEL`、`OCNL_LATENCY_MS`；
- `--model` 只尝试指定模型；失败时按顺序切换 fallback；
- `cmd` 模式解析 JSON 失败时会尝试取第一条非空单行文本作为命令（≤400 字符且不含“抱歉”“无法”）；`fix` 模式要求有效 JSON；
- 日志模式记为 `cmd` / `fix`。`prompt.cmd_system` 与 `prompt.fix_system` 同时被 `query` 和 Web `/api/test` 使用；agent 任务使用 `prompt.agent_system`。

---

## Web 配置台

```bash
oc-nl web                 # 使用 ui.web_port（0=随机空闲端口）并尝试打开浏览器
oc-nl web --port 8765     # 指定端口（N>0 优先于配置）
oc-nl web --no-open       # 不自动打开浏览器（也支持 --open=false）
```

- 只监听 **`127.0.0.1`**，不监听外部网卡。
- 端口优先级：`--port N`（N>0）> 配置项 `ui.web_port`（非 0 时）> 系统随机分配空闲端口（默认 `ui.web_port=0`）。
- 每次启动生成新的 32 个十六进制字符随机 token（仅存在进程内存中，服务退出即失效），并打印：

```text
oc-nl web 配置台已启动
  地址: http://127.0.0.1:43127/?token=xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
  提示: 按 Ctrl+C 停止服务
```

- 首页 `/` 必须携带 `?token=...` 才返回页面（否则 HTTP `403` 提示“需要访问令牌”）；
- 所有 `/api/*` 请求必须携带请求头 `X-OCNL-Token: <token>` 或查询参数 `?token=<token>`，否则返回 HTTP `401` 与 `{"ok":false,"error":"未授权：缺少有效 token"}`；
- 静态资源 `/styles.css`、`/app.js`、`/favicon.ico` 不需要 token，其中 favicon 返回 `204`；
- `ui.open_browser=true` 且未传 `--no-open` / `--open=false` 时，会依次尝试 `xdg-open`、`gio open` 打开浏览器；按 `Ctrl+C` 停止服务。

### 页面分区

| 标签页 | 功能 |
| --- | --- |
| 概览 Overview | 请求统计（总数/成功率/平均延迟/当前模型）、启用开关、模型超时调节、当前模型连通性测试、版本/配置/二进制/zshrc 状态 |
| 模型与服务 Models | 选择主模型（内置 10 个免费模型）、编辑 fallback 队列与请求顺序、Base URL / API Key / effort / timeout |
| 提示词 Prompt | 编辑 `prompt.agent_system`（多步任务代理模板，含占位符提示与字符计数）、`prompt.cmd_system` 与 `prompt.fix_system`，每项均支持恢复默认；也可用 `oc-nl config get/set prompt.agent_system` 或 `/api/config` 修改 |
| 触发规则 Triggers | 开关中文触发、英文最小词数（滑杆 1–8）、忽略前缀列表，并用 `/api/triggers/check` 实时试算 |
| 测试台 Playground | 以 `cmd` 或 `fix` 模式调用 `/api/test`，查看建议命令、耗时、模型与 fallback 尝试记录（不会执行命令） |
| 日志 Logs | 查看统计、按模型分布与最近请求记录，支持刷新和清空 |
| 关于与备份 About | 版本与路径信息、导出 / 导入配置 JSON、重置全部配置、终端用法速查 |

Web 配置台通过 `PUT /api/config` 保存的配置会直接写入 `~/.config/oc-nl/config.toml`（`0600`）；下一次提示符刷新时插件会自动重新加载。

### API 端点

授权说明：除静态资源外，所有 `/api/*` 请求需要 `X-OCNL-Token` 请求头或 `?token=` 查询参数。未授权返回 HTTP `401`。

| 方法与路径 | 请求体 | 响应（成功） |
| --- | --- | --- |
| `GET /api/config` | — | `{ config, meta }`；`meta` 含 `version`、`binary`、`config_path`、`config_exists`、`zshrc_enabled`、`history_path`、`defaults` |
| `PUT /api/config` | 完整 `Config` JSON（可省略字段由默认值补齐；Web 页面保存时会提交包含 `prompt.agent_system` 的完整配置） | `{ ok: true, config }`；校验失败 HTTP `400` `{ ok: false, error }`，写盘失败 HTTP `500` |
| `POST /api/config/reset` | — | `{ ok: true, config }`（恢复默认并写盘） |
| `GET /api/models` | — | `{ ok: true, source: "builtin", models: [{ id, name, free, context, output, capabilities, note }] }` |
| `POST /api/ping` | `{ "model": "可选模型 ID" }` | `{ ok, model, latency_ms, error? }` |
| `POST /api/test` | `{ mode, prompt, cmd, exit_code, note, cwd }` | `QueryResult`：`{ ok, command?, reason?, error?, model, latency_ms, attempts: [{ model, ok, latency_ms, error? }], raw? }` |
| `POST /api/triggers/check` | `{ input, triggers?: { chinese, english_min_words, ignore_prefixes } }` | `{ intercept, reason }`（不传 `triggers` 时使用磁盘配置） |
| `GET /api/logs` | — | `{ ok: true, entries: [...], stats: { total, ok, fail, avg_latency_ms, by_model: [{ model, count, ok }] } }` |
| `POST /api/logs/clear` | — | `{ ok: true }` |

说明：

- `POST /api/test` 使用**磁盘上已保存的配置**调用模型（不执行命令），并会像终端调用一样追加一条日志（模式 `cmd` / `fix`）；修改配置后请先保存再测试。
- `POST /api/triggers/check` 可直接使用前端编辑中的触发规则试算，无需先保存。
- `GET /api/logs` 最多返回最近 200 条日志记录，`stats` 基于这些已加载记录计算。

---

## 配置

配置文件路径优先级：

1. 环境变量 `OC_NL_CONFIG`（非空）；
2. `${XDG_CONFIG_HOME:-$HOME/.config}/oc-nl/config.toml`（默认 `~/.config/oc-nl/config.toml`）。

保存时会自动创建父目录并把文件权限设为 `0600`；配置文件不存在或解析失败时使用默认配置，部分缺失字段由默认值补齐（空 `version`、`effort`、`timeout_secs`、三个提示词也会回填默认值）。

### 默认配置项

| 配置项 | 默认值 | 说明 |
| --- | --- | --- |
| `version` | `1` | 配置版本；只读（`config set` 不接受） |
| `enabled` | `true` | 插件总开关 |
| `model.base_url` | `https://opencode.ai/inference/openai/v1` | OpenAI 兼容推理接口地址，必须以 `http://` 或 `https://` 开头 |
| `model.api_key` | `public` | 免费模型默认 Key，无需登录 |
| `model.model` | `deepseek-v4.1-flash-free` | 主模型 |
| `model.fallback` | `["big-pickle", "mimo-v2.6-flash-free", "flint-v1.1-free"]` | 备用模型队列，按顺序去重尝试 |
| `model.effort` | `low` | 推理强度（`none` / `minimal` / `low` / `medium` / `high` / `xhigh` / `max` 或自定义字符串） |
| `model.timeout_secs` | `45` | 单次模型请求超时，配置校验范围 `3–300` 秒 |
| `triggers.chinese` | `true` | 是否拦截包含中文的输入 |
| `triggers.english_min_words` | `3` | 英文最小词数，配置校验范围 `1–12` |
| `triggers.ignore_prefixes` | `["#", "!", "\\", "sudo ", "export ", "local ", "typeset ", "alias ", "unalias ", "cd ", "source ", ". ", "eval ", "exec "]` | 忽略前缀列表（尾部空格有意义） |
| `prompt.cmd_system` | 命令生成模板 | 供 `query --mode cmd` 与 Web `/api/test` 使用，要求模型输出 `{"command":"..."}` |
| `prompt.fix_system` | 报错修复模板 | 供 `query --mode fix` 与 Web `/api/test` 使用，要求模型输出 `{"command":"...","reason":"..."}` |
| `prompt.agent_system` | 多步任务代理模板 | 供 `agent` / 自然语言拦截 / `fix` 的每一步使用，要求模型输出 `run` / `done` JSON 动作 |
| `ui.web_port` | `0` | Web 配置台端口；`0` 表示由系统随机分配空闲端口 |
| `ui.open_browser` | `true` | 启动 Web 配置台时是否尝试打开浏览器 |
| `ui.theme` | `paper` | 配置中保存的主题名 |

模板占位符：`{cwd}`、`{request}`、`{cmd}`、`{exit_code}`、`{note}`（`agent_system` 默认使用 `{cwd}`、`{request}`、`{cmd}`、`{exit_code}`、`{note}`，运行时还会追加会话 ID、当前 cwd、上一条终端命令/退出码、最近会话上下文与本次任务真实执行记录）。

默认模板要点：

- `cmd_system`：要求模型只输出单行可执行 zsh 命令 JSON，不含 Markdown/反引号/解释；
- `fix_system`：要求模型根据上一条命令、退出码、说明输出修复命令 `command` 与简短中文原因 `reason`；
- `agent_system`：要求模型作为运行在用户终端里的任务代理，系统会直接执行命令并回传真实输出；每步只输出一个 JSON 对象，用 `run` 执行单条命令或 `done` 结束任务；命令非交互运行（stdin 为空），不要运行 `vim`/`top`/`less` 等交互程序或常驻服务，自动确认场景用 `-y`/`--yes`，失败后据退出码和输出调整，删除/`sudo`/改系统配置等破坏性操作必须确实必要并可能被用户拒绝。

### `config get/set` 支持的键

- `version`（只读）
- `enabled`
- `model.base_url`、`model.api_key`、`model.model`、`model.fallback`（逗号分隔）、`model.effort`、`model.timeout_secs`
- `triggers.chinese`、`triggers.english_min_words`、`triggers.ignore_prefixes`（逗号分隔）
- `prompt.cmd_system`、`prompt.fix_system`、`prompt.agent_system`
- `ui.web_port`、`ui.open_browser`、`ui.theme`

示例：

```bash
oc-nl config set model.model deepseek-v4.1-flash-free
oc-nl config set model.fallback "big-pickle,mimo-v2.6-flash-free,flint-v1.1-free"
oc-nl config set prompt.agent_system "你是运行在用户终端里的任务代理……"
oc-nl config set triggers.english_min_words 4
oc-nl config set enabled true
oc-nl ping
oc-nl query --mode cmd --prompt "查看占用 8080 端口的进程"
```

### 会话记忆与 cwd

- 路径：`${XDG_STATE_HOME:-$HOME/.local/state}/oc-nl/sessions/<id>.json`；
- 权限：`sessions` 目录 `0700`，会话 JSON 文件 `0600`；
- 结构：`id`、`created_at`、`updated_at`、`cwd`、`turns`；每轮包含 `ts`、`mode`（`cmd`/`fix`）、`request`、`commands`（命令、退出码、输出、`reason?`、`denied`、`duration_ms`）、`message?`、`error?`、`ok`；
- 保留策略：单会话超过 30 轮时删除最旧轮次；每次保存后全局清理，只保留最近修改的 80 个 `.json` 会话文件；
- 上下文注入：每次模型调用会附带该会话最近最多 6 轮、总计不超过约 6000 字符的请求、命令与真实输出（每条命令输出存入会话前截断至约 6000 字符，注入上下文时进一步压缩/截断）；
- 会话 ID：插件默认导出 `OC_NL_SESSION_ID="${OC_NL_SESSION_ID:-ocnl-$$}"`，因此同一终端的多轮自然语言任务与 `fix` 共享记忆；不同终端 PID 不同，默认互不干扰。`resolve_session_id` 顺序为 `--session` > `OC_NL_SESSION_ID` > `term-<ppid>` > `default`；
- cwd 同步：agent 每条命令通过临时探针文件记录执行后的 `pwd`（探针目录 `${XDG_STATE_HOME:-$HOME/.local/state}/oc-nl/tmp`，创建时尝试设为 `0700`），若目录有效则更新后续步骤的 `working_cwd`；最终目录经 `--cwd-file` 返回插件，插件用 `builtin cd -q` 同步当前终端并在变化时打印提示。会话文件中的 `cwd` 也会记录最终目录。

### 日志

- 路径：`${XDG_STATE_HOME:-$HOME/.local/state}/oc-nl/history.jsonl`（默认 `~/.local/state/oc-nl/history.jsonl`）；
- 每条记录：`ts`、`time`、`mode`、`model`、`latency_ms`、`ok`、`error?`、`preview`；
- 模式：`agent`（自然语言任务）、`fix`（排错修复，包括 agent 的 fix 模式）以及 `query` / Web 测试台记录的 `cmd`、`fix`；
- 请求预览截断到 120 字符，错误截断到 200 字符；追加后若总行数超过 400，会裁剪为最近 300 行；
- Web「日志」页与 `GET /api/logs` 最多读取最近 200 条；`oc-nl doctor` 统计最近最多 1000 条；可通过 Web 的“清空日志”或 `POST /api/logs/clear` 清空，也可直接删除该文件。

---

## 环境变量

### 运行时与插件

| 变量 | 说明 | 默认 / 取值 |
| --- | --- | --- |
| `OC_NL_BIN` | 指定插件使用的 `oc-nl` 二进制路径 | 默认优先 `$HOME/.local/bin/oc-nl`，其次 `PATH` 中的 `oc-nl` |
| `OC_NL_CONFIG` | 指定配置文件路径 | 未设置时为 `${XDG_CONFIG_HOME:-$HOME/.config}/oc-nl/config.toml` |
| `OC_NL_SESSION_ID` | 当前终端的会话 ID，决定会话记忆文件 | 插件默认导出 `ocnl-$$`；已设置则沿用；`agent --session` 优先 |
| `OC_NL_MAX_STEPS` | agent 默认最大步数（仅在未传 `--max-steps` 时生效） | 默认 `8`，限制 `1–20` |
| `OC_NL_CMD_TIMEOUT` | agent 单条命令执行超时（秒），超时会 SIGKILL 整个进程组 | 默认 `180`，限制 `1–3600` |
| `OC_NL_MODEL` | 覆盖主模型（仅本次调用生效，不写回配置） | 旧变量 `AGY_NL_MODEL` 兼容 |
| `OC_NL_FALLBACK_MODELS` | 覆盖 fallback 模型列表，逗号分隔（不写回配置） | 例如 `big-pickle,flint-v1.1-free`；无旧变量别名 |
| `OC_NL_API_KEY` | 覆盖 API Key（不写回配置） | 默认 `public`；旧变量 `AGY_NL_API_KEY` 兼容 |
| `OC_NL_BASE_URL` | 覆盖推理接口 Base URL（不写回配置） | 默认 `https://opencode.ai/inference/openai/v1` |
| `OC_NL_EFFORT` | 覆盖推理强度（不写回配置） | 旧变量 `AGY_NL_EFFORT` 兼容 |
| `OC_NL_TIMEOUT` | 覆盖模型请求超时（不写回配置） | 接受 `45`、`45s`、`45.5s`；四舍五入并限制在 `3–120` 秒；旧变量 `AGY_NL_TIMEOUT` 兼容 |
| `OC_NL_TUI_COLOR` | OOBE TUI 色彩模式 | `truecolor`（或 `true`/`24bit`/`rgb`）、`256`（或 `ansi256`）、`basic`（或 `16`/`mono`/`none`）；未设置或无法识别时根据 `COLORTERM` / `TERM` 自动判断，`NO_COLOR` 或 `TERM=dumb` 回退 basic |
| `OC_NL_NO_OOBE` | 非空时禁用插件的自动 OOBE 拉起 | 默认未设置（自动 OOBE 开启） |
| `OC_NL_NO_DOWNLOAD` | 非空时禁用插件自动下载缺失的二进制 | 默认未设置 |
| `OC_NL_DOWNLOAD_BASE` | 插件自动下载二进制的基准地址 | 默认 `https://github.com/13055751/oc-nl/releases/latest/download`，插件追加 `/oc-nl-<target>.tar.gz` |
| `OC_NL_AGENT` | oc-nl 执行 agent 命令时注入给子 shell 的内部标记 | 值为 `1` |
| `XDG_CONFIG_HOME` / `XDG_STATE_HOME` | 标准 XDG 目录变量，分别影响配置路径与状态/日志/会话路径 | 未设置时使用 `~/.config` 与 `~/.local/state` |
| `NO_COLOR` | 禁用 TUI 与 agent 输出的 ANSI 色彩 | 非空时生效（`OC_NL_TUI_COLOR` 优先于自动检测） |

补充说明：

- `OC_NL_MODEL`、`OC_NL_FALLBACK_MODELS`、`OC_NL_API_KEY`、`OC_NL_BASE_URL`、`OC_NL_EFFORT`、`OC_NL_TIMEOUT` 只在模型调用时通过 `Config::effective` 合并，**不会写入** `config.toml`；`OC_NL_TIMEOUT` 只影响模型请求，不影响 agent 单条命令超时（用 `OC_NL_CMD_TIMEOUT`）。
- 插件内部会通过 `oc-nl config shell` 同步运行时变量，一般不需要手动设置：`OC_NL_ENABLED`、`OC_NL_CHINESE`、`OC_NL_ENGLISH_MIN_WORDS`、`OC_NL_IGNORE_PREFIXES`。
- 旧变量仅这 4 个有兼容：`AGY_NL_MODEL`、`AGY_NL_EFFORT`、`AGY_NL_TIMEOUT`、`AGY_NL_API_KEY`。
- 安装脚本专用变量（`OC_NL_VERSION`、`OC_NL_INSTALL_DIR`、`OC_NL_REPO`、`OC_NL_PATCH_ZSHRC`）见“快速安装”一节。
- 颜色变量 `NO_COLOR` 影响 agent 进度与 TUI；OOBE TUI 额外支持 `OC_NL_TUI_COLOR`。

---

## 免费模型与 429 回退

oc-nl 直连 OpenCode 推理网关（OpenAI 兼容接口），使用免费模型无需登录，也不需要真实 API Key。默认模型配置：

| 配置项 | 默认值 |
| --- | --- |
| `model.base_url` | `https://opencode.ai/inference/openai/v1` |
| `model.api_key` | `public` |
| `model.model` | `deepseek-v4.1-flash-free` |
| `model.fallback` | `big-pickle` → `mimo-v2.6-flash-free` → `flint-v1.1-free` |
| `model.effort` | `low` |
| `model.timeout_secs` | `45` |
| `triggers.chinese` | `true` |
| `triggers.english_min_words` | `3` |
| `ui.web_port` / `ui.open_browser` / `ui.theme` | `0` / `true` / `paper` |

### 内置免费模型目录

`oc-nl models` 列出以下内置模型（`GET /api/models` 当前返回 `source: "builtin"`）：

| 模型 ID | 名称 | 上下文 / 输出 | 能力 | 备注 |
| --- | --- | --- | --- | --- |
| `deepseek-v4.1-flash-free` | DeepSeek V4.1 Flash 1214 Free | 200K / 32K | tools, structured_output, reasoning | 通用推荐 · 中文与 Shell 命令生成强（默认主模型） |
| `big-pickle` | Big Pickle | 200K / 32K | tools, structured_output, reasoning | 推理型 · 适合复杂多步问题（默认替补 1） |
| `muse-ember-1.1-free` | Muse Ember 1.1 Free | 1.0M / 270K | tools, reasoning | 百万上下文 · 多模态输入 |
| `subq-savant-1.4-free` | SubQ Savant 1.4 Free | 4.2M / 4.2M | tools, reasoning | 超长上下文实验模型 |
| `flint-v1.1-free` | Flint 1.1 Free | 200K / 32K | tools, reasoning | 轻快通用 · 备用顺手（默认替补 3） |
| `mimo-v2.6-flash-free` | MiMo v2.6 Flash Free | 200K / 32K | tools | 轻量快速（默认替补 2） |
| `hy4-flash-free` | HY4 Flash Free | 200K / 32K | — | 快速响应备用 |
| `iceman-free` | Iceman Free | 200K / 32K | — | 稳定备用 |
| `nemotron-3.5-lightning-free` | Nemotron 3.5 Lightning Free | 200K / 32K | — | 极速响应 |
| `nemotron-3.5-super-vl-free` | Nemotron 3.5 Super VL Free | 200K / 32K | — | 视觉语言模型 |

### 回退机制与错误提示

- 请求链为：主模型 → `model.fallback`（自动去重、忽略空项）。`--model <ID>`（`agent` / `query` / `ping`）只尝试指定模型，不走 fallback。
- 每次模型请求按模型链顺序尝试：
  - 遇到限流 **429**（`RateLimit`）、额度用尽、鉴权失败、模型不可用、请求错误，或 `query` 模式下模型输出无法解析为有效命令时，记录一次失败尝试并**自动切换下一个模型**；
  - `generate_text`（agent 每步）收到空响应时记录“模型返回了空内容”并继续切换下一个模型；
  - 遇到**请求超时**时记录失败并停止本次调用的后续 fallback，避免在多个模型上反复等待；
  - `fallback` 是自动切换，不是对同一模型原地重试；全部失败时返回最终错误并结束本次调用/任务（agent 解析动作失败也会结束并带上模型输出预览）。
- 错误信息会转换成中文友好提示，例如：
  - 429：`免费模型触发限流（429）`，若网关返回 `Retry-After` 会追加 `，约 N 秒后可重试`；
  - 额度：`免费额度已用完`；鉴权：`API Key 无效或未授权`；上下文超限：`输入超出模型上下文长度`；内容拦截：`内容被安全策略拦截`；
  - 其他：`模型调用失败：<网关返回的原文>`、`请求超时（45s）`、`模型未返回有效的命令 JSON` 等。
- 每次尝试（模型、是否成功、耗时、错误）会记录在 `query` 返回的 `attempts` 数组里；agent 的最终结果只记录最终模型与整体耗时（`oc-nl agent` JSON 不含 attempts；`/api/test` 与 `query` 返回 attempts）。
- 默认模型超时 45 秒（每个模型尝试单独计时；配置校验允许 `3–300` 秒，环境变量 `OC_NL_TIMEOUT` 会限制在 `3–120` 秒）；命令执行超时另由 `OC_NL_CMD_TIMEOUT` 控制（默认 180 秒）。

### 模型交互 JSON 协议

- **agent 每一步**（`prompt.agent_system`）：模型只输出一个 JSON 对象：
  - 执行命令：`{"action":"run","command":"单条可直接执行的 zsh 命令","reason":"简短中文意图"}`（解析器也容忍 `execute`/`shell`/`command` 及 `cmd` 字段别名）；
  - 完成：`{"action":"done","message":"简短中文结果","ok":true}`（容忍 `finish`/`complete`/`final`、`summary`/`text` 字段，以及省略 `action` 的容错）；`ok:false` 会视为任务失败；
  - 命令在非交互环境运行：stdin 为空，不启动交互式程序；模型需自行据退出码和输出调整下一步。
- **query / Web `/api/test`**（`cmd_system` / `fix_system`）：
  - `cmd` 模式：`{"command":"..."}`；无效 JSON 时尝试取第一条非空单行文本（≤400 字符且不含“抱歉”“无法”）；
  - `fix` 模式：`{"command":"...","reason":"..."}`；
  - `query` 与 `/api/test` 只返回命令建议，**不执行**。

---

## 从源码构建与 Release

### 本地构建

要求：Rust **≥ 1.88**，Cargo edition **2021**，Linux 环境。

```bash
cargo build --release
./target/release/oc-nl version
install -m 0755 target/release/oc-nl ~/.local/bin/oc-nl
```

Release 资产使用 musl 静态构建。以 x86_64 为例（Debian/Ubuntu 需先安装 `musl-tools`）：

```bash
rustup target add x86_64-unknown-linux-musl
cargo build --release --target x86_64-unknown-linux-musl
```

### GitHub Actions 发布流程

工作流位于 `.github/workflows/release.yml`（`build-and-release`）：

- 触发条件：推送到 `main`、推送 `v*` 标签、Pull Request、手动 `workflow_dispatch`；权限 `contents: write`。
- `build` 任务使用矩阵构建两个目标并上传构建产物（Actions artifact）：
  - `x86_64-unknown-linux-musl`：安装 `musl-tools`，在 `ubuntu-latest` 上原生构建；
  - `aarch64-unknown-linux-musl`：通过 `houseabsolute/actions-rust-cross@v1` 交叉构建。
- 每个目标把 `target/<target>/release/oc-nl` 复制为 `dist/oc-nl`，尝试 `strip` 后打包为 `oc-nl-<target>.tar.gz`（压缩包根目录为 `oc-nl`）。
- 只有推送 `v*` 标签时，`release` 任务才会下载全部产物，通过 `softprops/action-gh-release@v2` 创建 Release 并上传资产，同时自动生成 Release Notes。

发布新版本示例：

```bash
git tag v0.1.0
git push origin v0.1.0
```

Release 资产文件名：

- `oc-nl-x86_64-unknown-linux-musl.tar.gz`
- `oc-nl-aarch64-unknown-linux-musl.tar.gz`

---

## 目录结构

```text
oc-nl/
├── .github/workflows/release.yml   # CI：构建 musl 二进制并发布 GitHub Release
├── assets/web/                     # 本地 Web 配置台静态资源（由 include_str! 内嵌进二进制）
│   ├── index.html
│   ├── styles.css
│   └── app.js
├── plugin/oc-nl.plugin.zsh         # Oh My Zsh 插件：ZLE 拦截、内联 agent、fix、会话 ID、cwd 同步、自动下载
├── src/
│   ├── main.rs                     # CLI 入口、子命令分发（agent/query/ping/config/web 等）
│   ├── agent.rs                    # 多步 agent 循环、会话记忆、cwd 探针、高风险确认、命令执行与超时
│   ├── config.rs                   # 配置模型、默认值（含 agent_system）、TOML 读写（0600）与环境变量覆盖
│   ├── engine.rs                   # 模型调用、JSON/文本解析、fallback、429/超时错误转换
│   ├── triggers.rs                 # 触发判定（与 zsh 插件逻辑对应，供 Web 试算）
│   ├── models.rs                   # 内置 10 个免费模型目录
│   ├── logs.rs                     # 本地 JSONL 历史日志（裁剪与读取）
│   ├── web.rs                      # 本地 HTTP 服务、token 校验与 /api/* 接口
│   └── tui/                        # OOBE 首次配置 TUI
│       ├── mod.rs                  # 入口、TUI 生命周期、--yes 与 TTY 判断
│       ├── app.rs                  # 向导状态、键盘交互、校验与保存
│       ├── canvas.rs               # 字符画布、调色板与颜色模式检测
│       ├── layout.rs               # 布局、步骤标签与组件
│       └── render.rs               # 各步骤界面绘制
├── install.sh                      # 一键安装脚本
├── Cargo.toml                      # Rust 包定义与依赖
├── Cargo.lock
├── README.md
└── .gitignore
```

---

## 安全与隐私

- **配置文件**：`~/.config/oc-nl/config.toml`（受 `XDG_CONFIG_HOME` / `OC_NL_CONFIG` 影响），保存时权限设为 `0600`。如果填写了自定义 `model.api_key`，请勿提交到版本库或分享给他人。
- **agent 直接执行命令**：自然语言任务会被模型规划为真实的 shell 命令并直接在终端执行，**不是沙箱**。高风险确认是基于模式匹配的启发式防护（如 `sudo`、`rm`、`dd`/`mkfs`、关机重启、`chmod -R`/`chmod 777`、`chown -R`、`git reset --hard`/`git clean -f`/强制推送、`kill -9`/`pkill`/`killall`、`systemctl`、防火墙、用户管理、`crontab -r`、Fork 炸弹、`| sh`/`| bash`/`| zsh`、写 `/etc` 或 `/dev/sd*`、`docker system prune`/`docker volume rm`/`docker rm -f`、`kubectl delete`/`terraform destroy`、发布/删除版本、`base64 -d | sh`、`eval "$(curl ...)"` 等），**不是穷尽列表**，也可能误报/漏报；请在终端里留意每一步实际执行的命令和输出，必要时按 `Ctrl+C` 中断。
- **确认交互**：高风险确认直接读写 `/dev/tty`；非 TTY 环境（脚本、CI、管道）无法读取确认时默认拒绝执行；`--yes` 会自动批准本次任务的全部高风险命令（不持久化），只应在可信任务中使用。`a` 仅对当前任务剩余步骤自动批准，下一次调用重新确认。
- **命令执行环境**：agent 每条命令以 `zsh -c`（找不到时回退 `sh`）在独立进程组、stdin 为空的环境中执行，并注入 `OC_NL_AGENT=1`；默认单条命令超时 180 秒，超时会 SIGKILL 整个进程组并将退出码记为 124。已有的文件和系统改动不会回滚。
- **发送给模型的内容**：除了你的需求、cwd、上一条命令/退出码/说明，agent 还会把同一终端会话中最近最多 6 轮、总计约 6000 字符的历史（含命令与真实输出）以及本次任务执行记录发送到 `model.base_url`；请求只发往你配置的推理网关（默认 OpenCode），oc-nl 没有额外的遥测或数据上报逻辑。使用自定义 Base URL 或处理敏感数据时请注意输出中可能包含的凭据/隐私信息。
- **Web 配置台**：只绑定 `127.0.0.1`，不监听外部网卡；token 仅存在于当前服务进程内存中，服务停止即失效；不要把带 `?token=` 的完整地址分享给他人。静态资源不需要 token，但不包含配置或密钥。
- **会话记忆**：`~/.local/state/oc-nl/sessions/<id>.json`（`sessions/` 目录 `0700`、文件 `0600`）保存需求、命令、输出、结论与错误，可能包含敏感内容；可删除对应终端会话文件或整个 `sessions` 目录来清除记忆。默认单会话保留 30 轮、全局保留最近 80 个会话文件。
- **历史日志**：`~/.local/state/oc-nl/history.jsonl` 仅存本机，包含请求预览（120 字符）与错误（200 字符），可能包含敏感信息；可在 Web「日志」页清空或直接删除文件；超过 400 行会在下次追加时裁剪为最近 300 行。
- **安装来源**：`install.sh` 与插件自动下载通过 HTTPS 从 GitHub 获取 Release 压缩包/插件文件，`install.sh` 仅校验压缩包内包含 `oc-nl` 文件；请从可信网络运行。

---

## 常见问题

**`oc-nl: command not found` 或提示找不到 `oc-nl` 二进制？**

确认 `~/.local/bin` 在 `PATH` 中，或把 `OC_NL_BIN` 设为二进制绝对路径；运行 `oc-nl doctor` 查看二进制、配置文件、插件文件、zshrc 与会话目录状态。插件找不到二进制且允许下载时会尝试用 `curl` 从 GitHub Release 自动下载。

**输入中文/英文没有触发？**

确认插件已加载、`oc-nl status` 显示“开启”，并且输入位于行首且为单行。以下情况会直接放行：首词是已知命令或当前目录存在的文件、以 `/`/`./`/`../`/`~` 开头、含 `=` 或 `://`、命中忽略前缀（含 `#`、`!`、`\`、`sudo ` 等），或英文首词是像 `find`/`git` 这样的真实命令。可检查 `triggers.*`，或在 Web「触发规则」页试跑，或直接用 `oc-nl agent "需求"`。

**agent 任务中途失败或提示“已达到最大步数”？**

查看终端里每一步的命令与真实输出，失败时可以把错误信息作为补充说明再追问，或加大步数上限：

```bash
oc-nl agent "继续完成刚才的任务" --max-steps 16
```

最大步数限制在 1–20。也可以减少一次性需求范围，或设置 `OC_NL_CMD_TIMEOUT` 避免长命令超时（默认 180 秒）。

**高风险命令一直提示/被拒绝？**

交互终端会提示 `[y] 执行 / [a] 本次任务后续高风险都执行 / [n] 拒绝`，输入其他内容或直接回车也按拒绝处理；非交互环境没有 TTY 时默认拒绝，仅在可信任务中加 `--yes`。拒绝的命令会记录为 `denied: true` 并反馈给模型，让模型尝试安全方案或结束。

**为什么任务结束后当前终端目录变了？**

agent 的 `cd` 会跨步骤保留并同步回当前终端（会话也记录 `cwd`）。任务结束时会打印 `oc-nl: 当前目录已切换 → <目录>`；想回到原目录执行 `cd -` 或显式 `cd` 即可。

**提示 429 或免费额度不足？**

oc-nl 会自动切换到 fallback 模型；如果全部失败，可稍后重试、在 Web「模型与服务」页调整主模型/替补顺序，或用 `oc-nl ping` 与 `oc-nl ping --model <ID>` 检查连通性。

**Web 页面提示“需要访问令牌”或 401？**

首页必须使用启动 `oc-nl web` 时终端打印的完整链接（含 `?token=...`）；API 调用必须在请求头携带 `X-OCNL-Token` 或查询参数 `?token=`。服务重启后旧 token 失效，请使用新打印的链接。

**想清除会话记忆或回到默认配置？**

删除 `~/.local/state/oc-nl/sessions/` 下对应 `<id>.json`（或整个目录）即可清除会话记忆；`oc-nl config reset` 或在 Web「关于与备份」页点击“重置全部配置”可恢复默认配置；也可以在 Web 中导出/导入配置 JSON 备份。若终端未自动刷新配置，可执行 `exec zsh`。

**之前用过旧版内联实现，现在出现重复行为？**

请参考“从旧内联实现迁移”：删除 `~/.zshrc` 中旧内联函数/旧钩子块，只保留 `plugins=(... oc-nl)`。本仓库安装脚本不会自动删除旧块，因为它无法可靠识别并安全改写任意用户自定义内容。
