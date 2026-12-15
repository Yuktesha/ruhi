#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

echo "[1/4] 註冊如喜 IBus 元件到系統目錄（需要輸入一次 Linux 密碼）..."
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
TMP_XML="$(mktemp)"
trap 'rm -f "${TMP_XML}"' EXIT
sed \
  -e "s|/usr/libexec/ibus-engine-ruhi|${HOME}/.local/libexec/ibus-engine-ruhi|g" \
  -e "s|/usr/share/icons/hicolor/128x128/apps/ruhi.png|${REPO_ROOT}/assets/ruhi.png|g" \
  -e "s|/usr/share/icons/hicolor/scalable/apps/ruhi.svg|${REPO_ROOT}/LOGO.svg|g" \
  "${SCRIPT_DIR}/ruhi.xml" > "${TMP_XML}"
sudo cp "${TMP_XML}" /usr/share/ibus/component/ruhi.xml
sudo chmod 644 /usr/share/ibus/component/ruhi.xml

echo "[2/4] 更新 IBus 引擎快取..."
sudo ibus write-cache --system
ibus write-cache

echo "[3/4] 重新載入 IBus..."
ibus restart || true
sleep 2

echo "[4/4] 將如喜（RuhI）加入 Ubuntu 桌面輸入法清單..."
gsettings set org.gnome.desktop.input-sources sources "[('xkb', 'us'), ('ibus', 'ruhi'), ('ibus', 'chewing')]"

echo ""
echo "=== 驗證結果 ==="
ibus list-engine | grep -i ruhi || echo "(若未顯示，請稍候幾秒或重新登入一次)"
echo "目前輸入法清單：$(gsettings get org.gnome.desktop.input-sources sources)"
echo ""
echo "完成！現在按 Super + Space（Win鍵 + 空白鍵）或點右上角輸入法圖示即可切換到「RuhI (如喜)」！"
