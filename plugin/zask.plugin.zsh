# zask.plugin.zsh — OpenCode 驱动的终端任务代理 + 上条命令排错
# 直接在当前终端多步执行自然语言需求；每个终端独立保留会话记忆与 cwd。
# 核心引擎为 Rust 二进制 `zask`（直连 OpenCode 推理网关，无需本地 opencode 服务）。
# 兼容旧别名 `agy-nl`。

(( ${+_ZASK_LOADED} )) && return 0
typeset -g _ZASK_LOADED=1

# ---------- 二进制定位与旧环境变量兼容 ----------
if [[ -n "${ZASK_BIN:-}" ]]; then
  if [[ ! -x "$ZASK_BIN" ]] && (( $+commands[$ZASK_BIN] )); then
    ZASK_BIN="${commands[$ZASK_BIN]}"
  fi
elif [[ -x "$HOME/.local/bin/zask" ]]; then
  ZASK_BIN="$HOME/.local/bin/zask"
elif (( $+commands[zask] )); then
  ZASK_BIN="${commands[zask]}"
else
  ZASK_BIN="$HOME/.local/bin/zask"
fi

(( ${+AGY_NL_MODEL} )) && [[ -z "${ZASK_MODEL:-}" ]] && export ZASK_MODEL="$AGY_NL_MODEL"
(( ${+AGY_NL_EFFORT} )) && [[ -z "${ZASK_EFFORT:-}" ]] && export ZASK_EFFORT="$AGY_NL_EFFORT"
(( ${+AGY_NL_TIMEOUT} )) && [[ -z "${ZASK_TIMEOUT:-}" ]] && export ZASK_TIMEOUT="$AGY_NL_TIMEOUT"
(( ${+AGY_NL_API_KEY} )) && [[ -z "${ZASK_API_KEY:-}" ]] && export ZASK_API_KEY="$AGY_NL_API_KEY"

# 每个交互终端一个稳定会话 ID（同一终端里的多轮自然语言共享上下文）
typeset -gx ZASK_SESSION_ID="${ZASK_SESSION_ID:-zask-$$}"

# 由 `zask config shell` 同步的运行时状态默认值
typeset -g ZASK_ENABLED=1
typeset -g ZASK_CHINESE=1
typeset -g ZASK_ENGLISH_MIN_WORDS=3
typeset -g ZASK_HINT="${ZASK_HINT:-1}"
typeset -ga ZASK_IGNORE_PREFIXES=(
  '#' '!' '\' 'sudo ' 'export ' 'local ' 'typeset ' 'alias ' 'unalias '
  'cd ' 'source ' '. ' 'eval ' 'exec '
)
typeset -g _ZASK_CFG_MTIME=""
typeset -g _ZASK_OOBE_CHECKED=0

# ZLE 行尾幽灵提示内部状态（仅在 POSTDISPLAY 空闲时启用，不与 zsh-autosuggestions 冲突）
typeset -g _ZASK_HINT_ACTIVE=0
typeset -g _ZASK_HINT_TEXT=""
typeset -g _ZASK_HINT_HL=""

# ---------- 墨线左轨 · 终端样式助手（遵循 NO_COLOR / TERM=dumb / TTY 门控） ----------
_zask_color_allowed() {
  local fd="$1"
  [[ -z "${NO_COLOR:-}" && "${TERM:-dumb}" != "dumb" ]] || return 1
  if [[ "$fd" == "2" ]]; then
    [[ -t 2 ]]
  else
    [[ -t 1 ]]
  fi
}

_zask_ui_tokens() {
  local fd="${1:-1}"
  if _zask_color_allowed "$fd"; then
    _oc_rst=$'\e[0m'
    _oc_bold=$'\e[1m'
    _oc_dim=$'\e[2m'
    case "${COLORTERM:-}" in
      truecolor|24bit)
        _oc_brand=$'\e[38;2;185;28;28m'
        _oc_ok=$'\e[38;2;22;163;74m'
        _oc_warn=$'\e[38;2;217;119;6m'
        _oc_err=$'\e[38;2;185;28;28m'
        _oc_info=$'\e[38;2;37;99;235m'
        ;;
      *)
        _oc_brand=$'\e[31m'
        _oc_ok=$'\e[32m'
        _oc_warn=$'\e[33m'
        _oc_err=$'\e[31m'
        _oc_info=$'\e[34m'
        ;;
    esac
  else
    _oc_rst="" _oc_bold="" _oc_dim="" _oc_brand="" _oc_ok="" _oc_warn="" _oc_err="" _oc_info=""
  fi
}

