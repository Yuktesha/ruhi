#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# RuhI (如喜) 通用智慧型輸入法 - Linux 雙前端 (IBus + Fcitx5) 發布包封裝腳本 (.tar.gz 與 .deb)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

VERSION=""
SKIP_BUILD=0
IBUS_ONLY=0
WITH_GLMS=0

usage() {
    cat <<'EOF'
用法: scripts/package_linux.sh [選項]
  --version <ver>   指定發布版本號（預設自 PKGBUILD / ruhi-core/Cargo.toml 讀取）
  --skip-build      略過 Cargo / CMake 編譯步驟，直接封裝既有產物
  --ibus-only       僅封裝 IBus 前端，略過 Fcitx5 C++ 外掛編譯
  --with-glms       一併封入 ~271 MB 雙專家 GLMs 權重檔（預設輕量分包，僅附 glm_manifest.json）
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
        --ibus-only)
            IBUS_ONLY=1
            shift
            ;;
        --with-glms)
            WITH_GLMS=1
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

if [ -z "$VERSION" ] && [ -f "$ROOT/ruhi-linux/packaging/PKGBUILD" ]; then
    VERSION="$(sed -nE 's/^pkgver=([^\r\n]+).*/\1/p' "$ROOT/ruhi-linux/packaging/PKGBUILD" | head -n1)"
fi
if [ -z "$VERSION" ]; then
    VERSION="$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([^"]+)".*/\1/p' "$ROOT/ruhi-core/Cargo.toml" | head -n1)"
fi
if [ -z "$VERSION" ]; then
    echo "[錯誤] 無法解析版本號" >&2
    exit 1
fi

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/ruhi_target}"
BUILD_DIR="${RUHI_LINUX_BUILD_DIR:-$HOME/ruhi_linux_build}"

PKG_NAME="RuhI_v${VERSION}_Linux_x86_64"
DIST_DIR="$ROOT/dist"
STAGE_DIR="$DIST_DIR/$PKG_NAME"
TAR_OUT="$DIST_DIR/${PKG_NAME}.tar.gz"
IBUS_DEB_NAME="ibus-ruhi_${VERSION}_amd64.deb"
IBUS_DEB_OUT="$DIST_DIR/$IBUS_DEB_NAME"
FCITX_DEB_NAME="fcitx5-ruhi_${VERSION}_amd64.deb"
FCITX_DEB_OUT="$DIST_DIR/$FCITX_DEB_NAME"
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

HAS_FCITX5=0

if [ "$SKIP_BUILD" -eq 0 ]; then
    if ! command -v cargo >/dev/null 2>&1; then
        echo "[錯誤] 找不到必要建置工具: cargo" >&2
        exit 1
    fi

    echo "[*] 1/4 編譯 ruhi-session (libruhi_session.so)..."
    cargo build --release --manifest-path "$ROOT/ruhi-session/Cargo.toml"

    echo "[*] 2/4 編譯 ruhi-core 雙專家神經重排守護進程 (ruhi_reranker --features gpu-wgpu) 與原生 IBus 引擎 (ibus-engine-ruhi)..."
    cargo build --release --manifest-path "$ROOT/ruhi-core/Cargo.toml" --bin ruhi_reranker --features gpu-wgpu
    cargo build --release --manifest-path "$ROOT/ruhi-linux/ibus-rs/Cargo.toml"

    if [ -f "$ROOT/ruhi_lexicon/data/longkan.tsv" ] && { [ ! -f "$ROOT/ruhi_lexicon/data/longkan.bin" ] || [ "$ROOT/ruhi_lexicon/data/longkan.tsv" -nt "$ROOT/ruhi_lexicon/data/longkan.bin" ]; }; then
        echo "[*] 正在由 longkan.tsv 即時編譯 longkan.bin..."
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
            echo "[提示] ruhi-settings 建置略過（可選桌面介面組件），繼續封裝核心與輸入法前端。"
        fi
    fi

    if [ "$IBUS_ONLY" -eq 0 ] \
        && command -v cmake >/dev/null 2>&1 \
        && command -v ctest >/dev/null 2>&1 \
        && command -v pkg-config >/dev/null 2>&1 \
        && pkg-config --exists Fcitx5Core 2>/dev/null; then
        echo "[*] 4/4 設定與編譯 Fcitx5 C++ 模組 (ruhi-linux)..."
        cmake -B "$BUILD_DIR" -S "$ROOT/ruhi-linux" \
            -DCMAKE_BUILD_TYPE=Release \
            -DRUHI_SESSION_LIB_DIR="$CARGO_TARGET_DIR/release"
        cmake --build "$BUILD_DIR" --parallel

        echo "[*] 執行 CTest C-ABI 整合測試..."
        RUHI_TEST_DATA_DIR="$ROOT/ruhi_lexicon/data" \
            ctest --test-dir "$BUILD_DIR" --output-on-failure
        HAS_FCITX5=1
    else
        echo "[提示] 本機未偵測到完整 Fcitx5 開發套件或已指定 --ibus-only，本次將封裝 IBus 雙軌通用包並略過 Fcitx5 外掛編譯。"
    fi
