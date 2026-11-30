#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# RuhI (如喜) 通用智慧型輸入法 - Linux 發布包封裝腳本 (.tar.gz 與 .deb)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

VERSION=""
SKIP_BUILD=0

usage() {
    cat <<'EOF'
用法: scripts/package_linux.sh [選項]
  --version <ver>   指定發布版本號（預設自 ruhi-core/Cargo.toml 讀取）
  --skip-build      略過 Cargo / CMake 編譯步驟，直接封裝既有產物
  -h, --help        顯示此說明
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --version)
            if [ "$#" -lt 2 ]; then
                echo "[錯誤] --version 缺少參數值" >&2
                exit 1
            fi
            VERSION="$2"
            shift 2
            ;;
        --skip-build)
            SKIP_BUILD=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "[錯誤] 未知參數: $1" >&2
            usage >&2
            exit 1
            ;;
    esac
done

if [ -z "$VERSION" ]; then
    VERSION="$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([^"]+)".*/\1/p' "$ROOT/ruhi-core/Cargo.toml" | head -n1)"
fi
if [ -z "$VERSION" ]; then
    echo "[錯誤] 無法自 $ROOT/ruhi-core/Cargo.toml 解析版本號" >&2
    exit 1
fi

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/ruhi_target}"
BUILD_DIR="${RUHI_LINUX_BUILD_DIR:-$HOME/ruhi_linux_build}"

PKG_NAME="RuhI_v${VERSION}_Linux_x86_64"
DIST_DIR="$ROOT/dist"
STAGE_DIR="$DIST_DIR/$PKG_NAME"
TAR_OUT="$DIST_DIR/${PKG_NAME}.tar.gz"
DEB_NAME="fcitx5-ruhi_${VERSION}_amd64.deb"
DEB_OUT="$DIST_DIR/$DEB_NAME"
DEB_STAGE="/tmp/ruhi_deb_stage_$$"

cleanup() {
    rm -rf "$DEB_STAGE"
}
trap cleanup EXIT

echo "========================================================"
echo "  正在封裝 RuhI (如喜) Linux 發布版 v${VERSION}"
echo "  CARGO_TARGET_DIR = $CARGO_TARGET_DIR"
echo "  BUILD_DIR        = $BUILD_DIR"
echo "========================================================"

if [ "$SKIP_BUILD" -eq 0 ]; then
    for cmd in cargo cmake ctest; do
        if ! command -v "$cmd" >/dev/null 2>&1; then
            echo "[錯誤] 找不到必要建置工具: $cmd" >&2
            exit 1
        fi
    done

    echo "[*] 1/4 編譯 ruhi-session (libruhi_session.so)..."
    cargo build --release --manifest-path "$ROOT/ruhi-session/Cargo.toml"

    echo "[*] 2/4 編譯 ruhi-core 神經重排守護進程 (ruhi_reranker)..."
    cargo build --release --manifest-path "$ROOT/ruhi-core/Cargo.toml" --bin ruhi_reranker

    if [ -f "$ROOT/ruhi_lexicon/data/longkan.tsv" ] && [ ! -f "$ROOT/ruhi_lexicon/data/longkan.bin" ]; then
        echo "[*] 偵測到缺少 longkan.bin，由 longkan.tsv 即時重建..."
        cargo run --release --manifest-path "$ROOT/ruhi-core/Cargo.toml" --bin ruhi_lkbin -- \
            "$ROOT/ruhi_lexicon/data/longkan.tsv" "$ROOT/ruhi_lexicon/data/longkan.bin"
    fi
    if [ -f "$ROOT/ruhi_lexicon/data/lexicon_core.tsv" ] && { [ ! -f "$ROOT/ruhi_lexicon/data/lexicon_core.bin" ] || [ "$ROOT/ruhi_lexicon/data/lexicon_core.tsv" -nt "$ROOT/ruhi_lexicon/data/lexicon_core.bin" ]; }; then
        echo "[*] 正在由 lexicon_core.tsv 即時編譯 lexicon_core.bin..."
        cargo run --release --manifest-path "$ROOT/ruhi-core/Cargo.toml" --bin ruhi_lexbin -- \
            "$ROOT/ruhi_lexicon/data/lexicon_core.tsv" "$ROOT/ruhi_lexicon/data/lexicon_core.bin"
    fi

    if [ -f "$ROOT/ruhi-settings/Cargo.toml" ]; then
        echo "[*] 3/4 嘗試編譯選配偏好設定中心 (ruhi-settings)..."
        if ! cargo build --release --manifest-path "$ROOT/ruhi-settings/Cargo.toml"; then
            echo "[提示] ruhi-settings 建置略過（可選桌面介面組件），繼續封裝核心與 Fcitx5 外掛。"
        fi
    fi

    echo "[*] 4/4 設定與編譯 Fcitx5 C++ 模組 (ruhi-linux)..."
    cmake -B "$BUILD_DIR" -S "$ROOT/ruhi-linux" \
        -DCMAKE_BUILD_TYPE=Release \
        -DRUHI_SESSION_LIB_DIR="$CARGO_TARGET_DIR/release"
    cmake --build "$BUILD_DIR" --parallel

    echo "[*] 執行 CTest C-ABI 整合測試..."
    RUHI_TEST_DATA_DIR="$ROOT/ruhi_lexicon/data" \
        ctest --test-dir "$BUILD_DIR" --output-on-failure
