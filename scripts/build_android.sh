#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# RuhI (如喜) Android 外接鍵盤版一鍵編譯與部署腳本 (Linux / macOS)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

RELEASE_BUILD=0
INCLUDE_X86_64=0
INSTALL_APK=0
SKIP_RUST=0

usage() {
    cat <<'EOF'
用法: scripts/build_android.sh [選項]
  --release         建置 Release 版 APK（預設為 Debug 版）
  --include-x86_64  額外編譯 x86_64 ABI（供模擬器使用）
  --install         透過 adb install -r 安裝至已連線之 Android 裝置
  --skip-rust       略過 Rust / cargo-ndk 編譯步驟
  -h, --help        顯示此說明
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --release) RELEASE_BUILD=1; shift ;;
        --include-x86_64) INCLUDE_X86_64=1; shift ;;
        --install) INSTALL_APK=1; shift ;;
        --skip-rust) SKIP_RUST=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *)
            echo "[錯誤] 未知參數: $1" >&2
            usage >&2
            exit 1
            ;;
    esac
done

JNI_DIR="$REPO_ROOT/ruhi-android-jni"
ANDROID_DIR="$REPO_ROOT/ruhi-android"
SRC_DATA_DIR="$REPO_ROOT/ruhi_lexicon/data"
ASSETS_DATA_DIR="$ANDROID_DIR/app/src/main/assets/ruhi_data"
JNI_LIBS_DIR="$ANDROID_DIR/app/src/main/jniLibs"

# 1. 偵測 JDK 17、Android SDK 與 NDK
if [ -z "${JAVA_HOME:-}" ] || [ ! -x "$JAVA_HOME/bin/java" ]; then
    for cand in \
        "$HOME/.local/jdk-17" \
        "/usr/lib/jvm/java-17-openjdk-amd64" \
        "/usr/lib/jvm/temurin-17-jdk-amd64" \
        "/usr/lib/jvm/java-21-openjdk-amd64"; do
        if [ -x "$cand/bin/java" ]; then
            export JAVA_HOME="$cand"
            break
        fi
    done
fi
if [ -n "${JAVA_HOME:-}" ] && [ -d "$JAVA_HOME/bin" ]; then
    export PATH="$JAVA_HOME/bin:$PATH"
fi
if ! command -v java >/dev/null 2>&1; then
    echo "[錯誤] 找不到 Java (JDK 17+)。請先安裝 JDK 17 並設定 JAVA_HOME。" >&2
    exit 1
fi

SDK_DIR=""
for cand in "${ANDROID_HOME:-}" "${ANDROID_SDK_ROOT:-}" "$HOME/Android/Sdk" "/opt/android-sdk"; do
    if [ -n "$cand" ] && [ -d "$cand" ]; then
        SDK_DIR="$cand"
        break
    fi
done
if [ -z "$SDK_DIR" ]; then
    echo "[錯誤] 找不到 Android SDK！請設定 ANDROID_HOME 或安裝於 ~/Android/Sdk。" >&2
    exit 1
fi
export ANDROID_HOME="$SDK_DIR"
export ANDROID_SDK_ROOT="$SDK_DIR"

NDK_BASE="$SDK_DIR/ndk"
if [ ! -d "$NDK_BASE" ]; then
    echo "[錯誤] 找不到 Android NDK 目錄：$NDK_BASE" >&2
    exit 1
fi
NDK_DIR="$(find "$NDK_BASE" -mindepth 1 -maxdepth 1 -type d | sort -rV | head -n1)"
if [ -z "$NDK_DIR" ] || [ ! -d "$NDK_DIR" ]; then
    echo "[錯誤] 未在 $NDK_BASE 發現已安裝之 NDK 版本。" >&2
    exit 1
fi
export ANDROID_NDK_HOME="$NDK_DIR"

echo "[Java]        $(java -version 2>&1 | head -n1)"
echo "[Android SDK] $SDK_DIR"
echo "[Android NDK] $NDK_DIR"

# 確保 local.properties 指向本機 Android SDK
printf 'sdk.dir=%s\n' "$SDK_DIR" > "$ANDROID_DIR/local.properties"

# 2. 同步 RLNG0002 統計 N-gram 語言模型與唯讀 mmap 核心詞庫（含正本 TSV 回退；暫排除龍龕、倉頡、行列、四角、日韓）
CORE_TSV="$SRC_DATA_DIR/lexicon_core.tsv"
CORE_BIN="$SRC_DATA_DIR/lexicon_core.bin"
if [ -f "$CORE_TSV" ] && { [ ! -f "$CORE_BIN" ] || [ "$CORE_TSV" -nt "$CORE_BIN" ]; }; then
    echo "[Lexicon Bin] 正在由 lexicon_core.tsv 重建 lexicon_core.bin..."
    cargo run --release --manifest-path "$REPO_ROOT/ruhi-core/Cargo.toml" --bin ruhi_lexbin -- "$CORE_TSV" "$CORE_BIN"
fi

CURATED_FILES=(
    "lexicon_core.bin"
    "lexicon_english.tsv"
    "transitions_user.tsv"
    "patterns_user.jsonl"
    "feature_weights.tsv"
    "morpheme_ontology.json"
    "glm_manifest.json"
    "ngram_zh_tw.bin"
    "symbols.tsv"
    "symbol_tree.tsv"
    "templates.tsv"
    "packs/pack_western_sanskrit.tsv"
)

