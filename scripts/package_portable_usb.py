#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
如喜（RuhI）真・跨平台隨身可攜保管庫（RuhI_Portable_USB）封裝工具。
純 Python 標準函式庫實作，生成同時承載：
  - 單份跨平台共享官方詞庫＋清單 (`data/`，選配 `--with-glms` 納入 271 MB 共享雙向神經專家模型)
  - 統一跨平台個人記憶大腦槽 (`profile/`)
  - Linux (`bin/linux-x86_64/`) / Windows (`bin/windows-x64/`) / Android (`bin/android/`) 原生產物
  - 雙平台 Mount/Unmount/Recover 啟動器 (`launch_ruhi_linux.sh`, `launch_ruhi_windows.ps1`)
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Iterable, Optional

ROOT_DIR = Path(__file__).resolve().parent.parent
DATA_SRC_DIR = ROOT_DIR / "ruhi_lexicon" / "data"

GLM_BINARY_NAMES = (
    "rlnm_zh_tw.bin",
    "rlnm_zh_tw_r2l.bin",
    "bisem_zh_tw.glmb",
)

PROFILE_TRACKED_FILES = (
    "config.json",
    "settings_config.json",
    "user_dict.tsv",
    "user_cache_lm.tsv",
    "variant_prefs.json",
    "user_western_prefs.json",
    "user_sem_profile.rsem",
    "symbols_user.tsv",
    "templates_user.tsv",
    "transitions_user.tsv",
    "deleted_dict.tsv",
)

README_TEXT = """如喜（RuhI）真・跨平台隨身可攜包 (RuhI Portable / Roaming USB)
====================================================================

本隨身目錄將「官方共享詞庫＋GLMs（data/）」與「個人記憶大腦（profile/）」集中保存在同一載體中，
並提供零殘留的雙平台 Mount -> Active -> Unmount 啟動器。

1. Linux 隨身啟動（無需 sudo，不汙染宿主機 ~/.config / ~/.local/share）：
   ./launch_ruhi_linux.sh          # 互動式掛載，結束按 Enter 或 Ctrl+C 安全卸載並還原宿主機
   ./launch_ruhi_linux.sh stop     # 若以 --daemon 啟動，用此指令卸載還原
   ./launch_ruhi_linux.sh status   # 檢視隨身庫與目前掛載狀態

2. Windows 隨身啟動（掛載前自動快照宿主機登錄項，結束後完整還原）：
   powershell -ExecutionPolicy Bypass -File .\\launch_ruhi_windows.ps1 -Action Start
   powershell -ExecutionPolicy Bypass -File .\\launch_ruhi_windows.ps1 -Action Stop
   powershell -ExecutionPolicy Bypass -File .\\launch_ruhi_windows.ps1 -Action Status
   powershell -ExecutionPolicy Bypass -File .\\launch_ruhi_windows.ps1 -Action Recover

3. 跨平台個人記憶大腦同步（或搭配 Android OTG/雲端漫遊）：
   ruhi-settings --portable-export <本目錄路徑>
   ruhi-settings --portable-import <本目錄路徑>
   ruhi-settings --portable-status <本目錄路徑>
"""


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while True:
            chunk = f.read(65536)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def copy_if_exists(candidates: Iterable[Path], dst: Path, executable: bool = False) -> Optional[Path]:
    for cand in candidates:
        if cand.is_file():
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(cand, dst)
            if executable and os.name != "nt":
                dst.chmod(0o755)
            return cand
    return None


def list_official_data_files() -> list[Path]:
    """透過 git ls-files 取得受版控之乾淨官方詞庫檔案；無 git 時排除本地暫存與未追蹤模型備份。"""
    try:
        res = subprocess.run(
            ["git", "-C", str(ROOT_DIR), "ls-files", "-z", "ruhi_lexicon/data"],
            capture_output=True,
            check=True,
        )
        out: list[Path] = []
        for rel_b in res.stdout.split(b"\0"):
            if not rel_b:
                continue
            p = ROOT_DIR / rel_b.decode("utf-8")
            if p.is_file():
                out.append(p)
        if out:
            return out
    except Exception:
        pass

    skip_names = {"user_cache_lm.tsv", *GLM_BINARY_NAMES}
    out = []
    for p in sorted(DATA_SRC_DIR.iterdir()):
        if not p.is_file():
            continue
        if p.name in skip_names or p.name.endswith("_backup.bin"):
            continue
        out.append(p)
    return out


