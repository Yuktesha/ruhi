#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# RuhI (如喜) 通用智慧型輸入法 - macOS Universal Binary (.app / .zip / .pkg) 建置與封裝腳本
set -euo pipefail

export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-12.0}"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

if [ "$(uname -s)" != "Darwin" ]; then
    echo "[錯誤] 此腳本僅支援於 macOS (Darwin) 環境執行。" >&2
    exit 1
fi

VERSION=""
ARCH="universal"
EXTRA_DATA_DIR=""
SKIP_TESTS=0

usage() {
    cat <<'EOF'
用法: scripts/build_macos.sh [選項]
  --version <ver>           指定發布版本號（預設自 ruhi-macos/Resources/Info.plist 讀取，若無則回退至 ruhi-core/Cargo.toml）
  --arch <universal|arm64|x86_64>
                            指定建置目標架構（預設: universal）
  --extra-data-dir <dir>    選配二進位模型目錄（如 ngram_zh_tw.bin、rlnm_zh_tw.bin、rlnm_zh_tw_r2l.bin、bisem_zh_tw.glmb）
  --skip-tests              略過 Cargo 單元測試與 Swift C-ABI 整合測試
  -h, --help                顯示此說明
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
        --arch)
            if [ "$#" -lt 2 ]; then
                echo "[錯誤] --arch 缺少參數值" >&2
                exit 1
            fi
            ARCH="$2"
            shift 2
            ;;
        --extra-data-dir)
            if [ "$#" -lt 2 ]; then
                echo "[錯誤] --extra-data-dir 缺少參數值" >&2
                exit 1
            fi
            EXTRA_DATA_DIR="$2"
            shift 2
            ;;
        --skip-tests)
            SKIP_TESTS=1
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

case "$ARCH" in
    universal|arm64|x86_64) ;;
    *)
        echo "[錯誤] 不支援的架構選項: ${ARCH}（僅允許 universal、arm64、x86_64）" >&2
        exit 1
        ;;
esac

if [ -n "$EXTRA_DATA_DIR" ] && [ ! -d "$EXTRA_DATA_DIR" ]; then
    echo "[錯誤] 找不到指定的 --extra-data-dir 目錄: $EXTRA_DATA_DIR" >&2
    exit 1
fi

if [ -z "$VERSION" ] && [ -f "$ROOT/ruhi-macos/Resources/Info.plist" ]; then
    if [ -x "/usr/libexec/PlistBuddy" ]; then
        VERSION="$("/usr/libexec/PlistBuddy" -c "Print :CFBundleShortVersionString" "$ROOT/ruhi-macos/Resources/Info.plist" 2>/dev/null || true)"
    elif command -v python3 >/dev/null 2>&1; then
        VERSION="$(python3 -c 'import plistlib, sys; print(plistlib.load(open(sys.argv[1], "rb")).get("CFBundleShortVersionString", ""))' "$ROOT/ruhi-macos/Resources/Info.plist" 2>/dev/null || true)"
    else
        VERSION="$(sed -n '/<key>CFBundleShortVersionString<\/key>/{n;s/.*<string>\([^<]*\)<\/string>.*/\1/p;q;}' "$ROOT/ruhi-macos/Resources/Info.plist" 2>/dev/null || true)"
    fi
fi
if [ -z "$VERSION" ]; then
    VERSION="$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([^"]+)".*/\1/p' "$ROOT/ruhi-core/Cargo.toml" | head -n1)"
fi
if [ -z "$VERSION" ]; then
    echo "[錯誤] 無法自 $ROOT/ruhi-macos/Resources/Info.plist 或 $ROOT/ruhi-core/Cargo.toml 解析版本號" >&2
    exit 1
fi

echo "========================================================"
echo "  正在建置 RuhI (如喜) macOS 輸入法套件 v${VERSION}"
echo "  目標架構: ${ARCH}"
echo "========================================================"

# 1. 檢查必要與選配建置工具
for cmd in cargo swiftc lipo codesign zip; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
        echo "[錯誤] 找不到必要建置工具: $cmd" >&2
        exit 1
    fi
done

HAS_PKGBUILD=0
if command -v pkgbuild >/dev/null 2>&1; then
    HAS_PKGBUILD=1
else
    echo "[警告] 未偵測到 pkgbuild，稍後將略過 .pkg 安裝檔封裝（仍會產出 .app 與 .zip）。"
fi

