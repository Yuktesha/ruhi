#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

echo "[1/5] 編譯純 Rust IBus 原生輸入法引擎 (ibus-engine-ruhi)..."
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cargo build --release --manifest-path "${REPO_ROOT}/ruhi-linux/ibus-rs/Cargo.toml"
IBUS_BIN="${CARGO_TARGET_DIR:-${REPO_ROOT}/ruhi-linux/ibus-rs/target}/release/ibus-engine-ruhi"
mkdir -p "${HOME}/.local/libexec"
rm -f "${HOME}/.local/libexec/ibus-engine-ruhi"
install -Dm755 "${IBUS_BIN}" "${HOME}/.local/libexec/ibus-engine-ruhi"

echo "[2/5] 註冊如喜 IBus 元件到系統目錄（需要輸入一次 Linux 密碼）..."
TMP_XML="$(mktemp)"
trap 'rm -f "${TMP_XML}"' EXIT
sed \
  -e "s|/usr/libexec/ibus-engine-ruhi|${HOME}/.local/libexec/ibus-engine-ruhi|g" \
  -e "s|/usr/share/icons/hicolor/128x128/apps/ruhi.png|${REPO_ROOT}/assets/ruhi.png|g" \
  -e "s|/usr/share/icons/hicolor/scalable/apps/ruhi.svg|${REPO_ROOT}/LOGO.svg|g" \
  "${SCRIPT_DIR}/ruhi.xml" > "${TMP_XML}"
sudo cp "${TMP_XML}" /usr/share/ibus/component/ruhi.xml
sudo chmod 644 /usr/share/ibus/component/ruhi.xml

echo "[3/5] 更新 IBus 引擎快取..."
sudo ibus write-cache --system
ibus write-cache

echo "[4/5] 重新整理如喜 IBus 引擎行程（避免破壞 GNOME Wayland ibus-daemon 連線）..."
pids=$(pgrep -f '/\.local/libexec/ibus-engine-ruhi' || true)
if [ -n "$pids" ]; then
  kill -TERM $pids || true
fi
sleep 1

echo "[5/5] 將如喜（RuhI）加入 Ubuntu 桌面輸入法清單..."
gsettings set org.gnome.desktop.input-sources sources "[('xkb', 'us'), ('ibus', 'ruhi'), ('ibus', 'chewing')]"

echo ""
echo "=== 驗證結果 ==="
ibus list-engine | grep -i ruhi || echo "(若未顯示，請稍候幾秒或重新登入一次)"
echo "目前輸入法清單：$(gsettings get org.gnome.desktop.input-sources sources)"
echo ""
echo "完成！現在按 Super + Space（Win鍵 + 空白鍵）或點右上角輸入法圖示即可切換到「RuhI (如喜)」！"