mkdir -p "$ASSETS_DATA_DIR/packs"
rm -f "$ASSETS_DATA_DIR/lexicon_core.tsv"
MANIFEST_LINES=""
for rel in "${CURATED_FILES[@]}"; do
    src="$SRC_DATA_DIR/$rel"
    if [ ! -f "$src" ]; then
        echo "[錯誤] 找不到必要資料檔：$src" >&2
        exit 1
    fi
    dst="$ASSETS_DATA_DIR/$rel"
    mkdir -p "$(dirname "$dst")"
    cp -f "$src" "$dst"
    h="$(sha256sum "$dst" | awk '{print toupper($1)}')"
    rel_win="${rel//\//\\}"
    if [ -z "$MANIFEST_LINES" ]; then
        MANIFEST_LINES="${rel_win}=${h}"
    else
        MANIFEST_LINES="${MANIFEST_LINES}"$'\n'"${rel_win}=${h}"
    fi
done

MANIFEST_HASH="$(printf '%s' "$MANIFEST_LINES" | sha256sum | awk '{print tolower($1)}')"
printf '%s\n' "$MANIFEST_HASH" > "$ASSETS_DATA_DIR/manifest_version.txt"
echo "[Assets] 已同步 ${#CURATED_FILES[@]} 份精選資料檔，版本雜湊：$MANIFEST_HASH"

# 3. 編譯原生 ARM64 (及可選 x86_64) libruhi_android_jni.so（含 16 KB 分頁對齊）
ABIS=("arm64-v8a")
if [ "$INCLUDE_X86_64" -eq 1 ]; then
    ABIS+=("x86_64")
fi

if [ "$SKIP_RUST" -eq 0 ]; then
    if ! command -v cargo-ndk >/dev/null 2>&1; then
        echo "[錯誤] 找不到 cargo-ndk，請先執行：cargo install cargo-ndk --locked" >&2
        exit 1
    fi
    mkdir -p "$JNI_LIBS_DIR"
    NDK_ARGS=()
    for abi in "${ABIS[@]}"; do
        NDK_ARGS+=("-t" "$abi")
    done
    NDK_ARGS+=("-P" "29" "-o" "$JNI_LIBS_DIR" "build" "--release" "--manifest-path" "$JNI_DIR/Cargo.toml")

    PAGE_FLAG="-C link-arg=-Wl,-z,max-page-size=16384"
    if [ -n "${RUSTFLAGS:-}" ]; then
        NEW_RUSTFLAGS="$RUSTFLAGS $PAGE_FLAG"
    else
        NEW_RUSTFLAGS="$PAGE_FLAG"
    fi

    echo "[Rust NDK] 開始編譯 (${ABIS[*]})..."
    (
        cd "$JNI_DIR"
        RUSTFLAGS="$NEW_RUSTFLAGS" cargo ndk "${NDK_ARGS[@]}"
    )
fi

# ruhi-core 與 ruhi-session 同時宣告 cdylib 產出之冗餘 .so 不需隨 APK 打包（已靜態連結至 libruhi_android_jni.so）
find "$JNI_LIBS_DIR" -type f \( -name "libruhi.so" -o -name "libruhi_session.so" \) -delete 2>/dev/null || true

for abi in "${ABIS[@]}"; do
    so_path="$JNI_LIBS_DIR/$abi/libruhi_android_jni.so"
    if [ -f "$so_path" ]; then
        mb="$(awk -v sz="$(stat -c%s "$so_path")" 'BEGIN { printf "%.2f", sz / 1048576 }')"
        echo "[Native SO] $abi -> $so_path (${mb} MB)"
    fi
done

# 4. 建置 Android APK
GRADLE_TASK="assembleDebug"
if [ "$RELEASE_BUILD" -eq 1 ]; then
    GRADLE_TASK="assembleRelease"
fi
ABI_PROP="-PruhiAbis=$(IFS=,; echo "${ABIS[*]}")"

chmod +x "$ANDROID_DIR/gradlew"
echo "[Gradle] 執行 $GRADLE_TASK ($ABI_PROP)..."
(
    cd "$ANDROID_DIR"
    ./gradlew "$GRADLE_TASK" "$ABI_PROP"
)

if [ "$RELEASE_BUILD" -eq 1 ]; then
    APK_PATH="$ANDROID_DIR/app/build/outputs/apk/release/app-release.apk"
    if [ ! -f "$APK_PATH" ] && [ -f "$ANDROID_DIR/app/build/outputs/apk/release/app-release-unsigned.apk" ]; then
        APK_PATH="$ANDROID_DIR/app/build/outputs/apk/release/app-release-unsigned.apk"
    fi
else
    APK_PATH="$ANDROID_DIR/app/build/outputs/apk/debug/app-debug.apk"
fi

if [ ! -f "$APK_PATH" ]; then
    echo "[錯誤] 找不到產出之 APK 檔案：$APK_PATH" >&2
    exit 1
fi

apk_mb="$(awk -v sz="$(stat -c%s "$APK_PATH")" 'BEGIN { printf "%.2f", sz / 1048576 }')"
echo "[APK 完成] $APK_PATH (${apk_mb} MB)"

# 5. 若指定 --install，透過 adb 覆蓋安裝至已連線 Android 裝置
if [ "$INSTALL_APK" -eq 1 ]; then
    ADB_BIN="$SDK_DIR/platform-tools/adb"
    if [ ! -x "$ADB_BIN" ]; then
        echo "[錯誤] 找不到 adb：$ADB_BIN" >&2
        exit 1
    fi
    echo "[ADB] 正在安裝 APK 至實機..."
    "$ADB_BIN" install -r "$APK_PATH"
    echo "[ADB] 安裝完成！"
fi