_zask_short_path() {
  local p="$1"
  if [[ -n "${HOME:-}" && "$p" == "$HOME" ]]; then
    print -r -- "~"
  elif [[ -n "${HOME:-}" && "$p" == "$HOME/"* ]]; then
    print -r -- "~/${p#"$HOME/"}"
  else
    print -r -- "$p"
  fi
}

_zask_print_err() {
  local _oc_rst _oc_bold _oc_dim _oc_brand _oc_ok _oc_warn _oc_err _oc_info
  _zask_ui_tokens 2
  print -ru2 -- "${_oc_dim}│${_oc_rst} ${_oc_err}✗${_oc_rst} $1"
}

_zask_print_warn() {
  local _oc_rst _oc_bold _oc_dim _oc_brand _oc_ok _oc_warn _oc_err _oc_info
  _zask_ui_tokens 2
  print -ru2 -- "${_oc_dim}│${_oc_rst} ${_oc_warn}⚠${_oc_rst} $1"
}

_zask_config_file() {
  if [[ -n "${ZASK_CONFIG:-}" ]]; then
    print -r -- "$ZASK_CONFIG"
  else
    print -r -- "${XDG_CONFIG_HOME:-$HOME/.config}/zask/config.toml"
  fi
}

_zask_detect_target() {
  local os arch
  os="$(uname -s 2>/dev/null)"
  arch="$(uname -m 2>/dev/null)"
  [[ "$os" == "Linux" ]] || return 1
  case "$arch" in
    x86_64|amd64) print -r -- "x86_64-unknown-linux-musl" ;;
    aarch64|arm64) print -r -- "aarch64-unknown-linux-musl" ;;
    *) return 1 ;;
  esac
}

_zask_download_bin() {
  [[ -n "${ZASK_NO_DOWNLOAD:-}" ]] && return 1
  (( $+commands[curl] )) || return 1
  local target base url tmp dest
  target="$(_zask_detect_target)" || return 1
  base="${ZASK_DOWNLOAD_BASE:-https://github.com/revelune/zask/releases/latest/download}"
  url="${base%/}/zask-${target}.tar.gz"
  tmp="$(mktemp -d 2>/dev/null)" || return 1

  local _oc_rst _oc_bold _oc_dim _oc_brand _oc_ok _oc_warn _oc_err _oc_info
  _zask_ui_tokens 2
  if _zask_color_allowed 2; then
    print -rnu2 -- "${_oc_dim}│${_oc_rst} ${_oc_info}·${_oc_rst} 未找到二进制，正在下载 ${target} ..."
  else
    print -ru2 -- "│ · 未找到二进制，正在下载 ${target} ..."
  fi

  if ! curl -fsSL --connect-timeout 8 --max-time 90 "$url" -o "$tmp/zask.tar.gz"; then
    rm -rf -- "$tmp"
    _zask_color_allowed 2 && print -rnu2 -- $'\r\e[2K'
    _zask_print_err "下载失败，请检查网络或手动安装：$url"
    return 1
  fi
  if ! tar -xzf "$tmp/zask.tar.gz" -C "$tmp" 2>/dev/null || [[ ! -f "$tmp/zask" ]]; then
    rm -rf -- "$tmp"
    _zask_color_allowed 2 && print -rnu2 -- $'\r\e[2K'
    _zask_print_err "压缩包解压失败：$url"
    return 1
  fi
  dest="$ZASK_BIN"
  if [[ "$dest" != */* ]]; then
    dest="$HOME/.local/bin/$dest"
    ZASK_BIN="$dest"
  fi
  mkdir -p "${dest:h}" 2>/dev/null || { rm -rf -- "$tmp"; return 1; }
  if ! mv -f "$tmp/zask" "$dest" 2>/dev/null; then
    rm -rf -- "$tmp"
    _zask_color_allowed 2 && print -rnu2 -- $'\r\e[2K'
    _zask_print_err "无法写入 $dest"
    return 1
  fi
  chmod +x "$dest" 2>/dev/null
  rm -rf -- "$tmp"
  _zask_color_allowed 2 && print -rnu2 -- $'\r\e[2K'
  print -ru2 -- "${_oc_dim}│${_oc_rst} ${_oc_ok}✓${_oc_rst} 已自动安装到 $(_zask_short_path "$dest")"
  return 0
}

_zask_require_bin() {
  if [[ -x "$ZASK_BIN" ]]; then
    return 0
  fi
  if [[ "$ZASK_BIN" != */* ]] && (( $+commands[$ZASK_BIN] )); then
    ZASK_BIN="${commands[$ZASK_BIN]}"
    return 0
  fi
  _zask_download_bin
}

