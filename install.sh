#!/usr/bin/env bash
# oc-nl installer — installs the Rust terminal task agent binary and (when present) the Oh My Zsh plugin.
# Usage: bash install.sh   or   curl -fsSL .../install.sh | bash
set -euo pipefail

# ---------- Colors & output helpers (separate stdout/stderr TTY gates, NO_COLOR compliant) ----------
C_RESET=""; C_BOLD=""; C_DIM=""; C_BRAND=""; C_GREEN=""; C_YELLOW=""; C_BLUE=""; C_RED=""
if [[ -t 1 && -z "${NO_COLOR:-}" && "${TERM:-dumb}" != "dumb" ]]; then
  C_RESET=$'\033[0m'; C_BOLD=$'\033[1m'; C_DIM=$'\033[2m'
  case "${COLORTERM:-}" in
    truecolor|24bit)
      C_BRAND=$'\033[38;2;185;28;28m'
      C_RED=$'\033[38;2;185;28;28m'
      C_GREEN=$'\033[38;2;22;163;74m'
      C_YELLOW=$'\033[38;2;217;119;6m'
      C_BLUE=$'\033[38;2;37;99;235m'
      ;;
    *)
      C_BRAND=$'\033[31m'; C_RED=$'\033[31m'; C_GREEN=$'\033[32m'
      C_YELLOW=$'\033[33m'; C_BLUE=$'\033[34m'
      ;;
  esac
fi

E_RESET=""; E_BOLD=""; E_DIM=""; E_RED=""; E_YELLOW=""
if [[ -t 2 && -z "${NO_COLOR:-}" && "${TERM:-dumb}" != "dumb" ]]; then
  E_RESET=$'\033[0m'; E_BOLD=$'\033[1m'; E_DIM=$'\033[2m'
  case "${COLORTERM:-}" in
    truecolor|24bit)
      E_RED=$'\033[38;2;185;28;28m'
      E_YELLOW=$'\033[38;2;217;119;6m'
      ;;
    *)
      E_RED=$'\033[31m'; E_YELLOW=$'\033[33m'
      ;;
  esac
fi

ok()   { printf '%s│%s %s✓%s %s\n' "$C_DIM" "$C_RESET" "$C_GREEN" "$C_RESET" "$*"; }
info() { printf '%s│%s %s·%s %s\n' "$C_DIM" "$C_RESET" "$C_BLUE" "$C_RESET" "$*"; }
warn() { printf '%s│%s %s⚠%s %s\n' "$E_DIM" "$E_RESET" "$E_YELLOW" "$E_RESET" "$*" >&2; }
die()  { printf '%s│%s %s✗%s %s\n' "$E_DIM" "$E_RESET" "$E_RED" "$E_RESET" "$*" >&2; exit 1; }

printf '\n%s▌%s %soc-nl%s %s· 终端任务代理安装程序%s\n' "$C_BRAND" "$C_RESET" "$C_BOLD" "$C_RESET" "$C_DIM" "$C_RESET"

# ---------- Configuration ----------
REPO="${OC_NL_REPO:-revelune/oc-nl}"
VERSION="${OC_NL_VERSION:-latest}"
INSTALL_DIR="${OC_NL_INSTALL_DIR:-$HOME/.local/bin}"
PATCH_ZSHRC="${OC_NL_PATCH_ZSHRC:-0}"

# Expand a leading ~/ because it comes from an environment variable.
case "$INSTALL_DIR" in
  "~/"*) INSTALL_DIR="$HOME/${INSTALL_DIR#\~/}" ;;
  "~")   INSTALL_DIR="$HOME" ;;
esac

[[ -n "$REPO" ]] || die "OC_NL_REPO 不能为空"
[[ -n "$VERSION" ]] || die "OC_NL_VERSION 不能为空"
[[ -n "$INSTALL_DIR" ]] || die "OC_NL_INSTALL_DIR 不能为空"
[[ "$INSTALL_DIR" != "/" ]] || die "拒绝安装到根目录 /，请设置 OC_NL_INSTALL_DIR"

# ---------- Platform detection ----------
OS="$(uname -s 2>/dev/null || true)"
[[ "$OS" == "Linux" ]] || die "oc-nl 目前仅支持 Linux（当前系统: ${OS:-未知}）"

ARCH="$(uname -m 2>/dev/null || true)"
case "$ARCH" in
  x86_64|amd64)   TARGET="x86_64-unknown-linux-musl" ;;
  aarch64|arm64)  TARGET="aarch64-unknown-linux-musl" ;;
  *) die "不支持的 CPU 架构: ${ARCH:-未知}（仅支持 x86_64 / aarch64）" ;;
