//! Windows 作業系統方言翻譯層 (`platform::windows`)

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

use super::{mask_vk_processkey_lparam, GuiResourceUsage, TitlebarColorSpec};

#[inline]
fn rgb_to_bgr_colorref(rgb: [u8; 3]) -> u32 {
    (rgb[0] as u32) | ((rgb[1] as u32) << 8) | ((rgb[2] as u32) << 16)
}

pub fn attach_parent_console_if_gui_subsystem() {
    #[cfg(not(debug_assertions))]
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}

pub fn apply_window_border_color_rgb(hwnd: isize, border_rgb: [u8; 3]) -> bool {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};

    if hwnd == 0 {
        return false;
    }
    const DWMWA_BORDER_COLOR: u32 = 34;
    let colorref = rgb_to_bgr_colorref(border_rgb);
    unsafe {
        let raw_hwnd = hwnd as HWND;
        let root = GetAncestor(raw_hwnd, GA_ROOT);
        let target = if !root.is_null() { root } else { raw_hwnd };
        DwmSetWindowAttribute(
            target,
            DWMWA_BORDER_COLOR,
            &colorref as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        ) == 0
    }
}

pub fn apply_titlebar_theme_with_border(spec: TitlebarColorSpec, border_rgb: Option<[u8; 3]>) {
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GetForegroundWindow, GA_ROOT};

    unsafe {
        let fg = GetForegroundWindow();
        if !fg.is_null() {
            let root = GetAncestor(fg, GA_ROOT);
            let hwnd = if !root.is_null() { root } else { fg };
            let dark_flag: i32 = if spec.dark_mode { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                hwnd,
                20,
                &dark_flag as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            let caption_color = rgb_to_bgr_colorref(spec.caption_rgb);
            let text_color = rgb_to_bgr_colorref(spec.text_rgb);
            let _ = DwmSetWindowAttribute(
                hwnd,
                35,
                &caption_color as *const u32 as *const _,
                std::mem::size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                36,
                &text_color as *const u32 as *const _,
                std::mem::size_of::<u32>() as u32,
            );
            if let Some(rgb) = border_rgb {
                let border_color = rgb_to_bgr_colorref(rgb);
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    34,
                    &border_color as *const u32 as *const _,
                    std::mem::size_of::<u32>() as u32,
                );
            }
        }
    }
}

pub fn detect_system_dark_mode() -> Option<bool> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    };

    let subkey_w: Vec<u16> =
        "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
    let val_w: Vec<u16> = "AppsUseLightTheme"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_READ,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return None;
        }
        let mut data: u32 = 0;
        let mut data_len: u32 = std::mem::size_of::<u32>() as u32;
        let mut reg_type: u32 = 0;
        let status = RegQueryValueExW(
            hkey,
            val_w.as_ptr(),
            std::ptr::null_mut(),
            &mut reg_type,
            (&mut data as *mut u32).cast::<u8>(),
            &mut data_len,
        );
        RegCloseKey(hkey);
        if status == ERROR_SUCCESS && reg_type == REG_DWORD {
            Some(data == 0)
        } else {
            None
        }
    }
}

pub fn detect_system_ui_language() -> &'static str {
    unsafe {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        let sys_lang = GetUserDefaultUILanguage();
        match sys_lang & 0x03FF {
            0x04 => "zh-TW",
            0x11 => "ja-JP",
            0x12 => "ko-KR",
            0x09 | 0x0C | 0x07 | 0x0A => "en-US",
            _ => "zh-TW",
        }
    }
}

pub fn open_url_or_path(target: &str) -> bool {
    unsafe {
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: *mut std::ffi::c_void,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }
        const SW_SHOWNORMAL: i32 = 1;
        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let file: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
        let res = ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
        res > 32
    }
}

pub fn open_text_file(path: &Path) -> bool {
    if Command::new("notepad.exe").arg(path).spawn().is_ok() {
        return true;
    }
    open_url_or_path(&path.to_string_lossy())
}