_zask_reload() {
  local out
  if [[ -x "$ZASK_BIN" ]]; then
    out="$("$ZASK_BIN" config shell 2>/dev/null)" || return 0
    [[ -n "$out" ]] && eval "$out"
  fi
}

_zask_cfg_mtime() {
  local cfg="$1" mt=""
  if [[ -r "$cfg" ]]; then
    zmodload -F zsh/stat b:zstat 2>/dev/null
    local -A _st
    if zstat -H _st -- "$cfg" 2>/dev/null; then
      mt="${_st[mtime]:-}"
    fi
  fi
  print -r -- "$mt"
}

# ---------- 命令接口 ----------
zask() {
  local sub="${1:-status}"
  local _oc_rst _oc_bold _oc_dim _oc_brand _oc_ok _oc_warn _oc_err _oc_info
  _zask_ui_tokens 1

  case "$sub" in
    on|off)
      if ! _zask_require_bin; then
        _zask_print_err "找不到可执行文件 $ZASK_BIN"
        return 1
      fi
      local val=true
      [[ "$sub" == off ]] && val=false
      if ! "$ZASK_BIN" config set enabled "$val" >/dev/null; then
        _zask_print_err "写入配置失败"
        return 1
      fi
      _zask_reload
      _ZASK_CFG_MTIME="$(_zask_cfg_mtime "$(_zask_config_file)")"
      if [[ "$sub" == on ]]; then
        print -r -- "${_oc_brand}▌${_oc_rst} ${_oc_bold}zask${_oc_rst} ${_oc_ok}✓ 已开启${_oc_rst} ${_oc_dim}· 直接输入自然语言即可执行${_oc_rst}"
      else
        print -r -- "${_oc_brand}▌${_oc_rst} ${_oc_bold}zask${_oc_rst} ${_oc_dim}· 已关闭（随时运行 zask on 重新开启）${_oc_rst}"
      fi
      ;;
    status)
      if ! _zask_require_bin; then
        _zask_print_warn "二进制未安装（期望路径 $ZASK_BIN），首次使用时会尝试自动下载"
        return 1
      fi
      local model fallback timeout state state_color cstate hstate prefix_n cfg_short
      model="$("$ZASK_BIN" config get model.model 2>/dev/null)"
      fallback="$("$ZASK_BIN" config get model.fallback 2>/dev/null)"
      timeout="$("$ZASK_BIN" config get model.timeout_secs 2>/dev/null)"
      _zask_reload
      if (( ZASK_ENABLED )); then
        state="已开启"
        state_color="$_oc_ok"
      else
        state="已关闭"
        state_color="$_oc_dim"
      fi
      cstate="关"
      (( ${ZASK_CHINESE:-1} )) && cstate="开"
      hstate="关"
      (( ${ZASK_HINT:-1} )) && hstate="开"
      prefix_n=${#ZASK_IGNORE_PREFIXES}
      cfg_short="$(_zask_short_path "$(_zask_config_file)")"
      print -r -- "${_oc_brand}▌${_oc_rst} ${_oc_bold}zask${_oc_rst} ${_oc_dim}·${_oc_rst} ${state_color}${state}${_oc_rst}"
      print -r -- "${_oc_dim}│${_oc_rst} ${_oc_dim}模型${_oc_rst}  ${_oc_bold}${model:-默认}${_oc_rst} ${_oc_dim}· 备选 ${fallback:-无} · 超时 ${timeout:-45}s${_oc_rst}"
      print -r -- "${_oc_dim}│${_oc_rst} ${_oc_dim}规则${_oc_rst}  中文 ${cstate} ${_oc_dim}·${_oc_rst} 英文 ≥${ZASK_ENGLISH_MIN_WORDS:-3}词 ${_oc_dim}·${_oc_rst} 忽略前缀 ${prefix_n} 项 ${_oc_dim}·${_oc_rst} 输入提示 ${hstate}"
      print -r -- "${_oc_dim}│${_oc_rst} ${_oc_dim}配置${_oc_rst}  ${cfg_short}"
      print -r -- "${_oc_dim}│${_oc_rst} ${_oc_dim}用法${_oc_rst}  zask on | off | status | setup | web | doctor | models | agent <需求>"
      print -r -- "${_oc_dim}│${_oc_rst} ${_oc_dim}提示${_oc_rst}  行首加 \\ 跳过拦截 ${_oc_dim}·${_oc_rst} 上条命令出错时输入 ${_oc_bold}fix${_oc_rst} ${_oc_dim}[补充说明]${_oc_rst}"
      ;;
    setup)
      _zask_require_bin || { _zask_print_err "找不到可执行文件 $ZASK_BIN"; return 1; }
      "$ZASK_BIN" setup "${@:2}"
      local rc=$?
      _zask_reload
      _ZASK_CFG_MTIME="$(_zask_cfg_mtime "$(_zask_config_file)")"
      return $rc
      ;;
    web|ui)
      _zask_require_bin || { _zask_print_err "找不到可执行文件 $ZASK_BIN"; return 1; }
      "$ZASK_BIN" web "${@:2}"
      ;;
    agent|run|query|ping|config|models|doctor|version|help|--help|-h)
      _zask_require_bin || { _zask_print_err "找不到可执行文件 $ZASK_BIN"; return 1; }
      "$ZASK_BIN" "$sub" "${@:2}"
      ;;
    *)
      _zask_print_err "未知子命令 '$sub'"
      print -ru2 -- "${_oc_dim}│${_oc_rst} 用法: zask on | off | status | setup | web | doctor | models | agent <需求>"
      return 1
      ;;
  esac
}

