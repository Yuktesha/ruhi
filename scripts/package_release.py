# -*- coding: utf-8 -*-
"""
RuhI (如喜) 輸入法 - GitHub 發布版自動化封裝工具 (Release Packager)
================================================================
依據 TSF_WIN32_COMPATIBILITY_AND_INSTALLER_SPEC.md 規格：
1. 驗證 ruhi_tsf.dll 之 PE 導入表（嚴格排除 comctl32.dll 與 TaskDialogIndirect 靜態依賴）
2. 匯總最新編譯產物 (ruhi_tsf.dll, ruhi.dll, ruhi-settings.exe)
3. 封裝完整官方詞庫 (data/)、偏好設定中心、一鍵安裝/解除安裝腳本 (UTF-8 BOM)
4. 產生標準壓縮檔 RuhI_v<version>_Windows_x64.zip 與 SHA256 校驗碼
"""

import argparse
import re
import sys
import shutil
import hashlib
import subprocess
import zipfile
from pathlib import Path

if sys.platform == "win32":
    try:
        sys.stdout.reconfigure(encoding="utf-8")
        sys.stderr.reconfigure(encoding="utf-8")
    except Exception:
        pass


def calculate_sha256(filepath: Path) -> str:
    h = hashlib.sha256()
    with open(filepath, "rb") as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest()


def verify_pe_imports(dll_path: Path):
    print(f"[*] 正在執行 PE 導入表審計: {dll_path}...")
    try:
        import pefile
    except ImportError:
        print("[!] 尚未安裝 pefile 模組，嘗試安裝...")
        subprocess.check_call([sys.executable, "-m", "pip", "install", "pefile"])
        import pefile

    pe = pefile.PE(str(dll_path))
    imported_dlls = [
        entry.dll.decode("utf-8", "ignore").lower()
        for entry in getattr(pe, "DIRECTORY_ENTRY_IMPORT", [])
    ]

    # 規範 1：導入表中絕對不得包含 comctl32.dll
    if "comctl32.dll" in imported_dlls:
        raise RuntimeError(
            "【嚴重違規】PE 導入表包含 comctl32.dll 靜態依賴！會導致傳統 Win32 程式（如 conhost.exe、LibreOffice）載入失敗！"
        )

    # 規範 2：絕對不得靜態導入 TaskDialogIndirect
    imported_funcs = []
    for entry in getattr(pe, "DIRECTORY_ENTRY_IMPORT", []):
        for imp in entry.imports:
            if imp.name:
                imported_funcs.append(imp.name.decode("utf-8", "ignore"))

    if any("taskdialog" in f.lower() for f in imported_funcs):
        raise RuntimeError(
            "【嚴重違規】PE 導入表包含 TaskDialog 靜態進入點！必須於執行期動態獲取！"
        )

    print("  [OK] PE 導入表審計通過！零 comctl32.dll 靜態依賴，安全相容全 Windows 生態。")