fi

SESSION_SO="$CARGO_TARGET_DIR/release/libruhi_session.so"
RERANKER_BIN="$CARGO_TARGET_DIR/release/ruhi_reranker"
SETTINGS_BIN="$CARGO_TARGET_DIR/release/ruhi-settings"
FCITX_SO="$BUILD_DIR/ruhi.so"

for req in "$SESSION_SO" "$RERANKER_BIN" "$FCITX_SO"; do
    if [ ! -f "$req" ]; then
        echo "[錯誤] 找不到必要產物: $req" >&2
        exit 1
    fi
done

echo "[*] 準備發布暫存目錄: $STAGE_DIR"
rm -rf "$STAGE_DIR"
mkdir -p \
    "$STAGE_DIR/lib" \
    "$STAGE_DIR/fcitx5/addon" \
    "$STAGE_DIR/fcitx5/inputmethod" \
    "$STAGE_DIR/bin" \
    "$STAGE_DIR/icons" \
    "$STAGE_DIR/data" \
    "$STAGE_DIR/docs"

install -Dm755 "$SESSION_SO" "$STAGE_DIR/lib/libruhi_session.so"
install -Dm755 "$FCITX_SO" "$STAGE_DIR/fcitx5/ruhi.so"
install -Dm755 "$RERANKER_BIN" "$STAGE_DIR/bin/ruhi_reranker"

if command -v patchelf >/dev/null 2>&1; then
    patchelf --set-rpath '$ORIGIN/..' "$STAGE_DIR/fcitx5/ruhi.so" || true
fi

HAS_SETTINGS=0
if [ -x "$SETTINGS_BIN" ]; then
    install -Dm755 "$SETTINGS_BIN" "$STAGE_DIR/bin/ruhi-settings"
    HAS_SETTINGS=1
    echo "[OK] 已納入選配偏好設定中心: ruhi-settings"
fi

install -Dm644 "$ROOT/ruhi-linux/data/ruhi.conf" "$STAGE_DIR/fcitx5/addon/ruhi.conf"
install -Dm644 "$ROOT/ruhi-linux/data/ruhi-im.conf" "$STAGE_DIR/fcitx5/inputmethod/ruhi.conf"
install -Dm644 "$ROOT/assets/ICON.svg" "$STAGE_DIR/icons/fcitx-ruhi.svg"

echo "[*] 同步乾淨官方詞庫資料 (Git 追蹤檔案 + 已驗證 .bin 模型)..."
if command -v git >/dev/null 2>&1 && git -C "$ROOT" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    while IFS= read -r -d '' rel; do
        src="$ROOT/$rel"
        if [ -f "$src" ]; then
            sub="${rel#ruhi_lexicon/data/}"
            dst="$STAGE_DIR/data/$sub"
            mkdir -p "$(dirname "$dst")"
            cp -p "$src" "$dst"
        fi
    done < <(git -C "$ROOT" ls-files -z ruhi_lexicon/data)
else
    echo "[警告] 非 Git 工作樹，改以目錄過濾模式複製 ruhi_lexicon/data..."
    cp -a "$ROOT/ruhi_lexicon/data/." "$STAGE_DIR/data/"
    find "$STAGE_DIR/data" -maxdepth 1 -type f \( -name "*.json" -o -name "*.txt" \) \
        ! -name "morpheme_ontology.json" ! -name "tailcat_official_feed.json" -delete
fi

for bin_name in lexicon_core.bin ngram_zh_tw.bin rlnm_zh_tw.bin rlnm_zh_tw_r2l.bin longkan.bin; do
    src_bin="$ROOT/ruhi_lexicon/data/$bin_name"
    if [ -f "$src_bin" ]; then
        cp -p "$src_bin" "$STAGE_DIR/data/$bin_name"
        digest="$(sha256sum "$STAGE_DIR/data/$bin_name" | awk '{print $1}')"
        echo "  [資源驗證] $bin_name | SHA256=$digest"
    else
        echo "  [警告] 未找到 $bin_name，將略過封裝該二進位資源。"
    fi
