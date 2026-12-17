#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# 如喜（RuhI）Linux 端免登出熱重載與 IBus 自助重啟腳本（對應 Windows scripts/hot_reload.ps1）
#
# 用法：
#   ruhi-reload             # 熱重啟 ibus-engine-ruhi（保留 GNOME ibus-daemon）並確保 ruhi_reranker 就緒
#   ruhi-reload --reranker  # 連同常駐 AI 雙專家側車 ruhi_reranker 強制重載
#   ruhi-reload --build     # 增量 Release 編譯＋原子化安裝 ibus-engine-ruhi / ruhi-settings / ruhi_reranker 後熱重載
#   ruhi-reload --status    # 僅檢視運作狀態，不做任何重啟

set -euo pipefail

SCRIPT_PATH="$(readlink -f "$0")"
SCRIPT_DIR="$(dirname "$SCRIPT_PATH")"
if [ -f "$SCRIPT_DIR/../ruhi-core/Cargo.toml" ]; then
  REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
else
  REPO_ROOT="/home/yuktesha/ATGprjs/ruhi"
fi

LOCAL_BIN="$HOME/.local/bin"
LOCAL_LIBEXEC="$HOME/.local/libexec"
LOCAL_DATA="$HOME/.local/share/ruhi/data"
UID_NUM="$(id -u)"
SOCK_PATH="/run/user/${UID_NUM}/ruhi_neural_reranker_v1.sock"
RERANKER_LOG="/tmp/ruhi_reranker_live.log"

DO_BUILD=0
RELOAD_RERANKER=0
STATUS_ONLY=0

for arg in "$@"; do
  case "$arg" in
    --build|-b)
      DO_BUILD=1
      RELOAD_RERANKER=1
      ;;
    --reranker|-r)
      RELOAD_RERANKER=1
      ;;
    --status|-s)
      STATUS_ONLY=1
      ;;
    --help|-h)
      sed -n '3,11p' "$SCRIPT_PATH"
      exit 0
      ;;
    *)
      echo "[錯誤] 未知參數: $arg（可用 --status / --reranker / --build）" >&2
      exit 1
      ;;
  esac
done

atomic_install() {
  local src="$1"
  local dst="$2"
  mkdir -p "$(dirname "$dst")"
  cp "$src" "${dst}.tmp"
  chmod +x "${dst}.tmp"
  mv -f "${dst}.tmp" "$dst"
}

print_status() {
  echo "=== 如喜（RuhI）Linux 即時運行狀態 ==="
  pgrep -af 'ibus-daemon|ibus-engine-ruhi|ruhi_reranker' || echo "(目前無相關背景行程)"
  if [ -S "$SOCK_PATH" ]; then
    echo "神經側車 Socket: $SOCK_PATH (已連線就緒)"
  else
    echo "神經側車 Socket: $SOCK_PATH (尚未建立)"
  fi
  if command -v ibus >/dev/null 2>&1; then
    echo "目前作用中 IBus 引擎: $(ibus engine 2>/dev/null || echo '未知')"
  fi
}

if [ "$STATUS_ONLY" -eq 1 ]; then
  print_status
  exit 0
fi

if [ "$DO_BUILD" -eq 1 ]; then
  echo "[1/3] 編譯並檢核 Rust Release 目標..."
  cargo build --release --manifest-path "$REPO_ROOT/ruhi-linux/ibus-rs/Cargo.toml"
  "$REPO_ROOT/ruhi-linux/ibus-rs/target/release/ibus-engine-ruhi" --test
  atomic_install \
    "$REPO_ROOT/ruhi-linux/ibus-rs/target/release/ibus-engine-ruhi" \
    "$LOCAL_LIBEXEC/ibus-engine-ruhi"

  cargo build --release --manifest-path "$REPO_ROOT/ruhi-settings/Cargo.toml" --bin ruhi-settings
  atomic_install \
    "$REPO_ROOT/ruhi-settings/target/release/ruhi-settings" \
    "$LOCAL_BIN/ruhi-settings"

  cargo build --release --features gpu-wgpu --manifest-path "$REPO_ROOT/ruhi-core/Cargo.toml" --bin ruhi_reranker
  atomic_install \
    "$REPO_ROOT/ruhi-core/target/release/ruhi_reranker" \
    "$LOCAL_BIN/ruhi_reranker"