# 兼容旧名称
agy-nl() {
  zask "${@:-status}"
}

# ---------- 上一条命令记录 + 首次向导延后触发（保护 Powerlevel10k Instant Prompt） ----------
_zask_preexec() {
  local line="$1"
  local first="${line%%[[:space:]]*}"
  case "$first" in
    fix|zask|agy-nl|_zask_inline_agent|clear|cls|exit|history|"")
      return
      ;;
  esac
  typeset -g _ZASK_CUR_CMD="$line"
  typeset -g _ZASK_CUR_CWD="$PWD"
}

_zask_precmd() {
  local rc=$?
  if [[ -n "${_ZASK_CUR_CMD:-}" ]]; then
    typeset -g _ZASK_LAST_CMD="$_ZASK_CUR_CMD"
    typeset -g _ZASK_LAST_EXIT="$rc"
    typeset -g _ZASK_LAST_CWD="${_ZASK_CUR_CWD:-$PWD}"
    typeset -g _ZASK_CUR_CMD=""
  fi
  if [[ -x "$ZASK_BIN" ]]; then
    local mt
    mt="$(_zask_cfg_mtime "$(_zask_config_file)")"
    if [[ "$mt" != "${_ZASK_CFG_MTIME:-}" ]]; then
      _ZASK_CFG_MTIME="$mt"
      _zask_reload
    fi
    if (( ! _ZASK_OOBE_CHECKED )); then
      _ZASK_OOBE_CHECKED=1
      if [[ -t 0 && -t 1 && -z "${ZASK_NO_OOBE:-}" ]]; then
        if ! "$ZASK_BIN" setup-status >/dev/null 2>&1; then
          "$ZASK_BIN" setup
          _zask_reload
          _ZASK_CFG_MTIME="$(_zask_cfg_mtime "$(_zask_config_file)")"
        fi
      fi
    fi
  fi
}