done

printf '# RuhI (如喜) 使用者自建詞庫 (word\tbopomofo\tweight\tcontext)\n' > "$STAGE_DIR/user_dict.tsv"
printf '# ruhi user_cache_lm v1\n# kind\tleft\tword\tright\tstrength\tlast_ts\thits\n' > "$STAGE_DIR/user_cache_lm.tsv"
printf '{"enabled": true, "preset": "general", "pairs": {}, "surname_or_name_overrides": {}}\n' > "$STAGE_DIR/variant_prefs.json"

for doc in LICENSE THIRD_PARTY_LICENSES.md README.md CHANGELOG.md; do
    if [ -f "$ROOT/$doc" ]; then
        install -Dm644 "$ROOT/$doc" "$STAGE_DIR/$doc"
    fi
done
for doc_path in docs/USER_MANUAL.md docs/RUHI_LINUX_FCITX5_ARCHITECTURE.md; do
    if [ -f "$ROOT/$doc_path" ]; then
        install -Dm644 "$ROOT/$doc_path" "$STAGE_DIR/$doc_path"
    fi
done

cat <<'EOF' > "$STAGE_DIR/install.sh"
#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# RuhI (如喜) Linux 發行壓縮包安裝腳本（支援使用者目錄與系統全域安裝）
set -euo pipefail

PKG_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MODE="user"

case "${1:-}" in
    --system)
        MODE="system"
        ;;
    --user|"")
        MODE="user"
        ;;
    -h|--help)
        echo "用法: ./install.sh [--user | --system]"
        exit 0
        ;;
    *)
        echo "[錯誤] 未知選項: $1" >&2
        exit 1
        ;;
esac

if [ "$MODE" = "system" ]; then
    SUDO=""
    if [ "$(id -u)" -ne 0 ]; then
        SUDO="sudo"
    fi
    echo "[*] 正在執行系統層級安裝至 /usr/..."
    $SUDO install -Dm755 "$PKG_DIR/lib/libruhi_session.so" "/usr/lib/x86_64-linux-gnu/libruhi_session.so"
    $SUDO install -Dm755 "$PKG_DIR/fcitx5/ruhi.so" "/usr/lib/x86_64-linux-gnu/fcitx5/ruhi.so"
    $SUDO install -Dm755 "$PKG_DIR/bin/ruhi_reranker" "/usr/local/bin/ruhi_reranker"
    if [ -x "$PKG_DIR/bin/ruhi-settings" ]; then
        $SUDO install -Dm755 "$PKG_DIR/bin/ruhi-settings" "/usr/local/bin/ruhi-settings"
    fi
    $SUDO install -Dm644 "$PKG_DIR/fcitx5/addon/ruhi.conf" "/usr/share/fcitx5/addon/ruhi.conf"
    $SUDO install -Dm644 "$PKG_DIR/fcitx5/inputmethod/ruhi.conf" "/usr/share/fcitx5/inputmethod/ruhi.conf"
    $SUDO install -Dm644 "$PKG_DIR/icons/fcitx-ruhi.svg" "/usr/share/icons/hicolor/scalable/apps/fcitx-ruhi.svg"
    $SUDO mkdir -p "/usr/share/ruhi/data"
    $SUDO cp -a "$PKG_DIR/data/." "/usr/share/ruhi/data/"
    $SUDO ldconfig
    echo "[OK] 系統層級安裝完成！請重新啟動 fcitx5 (fcitx5 -r) 並於設定中加入「如喜（RuhI）」。"