fi

echo "[2/3] 檢查雙專家 AI 側車 ruhi_reranker..."
NEED_START_RERANKER=0
if [ "$RELOAD_RERANKER" -eq 1 ] || ! pgrep -x ruhi_reranker >/dev/null 2>&1 || [ ! -S "$SOCK_PATH" ]; then
  OLD_RR=$(pgrep -x ruhi_reranker || true)
  if [ -n "$OLD_RR" ]; then
    kill $OLD_RR 2>/dev/null || true
    for _ in $(seq 1 40); do
      pgrep -x ruhi_reranker >/dev/null 2>&1 || break
      sleep 0.1
    done
  fi
  rm -f "$SOCK_PATH"
  NEED_START_RERANKER=1
fi

if [ "$NEED_START_RERANKER" -eq 1 ]; then
  MODEL_PATH="$LOCAL_DATA/rlnm_zh_tw.bin"
  if [ ! -f "$MODEL_PATH" ]; then
    MODEL_PATH="$REPO_ROOT/ruhi_lexicon/data/rlnm_zh_tw.bin"
  fi
  if [ -x "$LOCAL_BIN/ruhi_reranker" ] && [ -f "$MODEL_PATH" ]; then
    setsid -f "$LOCAL_BIN/ruhi_reranker" --model "$MODEL_PATH" </dev/null >"$RERANKER_LOG" 2>&1
    for _ in $(seq 1 100); do
      if [ -S "$SOCK_PATH" ] && grep -q "已就緒:" "$RERANKER_LOG" 2>/dev/null; then
        break
      fi
      sleep 0.1
    done
    echo "ruhi_reranker 已啟動: $(grep '已就緒:' "$RERANKER_LOG" | tail -n 1 || true)"
  else
    echo "[警告] 找不到 $LOCAL_BIN/ruhi_reranker 或模型檔 $MODEL_PATH，略過啟動側車。"
  fi
else
  echo "ruhi_reranker 維持常駐熱身運行中。"
fi

echo "[3/3] 安全重啟 ibus-engine-ruhi（不中斷 GNOME ibus-daemon）..."
PREV_ENGINE=""
if command -v ibus >/dev/null 2>&1; then
  PREV_ENGINE="$(ibus engine 2>/dev/null || true)"
fi

OLD_IBUS=$(pgrep -f '/ibus-engine-ruhi' || true)
if [ -n "$OLD_IBUS" ]; then
  kill $OLD_IBUS 2>/dev/null || true
  for _ in $(seq 1 30); do
    pgrep -f '/ibus-engine-ruhi' >/dev/null 2>&1 || break
    sleep 0.1
  done
  REMAIN=$(pgrep -f '/ibus-engine-ruhi' || true)
  if [ -n "$REMAIN" ]; then
    kill -9 $REMAIN 2>/dev/null || true
    sleep 0.2
  fi
fi

# 若目前引擎就是 ruhi，短暫切換一次觸發 ibus-daemon 重建新鮮子行程；否則切換啟用後再還原
if command -v ibus >/dev/null 2>&1; then
  if [ "$PREV_ENGINE" = "ruhi" ]; then
    ibus engine xkb:us::eng 2>/dev/null || true
    sleep 0.3
    ibus engine ruhi 2>/dev/null || true
  else
    ibus engine ruhi 2>/dev/null || true
    sleep 0.5
    if [ -n "$PREV_ENGINE" ]; then
      ibus engine "$PREV_ENGINE" 2>/dev/null || true
    fi
  fi
fi

sleep 0.5
print_status
echo "✅ 如喜（RuhI）熱重載完成！"