compute_sha256_file() {
    local target_file="$1"
    local out_file="$2"
    local dir_name
    local base_name
    dir_name="$(dirname "$target_file")"
    base_name="$(basename "$target_file")"
    if command -v shasum >/dev/null 2>&1; then
        (cd "$dir_name" && shasum -a 256 "$base_name" > "$(basename "$out_file")")
    elif command -v sha256sum >/dev/null 2>&1; then
        (cd "$dir_name" && sha256sum "$base_name" > "$(basename "$out_file")")
    else
        echo "[警告] 找不到 shasum 或 sha256sum，略過寫入 ${out_file}" >&2
    fi
}

session_target_dir() {
    local rust_target="$1"
    if [ -n "${CARGO_TARGET_DIR:-}" ]; then
        echo "$CARGO_TARGET_DIR/$rust_target/release"
    else
        echo "$ROOT/ruhi-session/target/$rust_target/release"
    fi
}

core_target_dir() {
    local rust_target="$1"
    if [ -n "${CARGO_TARGET_DIR:-}" ]; then
        echo "$CARGO_TARGET_DIR/$rust_target/release"
    else
        echo "$ROOT/ruhi-core/target/$rust_target/release"
    fi
}

DIST_DIR="$ROOT/dist"
APP_DIR="$DIST_DIR/RuhI.app"
WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/ruhi_macos_build_XXXXXX")"
cleanup() {
    rm -rf "$WORK_DIR"
}
trap cleanup EXIT

SDK_PATH=""
if command -v xcrun >/dev/null 2>&1; then
    SDK_PATH="$(xcrun --show-sdk-path 2>/dev/null || true)"
fi

BUILD_ARM64=0
BUILD_X86_64=0
ARCH_LABEL="$ARCH"
case "$ARCH" in
    universal)
        BUILD_ARM64=1
        BUILD_X86_64=1
        ;;
    arm64)
        BUILD_ARM64=1
        ;;
    x86_64)
        BUILD_X86_64=1
        ;;
esac

# 2. 編譯 Rust 靜態程式庫 (libruhi_session.a) 與神經重排序守護進程 (ruhi_reranker)
ARM64_SESSION_LIB=""
X86_64_SESSION_LIB=""
ARM64_RERANKER_BIN=""
X86_64_RERANKER_BIN=""

if [ "$BUILD_ARM64" -eq 1 ]; then
    echo "[*] 編譯 Rust 核心 (aarch64-apple-darwin)..."
    cargo build --release --target aarch64-apple-darwin --manifest-path "$ROOT/ruhi-session/Cargo.toml"
    cargo build --release --target aarch64-apple-darwin --manifest-path "$ROOT/ruhi-core/Cargo.toml" --bin ruhi_reranker
    ARM64_SESSION_LIB="$(session_target_dir aarch64-apple-darwin)/libruhi_session.a"
    ARM64_RERANKER_BIN="$(core_target_dir aarch64-apple-darwin)/ruhi_reranker"
fi

if [ "$BUILD_X86_64" -eq 1 ]; then
    echo "[*] 編譯 Rust 核心 (x86_64-apple-darwin)..."
    cargo build --release --target x86_64-apple-darwin --manifest-path "$ROOT/ruhi-session/Cargo.toml"
    cargo build --release --target x86_64-apple-darwin --manifest-path "$ROOT/ruhi-core/Cargo.toml" --bin ruhi_reranker
    X86_64_SESSION_LIB="$(session_target_dir x86_64-apple-darwin)/libruhi_session.a"
    X86_64_RERANKER_BIN="$(core_target_dir x86_64-apple-darwin)/ruhi_reranker"
fi

FINAL_RERANKER_BIN="$WORK_DIR/ruhi_reranker"
if [ "$ARCH" = "universal" ]; then
    echo "[*] 使用 lipo 合併 Universal Binary (libruhi_session.a 與 ruhi_reranker)..."
    lipo -create "$ARM64_SESSION_LIB" "$X86_64_SESSION_LIB" -output "$WORK_DIR/libruhi_session.a"
    lipo -create "$ARM64_RERANKER_BIN" "$X86_64_RERANKER_BIN" -output "$FINAL_RERANKER_BIN"
elif [ "$ARCH" = "arm64" ]; then
    cp -p "$ARM64_RERANKER_BIN" "$FINAL_RERANKER_BIN"