# ---------- Agent 执行助手（前台执行，实时输出；Ctrl+C 安全清理；同步 cwd 回当前终端） ----------
_zask_run_agent() {
  local mode="$1" request="$2" cmd="${3:-}" exit_code="${4:-}" note="${5:-}" cwd="${6:-$PWD}"
  local cwdfile="" rc=0 newcwd=""
  cwdfile="$(mktemp "${TMPDIR:-/tmp}/zask-cwd.XXXXXX" 2>/dev/null)" || cwdfile=""
  local -a args
  args=(agent "--mode=$mode" "--request=$request" "--cwd=$cwd" "--session=$ZASK_SESSION_ID")
  [[ -n "$cmd" ]] && args+=("--cmd=$cmd")
  [[ -n "$exit_code" ]] && args+=("--exit-code=$exit_code")
  [[ -n "$note" ]] && args+=("--note=$note")
  [[ -n "${_ZASK_LAST_CMD:-}" ]] && args+=("--last-cmd=$_ZASK_LAST_CMD")
  [[ -n "${_ZASK_LAST_EXIT:-}" ]] && args+=("--last-exit=$_ZASK_LAST_EXIT")
  [[ -n "$cwdfile" ]] && args+=("--cwd-file=$cwdfile")

  {
    "$ZASK_BIN" "${args[@]}"
    rc=$?
    if [[ -n "$cwdfile" && -s "$cwdfile" ]]; then
      newcwd="$(<"$cwdfile")"
      if [[ -n "$newcwd" && -d "$newcwd" && "$newcwd" != "$PWD" ]]; then
        if builtin cd -q -- "$newcwd" 2>/dev/null; then
          local _oc_rst _oc_bold _oc_dim _oc_brand _oc_ok _oc_warn _oc_err _oc_info
          _zask_ui_tokens 1
          print -r -- "${_oc_dim}│${_oc_rst} ${_oc_info}↪${_oc_rst} ${_oc_dim}目录已切换${_oc_rst} $(_zask_short_path "$newcwd")"
        fi
      fi
    fi
  } always {
    [[ -n "$cwdfile" ]] && rm -f -- "$cwdfile" 2>/dev/null
  }
  return $rc
}

fix() {
  if [[ -z "${_ZASK_LAST_CMD:-}" ]]; then
    _zask_print_warn "还没有记录到上一条命令"
    return 1
  fi
  if ! _zask_require_bin; then
    _zask_print_err "找不到可执行文件 $ZASK_BIN"
    return 1
  fi
  local note="$*"
  local req="修复上一条失败命令"
  [[ -n "$note" ]] && req="修复上一条失败命令：$note"

  local _oc_rst _oc_bold _oc_dim _oc_brand _oc_ok _oc_warn _oc_err _oc_info
  _zask_ui_tokens 1
  print -r -- ""
  print -r -- "${_oc_brand}▌${_oc_rst} ${_oc_bold}zask fix${_oc_rst} ${_oc_dim}· 排查上一条失败命令${_oc_rst}"
  print -r -- "${_oc_dim}│ 命令${_oc_rst} ${_ZASK_LAST_CMD} ${_oc_dim}(exit ${_ZASK_LAST_EXIT:-?})${_oc_rst}"
  [[ -n "$note" ]] && print -r -- "${_oc_dim}│ 说明${_oc_rst} $note"
  _zask_run_agent fix "$req" "$_ZASK_LAST_CMD" "${_ZASK_LAST_EXIT:-1}" "$note" "${_ZASK_LAST_CWD:-$PWD}"
}

