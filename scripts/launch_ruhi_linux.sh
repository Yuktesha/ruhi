#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# 如喜（RuhI）真・跨平台隨身可攜啟動器 — Linux 版（零 sudo、完整隔離、安全卸載還原）
#
# 用法：
#   ./launch_ruhi_linux.sh [start]           # 互動掛載（按 Enter 或 Ctrl+C 即安全卸載並還原宿主機）
#   ./launch_ruhi_linux.sh start --daemon    # 背景掛載執行，稍後以 ./launch_ruhi_linux.sh stop 卸載
#   ./launch_ruhi_linux.sh stop              # 寫回快取、結束隨身行程並還原宿主機 IBus 狀態
#   ./launch_ruhi_linux.sh status            # 檢視隨身保管庫與目前掛載狀態
#   ./launch_ruhi_linux.sh recover           # 異常斷電或強制關閉後手動還原宿主機狀態

set -euo pipefail

SCRIPT_PATH="$(readlink -f "$0")"
VAULT_ROOT="$(dirname "$SCRIPT_PATH")"
UID_NUM="$(id -u)"
JOURNAL_ENV="/tmp/ruhi_portable_journal_${UID_NUM}.env"

ACTION="start"
DAEMON_MODE=0
if [ "${1:-}" != "" ] && [[ "${1}" != -* ]]; then
  ACTION="$1"
  shift
fi
for arg in "$@"; do
  case "$arg" in
    --daemon|-d) DAEMON_MODE=1 ;;
    --help|-h)
      sed -n '3,11p' "$SCRIPT_PATH"
      exit 0
      ;;
    *)
      echo "[錯誤] 未知參數: $arg" >&2
      exit 1
      ;;
  esac
done

PROFILE_DIR="$VAULT_ROOT/profile"
DATA_DIR="$VAULT_ROOT/data"
BIN_DIR="$VAULT_ROOT/bin/linux-x86_64"

locate_bin() {
  local name="$1"
  shift
  if [ -x "$BIN_DIR/$name" ]; then
    printf '%s\n' "$BIN_DIR/$name"
    return 0
  fi
  for fallback in "$@"; do
    if [ -x "$fallback" ]; then
      printf '%s\n' "$fallback"
      return 0
    fi
  done
  return 1
}

read_journal() {
  if [ ! -f "$JOURNAL_ENV" ]; then
    return 1
  fi
  # shellcheck disable=SC1090
  source "$JOURNAL_ENV"
  return 0
}

write_journal() {
  cat > "${JOURNAL_ENV}.tmp" <<EOF
JOURNAL_VAULT_ROOT='$VAULT_ROOT'
PREV_ENGINE='$1'
HOST_HAD_IBUS_RUHI='$2'
PORTABLE_SOCK='$3'
PORTABLE_IBUS_PID='$4'
PORTABLE_RR_PID='$5'
STARTED_AT='$(date -Iseconds)'
EOF
  mv -f "${JOURNAL_ENV}.tmp" "$JOURNAL_ENV"
}

is_pid_alive() {
  local p="${1:-}"
  [ -n "$p" ] && kill -0 "$p" 2>/dev/null
}

graceful_stop_pid() {
  local p="${1:-}"
  if ! is_pid_alive "$p"; then
    return 0
  fi
  kill "$p" 2>/dev/null || true
  for _ in $(seq 1 40); do
    is_pid_alive "$p" || return 0
    sleep 0.1
  done
  kill -9 "$p" 2>/dev/null || true
}

