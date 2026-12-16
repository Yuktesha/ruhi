#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
SRC_DIR="${REPO_ROOT}/../_lib_rs/src/platform"
DST_DIR="${REPO_ROOT}/ruhi-settings/atg_lib/src/platform"

if [ ! -d "${SRC_DIR}" ]; then
  echo "[錯誤] 找不到全域 _lib_rs platform 目錄：${SRC_DIR}" >&2
  exit 1
fi

if [ "${1:-}" = "--check" ]; then
  for f in mod.rs unix.rs windows.rs; do
    diff -u "${SRC_DIR}/${f}" "${DST_DIR}/${f}"
  done
  echo "SYNC_CHECK_OK: _lib_rs/src/platform == ruhi-settings/atg_lib/src/platform"
  exit 0
fi

mkdir -p "${DST_DIR}"
for f in mod.rs unix.rs windows.rs; do
  cp "${SRC_DIR}/${f}" "${DST_DIR}/${f}"
  diff -u "${SRC_DIR}/${f}" "${DST_DIR}/${f}" >/dev/null
done
echo "SYNC_OK: copied platform/{mod.rs,unix.rs,windows.rs} from _lib_rs to ruhi-settings/atg_lib"