def main():
    parser = argparse.ArgumentParser(
        description="RuhI (如喜) 輸入法 - GitHub 發布版自動化封裝工具"
    )
    parser.add_argument(
        "--version",
        default=None,
        help="指定發布顯示版本號（預設自 ruhi-core/Cargo.toml 讀取）",
    )
    parser.add_argument(
        "--with-glms",
        action="store_true",
        help="將約 271 MB 雙專家 GLMs 權重檔一併封入主包（預設採輕量分包模式，僅附 glm_manifest.json）",
    )
    args = parser.parse_args()

    root = Path(__file__).resolve().parent.parent
    iss_path = root / "installer" / "ruhi_setup.iss"
    iss_match = None
    if iss_path.is_file():
        iss_txt = iss_path.read_text(encoding="utf-8-sig")
        iss_match = re.search(r'(?m)^#define\s+MyAppVersion\s+"([^"]+)"', iss_txt)
    if iss_match:
        default_version = iss_match.group(1)
    else:
        cargo_txt = (root / "ruhi-core" / "Cargo.toml").read_text(encoding="utf-8")
        default_version = re.search(r'(?m)^version\s*=\s*"([^"]+)"', cargo_txt).group(1)
    version = args.version.strip() if args.version else default_version
    pkg_name = f"RuhI_v{version}_Windows_x64"
    dist_dir = root / "dist"
    release_dir = dist_dir / pkg_name

    print("========================================================")
    print(f"  正在打包 RuhI (如喜) 通用多語系智慧型輸入法 v{version}...")
    print("========================================================")

    # 1. 來源路徑檢查
    tsf_dll = root / "ruhi-tsf" / "target" / "release" / "ruhi_tsf.dll"
    core_dll = root / "ruhi-core" / "target" / "release" / "ruhi.dll"
    reranker_exe = root / "ruhi-core" / "target" / "release" / "ruhi_reranker.exe"
    settings_exe_candidates = [
        root / "ruhi-settings" / "target" / "release" / "ruhi-settings.exe",
        root / "ruhi-settings.exe",
    ]
    settings_exe = next((p for p in settings_exe_candidates if p.exists()), None)

    if not tsf_dll.exists():
        raise FileNotFoundError(
            f"找不到發布版 DLL: {tsf_dll}，請先執行 cargo build --release！"
        )
    if not core_dll.exists():
        raise FileNotFoundError(
            f"找不到發布版 DLL: {core_dll}，請先執行 cargo build --release！"
        )
    if not reranker_exe.exists():
        raise FileNotFoundError(
            f"找不到發布版重排器執行檔: {reranker_exe}，請先執行 cargo build --release --manifest-path ruhi-core\\Cargo.toml --bin ruhi_reranker！"
        )

    # 2. PE 導入表審核
    verify_pe_imports(tsf_dll)

    # 3. 準備發布暫存目錄
    if release_dir.exists():
        shutil.rmtree(release_dir)
    release_dir.mkdir(parents=True, exist_ok=True)

    # 複製核心二進位檔與圖示 (100% Pure Rust: ruhi_tsf.dll, ruhi.dll, ruhi_reranker.exe, ruhi-settings.exe)
    shutil.copy2(tsf_dll, release_dir / "ruhi_tsf.dll")
    shutil.copy2(core_dll, release_dir / "ruhi.dll")
    shutil.copy2(reranker_exe, release_dir / "ruhi_reranker.exe")
    if settings_exe:
        shutil.copy2(settings_exe, release_dir / "ruhi-settings.exe")
        shutil.copy2(settings_exe, root / "ruhi-settings.exe")

    ico_src = root / "assets" / "ruhi.ico"
    if ico_src.exists():
        shutil.copy2(ico_src, release_dir / "ruhi.ico")

    # 複製詞庫與語意轉移檔（僅限 Git 已追蹤之檔案，杜絕本機改字紀錄等私人執行期資料混入安裝包）
    release_data = release_dir / "data"
    release_data.mkdir(parents=True, exist_ok=True)
    tracked = subprocess.check_output(
        ["git", "ls-files", "ruhi_lexicon/data"], cwd=root, text=True, encoding="utf-8"
    ).splitlines()
    for rel in tracked:
        if rel.startswith("ruhi_lexicon/data/tailcat_snapshots/"):
            continue
        src_item = root / rel
        if src_item.is_file():
            dst_item = release_data / Path(rel).relative_to("ruhi_lexicon/data")
            dst_item.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src_item, dst_item)

    # 確保核心詞庫二進位 mmap 索引 (lexicon_core.bin) 由正本 lexicon_core.tsv 即時重建並封裝進發布包
    core_tsv = root / "ruhi_lexicon" / "data" / "lexicon_core.tsv"
    core_bin = root / "ruhi_lexicon" / "data" / "lexicon_core.bin"
    if core_tsv.is_file():
        shutil.copy2(core_tsv, release_data / "lexicon_core.tsv")
        subprocess.run(
            [
                "cargo",
                "run",
                "--release",
                "--manifest-path",
                str(root / "ruhi-core" / "Cargo.toml"),
                "--bin",
                "ruhi_lexbin",
                "--",
                str(core_tsv),
                str(core_bin),
            ],
            cwd=root,
            check=True,
        )
    if core_bin.is_file():
        shutil.copy2(core_bin, release_data / "lexicon_core.bin")

    # 確保龍龕形音 4 碼完整碼表 (longkan.tsv) 封裝進發布包，並一律於打包前由正本 longkan.tsv 即時重建最新指紋之 longkan.bin
    lk_tsv = root / "ruhi_lexicon" / "data" / "longkan.tsv"
    lk_bin = root / "ruhi_lexicon" / "data" / "longkan.bin"
    if lk_tsv.is_file():
        shutil.copy2(lk_tsv, release_data / "longkan.tsv")
        subprocess.run(
            [
                "cargo",
                "run",
                "--release",
                "--manifest-path",
                str(root / "ruhi-core" / "Cargo.toml"),
                "--bin",
                "ruhi_lkbin",
                "--",
                str(lk_tsv),
                str(lk_bin),
            ],
            cwd=root,
            check=True,
        )
    if lk_bin.is_file():
        shutil.copy2(lk_bin, release_data / "longkan.bin")

    ng_bin = root / "ruhi_lexicon" / "data" / "ngram_zh_tw.bin"
    if not ng_bin.is_file():
        raise FileNotFoundError(
            f"錯誤：缺少必要語言模型二進位檔 {ng_bin}，無法封裝完整發布包。"
        )
    shutil.copy2(ng_bin, release_data / "ngram_zh_tw.bin")

    glm_manifest = root / "ruhi_lexicon" / "data" / "glm_manifest.json"
    if glm_manifest.is_file():
        shutil.copy2(glm_manifest, release_data / "glm_manifest.json")

    verify_bins = [
        ("lexicon_core.bin", release_data / "lexicon_core.bin"),
        ("longkan.bin", release_data / "longkan.bin"),
        ("ngram_zh_tw.bin", release_data / "ngram_zh_tw.bin"),
    ]
    if args.with_glms:
        rlnm_bin = root / "ruhi_lexicon" / "data" / "rlnm_zh_tw.bin"
        rlnm_r2l_bin = root / "ruhi_lexicon" / "data" / "rlnm_zh_tw_r2l.bin"
        bisem_glmb = root / "ruhi_lexicon" / "data" / "bisem_zh_tw.glmb"
        for req_p in (rlnm_bin, rlnm_r2l_bin, bisem_glmb):
            if not req_p.is_file():
                raise FileNotFoundError(f"錯誤：--with-glms 模式缺少模型檔案 {req_p}")
        shutil.copy2(rlnm_bin, release_data / "rlnm_zh_tw.bin")
        shutil.copy2(rlnm_r2l_bin, release_data / "rlnm_zh_tw_r2l.bin")
        shutil.copy2(bisem_glmb, release_data / "bisem_zh_tw.glmb")
        verify_bins.extend([
            ("rlnm_zh_tw.bin", release_data / "rlnm_zh_tw.bin"),
            ("rlnm_zh_tw_r2l.bin", release_data / "rlnm_zh_tw_r2l.bin"),
            ("bisem_zh_tw.glmb", release_data / "bisem_zh_tw.glmb"),
        ])
    else:
        print(
            "    [輕量分包模式] 已略過 ~271 MB GLMs 權重檔（隨附 glm_manifest.json，"
            "安裝或開啟設定中心時依本機版本按需詢問下載）"
        )

    for bin_label, bin_path in verify_bins:
        if bin_path.is_file():
            mb = bin_path.stat().st_size / (1024 * 1024)
            digest = calculate_sha256(bin_path)
            print(f"    [資源驗證] {bin_label}: {mb:.2f} MB | SHA256={digest}")

    # 複製設定範本並於 Portable 包同步具象化乾淨初始設定（確保雙模組解壓即同源讀寫）
    for example_name, live_name in [
        ("settings_config.example.json", "settings_config.json"),
        ("config.example.json", "config.json"),
    ]:
        for cand in [root / "installer" / example_name, root / example_name]:
            if cand.exists():
                shutil.copy2(cand, release_dir / example_name)
                shutil.copy2(cand, release_dir / live_name)
                break

    # 建立乾淨的使用者自建詞庫與情境快取語言模型初始檔頭（不散布開發者個人學習紀錄）
    (release_dir / "user_dict.tsv").write_text(
        "# RuhI (如喜) 使用者自建詞庫 (word\\tbopomofo\\tweight\\tcontext)\n",
        encoding="utf-8",
    )
    (release_dir / "user_cache_lm.tsv").write_text(
        "# ruhi user_cache_lm v1\n# kind\tleft\tword\tright\tstrength\tlast_ts\thits\n",
        encoding="utf-8",
    )
    (release_dir / "variant_prefs.json").write_text(
        '{"enabled": true, "preset": "general", "pairs": {}, "surname_or_name_overrides": {}}\n',
        encoding="utf-8",
    )
    (release_dir / "user_western_prefs.json").write_text(
        '{"version": 1, "entries": {}}\n',
        encoding="utf-8",
    )

    # 複製安裝與啟動腳本，並強制查核 Windows PowerShell 5.1 所需之 UTF-8 BOM 編碼
    for script_name in [
        "一鍵安裝.ps1",
        "一鍵解除安裝.ps1",
        "run_settings.ps1",
        "run_reranker.ps1",
        "hot_reload.ps1",
    ]:
        src_s = root / "scripts" / script_name
        if src_s.exists():
            raw_head = src_s.read_bytes()[:3]
            if raw_head != b"\xef\xbb\xbf":
                raise ValueError(
                    f"錯誤：PowerShell 腳本 {src_s} 缺少 UTF-8 BOM (EF BB BF)，違反 PS 5.1 相容規範！"
                )
            shutil.copy2(src_s, release_dir / script_name)

    # 複製文件（與 installer/ruhi_setup.iss 之使用者文件清單一致）
    for doc in ["LICENSE", "THIRD_PARTY_LICENSES.md", "README.md", "CHANGELOG.md"]:
        if (root / doc).exists():
            shutil.copy2(root / doc, release_dir / doc)

    docs_dir = release_dir / "docs"
    docs_dir.mkdir(parents=True, exist_ok=True)
    for doc_name in [
        "TSF_WIN32_COMPATIBILITY_AND_INSTALLER_SPEC.md",
        "RUHI_LINGUISTIC_ARCHITECTURE_AND_AI_TUNING_SPEC.md",
        "RUHI_LONGKAN_TECHNICAL_DISCLOSURE.md",
        "RUHI_MULTILINGUAL_EXPANSION_GUIDE.md",
        "RUHI_MULTILINGUAL_EXPANSION_GUIDE_EN.md",
        "RUHI_WESTERN_INPUT_AND_MIXED_TYPING_BLUEPRINT.md",
        "RUHI_KOREAN_RR_HANDOVER.md",
        "RUHI_FOUR_CORNER_NUMPAD_SPEC.md",
        "RUHI_V1_NEURAL_RERANKER_SPEC.md",
        "RUHI_V1_BENCHMARK_REPORT.md",
        "USER_MANUAL.md",
        "ruhi_interactive_workbench.html",
    ]:
        src_doc = root / "docs" / doc_name
        if src_doc.exists():
            shutil.copy2(src_doc, docs_dir / doc_name)

    # 防外流最終檢查：暫存目錄內任何文字檔不得含已封存之舊版 Apps Script ID
    archived_id = (
        "AKfycbx6nCVXW4yP0"
        + "VDRLrAbYCf5fqRkxCcqSACdJuKrC-Vpc4S52oL1owLlGJeWX11Q7PU_"
    )
    for p in release_dir.rglob("*"):
        if p.is_file() and p.suffix.lower() in {
            ".json",
            ".jsonl",
            ".tsv",
            ".txt",
            ".md",
            ".ps1",
        }:
            if archived_id in p.read_text(encoding="utf-8", errors="ignore"):
                raise RuntimeError(
                    f"安裝包暫存檔含已封存之舊版 Webhook ID，已中止打包: {p}"
                )

    print(f"[*] 已完成檔案封裝至暫存目錄: {release_dir}")

    # 4. 建立 ZIP 封裝檔
    zip_path = dist_dir / f"{pkg_name}.zip"
    if zip_path.exists():
        zip_path.unlink()

    print(f"[*] 正在建立發布壓縮檔: {zip_path}...")
    with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED) as zf:
        for file_path in release_dir.rglob("*"):
            if file_path.is_file():
                arcname = file_path.relative_to(dist_dir)
                zf.write(file_path, arcname)

    # 5. 計算 SHA256 校驗碼
    sha256_val = calculate_sha256(zip_path)
    sha256_file = dist_dir / f"{pkg_name}.zip.sha256"
    with open(sha256_file, "w", encoding="utf-8") as f:
        f.write(f"{sha256_val} *{zip_path.name}\n")

    zip_size_mb = zip_path.stat().st_size / (1024 * 1024)
    print("========================================================")
    print("  【打包成功！】發布包與校驗檔已產出：")
    print(f"  壓縮檔案: {zip_path} ({zip_size_mb:.2f} MB)")
    print(f"  SHA256:   {sha256_val}")
    print(f"  校驗檔案: {sha256_file}")
    print("========================================================")


if __name__ == "__main__":
    main()
