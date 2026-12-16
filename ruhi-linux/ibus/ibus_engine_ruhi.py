#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""RuhI (如喜) IBus Input Method Engine for Linux (GNOME Wayland / X11).

Bridges IBus directly to RuhI's pure-Rust `libruhi_session.so` C-ABI and
renders RuhI's signature three-layer Floating Input Desk (如喜三層懸浮輸入座):
  Row 1 (Top):    Composition Zone (大字組字區)
  Row 2 (Middle): Candidate Bar    (候選選字列)
  Row 3 (Bottom): Status Bar       (極簡底部狀態列，可拖曳移動)
Plus a 1.2s floating mini capsule toast when toggling modes with an empty buffer.
"""

from __future__ import annotations

import ctypes
import json
import logging
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any, Callable, Optional

# Use XWayland override-redirect popup so the floating Input Desk never steals
# keyboard focus and can be positioned precisely on GNOME Wayland & X11.
if "--test" not in sys.argv and "--no-gui" not in sys.argv:
    os.environ.setdefault("DISPLAY", ":0")
    os.environ["GDK_BACKEND"] = "x11"

import gi

gi.require_version("IBus", "1.0")
from gi.repository import GLib, GObject, IBus  # noqa: E402

GTK_AVAILABLE = False
try:
    if "--test" not in sys.argv and "--no-gui" not in sys.argv:
        gi.require_version("Gtk", "3.0")
        gi.require_version("Gdk", "3.0")
        from gi.repository import Gdk, Gtk, Pango  # noqa: E402

        ok, _ = Gtk.init_check([])
        GTK_AVAILABLE = bool(ok)
except Exception:
    GTK_AVAILABLE = False

LOG_PATH = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "ruhi-ibus.log"
LOG_PATH.parent.mkdir(parents=True, exist_ok=True)
logging.basicConfig(
    filename=str(LOG_PATH),
    level=logging.INFO,
    format="%(asctime)s [%(levelname)s] %(message)s",
)
log = logging.getLogger("ibus-ruhi")


def _resolve_lib_path() -> str:
    candidates = [
        os.environ.get("RUHI_SESSION_LIB", ""),
        str(Path.home() / ".local" / "lib" / "libruhi_session.so"),
        "/usr/lib/x86_64-linux-gnu/libruhi_session.so",
        "/usr/lib/aarch64-linux-gnu/libruhi_session.so",
        "/usr/local/lib/libruhi_session.so",
        "/usr/lib/libruhi_session.so",
        str(Path(__file__).resolve().parents[2] / "ruhi-session" / "target" / "release" / "libruhi_session.so"),
    ]
    for p in candidates:
        if p and Path(p).is_file():
            return p
    return "libruhi_session.so"


def _resolve_data_dir() -> str:
    env_dir = os.environ.get("RUHI_DATA_DIR", "").strip()
    if env_dir and (Path(env_dir) / "lexicon_core.tsv").is_file():
        return env_dir

    xdg_data = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local" / "share"))
    candidates = [
        xdg_data / "ruhi" / "data",
        Path("/usr/share/ruhi/data"),
        Path(__file__).resolve().parents[2] / "ruhi_lexicon" / "data",
    ]
    for d in candidates:
        if (d / "lexicon_core.tsv").is_file():
            return str(d)
    return str(candidates[0])


def _resolve_user_data_dir() -> str:
    xdg_data = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local" / "share"))
    user_dir = xdg_data / "ruhi"
    user_dir.mkdir(parents=True, exist_ok=True)
    return str(user_dir)


def _load_user_config_dict(data_dir: str, user_data_dir: str) -> dict[str, Any]:
    cfg: dict[str, Any] = {}
    xdg_cfg = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    cfg_path = xdg_cfg / "ruhi" / "config.json"
    if cfg_path.is_file():
        try:
            loaded = json.loads(cfg_path.read_text(encoding="utf-8"))
            if isinstance(loaded, dict):
                cfg = loaded
        except Exception as exc:
            log.warning("Failed to parse %s: %s", cfg_path, exc)

    if not cfg.get("user_data_dir"):
        cfg["user_data_dir"] = user_data_dir

    if not cfg.get("initial_keyboard_mode"):
        km = cfg.get("keyboard_mode")
        if isinstance(km, str) and km.strip():
            cfg["initial_keyboard_mode"] = km.strip()

    if not cfg.get("enabled_keyboard_modes"):
        cfg["enabled_keyboard_modes"] = ["auto", "english", "hsu"]

    if "mount_extensions" not in cfg:
        cfg["mount_extensions"] = True

    cfg["mode_switch_key"] = normalize_mode_switch_key(cfg.get("mode_switch_key"))
    cfg["desk_drag_behavior"] = normalize_desk_drag_behavior(cfg.get("desk_drag_behavior"))
    if not str(cfg.get("backspace_mode") or "").strip():
        cfg["backspace_mode"] = "three_tier"

    reranker_bin: Optional[Path] = None
    for cand in (
        Path.home() / ".local" / "bin" / "ruhi_reranker",
        Path("/usr/local/bin/ruhi_reranker"),
        Path("/usr/bin/ruhi_reranker"),
    ):
        if cand.is_file() and os.access(cand, os.X_OK):
            reranker_bin = cand
            break
    if reranker_bin is None:
        which_rr = shutil.which("ruhi_reranker")
        if which_rr:
            reranker_bin = Path(which_rr)
    model_bin = Path(data_dir) / "rlnm_zh_tw.bin"
    if not cfg.get("neural_reranker_exe_path") and reranker_bin is not None:
        cfg["neural_reranker_exe_path"] = str(reranker_bin)
    if not cfg.get("neural_reranker_model_path") and model_bin.is_file():
        cfg["neural_reranker_model_path"] = str(model_bin)
    if "enable_neural_reranker" not in cfg:
        cfg["enable_neural_reranker"] = reranker_bin is not None and model_bin.is_file()

    return cfg


def _detect_dark_theme(theme_pref: str) -> bool:
    pref = (theme_pref or "system").strip().lower()
    if pref == "dark":
        return True
    if pref == "light":
        return False
    try:
        out = subprocess.check_output(
            ["gsettings", "get", "org.gnome.desktop.interface", "color-scheme"],
            stderr=subprocess.DEVNULL,
            timeout=1.0,
        ).decode("utf-8", errors="ignore").lower()
        return "dark" in out
    except Exception:
        return True


LONG_SHIFT_HOLD_SEC = 0.35


def normalize_mode_switch_key(raw: Any) -> str:
    val = str(raw or "").strip().lower()
    if val in ("capslock", "caps", "caps_lock"):
        return "capslock"
    if val in ("shift", "shift_tap", "single_shift"):
        return "shift"
    return "capslock_and_long_shift"


def evaluate_shift_release(mode_switch_key: str, held_sec: float, tainted: bool) -> bool:
    if tainted:
        return False
    mode = normalize_mode_switch_key(mode_switch_key)
    if mode == "shift":
        return True
    if mode == "capslock_and_long_shift":
        return held_sec >= LONG_SHIFT_HOLD_SEC
    return False


_DESK_UI_LIB: Optional[ctypes.CDLL] = None


def _get_desk_ui_lib() -> Optional[ctypes.CDLL]:
    global _DESK_UI_LIB
    if _DESK_UI_LIB is not None:
        return _DESK_UI_LIB
    lib: Optional[ctypes.CDLL] = None
    if _SHARED_BRIDGE is not None:
        lib = _SHARED_BRIDGE.lib
    else:
        try:
            lib = ctypes.CDLL(_resolve_lib_path())
        except Exception as exc:
            log.warning("Failed to load libruhi_session for desk_ui helpers: %s", exc)
            return None
    required = (
        "ruhi_session_free_string",
        "ruhi_desk_theme_json",
        "ruhi_desk_auto_defaults_json",
        "ruhi_desk_resolve_position_json",
        "ruhi_desk_evaluate_drag_release_json",
    )
    if not all(hasattr(lib, name) for name in required):
        return None
    lib.ruhi_session_free_string.argtypes = [ctypes.c_void_p]
    lib.ruhi_session_free_string.restype = None
    lib.ruhi_desk_theme_json.argtypes = [ctypes.c_int32, ctypes.c_int32]
    lib.ruhi_desk_theme_json.restype = ctypes.c_void_p
    lib.ruhi_desk_auto_defaults_json.argtypes = [ctypes.c_int32, ctypes.c_int32]
    lib.ruhi_desk_auto_defaults_json.restype = ctypes.c_void_p
    lib.ruhi_desk_resolve_position_json.argtypes = [ctypes.c_char_p]
    lib.ruhi_desk_resolve_position_json.restype = ctypes.c_void_p
    lib.ruhi_desk_evaluate_drag_release_json.argtypes = [ctypes.c_char_p]
    lib.ruhi_desk_evaluate_drag_release_json.restype = ctypes.c_void_p
    _DESK_UI_LIB = lib
    return lib


def _call_desk_ui_json(fn_name: str, *args: Any) -> Optional[dict[str, Any]]:
    lib = _get_desk_ui_lib()
    if lib is None:
        return None
    ptr = getattr(lib, fn_name)(*args)
    if not ptr:
        return None
    try:
        raw = ctypes.cast(ptr, ctypes.c_char_p).value
        if not raw:
            return None
        parsed = json.loads(raw.decode("utf-8"))
        return parsed if isinstance(parsed, dict) else None
    except Exception as exc:
        log.warning("Failed to decode %s JSON: %s", fn_name, exc)
        return None
    finally:
        lib.ruhi_session_free_string(ptr)


def get_desk_theme_css(is_dark: bool, desk_opacity: int) -> dict[str, Any]:
    """Fetch unified CSS theme tokens from `ruhi::desk_ui` via `libruhi_session.so`."""
    bundle = _call_desk_ui_json(
        "ruhi_desk_theme_json", 1 if is_dark else 0, int(desk_opacity)
    )
    if isinstance(bundle, dict) and isinstance(bundle.get("css"), dict):
        return bundle["css"]
    alpha = max(20, min(100, int(desk_opacity))) / 100.0
    if is_dark:
        return {
            "bg": f"rgba(18, 20, 26, {alpha:.2f})",
            "fg": "#F6F3EC",
            "border": "#A38552",
            "badge_bg": "rgba(210, 174, 109, 0.22)",
            "badge_fg": "#E6C98F",
            "meta_fg": "#A8A094",
            "sep_bg": "#554A37",
            "sep_subtle": "rgba(163, 133, 82, 0.22)",
            "cand_active_bg": "rgba(210, 174, 109, 0.30)",
            "cand_active_fg": "#FFFFFF",
            "cand_fg": "#EAE6DC",
            "caret": "#D2AE6D",
            "ovr_fg": "#FFD3AE",
            "corner_radius_px": 16,
            "border_width_px": 1.5,
        }
    return {
        "bg": f"rgba(250, 248, 243, {alpha:.2f})",
        "fg": "#1D1B18",
        "border": "#B0863E",
        "badge_bg": "rgba(148, 107, 38, 0.28)",
        "badge_fg": "#6D4F16",
        "meta_fg": "#7B726A",
        "sep_bg": "#E0D0B4",
        "sep_subtle": "rgba(176, 134, 62, 0.25)",
        "cand_active_bg": "rgba(148, 107, 38, 0.40)",
        "cand_active_fg": "#111111",
        "cand_fg": "#2A2620",
        "caret": "#946B26",
        "ovr_fg": "#8A3300",
        "corner_radius_px": 16,
        "border_width_px": 1.5,
    }


def compute_auto_desk_defaults(mon_w: int, mon_h: int) -> tuple[int, int, int]:
    """Compute comfortable (font_size, candidate_font_size, max_composition_chars)
    from GTK logical monitor geometry (gw, gh), backed by `ruhi::desk_ui`.
    """
    data = _call_desk_ui_json("ruhi_desk_auto_defaults_json", int(mon_w), int(mon_h))
    if data is not None:
        return (
            int(data["font_size"]),
            int(data["candidate_font_size"]),
            int(data["max_composition_chars"]),
        )
    h = max(600, int(mon_h))
    w = max(800, int(mon_w))
    font_size = max(22, min(50, int(round(h * 0.024))))
    cand_size = max(16, min(32, int(round(font_size * 0.72))))
    max_chars = 18 if w <= 1366 else (22 if w <= 1920 else 25)
    return (font_size, cand_size, max_chars)


def compute_effective_max_comp_chars(mon_w: int, font_size: int, max_comp_chars: int) -> int:
    """Cap per-line char count against full monitor width (popup shifts left near the right edge)."""
    avail_px = max(320, int(mon_w) - 96)
    usable_px = max(240, avail_px - 60)
    fit_chars = int(usable_px / max(1.0, float(font_size) * 1.02))
    return max(4, min(int(max_comp_chars), fit_chars))


def normalize_desk_drag_behavior(raw: Any) -> str:
    val = str(raw or "").strip().lower()
    if val in ("switch_to_fixed", "pin_on_drag", "fixed_on_drag", "auto_fixed"):
        return "switch_to_fixed"
    return "temp_nudge"


def evaluate_desk_drag_release(
    display_mode: str,
    drag_behavior: str,
    fixed_pos: Optional[tuple[int, int]],
    temp_drag_pos: Optional[tuple[int, int]],
    moved: bool,
) -> tuple[
    str,
    Optional[tuple[int, int]],
    Optional[tuple[int, int]],
    Optional[tuple[int, int, bool]],
]:
    """Resolve post-drag mode, positions, and optional (x, y, switch_to_fixed) save action."""
    req = {
        "display_mode": (display_mode or "smart_auto"),
        "drag_behavior": str(drag_behavior or "temp_nudge"),
        "fixed_pos": {"x": int(fixed_pos[0]), "y": int(fixed_pos[1])}
        if fixed_pos is not None
        else None,
        "temp_drag_pos": {"x": int(temp_drag_pos[0]), "y": int(temp_drag_pos[1])}
        if temp_drag_pos is not None
        else None,
        "moved": bool(moved),
    }
    res = _call_desk_ui_json(
        "ruhi_desk_evaluate_drag_release_json",
        json.dumps(req, ensure_ascii=False).encode("utf-8"),
    )
    if res is not None:
        out_fixed = (
            (int(res["fixed_pos"]["x"]), int(res["fixed_pos"]["y"]))
            if isinstance(res.get("fixed_pos"), dict)
            else None
        )
        out_temp = (
            (int(res["temp_drag_pos"]["x"]), int(res["temp_drag_pos"]["y"]))
            if isinstance(res.get("temp_drag_pos"), dict)
            else None
        )
        sa = res.get("save_action")
        out_save = (
            (int(sa["x"]), int(sa["y"]), bool(sa["switch_to_fixed"]))
            if isinstance(sa, dict)
            else None
        )
        return (str(res["display_mode"]), out_fixed, out_temp, out_save)

    mode = (display_mode or "smart_auto").strip().lower()
    beh = normalize_desk_drag_behavior(drag_behavior)
    if not moved:
        return (mode, fixed_pos, temp_drag_pos, None)
    if mode == "floating_fixed" and fixed_pos is not None:
        return (mode, fixed_pos, None, (fixed_pos[0], fixed_pos[1], False))
    if (
        mode in ("smart_auto", "floating_follow")
        and beh == "switch_to_fixed"
        and temp_drag_pos is not None
    ):
        return (
            "floating_fixed",
            temp_drag_pos,
            None,
            (temp_drag_pos[0], temp_drag_pos[1], True),
        )
    return (mode, fixed_pos, temp_drag_pos, None)


def parse_fixed_desk_pos(cfg: dict[str, Any]) -> Optional[tuple[int, int]]:
    """Parse persisted (desk_x, desk_y) coordinates from config if both are valid numbers."""
    raw_x = cfg.get("desk_x")
    raw_y = cfg.get("desk_y")
    if (
        isinstance(raw_x, (int, float))
        and not isinstance(raw_x, bool)
        and isinstance(raw_y, (int, float))
        and not isinstance(raw_y, bool)
    ):
        return (int(round(raw_x)), int(round(raw_y)))
    return None


def resolve_desk_position(
    display_mode: str,
    fixed_pos: Optional[tuple[int, int]],
    temp_drag_pos: Optional[tuple[int, int]],
    has_valid_caret: bool,
    caret: tuple[int, int, int, int],
    monitor_geo: tuple[int, int, int, int],
    win_size: tuple[int, int],
    max_comp_chars: int,
    font_size: int,
) -> tuple[int, int]:
    """Compute clamped (tx, ty) for the Floating Input Desk via `ruhi::desk_ui`."""
    gx, gy, gw, gh = monitor_geo
    win_w, win_h = win_size
    cx, cy, cw, ch = caret
    req = {
        "display_mode": (display_mode or "smart_auto"),
        "fixed_pos": {"x": int(fixed_pos[0]), "y": int(fixed_pos[1])}
        if fixed_pos is not None
        else None,
        "temp_drag_pos": {"x": int(temp_drag_pos[0]), "y": int(temp_drag_pos[1])}
        if temp_drag_pos is not None
        else None,
        "has_valid_caret": bool(has_valid_caret),
        "caret": {"x": int(cx), "y": int(cy), "w": int(cw), "h": max(int(ch), 20)},
        "caret_gap": 4,
        "extra_grow_h": 0,
        "monitor": {"x": int(gx), "y": int(gy), "w": int(gw), "h": int(gh)},
        "win_w": int(win_w),
        "win_h": int(win_h),
        "max_comp_chars": int(max_comp_chars),
        "font_size": int(font_size),
    }
    res = _call_desk_ui_json(
        "ruhi_desk_resolve_position_json",
        json.dumps(req, ensure_ascii=False).encode("utf-8"),
    )
    if res is not None and "x" in res and "y" in res:
        return (int(res["x"]), int(res["y"]))

    max_w = max(320, gw - 32)
    mode = (display_mode or "smart_auto").strip().lower()

    ref_w = min(max_w, int(max_comp_chars * font_size * 1.02) + 52)
    fb_x = gx + max(16, (gw - ref_w) // 2)
    if fb_x + win_w > gx + gw - 16:
        fb_x = max(gx + 16, gx + gw - win_w - 16)
    fb_y = gy + gh - win_h - 110

    if mode == "floating_fixed":
        tx, ty = fixed_pos if fixed_pos is not None else (fb_x, fb_y)
    elif temp_drag_pos is not None:
        tx, ty = temp_drag_pos
    elif has_valid_caret:
        tx = cx
        if tx + win_w > gx + gw - 8:
            tx = max(gx + 8, gx + gw - win_w - 8)
        below_y = cy + max(ch, 20) + 4
        if below_y + win_h <= gy + gh - 8:
            ty = below_y
        else:
            ty = cy - win_h - 4
    else:
        tx, ty = fb_x, fb_y

    max_x = max(gx + 8, gx + gw - win_w - 8)
    max_y = max(gy + 8, gy + gh - win_h - 8)
    tx = max(gx + 8, min(tx, max_x))
    ty = max(gy + 8, min(ty, max_y))
    return (tx, ty)


def _arm_linux_parent_death_signal() -> None:
    """Ask the Linux kernel to send SIGTERM if our parent (ibus-daemon) dies."""
    if not sys.platform.startswith("linux"):
        return
    try:
        libc = ctypes.CDLL("libc.so.6")
        pr_set_pdeathsig = 1
        libc.prctl(pr_set_pdeathsig, signal.SIGTERM, 0, 0, 0)
        if os.getppid() == 1:
            raise SystemExit(0)
    except SystemExit:
        raise
    except Exception as exc:
        log.debug("Failed to arm PR_SET_PDEATHSIG: %s", exc)


class RuhiSessionBridge:
    """Thin ctypes wrapper around `libruhi_session.so`."""

    def __init__(self) -> None:
        lib_path = _resolve_lib_path()
        log.info("Loading libruhi_session from %s", lib_path)
        self.lib = ctypes.CDLL(lib_path)

        self.lib.ruhi_session_create.argtypes = [ctypes.c_char_p, ctypes.c_char_p]
        self.lib.ruhi_session_create.restype = ctypes.c_void_p

        self.lib.ruhi_session_destroy.argtypes = [ctypes.c_void_p]
        self.lib.ruhi_session_destroy.restype = None

        self.lib.ruhi_session_process_key_str.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
        self.lib.ruhi_session_process_key_str.restype = ctypes.c_void_p

        self.lib.ruhi_session_toggle_mode.argtypes = [ctypes.c_void_p]
        self.lib.ruhi_session_toggle_mode.restype = ctypes.c_void_p

        self.lib.ruhi_session_cycle_mode.argtypes = [ctypes.c_void_p, ctypes.c_int32]
        self.lib.ruhi_session_cycle_mode.restype = ctypes.c_void_p

        self.lib.ruhi_session_toggle_fullwidth.argtypes = [ctypes.c_void_p]
        self.lib.ruhi_session_toggle_fullwidth.restype = ctypes.c_void_p

        self.lib.ruhi_session_select_candidate.argtypes = [ctypes.c_void_p, ctypes.c_int32]
        self.lib.ruhi_session_select_candidate.restype = ctypes.c_void_p

        self.lib.ruhi_session_commit_all.argtypes = [ctypes.c_void_p]
        self.lib.ruhi_session_commit_all.restype = ctypes.c_void_p

        self.lib.ruhi_session_reset.argtypes = [ctypes.c_void_p]
        self.lib.ruhi_session_reset.restype = ctypes.c_void_p

        self.lib.ruhi_session_get_state.argtypes = [ctypes.c_void_p]
        self.lib.ruhi_session_get_state.restype = ctypes.c_void_p

        self.lib.ruhi_session_apply_config.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
        self.lib.ruhi_session_apply_config.restype = ctypes.c_void_p

        self.lib.ruhi_session_set_keyboard_mode.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
        self.lib.ruhi_session_set_keyboard_mode.restype = ctypes.c_void_p

        self.lib.ruhi_session_paste_text.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
        self.lib.ruhi_session_paste_text.restype = ctypes.c_void_p

        self.lib.ruhi_session_free_string.argtypes = [ctypes.c_void_p]
        self.lib.ruhi_session_free_string.restype = None

        self.data_dir = _resolve_data_dir()
        self.user_data_dir = _resolve_user_data_dir()
        xdg_cfg = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
        self._cfg_path = xdg_cfg / "ruhi" / "config.json"
        self._cfg_mtime: Optional[float] = None
        if self._cfg_path.is_file():
            try:
                self._cfg_mtime = self._cfg_path.stat().st_mtime
            except OSError:
                pass
        self.config_dict = _load_user_config_dict(self.data_dir, self.user_data_dir)
        self.config_json = json.dumps(self.config_dict, ensure_ascii=False)
        self._last_initial_kb = str(
            self.config_dict.get("initial_keyboard_mode")
            or self.config_dict.get("keyboard_mode")
            or "auto"
        ).strip()

        log.info(
            "Initializing RuhI session (data_dir=%s, user_data_dir=%s, display_mode=%s)",
            self.data_dir,
            self.user_data_dir,
            self.config_dict.get("input_display_mode", "smart_auto"),
        )
        self.handle = self.lib.ruhi_session_create(
            self.data_dir.encode("utf-8"),
            self.config_json.encode("utf-8"),
        )
        if not self.handle:
            raise RuntimeError(f"ruhi_session_create failed for data_dir={self.data_dir}")

    def _take_json(self, ptr: Optional[int]) -> Optional[dict[str, Any]]:
        if not ptr:
            return None
        try:
            raw = ctypes.cast(ptr, ctypes.c_char_p).value
            if not raw:
                return None
            parsed = json.loads(raw.decode("utf-8"))
            return parsed if isinstance(parsed, dict) else None
        except Exception as exc:
            log.warning("Failed to decode snapshot JSON: %s", exc)
            return None
        finally:
            self.lib.ruhi_session_free_string(ptr)

    def get_state(self) -> Optional[dict[str, Any]]:
        return self._take_json(self.lib.ruhi_session_get_state(self.handle))

    def reload_config_if_changed(self) -> Optional[dict[str, Any]]:
        if not self.handle or not self._cfg_path.is_file():
            return None
        try:
            cur_mtime = self._cfg_path.stat().st_mtime
        except OSError:
            return None
        if self._cfg_mtime is not None and cur_mtime == self._cfg_mtime:
            return None
        new_cfg = _load_user_config_dict(self.data_dir, self.user_data_dir)
        new_json = json.dumps(new_cfg, ensure_ascii=False)
        self._cfg_mtime = cur_mtime
        if new_json == self.config_json:
            return None
        self.config_dict = new_cfg
        self.config_json = new_json
        new_initial_kb = str(
            new_cfg.get("initial_keyboard_mode")
            or new_cfg.get("keyboard_mode")
            or "auto"
        ).strip()
        log.info("Reloading updated RuhI config from %s", self._cfg_path)
        snap = self._take_json(
            self.lib.ruhi_session_apply_config(self.handle, new_json.encode("utf-8"))
        )
        if new_initial_kb and new_initial_kb != self._last_initial_kb:
            self._last_initial_kb = new_initial_kb
            kb_snap = self._take_json(
                self.lib.ruhi_session_set_keyboard_mode(
                    self.handle, new_initial_kb.encode("utf-8")
                )
            )
            if kb_snap:
                snap = kb_snap
        return snap

    @staticmethod
    def _atomic_write_json(path: Path, data: dict[str, Any]) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        payload = json.dumps(data, indent=2, ensure_ascii=False)
        tmp_path: Optional[Path] = None
        try:
            with tempfile.NamedTemporaryFile(
                mode="w",
                encoding="utf-8",
                dir=path.parent,
                prefix=".config.",
                suffix=".tmp",
                delete=False,
            ) as tf:
                tf.write(payload)
                tmp_path = Path(tf.name)
            os.replace(tmp_path, path)
        except Exception:
            if tmp_path is not None:
                try:
                    tmp_path.unlink(missing_ok=True)
                except OSError:
                    pass
            raise

    def save_desk_position(self, x: int, y: int, switch_to_fixed: bool = False) -> None:
        """Persist fixed desk (desk_x, desk_y) and optional floating_fixed mode to config files."""
        ix, iy = int(x), int(y)
        try:
            data: dict[str, Any] = {}
            if self._cfg_path.is_file():
                try:
                    loaded = json.loads(self._cfg_path.read_text(encoding="utf-8"))
                    if isinstance(loaded, dict):
                        data = loaded
                except Exception as exc:
                    log.warning("Failed to parse %s before saving desk pos: %s", self._cfg_path, exc)
            data["desk_x"] = ix
            data["desk_y"] = iy
            if switch_to_fixed:
                data["input_display_mode"] = "floating_fixed"
            self._atomic_write_json(self._cfg_path, data)

            self.config_dict["desk_x"] = ix
            self.config_dict["desk_y"] = iy
            if switch_to_fixed:
                self.config_dict["input_display_mode"] = "floating_fixed"
            self.config_json = json.dumps(self.config_dict, ensure_ascii=False)
            self._cfg_mtime = self._cfg_path.stat().st_mtime

            if switch_to_fixed:
                settings_cfg_path = self._cfg_path.parent / "settings_config.json"
                if settings_cfg_path.is_file():
                    try:
                        s_loaded = json.loads(settings_cfg_path.read_text(encoding="utf-8"))
                        if isinstance(s_loaded, dict):
                            app = s_loaded.get("appearance")
                            if not isinstance(app, dict):
                                app = {}
                                s_loaded["appearance"] = app
                            app["input_display_mode"] = "floating_fixed"
                            self._atomic_write_json(settings_cfg_path, s_loaded)
                    except Exception as exc:
                        log.warning(
                            "Failed to update %s for floating_fixed: %s",
                            settings_cfg_path,
                            exc,
                        )
        except OSError as exc:
            log.warning("Failed to save desk position to %s: %s", self._cfg_path, exc)

    def process_key(self, key_str: str) -> Optional[dict[str, Any]]:
        return self._take_json(
            self.lib.ruhi_session_process_key_str(self.handle, key_str.encode("utf-8"))
        )

    def toggle_mode(self) -> Optional[dict[str, Any]]:
        return self._take_json(self.lib.ruhi_session_toggle_mode(self.handle))

    def cycle_mode(self, forward: bool) -> Optional[dict[str, Any]]:
        return self._take_json(self.lib.ruhi_session_cycle_mode(self.handle, 1 if forward else 0))

    def toggle_fullwidth(self) -> Optional[dict[str, Any]]:
        return self._take_json(self.lib.ruhi_session_toggle_fullwidth(self.handle))

    def select_candidate(self, index: int) -> Optional[dict[str, Any]]:
        return self._take_json(self.lib.ruhi_session_select_candidate(self.handle, int(index)))

    def commit_all(self) -> Optional[dict[str, Any]]:
        return self._take_json(self.lib.ruhi_session_commit_all(self.handle))

    def reset(self) -> Optional[dict[str, Any]]:
        return self._take_json(self.lib.ruhi_session_reset(self.handle))

    def paste_text(self, text: str) -> Optional[dict[str, Any]]:
        return self._take_json(
            self.lib.ruhi_session_paste_text(self.handle, text.encode("utf-8"))
        )

    def close(self) -> None:
        if self.handle:
            log.info("Destroying RuhI session and flushing user caches")
            self.lib.ruhi_session_destroy(self.handle)
            self.handle = None


def _is_word_run_char(ch: str) -> bool:
    if len(ch) != 1:
        return False
    o = ord(ch)
    if o < 128:
        return ch.isalnum() or ch in ("'", "-", "_")
    return 0x00C0 <= o <= 0x024F


def _char_display_units(ch: str) -> float:
    return 0.55 if ord(ch) < 128 else 1.0


def format_comp_markup_and_caret(
    text: str,
    cursor_pos: int,
    sel_start: int,
    sel_end: int,
    max_units: float,
    escape_fn: Optional[Callable[[str], str]] = None,
) -> tuple[str, Optional[int]]:
    """Wrap composition text cleanly without breaking English/Latin words across lines."""
    if escape_fn is None:
        if GTK_AVAILABLE:
            escape_fn = GLib.markup_escape_text
        else:
            import html as _html

            escape_fn = _html.escape

    n = len(text)
    cpos = max(0, min(cursor_pos, n))
    has_sel = sel_start >= 0 and sel_end > sel_start
    s = max(0, min(sel_start, n)) if has_sel else -1
    e = max(s, min(sel_end, n)) if has_sel else -1

    parts: list[str] = []
    plain_parts: list[str] = []
    caret_byte_idx: Optional[int] = None
    col_units = 0.0

    idx = 0
    while idx < n:
        ch = text[idx]
        if ch == "\n":
            if idx == cpos and not has_sel:
                caret_byte_idx = len("".join(plain_parts).encode("utf-8"))
            parts.append("\n")
            plain_parts.append("\n")
            col_units = 0.0
            idx += 1
            continue

        is_word_start = _is_word_run_char(ch) and (
            idx == 0 or not _is_word_run_char(text[idx - 1])
        )
        if is_word_start:
            end = idx + 1
            run_w = _char_display_units(ch)
            while end < n and _is_word_run_char(text[end]):
                run_w += _char_display_units(text[end])
                end += 1
            if col_units > 0.0 and col_units + run_w > max_units and run_w <= max_units:
                parts.append("\n")
                plain_parts.append("\n")
                col_units = 0.0
            for k in range(idx, end):
                wch = text[k]
                wch_w = _char_display_units(wch)
                if col_units > 0.0 and col_units + wch_w > max_units:
                    parts.append("\n")
                    plain_parts.append("\n")
                    col_units = 0.0
                if k == cpos and not has_sel:
                    caret_byte_idx = len("".join(plain_parts).encode("utf-8"))
                esc = escape_fn(wch)
                if has_sel and s <= k < e:
                    parts.append(
                        f'<span background="#D2AE6D" foreground="#111111">{esc}</span>'
                    )
                else:
                    parts.append(esc)
                plain_parts.append(wch)
                col_units += wch_w
            idx = end
            continue

        ch_w = _char_display_units(ch)
        if col_units > 0.0 and col_units + ch_w > max_units:
            parts.append("\n")
            plain_parts.append("\n")
            col_units = 0.0
        if idx == cpos and not has_sel:
            caret_byte_idx = len("".join(plain_parts).encode("utf-8"))
        esc = escape_fn(ch)
        if has_sel and s <= idx < e:
            parts.append(
                f'<span background="#D2AE6D" foreground="#111111">{esc}</span>'
            )
        else:
            parts.append(esc)
        plain_parts.append(ch)
        col_units += ch_w
        idx += 1

    if cpos == n and not has_sel:
        caret_byte_idx = len("".join(plain_parts).encode("utf-8"))
    return "".join(parts), caret_byte_idx


class RuhiInputDeskWindow:
    """Three-layer translucent Floating Input Desk (如喜三層懸浮輸入座) matching Windows order:
    Row 1 (Top):    Composition Zone (大字組字區)
    Row 2 (Middle): Candidate Bar    (候選選字列)
    Row 3 (Bottom): Status Bar       (極簡底部狀態列，拖曳可移動)
    """

    def __init__(self, cfg: dict[str, Any]) -> None:
        self.cfg = cfg
        self._on_select_cb: Optional[Callable[[int], None]] = None
        self._on_action_cb: Optional[Callable[[str], None]] = None
        self._on_open_settings_cb: Optional[Callable[[], None]] = None
        self._on_save_fixed_pos_cb: Optional[Callable[[int, int, bool], None]] = None
        self.display_mode: str = "smart_auto"
        self.drag_behavior: str = "temp_nudge"
        self._caret: tuple[int, int, int, int] = (0, 0, 0, 0)
        self._has_valid_caret: bool = False
        self._last_logged_caret: tuple[int, int, int, int] = (-1, -1, -1, -1)
        self._fixed_pos: Optional[tuple[int, int]] = None
        self._temp_drag_pos: Optional[tuple[int, int]] = None
        self._dragging = False
        self._drag_moved = False
        self._drag_origin = (0, 0)
        self._drag_offset = (0, 0)
        self._toast_timer_id: Optional[int] = None
        self._reposition_idle_id: Optional[int] = None
        self._caret_byte_idx: Optional[int] = None
        self._insert_mode: bool = True
        self._css_provider: Optional[Any] = None
        self._logged_auto_font: bool = False
        self._resolve_appearance_defaults(cfg)

        self.win = Gtk.Window(type=Gtk.WindowType.POPUP)
        self.win.set_decorated(False)
        self.win.set_accept_focus(False)
        self.win.set_focus_on_map(False)
        self.win.set_keep_above(True)
        self.win.set_app_paintable(True)
        self.win.set_skip_taskbar_hint(True)
        self.win.set_skip_pager_hint(True)
        # Keep resizable=True on POPUP so XWayland never locks old height and clips candidates!
        self.win.set_resizable(True)

        screen = Gdk.Screen.get_default()
        if screen is not None:
            visual = screen.get_rgba_visual()
            if visual is not None:
                self.win.set_visual(visual)

        self._install_css()

        # Root container card
        self.card = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        self.card.get_style_context().add_class("ruhi-desk")
        self.win.add(self.card)

        # Row 1 (TOP): Large composition text area inside a Gtk.Overlay so we can draw
        # a crisp 2.5px gold caret bar at exact Pango coordinates with zero text gap (no pycairo needed!).
        self.comp_overlay = Gtk.Overlay()
        self.comp_label = Gtk.Label()
        self.comp_label.get_style_context().add_class("ruhi-comp")
        self.comp_label.set_xalign(0.0)
        self.comp_label.set_valign(Gtk.Align.START)
        self.comp_label.set_vexpand(False)
        self.comp_label.set_line_wrap(False)
        self.comp_label.set_selectable(False)
        self.comp_overlay.add(self.comp_label)

        self.caret_fixed = Gtk.Fixed()
        self.caret_fixed.set_can_focus(False)
        self.caret_bar = Gtk.Box()
        self.caret_bar.get_style_context().add_class("ruhi-caret")
        self.caret_bar.set_size_request(3, max(16, int(self.font_size * 0.92)))
        self.caret_fixed.put(self.caret_bar, 0, 0)
        self.comp_overlay.add_overlay(self.caret_fixed)
        self.comp_overlay.set_overlay_pass_through(self.caret_fixed, True)
        self.card.pack_start(self.comp_overlay, False, False, 0)

        # Row 2 (MIDDLE): Candidate separator + candidate strip (directly under composition!)
        self.cand_sep = Gtk.Separator(orientation=Gtk.Orientation.HORIZONTAL)
        self.cand_sep.get_style_context().add_class("ruhi-sep")
        self.card.pack_start(self.cand_sep, False, False, 2)

        cand_orient = (
            Gtk.Orientation.VERTICAL
            if self.orientation == "vertical"
            else Gtk.Orientation.HORIZONTAL
        )
        self.cand_box = Gtk.Box(orientation=cand_orient, spacing=8)
        self.cand_box.get_style_context().add_class("ruhi-cand-bar")
        self.card.pack_start(self.cand_box, False, False, 0)

        # Row 3 (BOTTOM): Minimal draggable status bar (matching Windows RuhI Input Desk!)
        self.status_sep = Gtk.Separator(orientation=Gtk.Orientation.HORIZONTAL)
        self.status_sep.get_style_context().add_class("ruhi-sep-subtle")
        self.card.pack_start(self.status_sep, False, False, 1)

        self.status_ev = Gtk.EventBox()
        self.status_ev.set_visible_window(False)
        self.status_ev.add_events(
            Gdk.EventMask.BUTTON_PRESS_MASK
            | Gdk.EventMask.BUTTON_RELEASE_MASK
            | Gdk.EventMask.POINTER_MOTION_MASK
        )
        self.status_ev.connect("button-press-event", self._on_status_press)
        self.status_ev.connect("button-release-event", self._on_status_release)
        self.status_ev.connect("motion-notify-event", self._on_status_motion)

        status_box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        self.badge_label = Gtk.Label(label="如喜 · 通")
        self.badge_label.get_style_context().add_class("ruhi-badge")
        self.badge_label.set_halign(Gtk.Align.START)

        self.ins_label = Gtk.Label(label="插入")
        self.ins_label.get_style_context().add_class("ruhi-ins")
        self.ins_label.set_halign(Gtk.Align.START)

        self.lock_btn = Gtk.Button(label="鎖定")
        self.lock_btn.set_can_focus(False)
        self.lock_btn.set_focus_on_click(False)
        self.lock_btn.set_relief(Gtk.ReliefStyle.NONE)
        self.lock_btn.get_style_context().add_class("ruhi-action-btn")
        self.lock_btn.set_tooltip_text(
            "鎖定輸入座既有字詞，後續插字不會重算改動（快速鍵：Ctrl+L）"
        )
        self.lock_btn.connect("clicked", lambda _b: self._emit_action("Ctrl+L"))

        self.rescue_btn = Gtk.Button(label="救援")
        self.rescue_btn.set_can_focus(False)
        self.rescue_btn.set_focus_on_click(False)
        self.rescue_btn.set_relief(Gtk.ReliefStyle.NONE)
        self.rescue_btn.get_style_context().add_class("ruhi-action-btn")
        self.rescue_btn.set_tooltip_text(
            "還原重算前字詞並鎖定；再按一次復原上一步（快速鍵：Ctrl+Z）"
        )
        self.rescue_btn.connect("clicked", lambda _b: self._emit_action("Ctrl+Z"))

        self.settings_btn = Gtk.Button(label="⚙")
        self.settings_btn.set_can_focus(False)
        self.settings_btn.set_focus_on_click(False)
        self.settings_btn.set_relief(Gtk.ReliefStyle.NONE)
        self.settings_btn.get_style_context().add_class("ruhi-action-btn")
        self.settings_btn.get_style_context().add_class("ruhi-settings-btn")
        self.settings_btn.set_tooltip_text(
            "開啟如喜偏好設定中心（外觀、字體、鍵盤切換與自訂詞庫）"
        )
        self.settings_btn.connect("clicked", lambda _b: self._emit_open_settings())

        self.meta_label = Gtk.Label(label="")
        self.meta_label.get_style_context().add_class("ruhi-meta")
        self.meta_label.set_halign(Gtk.Align.END)
        self.meta_label.set_hexpand(True)

        status_box.pack_start(self.badge_label, False, False, 0)
        status_box.pack_start(self.ins_label, False, False, 0)
        status_box.pack_start(self.lock_btn, False, False, 0)
        status_box.pack_start(self.rescue_btn, False, False, 0)
        # pack_end places the first packed widget furthest right
        status_box.pack_end(self.settings_btn, False, False, 0)
        status_box.pack_end(self.meta_label, True, True, 0)
        self.status_ev.add(status_box)
        self.card.pack_start(self.status_ev, False, False, 0)

    def _resolve_appearance_defaults(self, cfg: dict[str, Any]) -> None:
        self.display_mode = str(cfg.get("input_display_mode", "smart_auto")).strip().lower()
        self.drag_behavior = normalize_desk_drag_behavior(cfg.get("desk_drag_behavior"))
        parsed_fixed = parse_fixed_desk_pos(cfg)
        if parsed_fixed is not None:
            self._fixed_pos = parsed_fixed
        _gx, _gy, gw, gh = self._get_monitor_geometry()
        auto_font, auto_cand, auto_max_chars = compute_auto_desk_defaults(gw, gh)

        used_auto = False
        raw_font = cfg.get("font_size")
        if raw_font is not None:
            self.font_size = max(18, min(88, int(raw_font)))
        else:
            self.font_size = auto_font
            used_auto = True

        raw_cand = cfg.get("candidate_font_size")
        if raw_cand is not None:
            self.cand_font_size = max(14, min(64, int(raw_cand)))
        else:
            self.cand_font_size = auto_cand
            used_auto = True

        raw_max_chars = cfg.get("max_composition_chars")
        if raw_max_chars is not None:
            self.max_comp_chars = max(10, min(60, int(raw_max_chars)))
        else:
            self.max_comp_chars = auto_max_chars
            used_auto = True

        if used_auto and not self._logged_auto_font:
            self._logged_auto_font = True
            log.info(
                "Auto-detected desk defaults for monitor %dx%d: font=%d cand=%d max_chars=%d",
                gw,
                gh,
                self.font_size,
                self.cand_font_size,
                self.max_comp_chars,
            )

        self.desk_opacity = max(35, min(100, int(cfg.get("desk_opacity", 80))))
        self.orientation = str(cfg.get("orientation", "horizontal")).strip().lower()
        self.is_dark = _detect_dark_theme(str(cfg.get("theme", "system")))

    def set_open_settings_cb(self, cb: Optional[Callable[[], None]]) -> None:
        self._on_open_settings_cb = cb

    def set_save_fixed_pos_cb(self, cb: Optional[Callable[[int, int, bool], None]]) -> None:
        self._on_save_fixed_pos_cb = cb

    def _emit_open_settings(self) -> None:
        if self._on_open_settings_cb is not None:
            self._on_open_settings_cb()

    def apply_config(self, cfg: dict[str, Any]) -> None:
        self.cfg = cfg
        self._temp_drag_pos = None
        self._dragging = False
        self._drag_moved = False
        self._resolve_appearance_defaults(cfg)
        if hasattr(self, "cand_box"):
            cand_orient = (
                Gtk.Orientation.VERTICAL
                if self.orientation == "vertical"
                else Gtk.Orientation.HORIZONTAL
            )
            self.cand_box.set_orientation(cand_orient)
        self._install_css()
        if hasattr(self, "win") and self.win.get_visible():
            self._schedule_layout()

    def _install_css(self) -> None:
        tok = get_desk_theme_css(self.is_dark, self.desk_opacity)
        bg = tok["bg"]
        fg = tok["fg"]
        border = tok["border"]
        badge_bg = tok["badge_bg"]
        badge_fg = tok["badge_fg"]
        meta_fg = tok["meta_fg"]
        sep_bg = tok["sep_bg"]
        sep_subtle = tok["sep_subtle"]
        cand_active_bg = tok["cand_active_bg"]
        cand_active_fg = tok["cand_active_fg"]
        cand_fg = tok["cand_fg"]
        caret_col = tok["caret"]
        ovr_fg = tok["ovr_fg"]
        corner_r = int(tok.get("corner_radius_px", 16))
        border_w = float(tok.get("border_width_px", 1.5))

        badge_px = max(13, min(20, int(self.cand_font_size * 0.56)))
        meta_px = max(12, min(18, int(self.cand_font_size * 0.50)))
        css = f"""
        window {{
            background-color: transparent;
        }}
        .ruhi-desk {{
            background-color: {bg};
            border: {border_w}px solid {border};
            border-radius: {corner_r}px;
            padding: 14px 22px 12px 22px;
        }}
        .ruhi-comp {{
            color: {fg};
            font-family: "Noto Sans CJK TC", "Noto Sans CJK HK", sans-serif;
            font-size: {self.font_size}px;
            font-weight: 500;
            padding: 2px 4px 4px 2px;
        }}
        .ruhi-caret {{
            background-color: {caret_col};
            border-radius: 1px;
        }}
        .ruhi-sep {{
            background-color: {sep_bg};
            min-height: 1px;
        }}
        .ruhi-sep-subtle {{
            background-color: {sep_subtle};
            min-height: 1px;
        }}
        .ruhi-cand-bar {{
            padding: 4px 0px;
        }}
        .ruhi-cand {{
            color: {cand_fg};
            font-family: "Noto Sans CJK TC", "Noto Sans CJK HK", sans-serif;
            font-size: {self.cand_font_size}px;
            padding: 4px 10px;
            border-radius: 10px;
        }}
        .ruhi-cand-active {{
            background-color: {cand_active_bg};
            color: {cand_active_fg};
            border: 1px solid {border};
            font-weight: 700;
        }}
        .ruhi-badge {{
            background-color: {badge_bg};
            color: {badge_fg};
            border-radius: 999px;
            padding: 2px 12px;
            font-family: "Noto Sans CJK TC", "Noto Sans CJK HK", sans-serif;
            font-size: {badge_px}px;
            font-weight: 700;
        }}
        .ruhi-ins {{
            background-color: rgba(210, 174, 109, 0.12);
            color: {meta_fg};
            border: 1px solid rgba(210, 174, 109, 0.30);
            border-radius: 999px;
            padding: 2px 9px;
            font-family: "Noto Sans CJK TC", "Noto Sans CJK HK", sans-serif;
            font-size: {meta_px}px;
            font-weight: 600;
        }}
        .ruhi-ovr {{
            background-color: rgba(235, 130, 66, 0.32);
            color: {ovr_fg};
            border: 1px solid rgba(235, 130, 66, 0.78);
            border-radius: 999px;
            padding: 2px 9px;
            font-family: "Noto Sans CJK TC", "Noto Sans CJK HK", sans-serif;
            font-size: {meta_px}px;
            font-weight: 700;
        }}
        .ruhi-action-btn {{
            background-image: none;
            background-color: rgba(210, 174, 109, 0.14);
            color: {badge_fg};
            border: 1px solid rgba(210, 174, 109, 0.42);
            border-radius: 999px;
            padding: 1px 9px;
            min-height: 0px;
            min-width: 0px;
            font-family: "Noto Sans CJK TC", "Noto Sans CJK HK", sans-serif;
            font-size: {meta_px}px;
            font-weight: 600;
        }}
        .ruhi-action-btn:hover {{
            background-color: {cand_active_bg};
            color: {cand_active_fg};
            border-color: {border};
        }}
        .ruhi-settings-btn {{
            padding: 1px 7px;
        }}
        .ruhi-meta {{
            color: {meta_fg};
            font-family: "Noto Sans CJK TC", "Noto Sans CJK HK", sans-serif;
            font-size: {meta_px}px;
        }}
        """
        provider = Gtk.CssProvider()
        provider.load_from_data(css.encode("utf-8"))
        screen = Gdk.Screen.get_default()
        if screen is not None:
            if getattr(self, "_css_provider", None) is not None:
                Gtk.StyleContext.remove_provider_for_screen(screen, self._css_provider)
            Gtk.StyleContext.add_provider_for_screen(
                screen, provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
            )
            self._css_provider = provider

    def _on_status_press(self, _widget: Any, event: Any) -> bool:
        if event.button == 1:
            wx, wy = self.win.get_position()
            self._dragging = True
            self._drag_moved = False
            self._drag_origin = (wx, wy)
            self._drag_offset = (int(event.x_root - wx), int(event.y_root - wy))
            return True
        return False

    def _on_status_release(self, _widget: Any, _event: Any) -> bool:
        was_dragging = self._dragging
        was_moved = self._drag_moved
        self._dragging = False
        self._drag_moved = False
        new_mode, new_fixed, new_temp, save_action = evaluate_desk_drag_release(
            self.display_mode,
            self.drag_behavior,
            self._fixed_pos,
            self._temp_drag_pos,
            was_dragging and was_moved,
        )
        self.display_mode = new_mode
        self._fixed_pos = new_fixed
        self._temp_drag_pos = new_temp
        if save_action is not None:
            sx, sy, switched = save_action
            if switched and not self.cand_box.get_visible():
                self.meta_label.set_text("↓ 選字 · ↑ 選詞 · Enter 送出 · 拖曳底部固定位置")
            if self._on_save_fixed_pos_cb is not None:
                self._on_save_fixed_pos_cb(sx, sy, switched)
        return True

    def _on_status_motion(self, _widget: Any, event: Any) -> bool:
        if self._dragging:
            nx = int(event.x_root - self._drag_offset[0])
            ny = int(event.y_root - self._drag_offset[1])
            if not self._drag_moved and (
                abs(nx - self._drag_origin[0]) >= 2
                or abs(ny - self._drag_origin[1]) >= 2
            ):
                self._drag_moved = True
            if self._drag_moved:
                if self.display_mode == "floating_fixed":
                    self._fixed_pos = (nx, ny)
                else:
                    self._temp_drag_pos = (nx, ny)
                self.win.move(nx, ny)
            return True
        return False

    def set_cursor_location(self, x: int, y: int, w: int, h: int) -> None:
        raw = (int(x), int(y), int(w), int(h))
        self._caret = raw
        self._has_valid_caret = (raw[0] > 0 or raw[1] > 0)
        if raw != self._last_logged_caret:
            self._last_logged_caret = raw
            log.info("Caret location reported by IBus: x=%d y=%d w=%d h=%d", *raw)
        if self.win.get_visible():
            self._schedule_layout()

    def _get_monitor_geometry(self) -> tuple[int, int, int, int]:
        display = Gdk.Display.get_default()
        if display is None:
            return (0, 0, 1920, 1080)
        ref_pt: Optional[tuple[int, int]] = None
        if self.display_mode == "floating_fixed" and self._fixed_pos is not None:
            ref_pt = self._fixed_pos
        elif self._temp_drag_pos is not None:
            ref_pt = self._temp_drag_pos
        elif self._has_valid_caret:
            ref_pt = (self._caret[0], self._caret[1])
        mon = display.get_monitor_at_point(ref_pt[0], ref_pt[1]) if ref_pt is not None else None
        if mon is None:
            mon = display.get_primary_monitor() or display.get_monitor(0)
        if mon is None:
            return (0, 0, 1920, 1080)
        geo = mon.get_geometry()
        return (geo.x, geo.y, geo.width, geo.height)

    def _effective_max_comp_chars(self) -> int:
        """Cap per-line char count against monitor width; near right edge the desk slides left."""
        _gx, _gy, gw, _gh = self._get_monitor_geometry()
        return compute_effective_max_comp_chars(gw, self.font_size, self.max_comp_chars)

    def _cancel_toast_timer(self) -> None:
        if self._toast_timer_id is not None:
            GLib.source_remove(self._toast_timer_id)
            self._toast_timer_id = None

    def _update_caret_overlay(self) -> None:
        """Position a 3px vertical gold bar (Insert) or thick underline block (Overwrite)."""
        if self._caret_byte_idx is None or not self.comp_label.get_visible():
            self.caret_bar.hide()
            return
        layout = self.comp_label.get_layout()
        if layout is None:
            self.caret_bar.hide()
            return
        plain = layout.get_text() or ""
        plain_bytes = plain.encode("utf-8")
        byte_idx = max(0, min(self._caret_byte_idx, len(plain_bytes)))
        pos = layout.index_to_pos(byte_idx)
        lx, ly = self.comp_label.get_layout_offsets()
        alloc = self.comp_label.get_allocation()
        x = int(round((lx - alloc.x) + (pos.x / Pango.SCALE)))
        y = int(round((ly - alloc.y) + (pos.y / Pango.SCALE)))
        line_h = max(16, int(round(max(pos.height / Pango.SCALE, self.font_size * 0.95))))
        if self._insert_mode:
            self.caret_bar.set_size_request(3, max(16, line_h - 8))
            self.caret_fixed.move(self.caret_bar, max(0, x - 1), max(0, y + 4))
        else:
            # Overwrite mode: thick horizontal bar right beneath the target character cell
            char_w = int(round(pos.width / Pango.SCALE))
            if char_w < 8:
                char_w = max(14, int(self.font_size * 0.55))
            self.caret_bar.set_size_request(char_w, 5)
            self.caret_fixed.move(self.caret_bar, max(0, x), max(0, y + line_h - 8))
        self.caret_fixed.show()
        self.caret_bar.show()
        self.caret_fixed.queue_resize()

    def _format_comp_markup(
        self, text: str, cursor_pos: int, sel_start: int, sel_end: int
    ) -> str:
        max_units = float(self._effective_max_comp_chars())
        markup, caret_byte_idx = format_comp_markup_and_caret(
            text,
            cursor_pos,
            sel_start,
            sel_end,
            max_units,
            GLib.markup_escape_text,
        )
        self._caret_byte_idx = caret_byte_idx
        return markup

    def _resize_and_reposition(self) -> bool:
        self._reposition_idle_id = None
        if not self.win.get_visible():
            return False
        gx, gy, gw, gh = self._get_monitor_geometry()
        max_w = max(320, gw - 32)
        compact_bar = not self.comp_overlay.get_visible() and not self.cand_box.get_visible()
        _min_w, nat_w = self.card.get_preferred_width()
        win_w = max(220 if compact_bar else 320, min(nat_w, max_w))
        _min_h, nat_h = self.card.get_preferred_height_for_width(win_w)
        win_h = max(nat_h, 36 if compact_bar else 58)
        self.win.resize(win_w, win_h)

        tx, ty = resolve_desk_position(
            self.display_mode,
            self._fixed_pos,
            self._temp_drag_pos,
            self._has_valid_caret,
            self._caret,
            (gx, gy, gw, gh),
            (win_w, win_h),
            self.max_comp_chars,
            self.font_size,
        )
        self.win.move(tx, ty)
        self._update_caret_overlay()
        return False

    def _schedule_layout(self) -> None:
        self._resize_and_reposition()
        if self._reposition_idle_id is None:
            self._reposition_idle_id = GLib.idle_add(self._resize_and_reposition)

    def show_mode_toast(self, mode_badge: str, fullwidth_mode: bool) -> None:
        """Briefly show a 1.2s mini status capsule when switching modes on an empty buffer."""
        self._cancel_toast_timer()
        self._temp_drag_pos = None
        self.comp_overlay.hide()
        self.comp_label.hide()
        self.caret_bar.hide()
        self.cand_sep.hide()
        self.cand_box.hide()
        self.status_sep.hide()
        badge_text = f"如喜 · {mode_badge}{'·全形' if fullwidth_mode else ''}"
        self.badge_label.set_text(badge_text)
        self.ins_label.hide()
        mode_sw = normalize_mode_switch_key(self.cfg.get("mode_switch_key"))
        if mode_sw == "shift":
            hint = "單按 Shift 切換 · Shift+Space 全半形"
        elif mode_sw == "capslock":
            hint = "CapsLock 切換 · Shift+Space 全半形"
        else:
            hint = "CapsLock／長按 Shift 切換 · Shift+Space 全半形"
        self.meta_label.set_text(hint)
        self.win.show()
        self.card.show()
        self.status_ev.show_all()
        self.ins_label.hide()
        self.lock_btn.hide()
        self.rescue_btn.hide()
        self.settings_btn.show()
        self._schedule_layout()
        self._toast_timer_id = GLib.timeout_add(1200, self._on_toast_timeout)

    def _emit_action(self, key_name: str) -> None:
        if self._on_action_cb is not None:
            self._on_action_cb(key_name)

    def _on_toast_timeout(self) -> bool:
        self._toast_timer_id = None
        self.win.hide()
        return False

    def update(
        self,
        snap: dict[str, Any],
        mode_badge: str,
        fullwidth_mode: bool,
        on_select: Callable[[int], None],
        on_action: Optional[Callable[[str], None]] = None,
        inline_mode: bool = False,
    ) -> None:
        self._cancel_toast_timer()
        self._on_select_cb = on_select
        self._on_action_cb = on_action
        has_buffer = bool(snap.get("has_buffer", False))
        show_candidates = bool(snap.get("show_candidates", False))
        composed = snap.get("composed", "") or ""
        preedit_raw = snap.get("preedit", "") or ""
        display_text = composed if composed else preedit_raw

        if not has_buffer and not show_candidates:
            self.hide()
            return

        self._insert_mode = bool(snap.get("insert_mode", True))

        # Row 1 (Top): Composition text (hidden in inline compatibility mode)
        if display_text and not inline_mode:
            cursor_pos = int(snap.get("cursor_pos", len(display_text)))
            sel_start = int(snap.get("selection_start", -1)) if composed else -1
            sel_end = int(snap.get("selection_end", -1)) if composed else -1
            markup = self._format_comp_markup(display_text, cursor_pos, sel_start, sel_end)
            self.comp_label.set_markup(markup)
            self.comp_overlay.show()
            self.comp_label.show()
            self._update_caret_overlay()
        else:
            self._caret_byte_idx = None
            self.comp_overlay.hide()
            self.comp_label.hide()
            self.caret_bar.hide()

        # Row 2 (Middle): Candidate strip directly beneath composition
        for child in self.cand_box.get_children():
            self.cand_box.remove(child)

        candidates = snap.get("candidates") or []
        has_visible_cands = bool(show_candidates and isinstance(candidates, list) and candidates)
        if has_visible_cands:
            page_size = int(snap.get("page_size", 9))
            eff_page_size = page_size if 1 <= page_size <= 10 else 9
            cand_idx = int(snap.get("candidate_idx", 0))
            clamped_idx = cand_idx if 0 <= cand_idx < len(candidates) else 0
            page_num = clamped_idx // eff_page_size
            total_pages = (len(candidates) + eff_page_size - 1) // eff_page_size
            page_start = page_num * eff_page_size
            page_end = min(len(candidates), page_start + eff_page_size)
            quick_key_mode = snap.get("quick_key_mode", "1234")
            labels = (
                ["a", "s", "d", "f", "g", "h", "j", "k", "l", ";"]
                if quick_key_mode == "asdf"
                else ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"]
            )
            self.meta_label.set_text(
                f"第 {page_num + 1}/{total_pages} 頁 · PgUp/PgDn 翻頁 · Esc 關閉"
            )

            for offset, global_idx in enumerate(range(page_start, page_end)):
                lbl_key = labels[offset] if offset < len(labels) else str(offset + 1)
                word_esc = GLib.markup_escape_text(str(candidates[global_idx]))
                item_markup = (
                    f'<span foreground="#D2AE6D" weight="bold">{lbl_key}.</span> {word_esc}'
                )
                ev = Gtk.EventBox()
                ev.set_visible_window(False)
                lbl = Gtk.Label()
                lbl.set_markup(item_markup)
                lbl.get_style_context().add_class("ruhi-cand")
                if global_idx == clamped_idx:
                    lbl.get_style_context().add_class("ruhi-cand-active")
                ev.add(lbl)
                ev.connect("button-press-event", self._make_cand_click(global_idx))
                self.cand_box.pack_start(ev, False, False, 0)

            if inline_mode:
                self.cand_sep.hide()
            else:
                self.cand_sep.show()
            self.cand_box.show_all()
        else:
            status_msg = str(snap.get("status_message") or "").strip()
            sel_s = int(snap.get("selection_start", -1)) if composed else -1
            sel_e = int(snap.get("selection_end", -1)) if composed else -1
            if status_msg:
                self.meta_label.set_text(status_msg)
            elif sel_s >= 0 and sel_e > sel_s:
                self.meta_label.set_text("Enter 加／退詞 · Shift+Enter 抑制 · Esc 取消標記")
            elif inline_mode:
                self.meta_label.set_text("↓ 選字 · Enter 送出 · 點右側 ⚙ 開啟設定")
            elif self.display_mode == "floating_fixed":
                self.meta_label.set_text("↓ 選字 · ↑ 選詞 · Enter 送出 · 拖曳底部固定位置")
            elif self.drag_behavior == "switch_to_fixed":
                self.meta_label.set_text("↓ 選字 · ↑ 選詞 · Enter 送出 · 拖曳底部切換固定")
            else:
                self.meta_label.set_text("↓ 選字 · ↑ 選詞 · Enter 送出 · 拖曳底部可暫移")
            self.cand_sep.hide()
            self.cand_box.hide()

        # Row 3 (Bottom): Minimal status bar + Insert/Overwrite badge
        badge_text = f"如喜 · {mode_badge}{'·全' if fullwidth_mode else ''}"
        self.badge_label.set_text(badge_text)
        ctx_ins = self.ins_label.get_style_context()
        if self._insert_mode:
            self.ins_label.set_text("插入")
            ctx_ins.remove_class("ruhi-ovr")
            ctx_ins.add_class("ruhi-ins")
        else:
            self.ins_label.set_text("覆蓋")
            ctx_ins.remove_class("ruhi-ins")
            ctx_ins.add_class("ruhi-ovr")
        if not inline_mode or has_visible_cands:
            self.status_sep.show()
        else:
            self.status_sep.hide()
        self.status_ev.show_all()
        if has_buffer:
            self.lock_btn.show()
            self.rescue_btn.show()
        else:
            self.lock_btn.hide()
            self.rescue_btn.hide()
        self.settings_btn.show()

        self.card.show()
        self.win.show()
        self._schedule_layout()

    def _make_cand_click(self, global_idx: int) -> Callable[[Any, Any], bool]:
        def _handler(_widget: Any, event: Any) -> bool:
            if event.button == 1 and self._on_select_cb is not None:
                self._on_select_cb(global_idx)
                return True
            return False

        return _handler

    def hide(self) -> None:
        self._cancel_toast_timer()
        self._dragging = False
        self._drag_moved = False
        self._temp_drag_pos = None
        self.win.hide()

    def destroy(self) -> None:
        self._cancel_toast_timer()
        if self._reposition_idle_id is not None:
            GLib.source_remove(self._reposition_idle_id)
            self._reposition_idle_id = None
        self.win.destroy()


_SHARED_BRIDGE: Optional[RuhiSessionBridge] = None
_SHARED_DESK: Optional[RuhiInputDeskWindow] = None


def get_shared_bridge() -> RuhiSessionBridge:
    global _SHARED_BRIDGE
    if _SHARED_BRIDGE is None:
        _SHARED_BRIDGE = RuhiSessionBridge()
    return _SHARED_BRIDGE


def get_shared_desk(cfg: dict[str, Any]) -> Optional[RuhiInputDeskWindow]:
    global _SHARED_DESK
    if not GTK_AVAILABLE:
        return None
    if _SHARED_DESK is None:
        try:
            _SHARED_DESK = RuhiInputDeskWindow(cfg)
        except Exception as exc:
            log.exception("Failed to create RuhiInputDeskWindow, falling back to inline: %s", exc)
            return None
    return _SHARED_DESK


def close_shared_resources() -> None:
    global _SHARED_BRIDGE, _SHARED_DESK
    if _SHARED_DESK is not None:
        try:
            _SHARED_DESK.destroy()
        except Exception:
            pass
        _SHARED_DESK = None
    if _SHARED_BRIDGE is not None:
        _SHARED_BRIDGE.close()
        _SHARED_BRIDGE = None


close_shared_bridge = close_shared_resources


_KP_DIGITS = {
    IBus.KEY_KP_0: "0",
    IBus.KEY_KP_1: "1",
    IBus.KEY_KP_2: "2",
    IBus.KEY_KP_3: "3",
    IBus.KEY_KP_4: "4",
    IBus.KEY_KP_5: "5",
    IBus.KEY_KP_6: "6",
    IBus.KEY_KP_7: "7",
    IBus.KEY_KP_8: "8",
    IBus.KEY_KP_9: "9",
}

_KP_OPS = {
    IBus.KEY_KP_Add: "KP_Add",
    IBus.KEY_KP_Subtract: "KP_Subtract",
    IBus.KEY_KP_Multiply: "KP_Multiply",
    IBus.KEY_KP_Divide: "KP_Divide",
    IBus.KEY_KP_Equal: "KP_Equal",
}

_CTRL_PUNCT_CHARS = set(",.';:`~/?![]\\-=\"<>")


def map_key_to_ruhi(
    keyval: int,
    has_ctrl: bool,
    has_shift: bool,
    has_buffer: bool,
    fullwidth_mode: bool,
    keyboard_mode: str = "auto",
) -> str:
    kb_low = (keyboard_mode or "").strip().lower()
    is_en_mode = kb_low in ("english", "en", "latin", "western", "euro", "sanskrit")
    is_four_corner = kb_low in ("four_corner", "4corner", "fc")

    if has_ctrl:
        if has_buffer:
            if keyval == IBus.KEY_BackSpace and not has_shift:
                return "Ctrl+BackSpace"
            if keyval in (IBus.KEY_Delete, IBus.KEY_KP_Delete) and not has_shift:
                return "Ctrl+Delete"
            if keyval in (IBus.KEY_Return, IBus.KEY_KP_Enter) and not has_shift:
                return "Ctrl+Return"
            if keyval in (IBus.KEY_Up, IBus.KEY_KP_Up):
                return "Ctrl+Shift+Up" if has_shift else "Ctrl+Up"
            if keyval in (IBus.KEY_Down, IBus.KEY_KP_Down):
                return "Ctrl+Shift+Down" if has_shift else "Ctrl+Down"
            if keyval in (IBus.KEY_Left, IBus.KEY_KP_Left):
                return "Ctrl+Shift+Left" if has_shift else "Ctrl+Left"
            if keyval in (IBus.KEY_Right, IBus.KEY_KP_Right):
                return "Ctrl+Shift+Right" if has_shift else "Ctrl+Right"
            if keyval in (IBus.KEY_Home, IBus.KEY_KP_Home):
                return "Ctrl+Shift+Home" if has_shift else "Ctrl+Home"
            if keyval in (IBus.KEY_End, IBus.KEY_KP_End):
                return "Ctrl+Shift+End" if has_shift else "Ctrl+End"
            if keyval in (IBus.KEY_a, IBus.KEY_A) and not has_shift:
                return "Ctrl+A"
            if keyval in (IBus.KEY_l, IBus.KEY_L) and not has_shift:
                return "Ctrl+L"
            if keyval in (IBus.KEY_z, IBus.KEY_Z):
                return "Ctrl+Shift+Z" if has_shift else "Ctrl+Z"
            if keyval in (IBus.KEY_y, IBus.KEY_Y, IBus.KEY_r, IBus.KEY_R) and not has_shift:
                return "Ctrl+Y"
        # Forward Ctrl + punctuation only when desk has buffer and not in English mode
        if has_buffer and not is_en_mode and 0x21 <= keyval <= 0x7E:
            ch = chr(keyval)
            if ch in _CTRL_PUNCT_CHARS:
                return f"Ctrl+Shift+{ch}" if has_shift else f"Ctrl+{ch}"
        return ""

    if keyval in (IBus.KEY_Return, IBus.KEY_KP_Enter):
        if not has_buffer:
            return ""
        return "Shift+Return" if has_shift else "Return"

    if keyval == IBus.KEY_BackSpace:
        if not has_buffer:
            return ""
        return "Shift+BackSpace" if has_shift else "BackSpace"

    if keyval in (IBus.KEY_Delete, IBus.KEY_KP_Delete):
        return "Delete" if has_buffer else ""

    if keyval in (IBus.KEY_Insert, IBus.KEY_KP_Insert):
        return "Insert" if (has_buffer and not has_shift) else ""

    if keyval == IBus.KEY_Escape:
        return "Escape" if has_buffer else ""

    if keyval == IBus.KEY_Tab:
        if not has_buffer:
            return ""
        return "Shift+Tab" if has_shift else "Tab"

    if keyval == IBus.KEY_ISO_Left_Tab:
        return "Shift+Tab" if has_buffer else ""

    if keyval in (IBus.KEY_space, IBus.KEY_KP_Space):
        if not has_buffer and not fullwidth_mode:
            return ""
        return "Space"

    if keyval in (IBus.KEY_Up, IBus.KEY_KP_Up):
        return "Up" if has_buffer else ""

    if keyval in (IBus.KEY_Down, IBus.KEY_KP_Down):
        if not has_buffer:
            return ""
        return "Shift+Down" if has_shift else "Down"

    if keyval in (IBus.KEY_Left, IBus.KEY_KP_Left):
        if not has_buffer:
            return ""
        return "Shift+Left" if has_shift else "Left"

    if keyval in (IBus.KEY_Right, IBus.KEY_KP_Right):
        if not has_buffer:
            return ""
        return "Shift+Right" if has_shift else "Right"

    if keyval in (IBus.KEY_Home, IBus.KEY_KP_Home):
        if not has_buffer:
            return ""
        return "Shift+Home" if has_shift else "Home"

    if keyval in (IBus.KEY_End, IBus.KEY_KP_End):
        if not has_buffer:
            return ""
        return "Shift+End" if has_shift else "End"

    if keyval in (IBus.KEY_Page_Up, IBus.KEY_KP_Page_Up):
        return "PageUp" if has_buffer else ""

    if keyval in (IBus.KEY_Page_Down, IBus.KEY_KP_Page_Down):
        return "PageDown" if has_buffer else ""

    if keyval in (IBus.KEY_KP_Decimal, IBus.KEY_KP_Separator):
        return "KP_Decimal" if (has_buffer or is_four_corner) else ""

    if keyval in _KP_DIGITS:
        if has_buffer or fullwidth_mode or is_four_corner:
            return _KP_DIGITS[keyval]
        return ""

    if keyval in _KP_OPS:
        if has_buffer or is_four_corner:
            return _KP_OPS[keyval]
        return ""

    if 0x21 <= keyval <= 0x7E:
        return chr(keyval)

    return ""


class RuhiIBusEngine(IBus.Engine):
    __gtype_name__ = "RuhiIBusEngine"

    def __init__(self) -> None:
        super().__init__()
        self._bridge: Optional[RuhiSessionBridge] = None
        self._desk: Optional[RuhiInputDeskWindow] = None
        self._use_floating_desk: bool = GTK_AVAILABLE
        self._has_buffer: bool = False
        self._fullwidth_mode: bool = False
        self._mode_badge: str = "通"
        self._keyboard_mode: str = "auto"
        self._page_size: int = 9
        self._page_start: int = 0
        self._last_snap: Optional[dict[str, Any]] = None
        self._last_cfg_check_mono: float = 0.0
        self._shift_press_mono: Optional[float] = None
        self._shift_keyval: Optional[int] = None
        self._shift_tainted: bool = False

        self._prop_list = IBus.PropList()
        self._mode_prop = IBus.Property(
            key="InputMode",
            prop_type=IBus.PropType.NORMAL,
            label=IBus.Text.new_from_string("如喜模式：通（CapsLock 切換）"),
            icon="",
            tooltip=IBus.Text.new_from_string("切換中／歐模式（CapsLock）"),
            sensitive=True,
            visible=True,
            state=IBus.PropState.UNCHECKED,
            sub_props=None,
        )
        self._mode_prop.set_symbol(IBus.Text.new_from_string("通"))
        self._prop_list.append(self._mode_prop)

        self._cycle_prop = IBus.Property(
            key="CycleMode",
            prop_type=IBus.PropType.NORMAL,
            label=IBus.Text.new_from_string("循環鍵盤模式（Ctrl+CapsLock）"),
            icon="",
            tooltip=IBus.Text.new_from_string("依序切換已啟用鍵盤模式"),
            sensitive=True,
            visible=True,
            state=IBus.PropState.UNCHECKED,
            sub_props=None,
        )
        self._prop_list.append(self._cycle_prop)

        self._desk_prop = IBus.Property(
            key="DeskMode",
            prop_type=IBus.PropType.TOGGLE,
            label=IBus.Text.new_from_string("如喜懸浮輸入座模式"),
            icon="",
            tooltip=IBus.Text.new_from_string("切換三層懸浮輸入座／系統行內組字"),
            sensitive=GTK_AVAILABLE,
            visible=True,
            state=IBus.PropState.CHECKED if GTK_AVAILABLE else IBus.PropState.UNCHECKED,
            sub_props=None,
        )
        self._prop_list.append(self._desk_prop)

        self._fullwidth_prop = IBus.Property(
            key="FullWidth",
            prop_type=IBus.PropType.TOGGLE,
            label=IBus.Text.new_from_string("全形模式（Shift+Space）"),
            icon="",
            tooltip=IBus.Text.new_from_string("切換半形／全形"),
            sensitive=True,
            visible=True,
            state=IBus.PropState.UNCHECKED,
            sub_props=None,
        )
        self._prop_list.append(self._fullwidth_prop)

        self._settings_prop = IBus.Property(
            key="OpenSettings",
            prop_type=IBus.PropType.NORMAL,
            label=IBus.Text.new_from_string("⚙ 如喜偏好設定中心..."),
            icon="",
            tooltip=IBus.Text.new_from_string(
                "開啟統一跨平台偏好設定中心（外觀、鍵盤、自訂詞庫與進階設定）"
            ),
            sensitive=True,
            visible=True,
            state=IBus.PropState.UNCHECKED,
            sub_props=None,
        )
        self._prop_list.append(self._settings_prop)

    def _ensure_bridge(self) -> Optional[RuhiSessionBridge]:
        if self._bridge is None:
            try:
                self._bridge = get_shared_bridge()
                mode_cfg = str(
                    self._bridge.config_dict.get("input_display_mode", "smart_auto")
                ).strip().lower()
                self._use_floating_desk = GTK_AVAILABLE and (mode_cfg != "inline_underline")
                if GTK_AVAILABLE:
                    self._desk = get_shared_desk(self._bridge.config_dict)
                    if self._desk is None:
                        self._use_floating_desk = False
                    else:
                        self._desk.set_open_settings_cb(self._open_settings)
                        self._desk.set_save_fixed_pos_cb(self._bridge.save_desk_position)
                snap = self._bridge.get_state()
                if snap:
                    self._sync_cached_state(snap)
            except Exception as exc:
                log.exception("Failed to initialize RuhI session bridge: %s", exc)
                return None
        return self._bridge

    def _maybe_reload_config(self, force: bool = False) -> None:
        bridge = self._bridge
        if bridge is None:
            return
        now = time.monotonic()
        if not force and (now - self._last_cfg_check_mono) < 1.0:
            return
        self._last_cfg_check_mono = now
        snap = bridge.reload_config_if_changed()
        if snap is None:
            return
        mode_cfg = str(
            bridge.config_dict.get("input_display_mode", "smart_auto")
        ).strip().lower()
        self._use_floating_desk = GTK_AVAILABLE and (mode_cfg != "inline_underline")
        if self._desk is not None:
            self._desk.apply_config(bridge.config_dict)
            self._desk.set_open_settings_cb(self._open_settings)
            self._desk.set_save_fixed_pos_cb(bridge.save_desk_position)
        elif GTK_AVAILABLE:
            self._desk = get_shared_desk(bridge.config_dict)
            if self._desk is not None:
                self._desk.set_open_settings_cb(self._open_settings)
                self._desk.set_save_fixed_pos_cb(bridge.save_desk_position)
        self._sync_cached_state(snap)
        self._refresh_status_props()

    def _sync_cached_state(self, snap: dict[str, Any]) -> None:
        self._has_buffer = bool(snap.get("has_buffer", False))
        self._fullwidth_mode = bool(snap.get("fullwidth_mode", False))
        badge = snap.get("mode_badge")
        if isinstance(badge, str) and badge:
            self._mode_badge = badge
        km = snap.get("keyboard_mode")
        if isinstance(km, str) and km:
            self._keyboard_mode = km

    def _refresh_status_props(self) -> None:
        sym = f"{self._mode_badge}·全" if self._fullwidth_mode else self._mode_badge
        self._mode_prop.set_symbol(IBus.Text.new_from_string(sym))
        mode_sw = "capslock_and_long_shift"
        if self._bridge is not None:
            mode_sw = normalize_mode_switch_key(self._bridge.config_dict.get("mode_switch_key"))
        if mode_sw == "shift":
            switch_hint = "單按 Shift 切換"
        elif mode_sw == "capslock":
            switch_hint = "CapsLock 切換"
        else:
            switch_hint = "CapsLock／長按 Shift 切換"
        self._mode_prop.set_label(
            IBus.Text.new_from_string(f"如喜模式：{sym}（{switch_hint}）")
        )
        self._desk_prop.set_state(
            IBus.PropState.CHECKED if self._use_floating_desk else IBus.PropState.UNCHECKED
        )
        self._fullwidth_prop.set_state(
            IBus.PropState.CHECKED if self._fullwidth_mode else IBus.PropState.UNCHECKED
        )
        self.update_property(self._mode_prop)
        self.update_property(self._desk_prop)
        self.update_property(self._fullwidth_prop)

    def _clear_ui(self) -> None:
        self.hide_preedit_text()
        self.hide_auxiliary_text()
        self.hide_lookup_table()
        if self._desk is not None:
            self._desk.hide()

    def _on_desk_candidate_clicked(self, global_idx: int) -> None:
        bridge = self._ensure_bridge()
        if bridge is not None:
            self._apply_snapshot(bridge.select_candidate(global_idx))

    def _on_desk_action_clicked(self, key_name: str) -> None:
        bridge = self._ensure_bridge()
        if bridge is not None:
            self._apply_snapshot(bridge.process_key(key_name))

    def _apply_snapshot(self, snap: Optional[dict[str, Any]], is_mode_toggle: bool = False) -> None:
        if not snap:
            return

        prev_badge = self._mode_badge
        prev_fw = self._fullwidth_mode
        self._last_snap = snap
        self._sync_cached_state(snap)

        committed = snap.get("committed_chunk", "")
        if isinstance(committed, str) and committed:
            self.commit_text(IBus.Text.new_from_string(committed))

        if self._use_floating_desk and self._desk is not None:
            self.hide_preedit_text()
            self.hide_auxiliary_text()
            self.hide_lookup_table()
            if (
                is_mode_toggle
                and not self._has_buffer
                and not snap.get("show_candidates", False)
            ):
                self._desk.show_mode_toast(self._mode_badge, self._fullwidth_mode)
            else:
                self._desk.update(
                    snap,
                    self._mode_badge,
                    self._fullwidth_mode,
                    self._on_desk_candidate_clicked,
                    self._on_desk_action_clicked,
                )
        elif self._desk is not None:
            self._update_inline_preedit_only(snap)
            self.hide_auxiliary_text()
            self.hide_lookup_table()
            if (
                is_mode_toggle
                and not self._has_buffer
                and not snap.get("show_candidates", False)
            ):
                self._desk.show_mode_toast(self._mode_badge, self._fullwidth_mode)
            else:
                self._desk.update(
                    snap,
                    self._mode_badge,
                    self._fullwidth_mode,
                    self._on_desk_candidate_clicked,
                    self._on_desk_action_clicked,
                    inline_mode=True,
                )
        else:
            self._apply_inline_ibus_ui(snap)

        if prev_badge != self._mode_badge or prev_fw != self._fullwidth_mode:
            self._refresh_status_props()

    def _update_inline_preedit_only(self, snap: dict[str, Any]) -> tuple[str, int, int]:
        has_buffer = self._has_buffer
        composed = snap.get("composed", "") or ""
        preedit_raw = snap.get("preedit", "") or ""
        display_text = composed if composed else preedit_raw
        sel_start = -1
        sel_end = -1

        if has_buffer and display_text:
            text_len = len(display_text)
            cursor_pos = int(snap.get("cursor_pos", text_len))
            cursor_pos = max(0, min(cursor_pos, text_len))
            sel_start = int(snap.get("selection_start", -1))
            sel_end = int(snap.get("selection_end", -1))

            ib_text = IBus.Text.new_from_string(display_text)
            attrs = IBus.AttrList()
            attrs.append(IBus.attr_underline_new(IBus.AttrUnderline.SINGLE, 0, text_len))
            if composed and sel_start >= 0 and sel_end > sel_start:
                s = max(0, min(sel_start, text_len))
                e = max(s, min(sel_end, text_len))
                if e > s:
                    attrs.append(IBus.attr_background_new(0xD2AE6D, s, e))
                    attrs.append(IBus.attr_foreground_new(0x111111, s, e))
            ib_text.set_attributes(attrs)
            self.update_preedit_text_with_mode(
                ib_text, cursor_pos, True, IBus.PreeditFocusMode.COMMIT
            )
        else:
            self.hide_preedit_text()
        return (composed, sel_start, sel_end)

    def _apply_inline_ibus_ui(self, snap: dict[str, Any]) -> None:
        has_buffer = self._has_buffer
        show_candidates = bool(snap.get("show_candidates", False))
        composed, sel_start, sel_end = self._update_inline_preedit_only(snap)

        status_msg = str(snap.get("status_message") or "").strip()
        if has_buffer or show_candidates or status_msg:
            if status_msg:
                aux = f"[如喜 | {self._mode_badge}{'·全' if self._fullwidth_mode else ''}] {status_msg}"
            elif composed and sel_start >= 0 and sel_end > sel_start:
                aux = f"[如喜 | {self._mode_badge}{'·全' if self._fullwidth_mode else ''}] Enter 加／退詞 · Shift+Enter 抑制"
            else:
                aux = f"[如喜 | {self._mode_badge}{'·全' if self._fullwidth_mode else ''}] 設定：系統列輸入法選單 → ⚙ 如喜偏好設定中心"
            self.update_auxiliary_text(IBus.Text.new_from_string(aux), True)
        else:
            self.hide_auxiliary_text()

        candidates = snap.get("candidates") or []
        if show_candidates and isinstance(candidates, list) and candidates:
            page_size = int(snap.get("page_size", 9))
            eff_page_size = page_size if 1 <= page_size <= 10 else 9
            cand_idx = int(snap.get("candidate_idx", 0))
            clamped_idx = cand_idx if 0 <= cand_idx < len(candidates) else 0
            quick_key_mode = snap.get("quick_key_mode", "1234")

            self._page_size = eff_page_size
            self._page_start = (clamped_idx // eff_page_size) * eff_page_size

            table = IBus.LookupTable.new(eff_page_size, 0, True, True)
            table.set_orientation(IBus.Orientation.HORIZONTAL)
            labels = (
                ["a", "s", "d", "f", "g", "h", "j", "k", "l", ";"]
                if quick_key_mode == "asdf"
                else ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"]
            )
            for lbl in labels[:eff_page_size]:
                table.append_label(IBus.Text.new_from_string(lbl))
            for cand in candidates:
                table.append_candidate(IBus.Text.new_from_string(str(cand)))
            table.set_cursor_pos(clamped_idx)
            self.update_lookup_table(table, True)
        else:
            self.hide_lookup_table()

    def do_set_cursor_location(self, x: int, y: int, w: int, h: int) -> None:
        if self._desk is not None:
            self._desk.set_cursor_location(x, y, w, h)

    def do_enable(self) -> None:
        bridge = self._ensure_bridge()
        self.register_properties(self._prop_list)
        if bridge:
            snap = bridge.get_state()
            if snap and snap.get("has_buffer"):
                self._apply_snapshot(snap)
        self._refresh_status_props()

    def _clear_shift_tap_state(self) -> None:
        self._shift_press_mono = None
        self._shift_keyval = None
        self._shift_tainted = False

    def do_disable(self) -> None:
        self._clear_shift_tap_state()
        self._clear_ui()

    def do_focus_in(self) -> None:
        bridge = self._ensure_bridge()
        self._maybe_reload_config(force=True)
        self.register_properties(self._prop_list)
        if bridge:
            snap = bridge.get_state()
            if snap and snap.get("has_buffer"):
                self._apply_snapshot(snap)
        self._refresh_status_props()

    def do_focus_out(self) -> None:
        self._clear_shift_tap_state()
        self._clear_ui()

    def do_reset(self) -> None:
        # GNOME 螢幕擷取、切換輸入法或焦點短暫跳脫會觸發 IBus reset；
        # 僅隱藏浮動視窗與預編 UI，絕不清空共享輸入座草稿（顯式清除請按 Escape）。
        self._clear_ui()

    def do_property_activate(self, prop_name: str, state: int) -> None:
        bridge = self._ensure_bridge()
        if not bridge:
            return
        if prop_name == "InputMode":
            self._apply_snapshot(bridge.toggle_mode(), is_mode_toggle=True)
        elif prop_name == "CycleMode":
            self._apply_snapshot(bridge.cycle_mode(True), is_mode_toggle=True)
        elif prop_name == "FullWidth":
            self._apply_snapshot(bridge.toggle_fullwidth(), is_mode_toggle=True)
        elif prop_name == "DeskMode" and GTK_AVAILABLE:
            self._use_floating_desk = not self._use_floating_desk
            if self._desk is None:
                self._desk = get_shared_desk(bridge.config_dict)
            if self._desk is not None:
                self._desk.set_open_settings_cb(self._open_settings)
                self._desk.set_save_fixed_pos_cb(bridge.save_desk_position)
            self._clear_ui()
            self._apply_snapshot(bridge.get_state())
            self._refresh_status_props()
        elif prop_name == "OpenSettings":
            self._open_settings()

    def _open_settings(self) -> None:
        exe = self._find_settings_executable()
        if exe:
            try:
                subprocess.Popen([exe], start_new_session=True)
            except Exception as exc:
                log.warning("Failed to launch %s: %s", exe, exc)
        else:
            log.warning("ruhi-settings binary not found")

    @staticmethod
    def _find_settings_executable() -> Optional[str]:
        candidates = [
            Path.home() / ".local" / "bin" / "ruhi-settings",
            Path("/usr/local/bin/ruhi-settings"),
            Path("/usr/bin/ruhi-settings"),
            Path(__file__).resolve().parents[2] / "ruhi-settings" / "target" / "release" / "ruhi-settings",
        ]
        for p in candidates:
            if p.is_file() and os.access(p, os.X_OK):
                return str(p)
        return shutil.which("ruhi-settings")

    def do_candidate_clicked(self, index: int, button: int, state: int) -> None:
        bridge = self._ensure_bridge()
        if not bridge:
            return
        global_idx = self._page_start + int(index)
        self._apply_snapshot(bridge.select_candidate(global_idx))

    def do_page_up(self) -> None:
        bridge = self._ensure_bridge()
        if bridge and self._has_buffer:
            self._apply_snapshot(bridge.process_key("PageUp"))

    def do_page_down(self) -> None:
        bridge = self._ensure_bridge()
        if bridge and self._has_buffer:
            self._apply_snapshot(bridge.process_key("PageDown"))

    def do_process_key_event(self, keyval: int, keycode: int, state: int) -> bool:
        is_release = bool(state & IBus.ModifierType.RELEASE_MASK)
        has_ctrl = bool(state & IBus.ModifierType.CONTROL_MASK)
        has_shift = bool(state & IBus.ModifierType.SHIFT_MASK)
        has_alt = bool(state & IBus.ModifierType.MOD1_MASK)
        has_super = bool(
            state
            & (
                IBus.ModifierType.SUPER_MASK
                | IBus.ModifierType.META_MASK
                | IBus.ModifierType.MOD4_MASK
            )
        )
        has_lock = bool(state & IBus.ModifierType.LOCK_MASK)

        is_shift_key = keyval in (IBus.KEY_Shift_L, IBus.KEY_Shift_R)
        if is_shift_key:
            if not is_release:
                if has_ctrl or has_alt or has_super:
                    self._shift_tainted = True
                elif self._shift_press_mono is None:
                    self._shift_press_mono = time.monotonic()
                    self._shift_keyval = keyval
                    self._shift_tainted = False
                elif self._shift_keyval != keyval:
                    self._shift_tainted = True
                return False

            press_t = self._shift_press_mono
            orig_kv = self._shift_keyval
            tainted = self._shift_tainted
            self._clear_shift_tap_state()
            if (
                press_t is not None
                and orig_kv == keyval
                and not has_ctrl
                and not has_alt
                and not has_super
            ):
                bridge = self._ensure_bridge()
                if bridge:
                    self._maybe_reload_config(force=False)
                    mode_sw = normalize_mode_switch_key(
                        bridge.config_dict.get("mode_switch_key")
                    )
                    held_sec = time.monotonic() - press_t
                    if evaluate_shift_release(mode_sw, held_sec, tainted):
                        snap = bridge.toggle_mode()
                        if snap:
                            self._apply_snapshot(snap, is_mode_toggle=True)
                            return True
            return False

        if is_release:
            return False

        if self._shift_press_mono is not None:
            self._shift_tainted = True

        if has_alt or has_super:
            return False

        bridge = self._ensure_bridge()
        if not bridge:
            return False
        self._maybe_reload_config(force=False)

        mode_sw = normalize_mode_switch_key(bridge.config_dict.get("mode_switch_key"))
        capslock_cfg = (
            str(bridge.config_dict.get("capslock_switch", "english_direct"))
            .strip()
            .lower()
        )
        capslock_managed = mode_sw != "shift" and capslock_cfg != "none"

        # CapsLock switches Chinese <-> English / cycles enabled modes
        if keyval == IBus.KEY_Caps_Lock:
            if not has_ctrl and not has_shift and not capslock_managed:
                return False
            if has_ctrl and not has_shift:
                snap = bridge.cycle_mode(True)
            elif has_shift and not has_ctrl:
                snap = bridge.cycle_mode(False)
            elif not has_ctrl and not has_shift:
                snap = bridge.toggle_mode()
            else:
                return False
            if snap:
                self._apply_snapshot(snap, is_mode_toggle=True)
                return True
            return False

        # Shift + Space toggles fullwidth / halfwidth
        if keyval == IBus.KEY_space and has_shift and not has_ctrl:
            if not bool(bridge.config_dict.get("shift_space_toggle_fullwidth", True)):
                return False
            snap = bridge.toggle_fullwidth()
            if snap:
                self._apply_snapshot(snap, is_mode_toggle=True)
                return True
            return False

        # Neutralize stray XKB CapsLock state only when RuhI manages CapsLock
        eff_keyval = keyval
        if has_lock and capslock_managed:
            if 0x41 <= eff_keyval <= 0x5A and not has_shift:
                eff_keyval += 32
            elif 0x61 <= eff_keyval <= 0x7A and has_shift:
                eff_keyval -= 32

        # Clipboard parity inside Input Desk (Ctrl+C/X/V, Ctrl+Insert, Shift+Delete, Shift+Insert)
        if self._has_buffer and GTK_AVAILABLE:
            is_copy = (
                has_ctrl
                and not has_shift
                and eff_keyval
                in (IBus.KEY_c, IBus.KEY_C, IBus.KEY_Insert, IBus.KEY_KP_Insert)
            )
            is_cut_ctrl = (
                has_ctrl and not has_shift and eff_keyval in (IBus.KEY_x, IBus.KEY_X)
            )
            is_cut_shift = (
                not has_ctrl
                and has_shift
                and eff_keyval in (IBus.KEY_Delete, IBus.KEY_KP_Delete)
            )
            is_paste = (
                has_ctrl and not has_shift and eff_keyval in (IBus.KEY_v, IBus.KEY_V)
            ) or (
                not has_ctrl
                and has_shift
                and eff_keyval in (IBus.KEY_Insert, IBus.KEY_KP_Insert)
            )
            if is_copy or is_cut_ctrl or is_cut_shift or is_paste:
                snap_cur = self._last_snap or bridge.get_state() or {}
                comp_cur = snap_cur.get("composed", "") or ""
                sel_s = int(snap_cur.get("selection_start", -1))
                sel_e = int(snap_cur.get("selection_end", -1))
                show_cands = bool(snap_cur.get("show_candidates", False))
                has_manual_sel = (
                    not show_cands
                    and sel_s >= 0
                    and sel_e > sel_s
                    and sel_e <= len(comp_cur)
                )
                cb = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
                if is_copy:
                    if has_manual_sel:
                        cb.set_text(comp_cur[sel_s:sel_e], -1)
                        cb.store()
                        return True
                    self._apply_snapshot(bridge.reset())
                    return True
                if is_cut_ctrl or (is_cut_shift and has_manual_sel):
                    if has_manual_sel:
                        cb.set_text(comp_cur[sel_s:sel_e], -1)
                        cb.store()
                        self._apply_snapshot(bridge.process_key("Delete"))
                    return True
                if is_paste:
                    pasted = cb.wait_for_text()
                    if pasted:
                        self._apply_snapshot(bridge.paste_text(pasted))
                    return True

        ruhi_key = map_key_to_ruhi(
            eff_keyval,
            has_ctrl,
            has_shift,
            self._has_buffer,
            self._fullwidth_mode,
            self._keyboard_mode,
        )
        if not ruhi_key:
            # Global Ctrl protection when Input Desk is active (matches Windows TSF)
            if has_ctrl and self._has_buffer:
                return True
            return False

        snap = bridge.process_key(ruhi_key)
        if not snap:
            return False

        if ruhi_key in ("Down", "Up", "Shift+Down", "Tab", "PageUp", "PageDown"):
            log.info(
                "Nav key=%s action=%s show_cands=%s n_cands=%d mode=%s",
                ruhi_key,
                snap.get("action"),
                snap.get("show_candidates"),
                len(snap.get("candidates") or []),
                snap.get("keyboard_mode"),
            )

        action = snap.get("action", "")
        has_buf_after = bool(snap.get("has_buffer", False))
        committed = snap.get("committed_chunk", "")

        if action == "none" and not has_buf_after and not committed:
            if has_lock and capslock_managed and not has_ctrl and 0x21 <= eff_keyval <= 0x7E:
                self.commit_text(IBus.Text.new_from_string(chr(eff_keyval)))
                return True
            return False

        self._apply_snapshot(snap)
        return True


class RuhiIBusApp:
    @staticmethod
    def _resolve_icon_path() -> str:
        candidates = [
            Path.home() / ".local" / "share" / "icons" / "hicolor" / "128x128" / "apps" / "ruhi.png",
            Path("/usr/share/icons/hicolor/128x128/apps/ruhi.png"),
            Path(__file__).resolve().parents[2] / "assets" / "ruhi.png",
            Path.home() / ".local" / "share" / "icons" / "hicolor" / "scalable" / "apps" / "ruhi.svg",
            Path("/usr/share/icons/hicolor/scalable/apps/ruhi.svg"),
            Path(__file__).resolve().parents[2] / "LOGO.svg",
        ]
        for p in candidates:
            if p.is_file():
                return str(p)
        return "ruhi"

    def __init__(self, exec_by_ibus: bool) -> None:
        self._bus_watchdog_id: Optional[int] = None
        if exec_by_ibus:
            _arm_linux_parent_death_signal()
        self._bus_setup(exec_by_ibus)

    def _bus_setup(self, exec_by_ibus: bool) -> None:
        IBus.init()
        self.use_gtk_loop = GTK_AVAILABLE
        self.mainloop = None if self.use_gtk_loop else GLib.MainLoop()
        self.bus = IBus.Bus()
        self.bus.connect("disconnected", self._on_disconnected)
        self.factory = IBus.Factory.new(self.bus.get_connection())
        self.factory.add_engine("ruhi", GObject.type_from_name("RuhiIBusEngine"))

        if exec_by_ibus:
            self.bus.request_name("org.freedesktop.IBus.RuhI", 0)
        else:
            comp = IBus.Component.new(
                "org.freedesktop.IBus.RuhI",
                "RuhI (如喜) Universal Chinese Input Method",
                "0.9.26.12.16",
                "Apache-2.0",
                "RuhOS Community",
                "https://github.com/Yuktesha/ruhi",
                "",
                "ibus-ruhi",
            )
            engine = IBus.EngineDesc.new(
                "ruhi",
                "RuhI (如喜)",
                "如喜（RuhI）智慧型中文／多語輸入法",
                "zh_TW",
                "Apache-2.0",
                "RuhOS Community",
                self._resolve_icon_path(),
                "us",
            )
            comp.add_engine(engine)
            self.bus.register_component(comp)

    def _on_disconnected(self, _bus: IBus.Bus) -> None:
        log.info("IBus bus disconnected signal received; quitting engine")
        self._quit()

    def _check_bus_alive(self) -> bool:
        try:
            if not self.bus.is_connected():
                log.warning("IBus bus is no longer connected; exiting engine")
                self._bus_watchdog_id = None
                self._quit()
                return False
        except Exception as exc:
            log.warning("IBus bus watchdog error (%s); exiting engine", exc)
            self._bus_watchdog_id = None
            self._quit()
            return False
        return True

    def run(self) -> None:
        signal.signal(signal.SIGTERM, lambda *_: self._quit())
        signal.signal(signal.SIGINT, lambda *_: self._quit())
        if hasattr(signal, "SIGHUP"):
            signal.signal(signal.SIGHUP, lambda *_: self._quit())
        self._bus_watchdog_id = GLib.timeout_add_seconds(5, self._check_bus_alive)
        try:
            if self.use_gtk_loop:
                Gtk.main()
            elif self.mainloop is not None:
                self.mainloop.run()
        finally:
            close_shared_resources()

    def _quit(self) -> None:
        if self._bus_watchdog_id is not None:
            try:
                GLib.source_remove(self._bus_watchdog_id)
            except Exception:
                pass
            self._bus_watchdog_id = None
        close_shared_resources()
        if self.use_gtk_loop:
            if Gtk.main_level() > 0:
                Gtk.main_quit()
        elif self.mainloop is not None and self.mainloop.is_running():
            self.mainloop.quit()


def _self_test() -> int:
    # 1. Auto desk font scaling assertions across 768p / 1080p / 1440p / 2160p
    assert compute_auto_desk_defaults(1366, 768) == (22, 16, 18)
    assert compute_auto_desk_defaults(1920, 1080) == (26, 19, 22)
    assert compute_auto_desk_defaults(2560, 1440) == (35, 25, 25)
    assert compute_auto_desk_defaults(3840, 2160) == (50, 32, 25)
    assert compute_effective_max_comp_chars(3072, 64, 15) == 15
    assert compute_effective_max_comp_chars(1366, 64, 25) == 18

    # 2. Mode switch key normalization & Shift release evaluator assertions
    assert normalize_mode_switch_key(None) == "capslock_and_long_shift"
    assert normalize_mode_switch_key("caps") == "capslock"
    assert normalize_mode_switch_key("shift") == "shift"
    assert not evaluate_shift_release("capslock", 0.50, False)
    assert evaluate_shift_release("shift", 0.05, False)
    assert not evaluate_shift_release("shift", 0.05, True)
    assert not evaluate_shift_release("capslock_and_long_shift", 0.15, False)
    assert evaluate_shift_release("capslock_and_long_shift", 0.36, False)
    assert not evaluate_shift_release("capslock_and_long_shift", 0.50, True)

    # 3. Fixed desk config parsing & position resolution assertions
    assert parse_fixed_desk_pos({}) is None
    assert parse_fixed_desk_pos({"desk_x": True, "desk_y": 200}) is None
    assert parse_fixed_desk_pos({"desk_x": 410, "desk_y": 620.4}) == (410, 620)

    mon = (0, 0, 1920, 1080)
    win = (400, 140)
    caret = (300, 200, 2, 24)
    # Switching back to smart_auto / floating_follow with a saved fixed_pos and cleared temp_drag_pos follows caret
    assert resolve_desk_position("smart_auto", (500, 300), None, True, caret, mon, win, 15, 64) == (300, 228)
    assert resolve_desk_position("floating_follow", (500, 300), None, True, caret, mon, win, 15, 64) == (300, 228)
    # Temporary drag during an active composition overrides caret until cleared
    assert resolve_desk_position("smart_auto", (500, 300), (650, 400), True, caret, mon, win, 15, 64) == (650, 400)
    # floating_fixed uses fixed_pos even when valid caret is present; None falls back to bottom-center anchor
    assert resolve_desk_position("floating_fixed", (500, 300), None, True, caret, mon, win, 15, 64) == (500, 300)
    fb_pos = resolve_desk_position("floating_fixed", None, None, True, caret, mon, win, 15, 64)
    assert fb_pos != (300, 228) and fb_pos[1] == 1080 - 140 - 110
    # Caret near bottom flips desk above caret
    assert resolve_desk_position("smart_auto", None, None, True, (300, 980, 2, 24), mon, win, 15, 64) == (300, 980 - 140 - 4)
    # Clamping to monitor bounds
    assert resolve_desk_position("floating_fixed", (-50, 5000), None, False, (0, 0, 0, 0), mon, win, 15, 64) == (8, 1080 - 140 - 8)
    assert resolve_desk_position("floating_fixed", (5000, -20), None, False, (0, 0, 0, 0), mon, win, 15, 64) == (1920 - 400 - 8, 8)
    # inline_underline follows caret even if fixed_pos is set
    assert resolve_desk_position("inline_underline", (500, 300), None, True, caret, mon, win, 15, 64) == (300, 228)

    # 3b. Drag behavior normalization & release state-transition assertions
    assert normalize_desk_drag_behavior(None) == "temp_nudge"
    assert normalize_desk_drag_behavior("temp_nudge") == "temp_nudge"
    assert normalize_desk_drag_behavior("switch_to_fixed") == "switch_to_fixed"
    assert normalize_desk_drag_behavior("pin_on_drag") == "switch_to_fixed"
    assert normalize_desk_drag_behavior("unknown") == "temp_nudge"

    assert evaluate_desk_drag_release("smart_auto", "temp_nudge", (100, 100), (620, 410), True) == (
        "smart_auto",
        (100, 100),
        (620, 410),
        None,
    )
    assert evaluate_desk_drag_release("smart_auto", "switch_to_fixed", (100, 100), (620, 410), True) == (
        "floating_fixed",
        (620, 410),
        None,
        (620, 410, True),
    )
    assert evaluate_desk_drag_release("floating_follow", "switch_to_fixed", None, (700, 500), True) == (
        "floating_fixed",
        (700, 500),
        None,
        (700, 500, True),
    )
    assert evaluate_desk_drag_release("inline_underline", "switch_to_fixed", (100, 100), (620, 410), True) == (
        "inline_underline",
        (100, 100),
        (620, 410),
        None,
    )
    assert evaluate_desk_drag_release("floating_fixed", "temp_nudge", (620, 410), None, True) == (
        "floating_fixed",
        (620, 410),
        None,
        (620, 410, False),
    )
    assert evaluate_desk_drag_release("smart_auto", "switch_to_fixed", (100, 100), (620, 410), False) == (
        "smart_auto",
        (100, 100),
        (620, 410),
        None,
    )

    # 3c. Unified Rust SSOT theme palette tokens via libruhi_session.so
    assert _get_desk_ui_lib() is not None, "libruhi_session.so must expose ruhi_desk_* C-ABI"
    dark_css = get_desk_theme_css(True, 85)
    light_css = get_desk_theme_css(False, 85)
    assert dark_css["border"] == "#A38552", f"unexpected dark border: {dark_css}"
    assert light_css["border"] == "#B0863E", f"unexpected light border: {light_css}"
    assert dark_css["bg"] == "rgba(18, 20, 26, 0.85)"

    # 4. Session C-ABI typing + commit sanity check
    bridge = get_shared_bridge()
    try:
        st0 = bridge.get_state()
        assert st0 is not None, "get_state returned None"
        st = None
        for k in ("b", "j", "6", "v", "u", "3"):
            st = bridge.process_key(k)
        assert st is not None and st.get("composed") == "如喜", f"unexpected composed: {st}"
        st_commit = bridge.process_key("Return")
        assert st_commit is not None and st_commit.get("committed_chunk") == "如喜", (
            f"unexpected commit: {st_commit}"
        )
        print(
            f"SELF_TEST_OK: mode={st0.get('keyboard_mode')} badge={st0.get('mode_badge')} "
            f"committed={st_commit.get('committed_chunk')}"
        )
        return 0
    finally:
        close_shared_resources()


def main() -> int:
    if "--test" in sys.argv:
        return _self_test()
    exec_by_ibus = "--ibus" in sys.argv
    app = RuhiIBusApp(exec_by_ibus=exec_by_ibus)
    app.run()
    return 0


if __name__ == "__main__":
    sys.exit(main())