unmount_and_restore() {
  local quiet="${1:-0}"
  if ! read_journal; then
    [ "$quiet" -eq 0 ] && echo "[提示] 目前沒有作用中的隨身掛載復原日誌 ($JOURNAL_ENV)。"
    return 0
  fi

  [ "$quiet" -eq 0 ] && echo "[卸載] 正在寫回快取並還原宿主機輸入法狀態..."
  if command -v ibus >/dev/null 2>&1; then
    if [ "${PREV_ENGINE:-}" = "ruhi" ]; then
      # 先短暫切開再結束隨身引擎，之後切回 ruhi 讓宿主 daemon 重新喚起本機安裝版本
      ibus engine "xkb:us::eng" >/dev/null 2>&1 || true
    elif [ -n "${PREV_ENGINE:-}" ]; then
      ibus engine "$PREV_ENGINE" >/dev/null 2>&1 || true
    fi
  fi

  graceful_stop_pid "${PORTABLE_IBUS_PID:-}"
  graceful_stop_pid "${PORTABLE_RR_PID:-}"

  if [ -n "${PORTABLE_SOCK:-}" ] && [ -S "$PORTABLE_SOCK" ]; then
    rm -f "$PORTABLE_SOCK" || true
  fi

  sync

  if [ "${HOST_HAD_IBUS_RUHI:-0}" -eq 1 ] && [ "${PREV_ENGINE:-}" = "ruhi" ] && command -v ibus >/dev/null 2>&1; then
    sleep 0.2
    ibus engine ruhi >/dev/null 2>&1 || true
  fi

  rm -f "$JOURNAL_ENV"
  [ "$quiet" -eq 0 ] && echo "[完成] 已安全還原宿主機，所有個人學習記憶已寫回 $PROFILE_DIR，可安心移除隨身載體。"
}

print_status() {
  echo "=== 如喜（RuhI）Linux 隨身可攜狀態 ==="
  echo "Vault 根目錄: $VAULT_ROOT"
  echo "Profile 目錄: $PROFILE_DIR"
  echo "Data 目錄:    $DATA_DIR"
  if [ -f "$DATA_DIR/lexicon_core.tsv" ]; then
    echo "詞庫就緒:     是"
  else
    echo "詞庫就緒:     否（缺少 $DATA_DIR/lexicon_core.tsv）"
  fi
  if [ -f "$DATA_DIR/rlnm_zh_tw.bin" ]; then
    echo "GLMs 側車:    已附帶雙向專家模型"
  else
    echo "GLMs 側車:    輕量模式（尚未下載 GLMs）"
  fi
  if read_journal; then
    echo "目前掛載:     進行中 (started=$STARTED_AT, prev_engine=$PREV_ENGINE)"
    echo "  隨身 IBus PID:     ${PORTABLE_IBUS_PID:-無} (存活=$(is_pid_alive "${PORTABLE_IBUS_PID:-}" && echo yes || echo no))"
    echo "  隨身 Reranker PID: ${PORTABLE_RR_PID:-無} (存活=$(is_pid_alive "${PORTABLE_RR_PID:-}" && echo yes || echo no))"
  else
    echo "目前掛載:     未掛載（待機）"
  fi
}

case "$ACTION" in
  status)
    print_status
    exit 0
    ;;
  stop|recover)
    unmount_and_restore 0
    exit 0
    ;;
  start)
    ;;
  *)
    echo "[錯誤] 未知子命令: $ACTION（可用：start / stop / status / recover）" >&2
    exit 1
    ;;
esac

if [ -f "$JOURNAL_ENV" ]; then
  echo "[警告] 偵測到尚未清理的前次隨身復原日誌：$JOURNAL_ENV" >&2
  echo "       若前次異常中斷，請先執行: $0 recover" >&2
  exit 1
fi

if [ ! -f "$DATA_DIR/lexicon_core.tsv" ]; then
  echo "[錯誤] 找不到共用詞庫 $DATA_DIR/lexicon_core.tsv，請確認此目錄為完整的 RuhI_Portable。" >&2
  exit 1
fi

IBUS_ENGINE_BIN="$(locate_bin ibus-engine-ruhi \
  "$VAULT_ROOT/ruhi-linux/ibus-rs/target/release/ibus-engine-ruhi" \
  "$HOME/.local/libexec/ibus-engine-ruhi")" || {
  echo "[錯誤] 找不到隨身 ibus-engine-ruhi 執行檔（預期於 $BIN_DIR/ibus-engine-ruhi）。" >&2
  exit 1
}

RERANKER_BIN="$(locate_bin ruhi_reranker \
  "$VAULT_ROOT/ruhi-core/target/release/ruhi_reranker" \
  "$HOME/.local/bin/ruhi_reranker" || true)"

mkdir -p "$PROFILE_DIR"

if ! command -v ibus >/dev/null 2>&1; then
  echo "[錯誤] 系統未安裝 ibus 指令，無法動態掛載如喜 IBus 引擎。" >&2
  exit 1