def copy_with_utf8_bom(src: Path, dst: Path) -> None:
    raw = src.read_bytes()
    if not raw.startswith(b"\xef\xbb\xbf"):
        raw = b"\xef\xbb\xbf" + raw
    dst.write_bytes(raw)


def write_portable_manifest(vault_root: Path) -> None:
    profile_dir = vault_root / "profile"
    records = []
    for name in PROFILE_TRACKED_FILES:
        p = profile_dir / name
        if p.is_file():
            records.append(
                {
                    "file_name": name,
                    "bytes": p.stat().st_size,
                    "sha256": sha256_file(p),
                }
            )
    now = dt.datetime.now(dt.timezone.utc).isoformat()
    manifest_path = vault_root / "ruhi_portable.json"
    created_at = now
    if manifest_path.is_file():
        try:
            old = json.loads(manifest_path.read_text(encoding="utf-8"))
            created_at = old.get("created_at") or now
        except Exception:
            pass
    manifest = {
        "schema_version": 1,
        "vault_name": vault_root.name or "RuhI_Portable_USB",
        "created_at": created_at,
        "updated_at": now,
        "last_synced_os": "windows" if os.name == "nt" else "linux",
        "profile_files": records,
    }
    manifest_path.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description="封裝如喜（RuhI）真・跨平台隨身可攜保管庫")
    parser.add_argument(
        "--out",
        default=str(ROOT_DIR / "dist" / "RuhI_Portable_USB"),
        help="輸出隨身保管庫目錄（預設 dist/RuhI_Portable_USB）",
    )
    parser.add_argument(
        "--with-glms",
        action="store_true",
        help="一併納入單份跨平台共享雙向神經專家 GLMs 模型檔（約 271 MB）",
    )
    parser.add_argument(
        "--seed-profile",
        action="store_true",
        help="若本機 ruhi-settings 可用，順手將本機個人記憶大腦匯入隨身 profile/",
    )
    parser.add_argument(
        "--all-apks",
        action="store_true",
        help="納入全部歷史 APK（預設僅複製最新一版已簽章 APK）",
    )
    args = parser.parse_args()

    vault_root = Path(args.out).resolve()
    profile_dir = vault_root / "profile"
    data_dir = vault_root / "data"
    linux_bin_dir = vault_root / "bin" / "linux-x86_64"
    win_bin_dir = vault_root / "bin" / "windows-x64"
    android_bin_dir = vault_root / "bin" / "android"

    for d in (profile_dir, data_dir, linux_bin_dir, win_bin_dir, android_bin_dir):
        d.mkdir(parents=True, exist_ok=True)

    # 1. 官方詞庫與清單
    data_count = 0
    for src in list_official_data_files():
        rel = src.relative_to(DATA_SRC_DIR)
        dst = data_dir / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)
        data_count += 1

    glm_count = 0
    if args.with_glms:
        for glm_name in GLM_BINARY_NAMES:
            src_glm = DATA_SRC_DIR / glm_name
            if not src_glm.is_file():
                alt = Path.home() / ".local" / "share" / "ruhi" / "data" / glm_name
                if alt.is_file():
                    src_glm = alt
            if src_glm.is_file():
                shutil.copy2(src_glm, data_dir / glm_name)
                glm_count += 1

    # 2. 收集各平台既有釋出二進位檔
    cargo_target = Path(os.environ.get("CARGO_TARGET_DIR", "")) if os.environ.get("CARGO_TARGET_DIR") else None
    linux_copied = []
    for name, exec_flag, cands in (
        (
            "ibus-engine-ruhi",
            True,
            [
                *([] if not cargo_target else [cargo_target / "release" / "ibus-engine-ruhi"]),
                ROOT_DIR / "ruhi-linux" / "ibus-rs" / "target" / "release" / "ibus-engine-ruhi",
                Path.home() / ".local" / "libexec" / "ibus-engine-ruhi",
            ],
        ),
        (
            "ruhi-settings",
            True,
            [
                *([] if not cargo_target else [cargo_target / "release" / "ruhi-settings"]),
                ROOT_DIR / "ruhi-settings" / "target" / "release" / "ruhi-settings",
                Path.home() / ".local" / "bin" / "ruhi-settings",
            ],
        ),
        (
            "ruhi_reranker",
            True,
            [
                *([] if not cargo_target else [cargo_target / "release" / "ruhi_reranker"]),
                ROOT_DIR / "ruhi-core" / "target" / "release" / "ruhi_reranker",
                Path.home() / ".local" / "bin" / "ruhi_reranker",
            ],
        ),
        (
            "libruhi_session.so",
            True,
            [
                *([] if not cargo_target else [cargo_target / "release" / "libruhi_session.so"]),
                ROOT_DIR / "ruhi-session" / "target" / "release" / "libruhi_session.so",
                Path.home() / ".local" / "lib" / "libruhi_session.so",
            ],
        ),
    ):
        if copy_if_exists(cands, linux_bin_dir / name, executable=exec_flag):
            linux_copied.append(name)

    win_copied = []
    for name in ("ruhi_tsf.dll", "ruhi.dll", "ruhi-settings.exe", "ruhi_reranker.exe"):
        cands = [
            ROOT_DIR / "dist" / name,
            ROOT_DIR / "target" / "x86_64-pc-windows-msvc" / "release" / name,
            ROOT_DIR / "target" / "release" / name,
        ]
        if copy_if_exists(cands, win_bin_dir / name, executable=False):
            win_copied.append(name)

    android_copied = []
    apk_dirs = [
        ROOT_DIR / "dist",
        ROOT_DIR / "ruhi-android" / "app" / "build" / "outputs" / "apk" / "release",
        ROOT_DIR / "ruhi-android" / "app" / "build" / "outputs" / "apk" / "debug",
    ]
    found_apks: list[Path] = []
    for adir in apk_dirs:
        if adir.is_dir():
            for apk in sorted(adir.glob("*.apk")):
                if "unsigned" in apk.name.lower() and not args.all_apks:
                    continue
                found_apks.append(apk)
    if found_apks:
        selected_apks = found_apks if args.all_apks else [max(found_apks, key=lambda p: p.stat().st_mtime)]
        for apk in selected_apks:
            dst_apk = android_bin_dir / apk.name
            if not dst_apk.exists():
                shutil.copy2(apk, dst_apk)
                android_copied.append(apk.name)

    # 3. 複製跨平台啟動器與說明書
    linux_launcher_dst = vault_root / "launch_ruhi_linux.sh"
    shutil.copy2(ROOT_DIR / "scripts" / "launch_ruhi_linux.sh", linux_launcher_dst)
    if os.name != "nt":
        linux_launcher_dst.chmod(0o755)

    copy_with_utf8_bom(
        ROOT_DIR / "scripts" / "launch_ruhi_windows.ps1",
        vault_root / "launch_ruhi_windows.ps1",
    )
    (vault_root / "README_PORTABLE.txt").write_text(README_TEXT, encoding="utf-8")

    # 4. 生成 / 更新清單與選配匯出本機個人記憶大腦
    settings_bin = (
        linux_bin_dir / "ruhi-settings"
        if (linux_bin_dir / "ruhi-settings").is_file()
        else win_bin_dir / "ruhi-settings.exe"
    )
    if args.seed_profile and settings_bin.is_file():
        subprocess.run([str(settings_bin), "--portable-export", str(vault_root)], check=True)
    elif settings_bin.is_file():
        subprocess.run([str(settings_bin), "--portable-init", str(vault_root)], check=True)
    else:
        write_portable_manifest(vault_root)

    print(
        json.dumps(
            {
                "vault_root": str(vault_root),
                "data_files": data_count,
                "glm_files": glm_count,
                "linux_bins": linux_copied,
                "windows_bins": win_copied,
                "android_apks": android_copied,
            },
            ensure_ascii=False,
            indent=2,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