fi

SESSION_SO="$CARGO_TARGET_DIR/release/libruhi_session.so"
RERANKER_BIN="$CARGO_TARGET_DIR/release/ruhi_reranker"
SETTINGS_BIN="$CARGO_TARGET_DIR/release/ruhi-settings"
FCITX_SO="$BUILD_DIR/ruhi.so"
IBUS_BIN="$CARGO_TARGET_DIR/release/ibus-engine-ruhi"
IBUS_XML="$ROOT/ruhi-linux/ibus/ruhi.xml"

for req in "$SESSION_SO" "$RERANKER_BIN" "$IBUS_BIN" "$IBUS_XML"; do
    if [ ! -f "$req" ]; then
        echo "[錯誤] 找不到必要產物: $req" >&2
        exit 1
    fi
done

if [ "$SKIP_BUILD" -eq 1 ] && [ "$IBUS_ONLY" -eq 0 ] && [ -f "$FCITX_SO" ]; then
    HAS_FCITX5=1
fi

echo "[*] 準備發布暫存目錄: $STAGE_DIR (IBus=1, Fcitx5=$HAS_FCITX5)"
rm -rf "$STAGE_DIR"
mkdir -p \
    "$STAGE_DIR/lib" \
    "$STAGE_DIR/ibus" \
    "$STAGE_DIR/bin" \
    "$STAGE_DIR/icons" \
    "$STAGE_DIR/data" \
    "$STAGE_DIR/docs"

install -Dm755 "$SESSION_SO" "$STAGE_DIR/lib/libruhi_session.so"
install -Dm755 "$RERANKER_BIN" "$STAGE_DIR/bin/ruhi_reranker"
install -Dm755 "$IBUS_BIN" "$STAGE_DIR/ibus/ibus-engine-ruhi"
install -Dm644 "$IBUS_XML" "$STAGE_DIR/ibus/ruhi.xml"

ICON_SRC="$ROOT/LOGO.svg"
if [ ! -f "$ICON_SRC" ]; then
    ICON_SRC="$ROOT/assets/ICON.svg"
fi
install -Dm644 "$ICON_SRC" "$STAGE_DIR/icons/ruhi.svg"
if [ -f "$ROOT/assets/ruhi.png" ]; then
    install -Dm644 "$ROOT/assets/ruhi.png" "$STAGE_DIR/icons/ruhi.png"
fi
if [ -f "$ROOT/assets/ruhi_48.png" ]; then
    install -Dm644 "$ROOT/assets/ruhi_48.png" "$STAGE_DIR/icons/ruhi_48.png"
fi
if [ -f "$ROOT/assets/ruhi-settings.svg" ]; then
    install -Dm644 "$ROOT/assets/ruhi-settings.svg" "$STAGE_DIR/icons/ruhi-settings.svg"
fi
if [ -f "$ROOT/assets/ruhi-settings.png" ]; then
    install -Dm644 "$ROOT/assets/ruhi-settings.png" "$STAGE_DIR/icons/ruhi-settings.png"
fi
if [ -f "$ROOT/assets/ruhi-settings_48.png" ]; then
    install -Dm644 "$ROOT/assets/ruhi-settings_48.png" "$STAGE_DIR/icons/ruhi-settings_48.png"
fi

if [ "$HAS_FCITX5" -eq 1 ]; then
    mkdir -p "$STAGE_DIR/fcitx5/addon" "$STAGE_DIR/fcitx5/inputmethod"
    install -Dm755 "$FCITX_SO" "$STAGE_DIR/fcitx5/ruhi.so"
    if command -v patchelf >/dev/null 2>&1; then
        patchelf --set-rpath '$ORIGIN/..' "$STAGE_DIR/fcitx5/ruhi.so" || true
    fi
    install -Dm644 "$ROOT/ruhi-linux/data/ruhi.conf" "$STAGE_DIR/fcitx5/addon/ruhi.conf"
    install -Dm644 "$ROOT/ruhi-linux/data/ruhi-im.conf" "$STAGE_DIR/fcitx5/inputmethod/ruhi.conf"
    install -Dm644 "$ROOT/assets/ICON.svg" "$STAGE_DIR/icons/fcitx-ruhi.svg"
    if [ -f "$ROOT/assets/ruhi.png" ]; then
        install -Dm644 "$ROOT/assets/ruhi.png" "$STAGE_DIR/icons/fcitx-ruhi.png"
    fi
fi

HAS_SETTINGS=0
if [ -x "$SETTINGS_BIN" ]; then
    install -Dm755 "$SETTINGS_BIN" "$STAGE_DIR/bin/ruhi-settings"
    mkdir -p "$STAGE_DIR/applications"
    cat <<'EOF' > "$STAGE_DIR/applications/ruhi-settings.desktop"