else
    echo "[*] 正在執行使用者層級安裝至 $HOME/.local/..."
    install -Dm755 "$PKG_DIR/lib/libruhi_session.so" "$HOME/.local/lib/libruhi_session.so"
    install -Dm755 "$PKG_DIR/fcitx5/ruhi.so" "$HOME/.local/lib/fcitx5/ruhi.so"
    install -Dm755 "$PKG_DIR/bin/ruhi_reranker" "$HOME/.local/bin/ruhi_reranker"
    if [ -x "$PKG_DIR/bin/ruhi-settings" ]; then
        install -Dm755 "$PKG_DIR/bin/ruhi-settings" "$HOME/.local/bin/ruhi-settings"
    fi
    install -Dm644 "$PKG_DIR/fcitx5/addon/ruhi.conf" "$HOME/.local/share/fcitx5/addon/ruhi.conf"
    install -Dm644 "$PKG_DIR/fcitx5/inputmethod/ruhi.conf" "$HOME/.local/share/fcitx5/inputmethod/ruhi.conf"
    install -Dm644 "$PKG_DIR/icons/fcitx-ruhi.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/fcitx-ruhi.svg"
    mkdir -p "$HOME/.local/share/ruhi/data"
    cp -a "$PKG_DIR/data/." "$HOME/.local/share/ruhi/data/"

    for tpl in user_dict.tsv user_cache_lm.tsv variant_prefs.json; do
        if [ -f "$PKG_DIR/$tpl" ] && [ ! -f "$HOME/.local/share/ruhi/$tpl" ]; then
            cp -p "$PKG_DIR/$tpl" "$HOME/.local/share/ruhi/$tpl"
        fi
    done

    echo "[OK] 使用者層級安裝完成！"
    echo "     請確認 ~/.local/bin 已納入 PATH，並執行 fcitx5 -r 重新載入輸入法。"
fi
EOF
chmod 0755 "$STAGE_DIR/install.sh"

cat <<'EOF' > "$STAGE_DIR/uninstall.sh"
#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# RuhI (如喜) Linux 發行壓縮包解除安裝腳本
set -euo pipefail

MODE="user"
PURGE=0

for arg in "$@"; do
    case "$arg" in
        --system) MODE="system" ;;
        --user) MODE="user" ;;
        --purge) PURGE=1 ;;
        -h|--help)
            echo "用法: ./uninstall.sh [--user | --system] [--purge]"
            exit 0
            ;;
        *)
            echo "[錯誤] 未知選項: $arg" >&2
            exit 1
            ;;
    esac
done

if [ "$MODE" = "system" ]; then
    SUDO=""
    if [ "$(id -u)" -ne 0 ]; then
        SUDO="sudo"
    fi
    $SUDO rm -f \
        "/usr/lib/x86_64-linux-gnu/libruhi_session.so" \
        "/usr/lib/x86_64-linux-gnu/fcitx5/ruhi.so" \
        "/usr/local/bin/ruhi_reranker" \
        "/usr/local/bin/ruhi-settings" \
        "/usr/share/fcitx5/addon/ruhi.conf" \
        "/usr/share/fcitx5/inputmethod/ruhi.conf" \
        "/usr/share/icons/hicolor/scalable/apps/fcitx-ruhi.svg"
    $SUDO rm -rf "/usr/share/ruhi"
    $SUDO ldconfig
    echo "[OK] 已移除系統層級 RuhI 檔案。"
else
    rm -f \
        "$HOME/.local/lib/libruhi_session.so" \
        "$HOME/.local/lib/fcitx5/ruhi.so" \
        "$HOME/.local/bin/ruhi_reranker" \
        "$HOME/.local/bin/ruhi-settings" \
        "$HOME/.local/share/fcitx5/addon/ruhi.conf" \
        "$HOME/.local/share/fcitx5/inputmethod/ruhi.conf" \
        "$HOME/.local/share/icons/hicolor/scalable/apps/fcitx-ruhi.svg"
    if [ "$PURGE" -eq 1 ]; then
        rm -rf "$HOME/.local/share/ruhi"
        echo "[OK] 已完整移除使用者層級 RuhI 檔案與個人詞庫資料。"
    else
        rm -rf "$HOME/.local/share/ruhi/data"
        echo "[OK] 已移除使用者層級 RuhI 程式與官方詞庫（保留個人詞庫設定）。"
    fi
fi
EOF
chmod 0755 "$STAGE_DIR/uninstall.sh"

echo "[*] 建立發布壓縮檔: $TAR_OUT"
rm -f "$TAR_OUT" "${TAR_OUT}.sha256"
tar -C "$DIST_DIR" -czf "$TAR_OUT" "$PKG_NAME"
(cd "$DIST_DIR" && sha256sum "${PKG_NAME}.tar.gz" > "${PKG_NAME}.tar.gz.sha256")
echo "[OK] 已產出: $TAR_OUT"
echo "[OK] SHA256: $(cat "${TAR_OUT}.sha256")"