esac

# ---------- Dependency checks ----------
command -v tar >/dev/null 2>&1 || die "缺少 tar，请先安装 tar 后重试"
if command -v curl >/dev/null 2>&1; then
  DOWNLOADER="curl"
elif command -v wget >/dev/null 2>&1; then
  DOWNLOADER="wget"
else
  die "未找到 curl 或 wget，请先安装其中之一后重试"
fi

# ---------- Locate script directory (for repo-local plugin) ----------
SCRIPT_DIR=""
if [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then
  SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" >/dev/null 2>&1 && pwd -P)" || SCRIPT_DIR=""
fi

# ---------- Temp dir & cleanup ----------
TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/oc-nl-install.XXXXXX")" || die "无法创建临时目录"
cleanup() {
  if [[ -n "${TMP_DIR:-}" && -d "$TMP_DIR" ]]; then
    rm -rf -- "$TMP_DIR"
  fi
}
trap cleanup EXIT

# download_file <url> <dest>
download_file() {
  local url="$1" dest="$2"
  if [[ "$DOWNLOADER" == "curl" ]]; then
    curl -fsSL --retry 3 --retry-delay 1 --connect-timeout 15 -o "$dest" "$url"
  else
    wget -q -O "$dest" "$url"
  fi
}

# ---------- Download release archive ----------
if [[ "$VERSION" == "latest" ]]; then
  URL="https://github.com/${REPO}/releases/latest/download/oc-nl-${TARGET}.tar.gz"
else
  URL="https://github.com/${REPO}/releases/${VERSION}/download/oc-nl-${TARGET}.tar.gz"
fi
ARCHIVE="$TMP_DIR/oc-nl-${TARGET}.tar.gz"

info "目标平台: Linux / ${TARGET}（${ARCH}）"
info "版本: ${VERSION} · 仓库: ${REPO}"
info "正在下载: ${URL}"
if ! download_file "$URL" "$ARCHIVE"; then
  die "下载失败: ${URL}
请检查网络连接、版本号（OC_NL_VERSION，例如 v0.1.0）或仓库名（OC_NL_REPO）。"
fi
[[ -s "$ARCHIVE" ]] || die "下载的文件为空: ${URL}"

# ---------- Verify archive contains oc-nl ----------
if ! TAR_LIST="$(tar -tzf "$ARCHIVE" 2>/dev/null)"; then
  die "下载的文件不是有效的 tar.gz 压缩包: ${URL}"
fi
if ! grep -qxE '(\./)?oc-nl' <<<"$TAR_LIST"; then
  die "压缩包中未找到 oc-nl 可执行文件（压缩包内容可能不完整）"
fi
mkdir -p "$TMP_DIR/extract"
if ! tar -xzf "$ARCHIVE" -C "$TMP_DIR/extract"; then
  die "解压失败: ${ARCHIVE}"
fi
SRC_BIN="$TMP_DIR/extract/oc-nl"
[[ -f "$SRC_BIN" ]] || die "解压后未找到 oc-nl 可执行文件"
ok "压缩包校验通过（包含 oc-nl）"

# ---------- Install binary ----------
if ! mkdir -p "$INSTALL_DIR" 2>/dev/null; then
  die "无法创建安装目录: ${INSTALL_DIR}（请检查权限，或设置 OC_NL_INSTALL_DIR）"
fi
[[ -w "$INSTALL_DIR" ]] || die "安装目录不可写: ${INSTALL_DIR}（请检查权限，或设置 OC_NL_INSTALL_DIR）"

DEST="${INSTALL_DIR}/oc-nl"
if command -v install >/dev/null 2>&1; then
  install -m 0755 "$SRC_BIN" "$DEST" 2>/dev/null || die "无法安装到 ${DEST}（请检查目录权限）"
else
  cp "$SRC_BIN" "$DEST" || die "无法复制到 ${DEST}（请检查目录权限）"
fi
chmod +x "$DEST" || die "无法设置可执行权限: ${DEST}"
ok "已安装可执行文件 → ${DEST}"

# Run `oc-nl version` when the installed binary is runnable.
if VERSION_OUT="$("$DEST" version 2>/dev/null)"; then
  if [[ -n "$VERSION_OUT" ]]; then
    ok "版本检查: ${VERSION_OUT}"
  else
    ok "可执行文件可以正常运行"
  fi
else
  warn "已安装，但运行 oc-nl version 失败（可能是架构不匹配或系统缺少运行环境）"
fi

# Warn if the install directory is not on PATH.
case ":${PATH:-}:" in
  *":${INSTALL_DIR}:"*) ;;
  *)
    warn "安装目录不在 PATH 中: ${INSTALL_DIR}"
    info "请把下面这行加入 ~/.zshrc（或 ~/.bashrc）后重开终端："
    printf '%s│%s   export PATH="%s:$PATH"\n' "$C_DIM" "$C_RESET" "$INSTALL_DIR"
    ;;