# ---------- ZLE 拦截：自然语言检测 + 非侵入式幽灵提示 ----------
_zask_should_intercept() {
  (( ${ZASK_ENABLED:-1} )) || return 1
  [[ "${CONTEXT:-}" == "start" ]] || return 1
  local buf="$1"
  [[ "$buf" == *$'\n'* ]] && return 1
  local trimmed="${buf#"${buf%%[![:space:]]*}"}"
  trimmed="${trimmed%"${trimmed##*[![:space:]]}"}"
  [[ -z "$trimmed" ]] && return 1
  local p
  for p in "${ZASK_IGNORE_PREFIXES[@]}"; do
    [[ -n "$p" && "$trimmed" == "$p"* ]] && return 1
  done
  local -a words=(${=trimmed})
  local first_word="${words[1]}"
  [[ "$first_word" == *=* || "$first_word" == /* || "$first_word" == ./* || "$first_word" == ../* || "$first_word" == "~"* || "$first_word" == *://* ]] && return 1
  if whence -- "$first_word" >/dev/null 2>&1 || [[ -e "$first_word" ]]; then
    return 1
  fi
  if (( ${ZASK_CHINESE:-1} )) && [[ "$trimmed" == *[一-龥]* ]]; then
    return 0
  fi
  local minw="${ZASK_ENGLISH_MIN_WORDS:-3}"
  [[ "$minw" == <-> ]] || minw=3
  if (( ${#words} >= minw )) \
    && [[ "$first_word" =~ '^[A-Za-z]+$' ]] \
    && [[ "$trimmed" != *" -"* ]] \
    && [[ "$trimmed" != *[\;\&\|\>\<\`]* ]] \
    && [[ "$trimmed" != *'$('* ]] \
    && [[ "$trimmed" != *'${'* ]]; then
    return 0
  fi
  return 1
}

_zask_clear_hint() {
  if (( _ZASK_HINT_ACTIVE )); then
    if [[ -n "$_ZASK_HINT_HL" ]]; then
      region_highlight=("${(@)region_highlight:#$_ZASK_HINT_HL}")
    fi
    if [[ "$POSTDISPLAY" == "$_ZASK_HINT_TEXT" ]]; then
      POSTDISPLAY=""
    fi
    _ZASK_HINT_ACTIVE=0
    _ZASK_HINT_TEXT=""
    _ZASK_HINT_HL=""
  fi
}

_zask_zle_line_pre_redraw() {
  _zask_clear_hint
  (( ${ZASK_HINT:-1} )) || return 0
  (( ${ZASK_ENABLED:-1} )) || return 0
  # 若 POSTDISPLAY 已被其他插件（如 zsh-autosuggestions）占用，则礼貌让位
  [[ -z "$POSTDISPLAY" ]] || return 0
  [[ -n "$BUFFER" ]] || return 0

  if _zask_should_intercept "$BUFFER"; then
    local hint='  → zask · Enter 执行 · \ 跳过'
    local start=${#BUFFER}
    local end=$(( start + ${#hint} ))
    local style="fg=8"
    if [[ -n "${NO_COLOR:-}" || "${TERM:-dumb}" == "dumb" ]]; then
      style="none"
    fi
    local hl="${start} ${end} ${style}, memo=zask"
    POSTDISPLAY="$hint"
    region_highlight+=("$hl")
    _ZASK_HINT_ACTIVE=1
    _ZASK_HINT_TEXT="$hint"
    _ZASK_HINT_HL="$hl"
  fi
}

_zask_zle_line_finish() {
  _zask_clear_hint
}

_zask_orig_accept_line() {
  if [[ -n "${_ZASK_PREV_ACCEPT:-}" ]]; then
    zle "$_ZASK_PREV_ACCEPT" -- "$@"
  else
    zle .accept-line -- "$@"
  fi
}

_zask_inline_agent() {
  local req="${_ZASK_INLINE_REQUEST:-}"
  unset _ZASK_INLINE_REQUEST
  [[ -n "$req" ]] || return 0
  print -s -- "$req" 2>/dev/null
  if ! _zask_require_bin; then
    _zask_print_err "找不到可执行文件 $ZASK_BIN（可运行 install.sh 安装）"
    return 1
  fi

  local _oc_rst _oc_bold _oc_dim _oc_brand _oc_ok _oc_warn _oc_err _oc_info
  _zask_ui_tokens 1
  local short_cwd="$(_zask_short_path "$PWD")"
  print -r -- ""
  print -r -- "${_oc_brand}▌${_oc_rst} ${_oc_bold}zask${_oc_rst} ${_oc_dim}·${_oc_rst} ${req}"
  print -r -- "${_oc_dim}│ 会话 ${ZASK_SESSION_ID} · ${short_cwd}${_oc_rst}"

  _zask_run_agent cmd "$req" "" "" "" "$PWD"
  local rc=$?
  if (( rc == 130 )); then
    print -r -- "${_oc_dim}│ 已取消${_oc_rst}"
  elif (( rc != 0 )); then
    _zask_print_warn "本次任务未完成（exit $rc）· 可直接追问或换个说法重试"
  fi
  return $rc
}

_zask_zshaddhistory() {
  [[ "$1" == _zask_inline_agent* ]] && return 1
  return 0
}

_zask_accept_line() {
  _zask_clear_hint
  if ! _zask_should_intercept "$BUFFER"; then
    zle _zask_orig_accept_line -- "$@"
    return
  fi
  # 交给普通 shell 执行行内函数：离开 ZLE 环境，命令输出/确认/目录切换都能正常工作
  typeset -g _ZASK_INLINE_REQUEST="$BUFFER"
  BUFFER="_zask_inline_agent"
  CURSOR=${#BUFFER}
  zle _zask_orig_accept_line -- "$@"
}

# ---------- 初始化与钩子 ----------
_zask_boot() {
  if [[ -x "$ZASK_BIN" ]] || { [[ "$ZASK_BIN" != */* ]] && (( $+commands[$ZASK_BIN] )); }; then
    _zask_reload
    _ZASK_CFG_MTIME="$(_zask_cfg_mtime "$(_zask_config_file)")"
  fi
}
_zask_boot