else
    cp -p "$X86_64_RERANKER_BIN" "$FINAL_RERANKER_BIN"
fi
chmod 0755 "$FINAL_RERANKER_BIN"

# 3. 建置主機架構 ruhi_lkbin／ruhi_lexbin，若缺少或過期則自正本 TSV 即時重建
echo "[*] 建置 ruhi_lkbin 與 ruhi_lexbin 並確認二進位索引狀態..."
cargo build --release --manifest-path "$ROOT/ruhi-core/Cargo.toml" --bin ruhi_lkbin --bin ruhi_lexbin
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

# 4. 執行自動化單元與 C-ABI 橋接整合測試
if [ "$SKIP_TESTS" -eq 0 ]; then
    echo "[*] 執行 ruhi-session 測試..."
    cargo test --release --manifest-path "$ROOT/ruhi-session/Cargo.toml"

    echo "[*] 執行 ruhi-core neural_reranker 測試..."
    cargo test --release --manifest-path "$ROOT/ruhi-core/Cargo.toml" --lib neural_reranker

    HOST_ARCH="$(uname -m)"
    case "$HOST_ARCH" in
        arm64)
            HOST_RUST_TARGET="aarch64-apple-darwin"
            HOST_SWIFT_TARGET="arm64-apple-macos12.0"
            ;;
        x86_64)
            HOST_RUST_TARGET="x86_64-apple-darwin"
            HOST_SWIFT_TARGET="x86_64-apple-macos12.0"
            ;;
        *)
            echo "[錯誤] 無法辨識的主機架構: $HOST_ARCH" >&2
            exit 1
            ;;
    esac

    HOST_SESSION_LIB="$(session_target_dir "$HOST_RUST_TARGET")/libruhi_session.a"
    if [ ! -f "$HOST_SESSION_LIB" ]; then
        echo "[*] 為主機架構 (${HOST_RUST_TARGET}) 編譯測試用 libruhi_session.a..."
        cargo build --release --target "$HOST_RUST_TARGET" --manifest-path "$ROOT/ruhi-session/Cargo.toml"
    fi

    TEST_BRIDGE_SRC="$ROOT/ruhi-macos/Tests/test_ruhi_macos_bridge.swift"
    if [ ! -f "$TEST_BRIDGE_SRC" ]; then
        echo "[錯誤] 找不到 Swift 橋接測試檔: $TEST_BRIDGE_SRC" >&2
        exit 1
    fi

    echo "[*] 編譯並執行 Swift C-ABI 橋接整合測試 (${HOST_SWIFT_TARGET})..."
    SWIFTC_SDK_ARGS=()
    if [ -n "$SDK_PATH" ]; then
        SWIFTC_SDK_ARGS=(-sdk "$SDK_PATH")
    fi

    TEST_BIN="$WORK_DIR/test_ruhi_macos_bridge"
    swiftc \
        -parse-as-library \
        -target "$HOST_SWIFT_TARGET" \
        "${SWIFTC_SDK_ARGS[@]}" \
        -import-objc-header "$ROOT/ruhi-session/include/ruhi_session.h" \
        "$ROOT/ruhi-session/include/RuhiSessionBridge.swift" \
        "$ROOT/ruhi-macos/Sources/RuhiMacConfig.swift" \
        "$ROOT/ruhi-macos/Sources/RuhiKeyMapper.swift" \
        "$TEST_BRIDGE_SRC" \
        "$HOST_SESSION_LIB" \
        -framework Foundation \
        -framework AppKit \
        -framework Carbon \
        -lc++ \
        -o "$TEST_BIN"

    RUHI_TEST_DATA_DIR="$ROOT/ruhi_lexicon/data" "$TEST_BIN"
else
    echo "[提示] 已指定 --skip-tests，略過自動化測試步驟。"
fi

# 5. 編譯 Swift 輸入法應用程式主體 (IMKInputController + SwiftUI 偏好設定)
# 注意：main.swift 為頂層程式進入點，嚴禁傳入 -parse-as-library。
if [ ! -d "$ROOT/ruhi-macos/Sources" ]; then
    echo "[錯誤] 找不到 ruhi-macos/Sources 目錄" >&2
    exit 1
fi

SWIFT_SOURCES=()
while IFS= read -r -d '' swift_file; do
    SWIFT_SOURCES+=("$swift_file")
done < <(find "$ROOT/ruhi-macos/Sources" -maxdepth 1 -type f -name '*.swift' -print0 | sort -z)