esac

# ---------- Install Oh My Zsh plugin ----------
OMZ_DIR="${HOME}/.oh-my-zsh"
PLUGIN_DEST=""
if [[ -d "$OMZ_DIR" ]]; then
  PLUGIN_DIR="${OMZ_DIR}/custom/plugins/oc-nl"
  PLUGIN_DEST="${PLUGIN_DIR}/oc-nl.plugin.zsh"
  LOCAL_PLUGIN=""
  if [[ -n "$SCRIPT_DIR" && -f "${SCRIPT_DIR}/plugin/oc-nl.plugin.zsh" ]]; then
    LOCAL_PLUGIN="${SCRIPT_DIR}/plugin/oc-nl.plugin.zsh"
  fi

  mkdir -p "$PLUGIN_DIR" || die "无法创建 OMZ 插件目录: ${PLUGIN_DIR}"
  if [[ -n "$LOCAL_PLUGIN" ]]; then
    cp "$LOCAL_PLUGIN" "$PLUGIN_DEST" || die "无法复制 OMZ 插件到: ${PLUGIN_DEST}"
    ok "已安装 Oh My Zsh 插件（来自本地仓库）→ ${PLUGIN_DEST}"
  else
    PLUGIN_URL="https://raw.githubusercontent.com/${REPO}/main/plugin/oc-nl.plugin.zsh"
    info "未找到本地插件文件（可能通过管道运行），正在下载: ${PLUGIN_URL}"
    if ! download_file "$PLUGIN_URL" "$PLUGIN_DEST" || [[ ! -s "$PLUGIN_DEST" ]]; then
      rm -f "$PLUGIN_DEST"
      die "OMZ 插件下载失败: ${PLUGIN_URL}
可手动下载该文件到 ${PLUGIN_DEST} 后重试。"
    fi
    ok "已安装 Oh My Zsh 插件（来自 GitHub）→ ${PLUGIN_DEST}"
  fi
else
  info "未检测到 Oh My Zsh（${OMZ_DIR}），跳过插件安装"
fi

# ---------- ~/.zshrc hint / optional patch ----------
ZSHRC="${HOME}/.zshrc"
if [[ ! -f "$ZSHRC" ]]; then
  warn "未找到 ~/.zshrc：请确认已安装 zsh 与 Oh My Zsh，并在 ~/.zshrc 的 plugins=(...) 中加入 oc-nl"
elif grep -q 'oc-nl' "$ZSHRC"; then
  ok "~/.zshrc 已包含 oc-nl 相关配置"
elif [[ "$PATCH_ZSHRC" == "1" ]]; then
  if ! command -v python3 >/dev/null 2>&1; then
    warn "已设置 OC_NL_PATCH_ZSHRC=1，但未找到 python3，未自动修改 ~/.zshrc"
    info "请手动在 ~/.zshrc 的 plugins=(...) 中加入 oc-nl，然后执行: exec zsh"
  else
    BACKUP="${ZSHRC}.oc-nl.bak"
    if ! cp "$ZSHRC" "$BACKUP"; then
      warn "无法备份 ~/.zshrc 到 ${BACKUP}，未自动修改"
      info "请手动在 ~/.zshrc 的 plugins=(...) 中加入 oc-nl，然后执行: exec zsh"
    else
      set +e
      python3 - "$ZSHRC" <<'PY'
import re
import sys

path = sys.argv[1]
with open(path, "r", encoding="utf-8", errors="surrogateescape") as fh:
    text = fh.read()

match = re.search(r"(?m)^[ \t]*plugins[ \t]*=[ \t]*\(", text)
if not match:
    sys.exit(2)

open_idx = text.find("(", match.start())
i = open_idx + 1
quote = None
while i < len(text):
    ch = text[i]
    if quote:
        if ch == "\\" and quote == '"' and i + 1 < len(text):
            i += 2
            continue
        if ch == quote:
            quote = None
        i += 1
        continue
    if ch in ("'", '"'):
        quote = ch
        i += 1
        continue
    if ch == "\\" and i + 1 < len(text):
        i += 2
        continue
    if ch == "#":
        newline = text.find("\n", i)
        if newline == -1:
            break
        i = newline + 1
        continue
    if ch == ")":
        break
    i += 1

if i >= len(text) or text[i] != ")":
    sys.exit(3)