[Desktop Entry]
Type=Application
Name=RuhI Settings
Name[zh_TW]=如喜偏好設定中心
Comment=Configure RuhI Input Method appearance, keyboard, and lexicon
Comment[zh_TW]=設定如喜輸入法之外觀、字體、鍵盤切換與自訂詞庫
Exec=ruhi-settings
Icon=ruhi-settings
StartupWMClass=ruhi-settings
Terminal=false
Categories=Settings;Utility;
EOF
    HAS_SETTINGS=1
    echo "[OK] 已納入選配偏好設定中心: ruhi-settings"
fi

echo "[*] 同步乾淨官方詞庫資料 (Git 追蹤檔案 + 已驗證 .bin 模型)..."
if command -v git >/dev/null 2>&1 && git -C "$ROOT" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    while IFS= read -r -d '' rel; do
        case "$rel" in
            ruhi_lexicon/data/tailcat_snapshots/*) continue ;;
        esac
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
    rm -rf "$STAGE_DIR/data/tailcat_snapshots"
    find "$STAGE_DIR/data" -maxdepth 1 -type f \( -name "*.json" -o -name "*.txt" \) \
        ! -name "morpheme_ontology.json" ! -name "tailcat_official_feed.json" -delete
fi

CORE_BINS="lexicon_core.bin ngram_zh_tw.bin longkan.bin"
if [ "$WITH_GLMS" -eq 1 ]; then
    CORE_BINS="$CORE_BINS rlnm_zh_tw.bin rlnm_zh_tw_r2l.bin bisem_zh_tw.glmb"
else
    echo "  [輕量分包模式] 略過 ~271 MB GLMs 權重檔（已隨附 glm_manifest.json 供安裝後按需下載）"
fi
for bin_name in $CORE_BINS; do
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
printf '{"version": 1, "entries": {}}\n' > "$STAGE_DIR/user_western_prefs.json"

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
# RuhI (如喜) Linux 發行壓縮包安裝腳本（支援 IBus 與 Fcitx5 雙前端、使用者目錄與系統全域安裝）
set -euo pipefail

PKG_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MODE="user"
FRONTEND="auto"
GLM_POLICY="prompt"

usage() {
    echo "用法: ./install.sh [--user | --system] [--frontend auto|ibus|fcitx5|all] [--with-glms | --skip-glms]"
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --system) MODE="system"; shift ;;
        --user) MODE="user"; shift ;;
        --with-glms) GLM_POLICY="yes"; shift ;;
        --skip-glms) GLM_POLICY="no"; shift ;;
        --frontend)
            if [ "$#" -lt 2 ]; then
                echo "[錯誤] --frontend 缺少參數" >&2
                exit 1
            fi
            FRONTEND="$2"
            shift 2
            ;;
        -h|--help) usage; exit 0 ;;
        *)
            echo "[錯誤] 未知選項: $1" >&2
            usage >&2
            exit 1
            ;;
    esac
done

INSTALL_IBUS=0
INSTALL_FCITX5=0
case "$FRONTEND" in
    ibus) INSTALL_IBUS=1 ;;
    fcitx5) INSTALL_FCITX5=1 ;;
    all) INSTALL_IBUS=1; INSTALL_FCITX5=1 ;;
    auto)
        [ -f "$PKG_DIR/ibus/ibus-engine-ruhi" ] && INSTALL_IBUS=1
        [ -f "$PKG_DIR/fcitx5/ruhi.so" ] && INSTALL_FCITX5=1
        ;;
    *)
        echo "[錯誤] 不支援的 --frontend: $FRONTEND" >&2
        exit 1
        ;;
esac

if [ "$INSTALL_IBUS" -eq 1 ] && [ ! -f "$PKG_DIR/ibus/ibus-engine-ruhi" ]; then
    echo "[錯誤] 此發布包未包含 IBus 前端。" >&2
    exit 1
fi
if [ "$INSTALL_FCITX5" -eq 1 ] && [ ! -f "$PKG_DIR/fcitx5/ruhi.so" ]; then
    echo "[錯誤] 此發布包未包含 Fcitx5 前端（僅包含 IBus 前端）。" >&2
    exit 1
fi

if [ "$MODE" = "system" ]; then
    SUDO=""
    if [ "$(id -u)" -ne 0 ]; then
        SUDO="sudo"
    fi
    echo "[*] 正在執行系統層級安裝至 /usr/..."
    $SUDO install -Dm755 "$PKG_DIR/lib/libruhi_session.so" "/usr/lib/x86_64-linux-gnu/libruhi_session.so"
    $SUDO install -Dm755 "$PKG_DIR/bin/ruhi_reranker" "/usr/local/bin/ruhi_reranker"
    if [ -x "$PKG_DIR/bin/ruhi-settings" ]; then
        $SUDO install -Dm755 "$PKG_DIR/bin/ruhi-settings" "/usr/local/bin/ruhi-settings"
        if [ -f "$PKG_DIR/applications/ruhi-settings.desktop" ]; then
            $SUDO install -Dm644 "$PKG_DIR/applications/ruhi-settings.desktop" "/usr/share/applications/ruhi-settings.desktop"
        fi
    fi
    $SUDO install -Dm644 "$PKG_DIR/icons/ruhi.svg" "/usr/share/icons/hicolor/scalable/apps/ruhi.svg"
    if [ -f "$PKG_DIR/icons/ruhi.png" ]; then
        $SUDO install -Dm644 "$PKG_DIR/icons/ruhi.png" "/usr/share/icons/hicolor/128x128/apps/ruhi.png"
    fi
    if [ -f "$PKG_DIR/icons/ruhi_48.png" ]; then
        $SUDO install -Dm644 "$PKG_DIR/icons/ruhi_48.png" "/usr/share/icons/hicolor/48x48/apps/ruhi.png"
    fi
    if [ -f "$PKG_DIR/icons/ruhi-settings.svg" ]; then
        $SUDO install -Dm644 "$PKG_DIR/icons/ruhi-settings.svg" "/usr/share/icons/hicolor/scalable/apps/ruhi-settings.svg"
    fi
    if [ -f "$PKG_DIR/icons/ruhi-settings.png" ]; then
        $SUDO install -Dm644 "$PKG_DIR/icons/ruhi-settings.png" "/usr/share/icons/hicolor/128x128/apps/ruhi-settings.png"
    fi
    if [ -f "$PKG_DIR/icons/ruhi-settings_48.png" ]; then
        $SUDO install -Dm644 "$PKG_DIR/icons/ruhi-settings_48.png" "/usr/share/icons/hicolor/48x48/apps/ruhi-settings.png"
    fi
    $SUDO mkdir -p "/usr/share/ruhi/data"
    $SUDO cp -a "$PKG_DIR/data/." "/usr/share/ruhi/data/"

    if [ "$INSTALL_IBUS" -eq 1 ]; then
        $SUDO install -Dm755 "$PKG_DIR/ibus/ibus-engine-ruhi" "/usr/libexec/ibus-engine-ruhi"
        $SUDO install -Dm644 "$PKG_DIR/ibus/ruhi.xml" "/usr/share/ibus/component/ruhi.xml"
        if command -v ibus >/dev/null 2>&1; then
            $SUDO ibus write-cache --system >/dev/null 2>&1 || true
        fi
    fi
    if [ "$INSTALL_FCITX5" -eq 1 ]; then
        $SUDO install -Dm755 "$PKG_DIR/fcitx5/ruhi.so" "/usr/lib/x86_64-linux-gnu/fcitx5/ruhi.so"
        $SUDO install -Dm644 "$PKG_DIR/fcitx5/addon/ruhi.conf" "/usr/share/fcitx5/addon/ruhi.conf"
        $SUDO install -Dm644 "$PKG_DIR/fcitx5/inputmethod/ruhi.conf" "/usr/share/fcitx5/inputmethod/ruhi.conf"
        $SUDO install -Dm644 "$PKG_DIR/icons/fcitx-ruhi.svg" "/usr/share/icons/hicolor/scalable/apps/fcitx-ruhi.svg"
        if [ -f "$PKG_DIR/icons/fcitx-ruhi.png" ]; then
            $SUDO install -Dm644 "$PKG_DIR/icons/fcitx-ruhi.png" "/usr/share/icons/hicolor/128x128/apps/fcitx-ruhi.png"
        fi
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        $SUDO gtk-update-icon-cache -f -t /usr/share/icons/hicolor >/dev/null 2>&1 || true
    fi
    $SUDO ldconfig
    echo "[OK] 系統層級安裝完成！請依使用的桌面重啟 IBus (`ibus restart`) 或 Fcitx5 (`fcitx5 -r`)。"
else
    echo "[*] 正在執行使用者層級安裝至 $HOME/.local/..."
    install -Dm755 "$PKG_DIR/lib/libruhi_session.so" "$HOME/.local/lib/libruhi_session.so"
    install -Dm755 "$PKG_DIR/bin/ruhi_reranker" "$HOME/.local/bin/ruhi_reranker"
    if [ -x "$PKG_DIR/bin/ruhi-settings" ]; then
        install -Dm755 "$PKG_DIR/bin/ruhi-settings" "$HOME/.local/bin/ruhi-settings"
        if [ -f "$PKG_DIR/applications/ruhi-settings.desktop" ]; then
            install -Dm644 "$PKG_DIR/applications/ruhi-settings.desktop" "$HOME/.local/share/applications/ruhi-settings.desktop"
        fi
    fi
    install -Dm644 "$PKG_DIR/icons/ruhi.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/ruhi.svg"
    if [ -f "$PKG_DIR/icons/ruhi.png" ]; then
        install -Dm644 "$PKG_DIR/icons/ruhi.png" "$HOME/.local/share/icons/hicolor/128x128/apps/ruhi.png"
    fi
    if [ -f "$PKG_DIR/icons/ruhi_48.png" ]; then
        install -Dm644 "$PKG_DIR/icons/ruhi_48.png" "$HOME/.local/share/icons/hicolor/48x48/apps/ruhi.png"
    fi
    if [ -f "$PKG_DIR/icons/ruhi-settings.svg" ]; then
        install -Dm644 "$PKG_DIR/icons/ruhi-settings.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/ruhi-settings.svg"
    fi
    if [ -f "$PKG_DIR/icons/ruhi-settings.png" ]; then
        install -Dm644 "$PKG_DIR/icons/ruhi-settings.png" "$HOME/.local/share/icons/hicolor/128x128/apps/ruhi-settings.png"
    fi
    if [ -f "$PKG_DIR/icons/ruhi-settings_48.png" ]; then
        install -Dm644 "$PKG_DIR/icons/ruhi-settings_48.png" "$HOME/.local/share/icons/hicolor/48x48/apps/ruhi-settings.png"
    fi
    mkdir -p "$HOME/.local/share/ruhi/data"
    cp -a "$PKG_DIR/data/." "$HOME/.local/share/ruhi/data/"

    for tpl in user_dict.tsv user_cache_lm.tsv variant_prefs.json user_western_prefs.json; do
        if [ -f "$PKG_DIR/$tpl" ] && [ ! -f "$HOME/.local/share/ruhi/$tpl" ]; then
            cp -p "$PKG_DIR/$tpl" "$HOME/.local/share/ruhi/$tpl"
        fi
    done

    if [ "$INSTALL_IBUS" -eq 1 ]; then
        install -Dm755 "$PKG_DIR/ibus/ibus-engine-ruhi" "$HOME/.local/libexec/ibus-engine-ruhi"
        SUDO=""
        if [ "$(id -u)" -ne 0 ]; then
            SUDO="sudo"
        fi
        TMP_XML="$(mktemp)"
        trap 'rm -f "$TMP_XML"' EXIT
        sed \
            -e "s|/usr/libexec/ibus-engine-ruhi|$HOME/.local/libexec/ibus-engine-ruhi|g" \
            -e "s|/usr/share/icons/hicolor/128x128/apps/ruhi.png|$HOME/.local/share/icons/hicolor/128x128/apps/ruhi.png|g" \
            -e "s|/usr/share/icons/hicolor/scalable/apps/ruhi.svg|$HOME/.local/share/icons/hicolor/scalable/apps/ruhi.svg|g" \
            "$PKG_DIR/ibus/ruhi.xml" > "$TMP_XML"
        echo "[*] 註冊 IBus 元件檔至 /usr/share/ibus/component/ruhi.xml..."
        $SUDO install -Dm644 "$TMP_XML" "/usr/share/ibus/component/ruhi.xml"
        if command -v ibus >/dev/null 2>&1; then
            $SUDO ibus write-cache --system >/dev/null 2>&1 || true
            ibus write-cache >/dev/null 2>&1 || true
        fi
    fi

    if [ "$INSTALL_FCITX5" -eq 1 ]; then
        install -Dm755 "$PKG_DIR/fcitx5/ruhi.so" "$HOME/.local/lib/fcitx5/ruhi.so"
        install -Dm644 "$PKG_DIR/fcitx5/addon/ruhi.conf" "$HOME/.local/share/fcitx5/addon/ruhi.conf"
        install -Dm644 "$PKG_DIR/fcitx5/inputmethod/ruhi.conf" "$HOME/.local/share/fcitx5/inputmethod/ruhi.conf"
        install -Dm644 "$PKG_DIR/icons/fcitx-ruhi.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/fcitx-ruhi.svg"
        if [ -f "$PKG_DIR/icons/fcitx-ruhi.png" ]; then
            install -Dm644 "$PKG_DIR/icons/fcitx-ruhi.png" "$HOME/.local/share/icons/hicolor/128x128/apps/fcitx-ruhi.png"
        fi
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" >/dev/null 2>&1 || true
    fi

    echo "[OK] 使用者層級安裝完成！"
    echo "     請確認 ~/.local/bin 已納入 PATH，並重啟 IBus (`ibus restart`) 或 Fcitx5 (`fcitx5 -r`)。"
fi

# 雙專家 GLMs 版本檢查與按需詢問下載（僅全新缺檔或版本過舊時提示）
SETTINGS_CMD=""
if command -v ruhi-settings >/dev/null 2>&1; then
    SETTINGS_CMD="$(command -v ruhi-settings)"
elif [ -x "$HOME/.local/bin/ruhi-settings" ]; then
    SETTINGS_CMD="$HOME/.local/bin/ruhi-settings"
elif [ -x "/usr/local/bin/ruhi-settings" ]; then
    SETTINGS_CMD="/usr/local/bin/ruhi-settings"
fi

if [ -n "$SETTINGS_CMD" ]; then
    if "$SETTINGS_CMD" --check-glms >/dev/null 2>&1; then
        echo "[OK] 本機雙專家 GLMs 模型已是相容最新狀態，無需重新下載。"
    else
        case "$GLM_POLICY" in
            yes)
                echo "[*] 正在下載並校驗雙專家 GLMs 模型包 (~271 MB)..."
                "$SETTINGS_CMD" --install-glms
                ;;
            no)
                echo "[提示] 已略過 GLMs 下載（離線規則與 N-gram 引擎正常可用；日後可執行 ruhi-settings --install-glms 補載）。"
                ;;
            *)
                if [ -t 0 ]; then
                    printf "偵測到全新安裝或本機 GLMs 版本過舊（約 271 MB），是否同意立即下載雙專家語意模型包？ [y/N] "
                    read -r ANS
                    case "$ANS" in
                        y|Y|yes|YES)
                            "$SETTINGS_CMD" --install-glms
                            ;;
                        *)
                            echo "[提示] 已略過 GLMs 下載（日後隨時可開啟「如喜偏好設定中心」→ 語法頁面補載）。"
                            ;;
                    esac
                else
                    echo "[提示] 非互動環境已自動略過下載 ~271 MB GLMs；需要時請執行: ruhi-settings --install-glms"
                fi
                ;;
        esac
    fi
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
        "/usr/libexec/ibus-engine-ruhi" \
        "/usr/share/ibus/component/ruhi.xml" \
        "/usr/local/bin/ruhi_reranker" \
        "/usr/local/bin/ruhi-settings" \
        "/usr/share/applications/ruhi-settings.desktop" \
        "/usr/share/fcitx5/addon/ruhi.conf" \
        "/usr/share/fcitx5/inputmethod/ruhi.conf" \
        "/usr/share/icons/hicolor/scalable/apps/ruhi.svg" \
        "/usr/share/icons/hicolor/128x128/apps/ruhi.png" \
        "/usr/share/icons/hicolor/48x48/apps/ruhi.png" \
        "/usr/share/icons/hicolor/scalable/apps/ruhi-settings.svg" \
        "/usr/share/icons/hicolor/128x128/apps/ruhi-settings.png" \
        "/usr/share/icons/hicolor/48x48/apps/ruhi-settings.png" \
        "/usr/share/icons/hicolor/scalable/apps/fcitx-ruhi.svg" \
        "/usr/share/icons/hicolor/128x128/apps/fcitx-ruhi.png"
    $SUDO rm -rf "/usr/share/ruhi"
    $SUDO ldconfig
    echo "[OK] 已移除系統層級 RuhI 檔案。"
else
    rm -f \
        "$HOME/.local/lib/libruhi_session.so" \
        "$HOME/.local/lib/fcitx5/ruhi.so" \
        "$HOME/.local/libexec/ibus-engine-ruhi" \
        "$HOME/.local/bin/ruhi_reranker" \
        "$HOME/.local/bin/ruhi-settings" \
        "$HOME/.local/share/applications/ruhi-settings.desktop" \
        "$HOME/.local/share/fcitx5/addon/ruhi.conf" \
        "$HOME/.local/share/fcitx5/inputmethod/ruhi.conf" \
        "$HOME/.local/share/icons/hicolor/scalable/apps/ruhi.svg" \
        "$HOME/.local/share/icons/hicolor/128x128/apps/ruhi.png" \
        "$HOME/.local/share/icons/hicolor/48x48/apps/ruhi.png" \
        "$HOME/.local/share/icons/hicolor/scalable/apps/ruhi-settings.svg" \
        "$HOME/.local/share/icons/hicolor/128x128/apps/ruhi-settings.png" \
        "$HOME/.local/share/icons/hicolor/48x48/apps/ruhi-settings.png" \
        "$HOME/.local/share/icons/hicolor/scalable/apps/fcitx-ruhi.svg" \
        "$HOME/.local/share/icons/hicolor/128x128/apps/fcitx-ruhi.png"
    if [ -f "/usr/share/ibus/component/ruhi.xml" ] && grep -q "$HOME/.local/libexec/ibus-engine-ruhi" "/usr/share/ibus/component/ruhi.xml" 2>/dev/null; then
        SUDO=""
        [ "$(id -u)" -ne 0 ] && SUDO="sudo"
        $SUDO rm -f "/usr/share/ibus/component/ruhi.xml" || true
    fi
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

copy_deb_docs() {
    local doc_dir="$1"
    mkdir -p "$doc_dir"
    if [ -f "$ROOT/README.md" ]; then
        install -Dm644 "$ROOT/README.md" "$doc_dir/README.md"
    fi
    if [ -f "$ROOT/docs/USER_MANUAL.md" ]; then
        install -Dm644 "$ROOT/docs/USER_MANUAL.md" "$doc_dir/USER_MANUAL.md"
    fi
    if [ -f "$ROOT/LICENSE" ]; then
        install -Dm644 "$ROOT/LICENSE" "$doc_dir/copyright"
    elif [ -f "$ROOT/THIRD_PARTY_LICENSES.md" ]; then
        install -Dm644 "$ROOT/THIRD_PARTY_LICENSES.md" "$doc_dir/copyright"
    fi
}

if command -v dpkg-deb >/dev/null 2>&1; then
    echo "[*] 偵測到 dpkg-deb，正在建立 IBus Debian 套件: $IBUS_DEB_OUT"
    rm -rf "$DEB_STAGE"
    mkdir -p \
        "$DEB_STAGE/DEBIAN" \
        "$DEB_STAGE/usr/lib/x86_64-linux-gnu" \
        "$DEB_STAGE/usr/libexec" \
        "$DEB_STAGE/usr/bin" \
        "$DEB_STAGE/usr/share/ibus/component" \
        "$DEB_STAGE/usr/share/applications" \
        "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps" \
        "$DEB_STAGE/usr/share/icons/hicolor/128x128/apps" \
        "$DEB_STAGE/usr/share/icons/hicolor/48x48/apps" \
        "$DEB_STAGE/usr/share/ruhi/data"

    cat <<EOF > "$DEB_STAGE/DEBIAN/control"
Package: ibus-ruhi
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: amd64
Maintainer: RuhOS Community <dev@ruhos.org>
Depends: ibus, libibus-1.0-5, libgtk-3-0t64 | libgtk-3-0, libc6
Conflicts: fcitx5-ruhi
Recommends: fonts-noto-cjk
Description: RuhI Universal Smart IME for IBus (GNOME / GTK Floating Input Desk)
 RuhI (如喜) integrates Hsu/Standard/ET26/Pinyin Bopomofo, Longkan shape-phonetic,
 Four-Corner, Cangjie, Array30, Japanese, Korean, and neural reranking.
EOF

    cat <<'EOF' > "$DEB_STAGE/DEBIAN/postinst"
#!/bin/sh
set -e
if [ "$1" = "configure" ]; then
    if [ -f /usr/lib/x86_64-linux-gnu/libruhi_session.so ]; then
        ldconfig
    fi
    if command -v ibus >/dev/null 2>&1; then
        ibus write-cache --system >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t /usr/share/icons/hicolor >/dev/null 2>&1 || true
    fi
fi
EOF
    chmod 0755 "$DEB_STAGE/DEBIAN/postinst"

    cat <<'EOF' > "$DEB_STAGE/DEBIAN/postrm"
#!/bin/sh
set -e
if [ "$1" = "remove" ] || [ "$1" = "purge" ]; then
    ldconfig
    if command -v ibus >/dev/null 2>&1; then
        ibus write-cache --system >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t /usr/share/icons/hicolor >/dev/null 2>&1 || true
    fi
fi
EOF
    chmod 0755 "$DEB_STAGE/DEBIAN/postrm"

    install -Dm755 "$SESSION_SO" "$DEB_STAGE/usr/lib/x86_64-linux-gnu/libruhi_session.so"
    install -Dm755 "$IBUS_BIN" "$DEB_STAGE/usr/libexec/ibus-engine-ruhi"
    install -Dm644 "$IBUS_XML" "$DEB_STAGE/usr/share/ibus/component/ruhi.xml"
    install -Dm755 "$RERANKER_BIN" "$DEB_STAGE/usr/bin/ruhi_reranker"
    if [ "$HAS_SETTINGS" -eq 1 ]; then
        install -Dm755 "$SETTINGS_BIN" "$DEB_STAGE/usr/bin/ruhi-settings"
        if [ -f "$STAGE_DIR/applications/ruhi-settings.desktop" ]; then
            install -Dm644 "$STAGE_DIR/applications/ruhi-settings.desktop" "$DEB_STAGE/usr/share/applications/ruhi-settings.desktop"
        fi
    fi
    install -Dm644 "$ICON_SRC" "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps/ruhi.svg"
    if [ -f "$STAGE_DIR/icons/ruhi.png" ]; then
        install -Dm644 "$STAGE_DIR/icons/ruhi.png" "$DEB_STAGE/usr/share/icons/hicolor/128x128/apps/ruhi.png"
    fi
    if [ -f "$STAGE_DIR/icons/ruhi_48.png" ]; then
        install -Dm644 "$STAGE_DIR/icons/ruhi_48.png" "$DEB_STAGE/usr/share/icons/hicolor/48x48/apps/ruhi.png"
    fi
    if [ -f "$STAGE_DIR/icons/ruhi-settings.svg" ]; then
        install -Dm644 "$STAGE_DIR/icons/ruhi-settings.svg" "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps/ruhi-settings.svg"
    fi
    if [ -f "$STAGE_DIR/icons/ruhi-settings.png" ]; then
        install -Dm644 "$STAGE_DIR/icons/ruhi-settings.png" "$DEB_STAGE/usr/share/icons/hicolor/128x128/apps/ruhi-settings.png"
    fi
    if [ -f "$STAGE_DIR/icons/ruhi-settings_48.png" ]; then
        install -Dm644 "$STAGE_DIR/icons/ruhi-settings_48.png" "$DEB_STAGE/usr/share/icons/hicolor/48x48/apps/ruhi-settings.png"
    fi
    cp -a "$STAGE_DIR/data/." "$DEB_STAGE/usr/share/ruhi/data/"
    copy_deb_docs "$DEB_STAGE/usr/share/doc/ibus-ruhi"

    rm -f "$IBUS_DEB_OUT" "${IBUS_DEB_OUT}.sha256"
    dpkg-deb -Zgzip --root-owner-group --build "$DEB_STAGE" "$IBUS_DEB_OUT"
    (cd "$DIST_DIR" && sha256sum "$IBUS_DEB_NAME" > "${IBUS_DEB_NAME}.sha256")
    echo "[OK] 已產出 IBus Debian 套件: $IBUS_DEB_OUT"
    echo "[OK] SHA256: $(cat "${IBUS_DEB_OUT}.sha256")"

    if [ "$HAS_FCITX5" -eq 1 ]; then
        echo "[*] 正在建立 Fcitx5 Debian 套件: $FCITX_DEB_OUT"
        rm -rf "$DEB_STAGE"
        mkdir -p \
            "$DEB_STAGE/DEBIAN" \
            "$DEB_STAGE/usr/lib/x86_64-linux-gnu/fcitx5" \
            "$DEB_STAGE/usr/bin" \
            "$DEB_STAGE/usr/share/fcitx5/addon" \
            "$DEB_STAGE/usr/share/fcitx5/inputmethod" \
            "$DEB_STAGE/usr/share/applications" \
            "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps" \
            "$DEB_STAGE/usr/share/icons/hicolor/128x128/apps" \
            "$DEB_STAGE/usr/share/icons/hicolor/48x48/apps" \
            "$DEB_STAGE/usr/share/ruhi/data"

        cat <<EOF > "$DEB_STAGE/DEBIAN/control"
Package: fcitx5-ruhi
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: amd64
Maintainer: RuhOS Community <dev@ruhos.org>
Depends: fcitx5 (>= 5.1), libc6, libstdc++6
Conflicts: ibus-ruhi
Recommends: fonts-noto-cjk
Description: RuhI Universal Smart IME for Fcitx5 (Pure Rust + Neural Reranker)
 RuhI (如喜) integrates Hsu/Standard/ET26/Pinyin Bopomofo, Longkan shape-phonetic,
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
            if [ -f "$STAGE_DIR/applications/ruhi-settings.desktop" ]; then
                install -Dm644 "$STAGE_DIR/applications/ruhi-settings.desktop" "$DEB_STAGE/usr/share/applications/ruhi-settings.desktop"
            fi
        fi
        install -Dm644 "$ROOT/ruhi-linux/data/ruhi.conf" "$DEB_STAGE/usr/share/fcitx5/addon/ruhi.conf"
        install -Dm644 "$ROOT/ruhi-linux/data/ruhi-im.conf" "$DEB_STAGE/usr/share/fcitx5/inputmethod/ruhi.conf"
        install -Dm644 "$ROOT/assets/ICON.svg" "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps/fcitx-ruhi.svg"
        if [ -f "$STAGE_DIR/icons/ruhi.png" ]; then
            install -Dm644 "$STAGE_DIR/icons/ruhi.png" "$DEB_STAGE/usr/share/icons/hicolor/128x128/apps/ruhi.png"
            install -Dm644 "$STAGE_DIR/icons/ruhi.png" "$DEB_STAGE/usr/share/icons/hicolor/128x128/apps/fcitx-ruhi.png"
        fi
        if [ -f "$STAGE_DIR/icons/ruhi_48.png" ]; then
            install -Dm644 "$STAGE_DIR/icons/ruhi_48.png" "$DEB_STAGE/usr/share/icons/hicolor/48x48/apps/ruhi.png"
        fi
        if [ -f "$STAGE_DIR/icons/ruhi-settings.svg" ]; then
            install -Dm644 "$STAGE_DIR/icons/ruhi-settings.svg" "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps/ruhi-settings.svg"
        fi
        if [ -f "$STAGE_DIR/icons/ruhi-settings.png" ]; then
            install -Dm644 "$STAGE_DIR/icons/ruhi-settings.png" "$DEB_STAGE/usr/share/icons/hicolor/128x128/apps/ruhi-settings.png"
        fi
        if [ -f "$STAGE_DIR/icons/ruhi-settings_48.png" ]; then
            install -Dm644 "$STAGE_DIR/icons/ruhi-settings_48.png" "$DEB_STAGE/usr/share/icons/hicolor/48x48/apps/ruhi-settings.png"
        fi
        cp -a "$STAGE_DIR/data/." "$DEB_STAGE/usr/share/ruhi/data/"
        copy_deb_docs "$DEB_STAGE/usr/share/doc/fcitx5-ruhi"

        rm -f "$FCITX_DEB_OUT" "${FCITX_DEB_OUT}.sha256"
        dpkg-deb -Zgzip --root-owner-group --build "$DEB_STAGE" "$FCITX_DEB_OUT"
        (cd "$DIST_DIR" && sha256sum "$FCITX_DEB_NAME" > "${FCITX_DEB_NAME}.sha256")
        echo "[OK] 已產出 Fcitx5 Debian 套件: $FCITX_DEB_OUT"
        echo "[OK] SHA256: $(cat "${FCITX_DEB_OUT}.sha256")"
    fi
else
    echo "[提示] 未偵測到 dpkg-deb，略過 .deb 套件封裝（已完成 .tar.gz 產出）。"
fi

echo "========================================================"
echo "  【封裝完成！】Linux 發布產物位於: $DIST_DIR"
echo "========================================================"