if [ "${#SWIFT_SOURCES[@]}" -eq 0 ]; then
    echo "[錯誤] ruhi-macos/Sources 中未找到任何 .swift 原始碼檔案" >&2
    exit 1
fi
SWIFT_SOURCES+=("$ROOT/ruhi-session/include/RuhiSessionBridge.swift")

SWIFTC_SDK_ARGS=()
if [ -n "$SDK_PATH" ]; then
    SWIFTC_SDK_ARGS=(-sdk "$SDK_PATH")
fi

compile_swift_arch() {
    local swift_target="$1"
    local session_lib="$2"
    local out_bin="$3"
    echo "[*] 編譯 Swift IMK 執行檔 (${swift_target})..."
    swiftc \
        -O \
        -target "$swift_target" \
        "${SWIFTC_SDK_ARGS[@]}" \
        -import-objc-header "$ROOT/ruhi-session/include/ruhi_session.h" \
        "${SWIFT_SOURCES[@]}" \
        "$session_lib" \
        -framework Cocoa \
        -framework InputMethodKit \
        -framework Carbon \
        -framework SwiftUI \
        -lc++ \
        -o "$out_bin"
}

FINAL_RUHI_BIN="$WORK_DIR/RuhI"
if [ "$ARCH" = "universal" ]; then
    compile_swift_arch "arm64-apple-macos12.0" "$ARM64_SESSION_LIB" "$WORK_DIR/RuhI-arm64"
    compile_swift_arch "x86_64-apple-macos12.0" "$X86_64_SESSION_LIB" "$WORK_DIR/RuhI-x86_64"
    echo "[*] 使用 lipo 合併 Universal Binary (RuhI)..."
    lipo -create "$WORK_DIR/RuhI-arm64" "$WORK_DIR/RuhI-x86_64" -output "$FINAL_RUHI_BIN"
elif [ "$ARCH" = "arm64" ]; then
    compile_swift_arch "arm64-apple-macos12.0" "$ARM64_SESSION_LIB" "$FINAL_RUHI_BIN"
else
    compile_swift_arch "x86_64-apple-macos12.0" "$X86_64_SESSION_LIB" "$FINAL_RUHI_BIN"
fi
chmod 0755 "$FINAL_RUHI_BIN"

# 6. 自 ruhi_icon_preview.png 產生 RuhI.icns（若失敗則非致命性略過）
ICNS_OUT="$WORK_DIR/RuhI.icns"
ICON_SRC="$ROOT/assets/ruhi_icon_preview.png"
if [ -f "$ICON_SRC" ] && command -v sips >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1; then
    echo "[*] 產生應用程式圖示 RuhI.icns..."
    ICONSET_DIR="$WORK_DIR/RuhI.iconset"
    mkdir -p "$ICONSET_DIR"
    if (
        sips -z 16 16     "$ICON_SRC" --out "$ICONSET_DIR/icon_16x16.png" >/dev/null &&
        sips -z 32 32     "$ICON_SRC" --out "$ICONSET_DIR/icon_16x16@2x.png" >/dev/null &&
        sips -z 32 32     "$ICON_SRC" --out "$ICONSET_DIR/icon_32x32.png" >/dev/null &&
        sips -z 64 64     "$ICON_SRC" --out "$ICONSET_DIR/icon_32x32@2x.png" >/dev/null &&
        sips -z 128 128   "$ICON_SRC" --out "$ICONSET_DIR/icon_128x128.png" >/dev/null &&
        sips -z 256 256   "$ICON_SRC" --out "$ICONSET_DIR/icon_128x128@2x.png" >/dev/null &&
        sips -z 256 256   "$ICON_SRC" --out "$ICONSET_DIR/icon_256x256.png" >/dev/null &&
        sips -z 512 512   "$ICON_SRC" --out "$ICONSET_DIR/icon_256x256@2x.png" >/dev/null &&
        sips -z 512 512   "$ICON_SRC" --out "$ICONSET_DIR/icon_512x512.png" >/dev/null &&
        sips -z 1024 1024 "$ICON_SRC" --out "$ICONSET_DIR/icon_512x512@2x.png" >/dev/null &&
        iconutil -c icns "$ICONSET_DIR" -o "$ICNS_OUT"
    ); then
        echo "[OK] 已成功產生 RuhI.icns"
    else
        echo "[警告] 產生 RuhI.icns 失敗，將略過內嵌圖示繼續封裝。" >&2
        rm -f "$ICNS_OUT"
    fi