mod ime_guard {
    use super::*;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, EnumThreadWindows, GetClassNameW, GetWindowLongPtrW, IsWindowVisible,
        SetWindowLongPtrW, GWLP_WNDPROC, WM_KEYDOWN, WM_NCDESTROY, WM_SYSKEYDOWN, WNDPROC,
    };

    static ORIG_WNDPROCS: OnceLock<Mutex<HashMap<isize, isize>>> = OnceLock::new();

    fn map() -> &'static Mutex<HashMap<isize, isize>> {
        ORIG_WNDPROCS.get_or_init(|| Mutex::new(HashMap::new()))
    }

    unsafe extern "system" fn ime_vk_processkey_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let key = hwnd as isize;
        let orig = map()
            .lock()
            .ok()
            .and_then(|mut m| {
                if msg == WM_NCDESTROY {
                    m.remove(&key)
                } else {
                    m.get(&key).copied()
                }
            })
            .unwrap_or(0);

        if msg == WM_NCDESTROY && orig != 0 {
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, orig);
        }

        let effective_lparam = if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            mask_vk_processkey_lparam(wparam, lparam)
        } else {
            lparam
        };

        if orig != 0 {
            let orig_proc: WNDPROC = Some(std::mem::transmute::<
                isize,
                unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
            >(orig));
            CallWindowProcW(orig_proc, hwnd, msg, wparam, effective_lparam)
        } else {
            0
        }
    }

    unsafe extern "system" fn enum_thread_wnd_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let mut cls_buf = [0u16; 128];
        let len = GetClassNameW(hwnd, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
        if len > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..len as usize]);
            let lower = cls.to_ascii_lowercase();
            if lower == "ime" || lower == "msctfime ui" || lower == "cicmarshalwndclass" {
                return 1;
            }
        }
        let our_proc = ime_vk_processkey_wndproc as *const () as isize;
        let cur = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if cur == 0 || cur == our_proc {
            if cur == our_proc && lparam != 0 {
                let installed_ptr = lparam as *mut bool;
                *installed_ptr = true;
            }
            return 1;
        }
        let key = hwnd as isize;
        if let Ok(mut guard) = map().lock() {
            guard.insert(key, cur);
        }
        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, our_proc);
        if prev != 0 && prev != cur {
            if let Ok(mut guard) = map().lock() {
                guard.insert(key, prev);
            }
        }
        if prev != 0 && lparam != 0 {
            let installed_ptr = lparam as *mut bool;
            *installed_ptr = true;
        }
        1
    }

    pub fn install_on_current_thread() -> bool {
        let mut installed = false;
        unsafe {
            let _ = EnumThreadWindows(
                GetCurrentThreadId(),
                Some(enum_thread_wnd_proc),
                &mut installed as *mut bool as LPARAM,
            );
        }
        installed
    }
}

pub fn install_ime_processkey_guard() -> bool {
    ime_guard::install_on_current_thread()
}

pub fn app_config_dir(app_name: &str) -> Option<PathBuf> {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        if !appdata.is_empty() {
            return Some(PathBuf::from(appdata).join(app_name));
        }
    }
    dirs::config_dir().map(|d| d.join(app_name))
}

pub fn ui_cjk_font_paths() -> &'static [&'static str] {
    &[
        r"C:\Windows\Fonts\msjh.ttc",
        r"C:\Windows\Fonts\msjhbd.ttc",
        r"C:\Windows\Fonts\mingliu.ttc",
    ]
}

pub fn ui_symbol_font_paths() -> &'static [&'static str] {
    &[r"C:\Windows\Fonts\seguisym.ttf"]
}

pub fn configure_background_command(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

pub fn shared_library_candidates(base_name: &str) -> Vec<String> {
    vec![format!("lib{base_name}.dll"), format!("{base_name}.dll")]
}

pub fn query_gui_resource_usage() -> GuiResourceUsage {
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetGuiResources, GR_GDIOBJECTS, GR_USEROBJECTS,
    };
    unsafe {
        let proc = GetCurrentProcess();
        GuiResourceUsage {
            gdi_objects: GetGuiResources(proc, GR_GDIOBJECTS),
            user_objects: GetGuiResources(proc, GR_USEROBJECTS),
        }
    }
}
