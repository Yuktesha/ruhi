#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# RuhI (如喜) 通用多語系智慧型輸入法 - Linux 本機建置與使用者層級安裝腳本
# 支援 Ubuntu, Debian, Arch Linux, Fedora 等現代 Linux 發行版
set -euo pipefail

echo -e "\033[1;36m========================================================\033[0m"
echo -e "\033[1;36m  正在為 Linux 建置並安裝 RuhI (如喜) 引擎與 Fcitx5 模組...\033[0m"
echo -e "\033[1;36m========================================================\033[0m"

if ! command -v cargo >/dev/null 2>&1; then
    echo -e "\033[1;31m[錯誤] 未偵測到 Cargo！請先安裝 Rust 工具鏈 (https://rustup.rs)\033[0m"
    exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

if [ -n "${CARGO_TARGET_DIR:-}" ]; then
    SESSION_RELEASE_DIR="$CARGO_TARGET_DIR/release"
    CORE_RELEASE_DIR="$CARGO_TARGET_DIR/release"
else
    SESSION_RELEASE_DIR="$ROOT_DIR/ruhi-session/target/release"
    CORE_RELEASE_DIR="$ROOT_DIR/ruhi-core/target/release"
fi
LINUX_BUILD_DIR="${RUHI_LINUX_BUILD_DIR:-$HOME/ruhi_linux_build}"

echo -e "\033[0;32m[*] 專案根目錄: $ROOT_DIR\033[0m"

# 1. 編譯 ruhi-session (產生 libruhi_session.so) 與單元測試
echo -e "\033[0;32m[*] 1/4 正在編譯跨平台會話核心 (ruhi-session -> libruhi_session.so)...\033[0m"
cargo build --release --manifest-path "$ROOT_DIR/ruhi-session/Cargo.toml"

SESSION_SO="$SESSION_RELEASE_DIR/libruhi_session.so"
if [ ! -f "$SESSION_SO" ]; then
    echo -e "\033[1;31m[錯誤] 編譯完成但未找到 $SESSION_SO\033[0m"
    exit 1
fi
echo -e "\033[1;32m[OK] 已生成會話核心動態連結庫: $SESSION_SO\033[0m"

echo -e "\033[0;32m[*] 正在執行 ruhi-session 單元測試驗證...\033[0m"
cargo test --release --manifest-path "$ROOT_DIR/ruhi-session/Cargo.toml" -- --quiet

# 2. 編譯 ruhi_reranker 神經重排 IPC 守護進程
echo -e "\033[0;32m[*] 2/4 正在編譯雙向神經重排序服務 (ruhi-core -> ruhi_reranker)...\033[0m"
cargo build --release --manifest-path "$ROOT_DIR/ruhi-core/Cargo.toml" --bin ruhi_reranker

RERANKER_BIN="$CORE_RELEASE_DIR/ruhi_reranker"
if [ ! -f "$RERANKER_BIN" ]; then
    echo -e "\033[1;31m[錯誤] 編譯完成但未找到 $RERANKER_BIN\033[0m"
    exit 1
fi

install -Dm755 "$SESSION_SO" "$HOME/.local/lib/libruhi_session.so"
install -Dm755 "$RERANKER_BIN" "$HOME/.local/bin/ruhi_reranker"
echo -e "\033[1;32m[OK] 已安裝動態庫與執行檔至 ~/.local/lib 與 ~/.local/bin\033[0m"

# 3. 同步乾淨官方詞庫與二進位模型至標準 XDG 使用者資料目錄
TARGET_DATA_DIR="$HOME/.local/share/ruhi/data"
mkdir -p "$TARGET_DATA_DIR"
echo -e "\033[0;32m[*] 3/4 正在同步官方詞庫與語言模型資料至 $TARGET_DATA_DIR...\033[0m"

if command -v git >/dev/null 2>&1 && git -C "$ROOT_DIR" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    while IFS= read -r -d '' rel; do
        src="$ROOT_DIR/$rel"
        if [ -f "$src" ]; then
            sub="${rel#ruhi_lexicon/data/}"
            dst="$TARGET_DATA_DIR/$sub"
            mkdir -p "$(dirname "$dst")"
            cp -p "$src" "$dst"
        fi
    done < <(git -C "$ROOT_DIR" ls-files -z ruhi_lexicon/data)
else
    cp -a "$ROOT_DIR/ruhi_lexicon/data/." "$TARGET_DATA_DIR/"
    find "$TARGET_DATA_DIR" -maxdepth 1 -type f \( -name "*.json" -o -name "*.txt" \) \
        ! -name "morpheme_ontology.json" ! -name "tailcat_official_feed.json" -delete
fi

for bin_name in ngram_zh_tw.bin rlnm_zh_tw.bin rlnm_zh_tw_r2l.bin bisem_zh_tw.glmb longkan.bin; do
    if [ -f "$ROOT_DIR/ruhi_lexicon/data/$bin_name" ]; then
        cp -p "$ROOT_DIR/ruhi_lexicon/data/$bin_name" "$TARGET_DATA_DIR/$bin_name"
    fi