else
    echo "[提示] 略過 RuhI.icns 產生（缺少來源 PNG 或 sips/iconutil 工具）。"
fi

# 7. 組裝 dist/RuhI.app
echo "[*] 組裝輸入法套件: $APP_DIR"
mkdir -p "$DIST_DIR"
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources/data"

INFO_PLIST_SRC=""
for cand in "$ROOT/ruhi-macos/Resources/Info.plist" "$ROOT/ruhi-macos/Info.plist"; do
    if [ -f "$cand" ]; then
        INFO_PLIST_SRC="$cand"
        break
    fi
done
if [ -z "$INFO_PLIST_SRC" ]; then
    echo "[錯誤] 找不到 ruhi-macos Info.plist 範本檔" >&2
    exit 1
fi

cp -p "$INFO_PLIST_SRC" "$APP_DIR/Contents/Info.plist"
PLIST_BUDDY=""
if [ -x "/usr/libexec/PlistBuddy" ]; then
    PLIST_BUDDY="/usr/libexec/PlistBuddy"
elif command -v PlistBuddy >/dev/null 2>&1; then
    PLIST_BUDDY="PlistBuddy"
fi

if [ -n "$PLIST_BUDDY" ]; then
    "$PLIST_BUDDY" -c "Set :CFBundleShortVersionString ${VERSION}" "$APP_DIR/Contents/Info.plist" 2>/dev/null || \
        "$PLIST_BUDDY" -c "Add :CFBundleShortVersionString string ${VERSION}" "$APP_DIR/Contents/Info.plist"
    "$PLIST_BUDDY" -c "Set :CFBundleVersion ${VERSION}" "$APP_DIR/Contents/Info.plist" 2>/dev/null || \
        "$PLIST_BUDDY" -c "Add :CFBundleVersion string ${VERSION}" "$APP_DIR/Contents/Info.plist"
else
    echo "[警告] 找不到 PlistBuddy，保留 Info.plist 預設版本號。" >&2
fi

cp -p "$FINAL_RUHI_BIN" "$APP_DIR/Contents/MacOS/RuhI"
cp -p "$FINAL_RERANKER_BIN" "$APP_DIR/Contents/MacOS/ruhi_reranker"
chmod 0755 "$APP_DIR/Contents/MacOS/RuhI" "$APP_DIR/Contents/MacOS/ruhi_reranker"

if [ -f "$ICNS_OUT" ]; then
    cp -p "$ICNS_OUT" "$APP_DIR/Contents/Resources/RuhI.icns"
    chmod 0644 "$APP_DIR/Contents/Resources/RuhI.icns"
fi

if [ -f "$ROOT/docs/USER_MANUAL.md" ]; then
    cp -p "$ROOT/docs/USER_MANUAL.md" "$APP_DIR/Contents/Resources/USER_MANUAL.md"
fi
for lic in LICENSE THIRD_PARTY_LICENSES.md; do
    if [ -f "$ROOT/$lic" ]; then
        cp -p "$ROOT/$lic" "$APP_DIR/Contents/Resources/$lic"
    fi
done

echo "[*] 同步乾淨官方詞庫資料 (Git 追蹤檔案 + 已驗證 .bin 模型)..."
if command -v git >/dev/null 2>&1 && git -C "$ROOT" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    while IFS= read -r -d '' rel; do
        src="$ROOT/$rel"
        if [ -f "$src" ]; then
            sub="${rel#ruhi_lexicon/data/}"
            dst="$APP_DIR/Contents/Resources/data/$sub"
            mkdir -p "$(dirname "$dst")"
            cp -p "$src" "$dst"
        fi
    done < <(git -C "$ROOT" ls-files -z ruhi_lexicon/data)
else
    echo "[警告] 非 Git 工作樹，改以目錄過濾模式複製 ruhi_lexicon/data..."
    cp -a "$ROOT/ruhi_lexicon/data/." "$APP_DIR/Contents/Resources/data/"
    find "$APP_DIR/Contents/Resources/data" -maxdepth 1 -type f \( -name "*.json" -o -name "*.txt" \) \
        ! -name "morpheme_ontology.json" ! -name "tailcat_official_feed.json" -delete
fi