close_idx = i
inner = text[open_idx + 1:close_idx]
if re.search(r"(?<![A-Za-z0-9_-])oc-nl(?![A-Za-z0-9_-])", inner):
    sys.exit(0)

if "\n" not in inner:
    stripped = inner.strip()
    if not stripped:
        new_inner = "oc-nl"
    else:
        lead = inner[: len(inner) - len(inner.lstrip())]
        trail = inner[len(inner.rstrip()):]
        new_inner = lead + stripped + " oc-nl" + trail
    new_text = text[: open_idx + 1] + new_inner + text[close_idx:]
else:
    line_start = text.rfind("\n", open_idx, close_idx) + 1
    before_close = text[line_start:close_idx]
    if before_close.strip() == "":
        close_indent = before_close
        item_indent = None
        for line in inner.split("\n")[1:]:
            if line.strip() and not line.strip().startswith("#"):
                item_indent = line[: len(line) - len(line.lstrip())]
                break
        if item_indent is None:
            item_indent = close_indent + "  "
        new_text = text[:line_start] + item_indent + "oc-nl\n" + text[line_start:]
    else:
        sep = "" if text[close_idx - 1].isspace() else " "
        new_text = text[:close_idx] + sep + "oc-nl" + text[close_idx:]

with open(path, "w", encoding="utf-8", errors="surrogateescape") as fh:
    fh.write(new_text)
PY
      PY_RC=$?
      set -e
      if [[ $PY_RC -eq 0 ]]; then
        ok "已把 oc-nl 加入 ~/.zshrc 的 plugins=(...)（备份: ${BACKUP}）"
      elif [[ $PY_RC -eq 2 ]]; then
        warn "未在 ~/.zshrc 找到 plugins=(...) 行，未自动修改（原文件已备份到 ${BACKUP}）"
        info "请手动在 ~/.zshrc 的 plugins=(...) 中加入 oc-nl，然后执行: exec zsh"
      else
        warn "自动修改 ~/.zshrc 失败（退出码 ${PY_RC}），请手动加入 oc-nl（备份: ${BACKUP}）"
      fi
    fi
  fi
else
  warn "~/.zshrc 中还没有启用 oc-nl 插件"
  if [[ -d "$OMZ_DIR" ]]; then
    info "请编辑 ~/.zshrc，在 plugins=(...) 中加入 oc-nl，例如：plugins=(git oc-nl)"
    info "然后执行: exec zsh"
    info "也可以重跑安装脚本并设置 OC_NL_PATCH_ZSHRC=1，让脚本自动安全地修改。"
  else
    info "检测到 ~/.zshrc 但未检测到 Oh My Zsh；oc-nl 插件依赖 OMZ，请先安装 Oh My Zsh。"
  fi
fi

# ---------- Done ----------
printf '\n'
printf '%s▌%s %s%s✓ oc-nl 安装完成%s\n' "$C_BRAND" "$C_RESET" "$C_BOLD" "$C_GREEN" "$C_RESET"
printf '%s│%s %s可执行文件%s  %s\n' "$C_DIM" "$C_RESET" "$C_DIM" "$C_RESET" "$DEST"
if [[ -n "$PLUGIN_DEST" ]]; then
  printf '%s│%s %sOMZ 插件  %s  %s\n' "$C_DIM" "$C_RESET" "$C_DIM" "$C_RESET" "$PLUGIN_DEST"
fi
printf '%s│%s\n' "$C_DIM" "$C_RESET"
printf '%s│%s %s下一步%s\n' "$C_DIM" "$C_RESET" "$C_BOLD" "$C_RESET"
printf '%s│%s   1. %sexec zsh%s        %s# 重新加载 zsh（或打开新终端）%s\n' "$C_DIM" "$C_RESET" "$C_BOLD" "$C_RESET" "$C_DIM" "$C_RESET"
printf '%s│%s   2. %soc-nl setup%s     %s# 首次配置向导（已完成可跳过）%s\n' "$C_DIM" "$C_RESET" "$C_BOLD" "$C_RESET" "$C_DIM" "$C_RESET"
printf '%s│%s   3. %soc-nl web%s       %s# 打开本地 Web 配置台%s\n' "$C_DIM" "$C_RESET" "$C_BOLD" "$C_RESET" "$C_DIM" "$C_RESET"
printf '%s│%s\n' "$C_DIM" "$C_RESET"
printf '%s│%s %s直接输入一句自然语言试试；高风险命令会先确认；命令失败后输入 fix 排错。%s\n' "$C_DIM" "$C_RESET" "$C_DIM" "$C_RESET"