fi

PREV_ENGINE="$(ibus engine 2>/dev/null || echo 'xkb:us::eng')"
HOST_IBUS_PIDS="$(pgrep -u "$UID_NUM" -f '/ibus-engine-ruhi' || true)"
HOST_HAD_IBUS=0
if [ -n "$HOST_IBUS_PIDS" ]; then
  HOST_HAD_IBUS=1
  echo "[掛載] 偵測到宿主機原本執行中的 ibus-engine-ruhi，暫時讓出焦點並保留復原紀錄..."
  if [ "$PREV_ENGINE" = "ruhi" ]; then
    ibus engine "xkb:us::eng" >/dev/null 2>&1 || true
    sleep 0.15
  fi
  for p in $HOST_IBUS_PIDS; do
    graceful_stop_pid "$p"
  done
fi

PORTABLE_SOCK="/tmp/ruhi_portable_reranker_${UID_NUM}_$$.sock"
rm -f "$PORTABLE_SOCK"
PORTABLE_RR_PID=""
PORTABLE_RR_LOG="$PROFILE_DIR/ruhi-portable-reranker.log"

if [ -n "${RERANKER_BIN:-}" ] && [ -f "$DATA_DIR/rlnm_zh_tw.bin" ]; then
  echo "[掛載] 啟動隨身隔離雙專家側車 ($PORTABLE_SOCK)..."
  RUHI_RERANKER_SOCKET="$PORTABLE_SOCK" \
  RUHI_ROOT_DIR="$PROFILE_DIR" \
  RUHI_DATA_DIR="$DATA_DIR" \
    setsid "$RERANKER_BIN" --model "$DATA_DIR/rlnm_zh_tw.bin" </dev/null >"$PORTABLE_RR_LOG" 2>&1 &
  PORTABLE_RR_PID="$!"
  for _ in $(seq 1 80); do
    [ -S "$PORTABLE_SOCK" ] && break
    sleep 0.1
  done
fi

echo "[掛載] 以零 sudo 模式掛載如喜隨身引擎（個人大腦：$PROFILE_DIR）..."
PORTABLE_IBUS_LOG="$PROFILE_DIR/ruhi-ibus.log"
RUHI_ROOT_DIR="$PROFILE_DIR" \
RUHI_USER_DATA_DIR="$PROFILE_DIR" \
RUHI_DATA_DIR="$DATA_DIR" \
RUHI_RERANKER_SOCKET="$PORTABLE_SOCK" \
RUHI_PORTABLE_LOG="$PORTABLE_IBUS_LOG" \
  "$IBUS_ENGINE_BIN" </dev/null >"$PROFILE_DIR/ruhi-portable-stdout.log" 2>&1 &
PORTABLE_IBUS_PID="$!"

write_journal "$PREV_ENGINE" "$HOST_HAD_IBUS" "$PORTABLE_SOCK" "$PORTABLE_IBUS_PID" "$PORTABLE_RR_PID"

if [ "$DAEMON_MODE" -eq 0 ]; then
  trap 'unmount_and_restore 0' EXIT INT TERM
fi

for _ in $(seq 1 60); do
  if ibus list-engine 2>/dev/null | grep -q "ruhi"; then
    break
  fi
  is_pid_alive "$PORTABLE_IBUS_PID" || break
  sleep 0.1
done

if ! is_pid_alive "$PORTABLE_IBUS_PID"; then
  echo "[錯誤] 隨身 ibus-engine-ruhi 啟動失敗，請查看：$PROFILE_DIR/ruhi-portable-stdout.log" >&2
  exit 1
fi

ibus engine ruhi >/dev/null 2>&1 || true

echo "========================================================"
echo "  如喜（RuhI）隨身模式已掛載運作中！"
echo "  - 個人記憶大腦：$PROFILE_DIR"
echo "  - 共享詞庫目錄：$DATA_DIR"
echo "========================================================"

if [ "$DAEMON_MODE" -eq 1 ]; then
  echo "已於背景掛載；完成使用後請執行：$0 stop"
  exit 0
fi

echo "請直接開始打字；完成使用後請按 [Enter] 鍵（或按 Ctrl+C）安全卸載並還原宿主機..."
read -r _ || true