for bin_name in lexicon_core.bin longkan.bin ngram_zh_tw.bin rlnm_zh_tw.bin rlnm_zh_tw_r2l.bin bisem_zh_tw.glmb; do
    src_bin=""
    if [ -n "$EXTRA_DATA_DIR" ] && [ -f "$EXTRA_DATA_DIR/$bin_name" ]; then
        src_bin="$EXTRA_DATA_DIR/$bin_name"
    elif [ -f "$ROOT/ruhi_lexicon/data/$bin_name" ]; then
        src_bin="$ROOT/ruhi_lexicon/data/$bin_name"
    fi

    if [ -n "$src_bin" ]; then
        cp -p "$src_bin" "$APP_DIR/Contents/Resources/data/$bin_name"
        if command -v shasum >/dev/null 2>&1; then
            digest="$(shasum -a 256 "$APP_DIR/Contents/Resources/data/$bin_name" | awk '{print $1}')"
        elif command -v sha256sum >/dev/null 2>&1; then
            digest="$(sha256sum "$APP_DIR/Contents/Resources/data/$bin_name" | awk '{print $1}')"
        else
            digest="unavailable"
        fi
        echo "  [資源驗證] $bin_name | SHA256=$digest"
    else
        echo "  [提示] 未找到選配模型 ${bin_name}，將不納入此次封裝。"
    fi
done

# 8. Ad-hoc 簽章與嚴格驗證
echo "[*] 執行 Ad-hoc 簽章與架構驗證..."
codesign --force --deep --sign - "$APP_DIR"
codesign --verify --deep --strict "$APP_DIR"
lipo -info "$APP_DIR/Contents/MacOS/RuhI"
lipo -info "$APP_DIR/Contents/MacOS/ruhi_reranker"

# 9. 封裝 .zip（含安裝／解除安裝腳本與說明文件）與 .pkg
PKG_BASE="RuhI_v${VERSION}_macOS_${ARCH_LABEL}"
ZIP_OUT="$DIST_DIR/${PKG_BASE}.zip"
PKG_OUT="$DIST_DIR/${PKG_BASE}.pkg"
ZIP_STAGE="$WORK_DIR/zip_stage"
mkdir -p "$ZIP_STAGE"

if command -v ditto >/dev/null 2>&1; then
    ditto "$APP_DIR" "$ZIP_STAGE/RuhI.app"
else
    cp -pR "$APP_DIR" "$ZIP_STAGE/RuhI.app"
fi

cat <<'EOF' > "$ZIP_STAGE/install_macos.command"
#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# RuhI (如喜) macOS 使用者層級一鍵安裝腳本
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SRC_APP="$SCRIPT_DIR/RuhI.app"
DEST_DIR="$HOME/Library/Input Methods"
DEST_APP="$DEST_DIR/RuhI.app"

if [ ! -d "$SRC_APP" ]; then
    echo "[錯誤] 找不到來源輸入法套件: $SRC_APP" >&2
    exit 1
fi

echo "[*] 正在安裝 RuhI.app 至 $DEST_DIR ..."
mkdir -p "$DEST_DIR"
pkill -x RuhI >/dev/null 2>&1 || true
pkill -x ruhi_reranker >/dev/null 2>&1 || true
rm -rf "$DEST_APP"

if command -v ditto >/dev/null 2>&1; then
    ditto "$SRC_APP" "$DEST_APP"
else
    cp -pR "$SRC_APP" "$DEST_APP"
fi

echo "[*] 正在移除 macOS Gatekeeper 隔離屬性 (com.apple.quarantine)..."
xattr -cr "$DEST_APP" || true

echo ""
echo "[OK] RuhI (如喜) 已安裝至: $DEST_APP"
echo "請依照下列步驟啟用輸入法："
echo "  1. 開啟「系統設定」➔「鍵盤」➔「輸入方式」旁的「編輯...」"
echo "  2. 點擊左下角「+」，選擇「繁體中文」➔「如喜（RuhI）」並按「加入」"
echo "  3. 若輸入法選單未立即出現「如喜（RuhI）」，請登出並重新登入 macOS"
EOF
chmod 0755 "$ZIP_STAGE/install_macos.command"

cat <<'EOF' > "$ZIP_STAGE/uninstall_macos.command"
#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# RuhI (如喜) macOS 使用者層級解除安裝腳本
set -euo pipefail

DEST_APP="$HOME/Library/Input Methods/RuhI.app"
USER_DATA_DIR="$HOME/Library/Application Support/RuhI"