done
echo -e "\033[1;32m[OK] 詞庫與模型資料同步完成！\033[0m"

# 4. 偵測 CMake 與 Fcitx5Core 開發標頭檔，自動編譯並安裝 Fcitx5 外掛
HAS_FCITX5_DEV=0
if command -v cmake >/dev/null 2>&1; then
    if command -v pkg-config >/dev/null 2>&1 && pkg-config --exists Fcitx5Core 2>/dev/null; then
        HAS_FCITX5_DEV=1
    elif compgen -G "/usr/lib*/cmake/Fcitx5Core/Fcitx5CoreConfig.cmake" >/dev/null 2>&1 \
        || compgen -G "/usr/local/lib*/cmake/Fcitx5Core/Fcitx5CoreConfig.cmake" >/dev/null 2>&1; then
        HAS_FCITX5_DEV=1
    fi
fi

FCITX5_INSTALLED=0
if [ "$HAS_FCITX5_DEV" -eq 1 ]; then
    echo -e "\033[0;32m[*] 4/4 偵測到 CMake 與 Fcitx5Core，正在編譯 ruhi-linux (ruhi.so)...\033[0m"
    cmake -B "$LINUX_BUILD_DIR" -S "$ROOT_DIR/ruhi-linux" \
        -DCMAKE_BUILD_TYPE=Release \
        -DRUHI_SESSION_LIB_DIR="$SESSION_RELEASE_DIR"
    cmake --build "$LINUX_BUILD_DIR" --parallel

    echo -e "\033[0;32m[*] 正在執行 CTest C-ABI 整合測試...\033[0m"
    RUHI_TEST_DATA_DIR="$ROOT_DIR/ruhi_lexicon/data" \
        ctest --test-dir "$LINUX_BUILD_DIR" --output-on-failure

    install -Dm755 "$LINUX_BUILD_DIR/ruhi.so" "$HOME/.local/lib/fcitx5/ruhi.so"
    if command -v patchelf >/dev/null 2>&1; then
        patchelf --set-rpath '$ORIGIN/..' "$HOME/.local/lib/fcitx5/ruhi.so" || true
    fi
    install -Dm644 "$ROOT_DIR/ruhi-linux/data/ruhi.conf" "$HOME/.local/share/fcitx5/addon/ruhi.conf"
    install -Dm644 "$ROOT_DIR/ruhi-linux/data/ruhi-im.conf" "$HOME/.local/share/fcitx5/inputmethod/ruhi.conf"
    install -Dm644 "$ROOT_DIR/assets/ICON.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/fcitx-ruhi.svg"
    FCITX5_INSTALLED=1
    echo -e "\033[1;32m[OK] Fcitx5 外掛與設定檔已安裝至 ~/.local/lib/fcitx5 與 ~/.local/share/fcitx5！\033[0m"
else
    echo -e "\033[1;33m[提示] 未偵測到 CMake 或 Fcitx5Core 開發標頭檔，略過 ruhi.so 編譯。\033[0m"
    echo -e "  若需啟用 Fcitx5 桌面外掛，請依發行版安裝開發套件後重新執行本腳本："
    echo -e "  - Ubuntu / Debian: sudo apt install libfcitx5core-dev fcitx5-modules-dev nlohmann-json3-dev cmake extra-cmake-modules pkg-config"
    echo -e "  - Fedora:          sudo dnf install fcitx5-devel json-devel cmake extra-cmake-modules pkgconf-pkg-config"
    echo -e "  - Arch Linux:      sudo pacman -S fcitx5 nlohmann-json cmake extra-cmake-modules"
fi

echo -e "\033[1;36m========================================================\033[0m"
echo -e "\033[1;32m  【建置完成！】RuhI (如喜) Linux 元件狀態：\033[0m"
echo -e "  - 會話共享庫:   $HOME/.local/lib/libruhi_session.so"
echo -e "  - 神經重排器:   $HOME/.local/bin/ruhi_reranker"
echo -e "  - 詞庫目錄:     $TARGET_DATA_DIR"
if [ "$FCITX5_INSTALLED" -eq 1 ]; then
    echo -e "  - Fcitx5 外掛:  $HOME/.local/lib/fcitx5/ruhi.so"
    echo -e "  - 下一步:       執行 fcitx5 -r 重新載入後，於 Fcitx5 設定中加入「如喜（RuhI）」"
else
    echo -e "  - Fcitx5 外掛:  尚未編譯（待安裝 Fcitx5 開發套件後補齊）"
fi
echo -e "  - 完整架構說明: docs/RUHI_LINUX_FCITX5_ARCHITECTURE.md"
echo -e "\033[1;36m========================================================\033[0m"