if command -v dpkg-deb >/dev/null 2>&1; then
    echo "[*] 偵測到 dpkg-deb，正在建立 Debian 套件: $DEB_OUT"
    rm -rf "$DEB_STAGE"
    mkdir -p \
        "$DEB_STAGE/DEBIAN" \
        "$DEB_STAGE/usr/lib/x86_64-linux-gnu/fcitx5" \
        "$DEB_STAGE/usr/bin" \
        "$DEB_STAGE/usr/share/fcitx5/addon" \
        "$DEB_STAGE/usr/share/fcitx5/inputmethod" \
        "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps" \
        "$DEB_STAGE/usr/share/ruhi/data" \
        "$DEB_STAGE/usr/share/doc/fcitx5-ruhi"

    cat <<EOF > "$DEB_STAGE/DEBIAN/control"
Package: fcitx5-ruhi
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: amd64
Maintainer: RuhOS Community <dev@ruhos.org>
Depends: fcitx5 (>= 5.1), libc6, libstdc++6
Recommends: fonts-noto-cjk
Description: RuhI Universal Smart IME for Fcitx5 (Pure Rust + Neural Reranker)
 RuhI (如喜) integrates Hsu/Standard/ET26 Bopomofo, Longkan shape-phonetic,
 Four-Corner, Cangjie, Array30, Japanese, Korean, and neural reranking.
EOF

    cat <<'EOF' > "$DEB_STAGE/DEBIAN/postinst"
#!/bin/sh
set -e
if [ "$1" = "configure" ] && [ -f /usr/lib/x86_64-linux-gnu/libruhi_session.so ]; then
    ldconfig
fi
EOF
    chmod 0755 "$DEB_STAGE/DEBIAN/postinst"

    cat <<'EOF' > "$DEB_STAGE/DEBIAN/postrm"
#!/bin/sh
set -e
if [ "$1" = "remove" ] || [ "$1" = "purge" ]; then
    ldconfig
fi
EOF
    chmod 0755 "$DEB_STAGE/DEBIAN/postrm"

    install -Dm755 "$SESSION_SO" "$DEB_STAGE/usr/lib/x86_64-linux-gnu/libruhi_session.so"
    install -Dm755 "$FCITX_SO" "$DEB_STAGE/usr/lib/x86_64-linux-gnu/fcitx5/ruhi.so"
    install -Dm755 "$RERANKER_BIN" "$DEB_STAGE/usr/bin/ruhi_reranker"
    if [ "$HAS_SETTINGS" -eq 1 ]; then
        install -Dm755 "$SETTINGS_BIN" "$DEB_STAGE/usr/bin/ruhi-settings"
    fi

    install -Dm644 "$ROOT/ruhi-linux/data/ruhi.conf" "$DEB_STAGE/usr/share/fcitx5/addon/ruhi.conf"
    install -Dm644 "$ROOT/ruhi-linux/data/ruhi-im.conf" "$DEB_STAGE/usr/share/fcitx5/inputmethod/ruhi.conf"
    install -Dm644 "$ROOT/assets/ICON.svg" "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps/fcitx-ruhi.svg"

    cp -a "$STAGE_DIR/data/." "$DEB_STAGE/usr/share/ruhi/data/"

    if [ -f "$ROOT/README.md" ]; then
        install -Dm644 "$ROOT/README.md" "$DEB_STAGE/usr/share/doc/fcitx5-ruhi/README.md"
    fi
    if [ -f "$ROOT/docs/USER_MANUAL.md" ]; then
        install -Dm644 "$ROOT/docs/USER_MANUAL.md" "$DEB_STAGE/usr/share/doc/fcitx5-ruhi/USER_MANUAL.md"
    fi
    if [ -f "$ROOT/LICENSE" ]; then
        install -Dm644 "$ROOT/LICENSE" "$DEB_STAGE/usr/share/doc/fcitx5-ruhi/copyright"
    elif [ -f "$ROOT/THIRD_PARTY_LICENSES.md" ]; then
        install -Dm644 "$ROOT/THIRD_PARTY_LICENSES.md" "$DEB_STAGE/usr/share/doc/fcitx5-ruhi/copyright"
    fi

    rm -f "$DEB_OUT" "${DEB_OUT}.sha256"
    dpkg-deb -Zgzip --root-owner-group --build "$DEB_STAGE" "$DEB_OUT"
    (cd "$DIST_DIR" && sha256sum "$DEB_NAME" > "${DEB_NAME}.sha256")
    echo "[OK] 已產出 Debian 套件: $DEB_OUT"
    echo "[OK] SHA256: $(cat "${DEB_OUT}.sha256")"
else
    echo "[提示] 未偵測到 dpkg-deb，略過 .deb 套件封裝（已完成 .tar.gz 產出）。"
fi

echo "========================================================"
echo "  【封裝完成！】Linux 發布產物位於: $DIST_DIR"
echo "========================================================"