if [[ -o interactive ]]; then
  autoload -Uz add-zsh-hook
  add-zsh-hook -D preexec _zask_preexec 2>/dev/null
  add-zsh-hook -D precmd _zask_precmd 2>/dev/null
  add-zsh-hook -D zshaddhistory _zask_zshaddhistory 2>/dev/null
  add-zsh-hook preexec _zask_preexec
  add-zsh-hook precmd _zask_precmd
  add-zsh-hook zshaddhistory _zask_zshaddhistory
fi

# 绑定 accept-line 与 ZLE 幽灵提示钩子（保留已有自定义 accept-line，仅绑定一次）
if [[ -o interactive && -z "${_ZASK_ZLE_BOUND:-}" ]]; then
  typeset -g _ZASK_ZLE_BOUND=1
  typeset -g _ZASK_PREV_ACCEPT=""
  () {
    local _oc_cur_widget="${widgets[accept-line]:-}"
    case "$_oc_cur_widget" in
      user:_zask_accept_line) ;;
      user:*)
        # 原 accept-line 是自定义 widget：把它的函数绑定到受控 widget 名，之后通过 _zask_orig_accept_line 调用
        if zle -N _zask_prev_accept "${_oc_cur_widget#user:}" 2>/dev/null; then
          _ZASK_PREV_ACCEPT="_zask_prev_accept"
        else
          _ZASK_PREV_ACCEPT=""
        fi
        ;;
      *) _ZASK_PREV_ACCEPT="" ;;
    esac
  }
  zle -N _zask_orig_accept_line
  zle -N accept-line _zask_accept_line

  if autoload -Uz add-zle-hook-widget 2>/dev/null; then
    add-zle-hook-widget -d line-pre-redraw _zask_zle_line_pre_redraw 2>/dev/null
    add-zle-hook-widget -d line-finish _zask_zle_line_finish 2>/dev/null
    add-zle-hook-widget line-pre-redraw _zask_zle_line_pre_redraw 2>/dev/null
    add-zle-hook-widget line-finish _zask_zle_line_finish 2>/dev/null
  fi
fi
