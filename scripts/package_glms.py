# -*- coding: utf-8 -*-
"""
RuhI (如喜) 通用智慧型輸入法 - 雙專家 GLMs 獨立模型包封裝與清單產生器
=========================================================================
將跨平台共用之 3 個重排與語意模型權重檔 (~273 MB) 與主程式執行檔完全解耦：
  - rlnm_zh_tw.bin      (L2R 105M 專家重排模型)
  - rlnm_zh_tw_r2l.bin  (R2L 105M 雙向驗證模型)
  - bisem_zh_tw.glmb    (BiSem-70M 雙向語意知識模型)

用法：
  python3 scripts/package_glms.py --manifest-only
  python3 scripts/package_glms.py --version 1.0.0 --min-version 1.0.0
"""

import argparse
import hashlib
import json
import shutil
import sys
import zipfile
from pathlib import Path

if sys.platform == "win32":
    try:
        sys.stdout.reconfigure(encoding="utf-8")
        sys.stderr.reconfigure(encoding="utf-8")
    except Exception:
        pass

GLM_FILES = [
    "rlnm_zh_tw.bin",
    "rlnm_zh_tw_r2l.bin",
    "bisem_zh_tw.glmb",
]


def calculate_sha256(filepath: Path) -> str:
    h = hashlib.sha256()
    with open(filepath, "rb") as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest()


def build_manifest(data_dir: Path, version: str, min_version: str, repo: str) -> dict:
    clean_ver = version.strip().lstrip("vV")
    clean_min = min_version.strip().lstrip("vV")
    release_tag = f"glm-v{clean_ver}"
    pack_zip_filename = f"RuhI_GLMs_zh_tw_v{clean_ver}.zip"
    download_base_url = f"https://github.com/{repo.strip().strip('/')}/releases/download/{release_tag}"

    file_entries = []
    for name in GLM_FILES:
        src = data_dir / name
        if not src.is_file():
            raise FileNotFoundError(f"找不到必要 GLM 模型檔案: {src}")
        size = src.stat().st_size
        digest = calculate_sha256(src)
        file_entries.append(
            {
                "name": name,
                "size": size,
                "sha256": digest,
            }
        )

    return {
        "schema_version": 1,
        "glm_version": clean_ver,
        "min_glm_version": clean_min,
        "release_tag": release_tag,
        "pack_zip_filename": pack_zip_filename,
        "download_base_url": download_base_url,
        "files": file_entries,
    }


def main():
    parser = argparse.ArgumentParser(
        description="RuhI (如喜) - 雙專家 GLMs 獨立模型包封裝與清單產生器"
    )
    parser.add_argument("--version", default="1.0.0", help="GLM 模型包版本號（預設 1.0.0）")
    parser.add_argument(
        "--min-version",
        default=None,
        help="最低相容 GLM 版本號（預設與 --version 相同）",
    )
    parser.add_argument(
        "--repo",
        default="Yuktesha/ruhi",
        help="GitHub owner/repo（預設 Yuktesha/ruhi）",
    )
    parser.add_argument(
        "--manifest-only",
        action="store_true",
        help="僅更新 ruhi_lexicon/data/glm_manifest.json，不建立 dist/ 模型發布檔",
    )
    args = parser.parse_args()

    min_ver = args.min_version if args.min_version else args.version
    root = Path(__file__).resolve().parent.parent
    data_dir = root / "ruhi_lexicon" / "data"
    manifest_path = data_dir / "glm_manifest.json"

    manifest = build_manifest(data_dir, args.version, min_ver, args.repo)
    manifest_json = json.dumps(manifest, ensure_ascii=False, indent=2) + "\n"
    manifest_path.write_text(manifest_json, encoding="utf-8")

    total_mb = sum(f["size"] for f in manifest["files"]) / (1024 * 1024)
    print(f"[OK] 已更新 GLM 清單: {manifest_path} (v{manifest['glm_version']}, 共 {total_mb:.2f} MB)")
    for f in manifest["files"]:
        mb = f["size"] / (1024 * 1024)
        print(f"  - {f['name']}: {mb:.2f} MB | SHA256={f['sha256']}")

    if args.manifest_only:
        return

    stage_dir = root / "dist" / manifest["release_tag"]
    stage_dir.mkdir(parents=True, exist_ok=True)
    staged_manifest = stage_dir / "glm_manifest.json"
    staged_manifest.write_text(manifest_json, encoding="utf-8")

    for name in GLM_FILES:
        shutil.copy2(data_dir / name, stage_dir / name)

    zip_path = stage_dir / manifest["pack_zip_filename"]
    if zip_path.exists():
        zip_path.unlink()
    with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_STORED) as zf:
        zf.write(staged_manifest, "glm_manifest.json")
        for name in GLM_FILES:
            zf.write(stage_dir / name, name)

    sum_lines = []
    for p in sorted(stage_dir.iterdir()):
        if p.is_file() and p.name != "SHA256SUMS.txt":
            sum_lines.append(f"{calculate_sha256(p)}  {p.name}")
    (stage_dir / "SHA256SUMS.txt").write_text("\n".join(sum_lines) + "\n", encoding="utf-8")

    print(f"[OK] 已產出獨立 GLM 發布目錄: {stage_dir}")
    print(f"  請上傳目錄內全部檔案至 GitHub Release Tag: {manifest['release_tag']}")


if __name__ == "__main__":
    main()