echo "[*] 正在停止 RuhI 輸入法程序..."
pkill -x RuhI >/dev/null 2>&1 || true
pkill -x ruhi_reranker >/dev/null 2>&1 || true

if [ -d "$DEST_APP" ]; then
    rm -rf "$DEST_APP"
    echo "[OK] 已移除: $DEST_APP"
else
    echo "[提示] 未偵測到使用者層級套件: $DEST_APP"
fi

if [ -d "/Library/Input Methods/RuhI.app" ]; then
    echo "[提示] 偵測到系統層級安裝 (/Library/Input Methods/RuhI.app)，如需移除請手動執行："
    echo "       sudo rm -rf \"/Library/Input Methods/RuhI.app\""
fi

if [ -d "$USER_DATA_DIR" ]; then
    echo "[提示] 已保留個人詞庫與偏好設定於: $USER_DATA_DIR"
    echo "       若欲完全清除，請手動執行: rm -rf \"$USER_DATA_DIR\""
fi
EOF
chmod 0755 "$ZIP_STAGE/uninstall_macos.command"

cat <<EOF > "$ZIP_STAGE/README_macOS.txt"
RuhI (如喜) 通用智慧型輸入法 - macOS 版 (v${VERSION} / ${ARCH_LABEL})
====================================================================

一、快速安裝方式（無須系統管理員權限）
1. 在終端機執行或雙擊此目錄內的「install_macos.command」，
   腳本會自動將 RuhI.app 複製至 ~/Library/Input Methods/RuhI.app，
   並執行 xattr -cr 解除 Gatekeeper 隔離屬性。
2. 開啟「系統設定」➔「鍵盤」➔「輸入方式」旁的「編輯...」。
3. 點擊左下角「+」號，於「繁體中文」分類下加入「如喜（RuhI）」。
4. 若未即時顯示於頂部狀態列輸入法選單，請重新登入 macOS。

二、手動安裝指令參考
  mkdir -p ~/Library/Input\ Methods
  cp -R RuhI.app ~/Library/Input\ Methods/
  xattr -cr ~/Library/Input\ Methods/RuhI.app

三、選配統計／雙向神經語言模型掛載位置
若您另外下載了以下選配二進位模型：
  - ngram_zh_tw.bin
  - rlnm_zh_tw.bin
  - rlnm_zh_tw_r2l.bin
可放置於使用者專用資料目錄（升級版本時不會被覆蓋）：
  ~/Library/Application Support/RuhI/data/
或置於套件內部：
  ~/Library/Input Methods/RuhI.app/Contents/Resources/data/

四、解除安裝
執行「uninstall_macos.command」即可移除本機輸入法程式。
個人自建詞庫與設定位於 ~/Library/Application Support/RuhI/。
EOF

echo "[*] 建立發布壓縮檔: $ZIP_OUT"
rm -f "$ZIP_OUT" "${ZIP_OUT}.sha256"
(cd "$ZIP_STAGE" && zip -r -y "$ZIP_OUT" RuhI.app install_macos.command uninstall_macos.command README_macOS.txt >/dev/null)
compute_sha256_file "$ZIP_OUT" "${ZIP_OUT}.sha256"
echo "[OK] 已產出: $ZIP_OUT"
if [ -f "${ZIP_OUT}.sha256" ]; then
    echo "[OK] SHA256: $(cat "${ZIP_OUT}.sha256")"
fi

if [ "$HAS_PKGBUILD" -eq 1 ]; then
    echo "[*] 正在建立 macOS 安裝套件 (.pkg): $PKG_OUT"
    rm -f "$PKG_OUT" "${PKG_OUT}.sha256"
    pkgbuild \
        --component "$APP_DIR" \
        --install-location "/Library/Input Methods" \
        --identifier "org.ruhos.ruhi.inputmethod.RuhI" \
        --version "$VERSION" \
        "$PKG_OUT"
    compute_sha256_file "$PKG_OUT" "${PKG_OUT}.sha256"
    echo "[OK] 已產出: $PKG_OUT"
    if [ -f "${PKG_OUT}.sha256" ]; then
        echo "[OK] SHA256: $(cat "${PKG_OUT}.sha256")"
    fi
fi

echo "========================================================"
echo "  【封裝完成！】macOS 發布產物位於: $DIST_DIR"
echo "========================================================"
