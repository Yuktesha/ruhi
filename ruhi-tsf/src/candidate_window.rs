use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::panic::catch_unwind;
use windows_core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED, ODT_MENU};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use crate::logger;
use crate::service::RuhiConfig;

const WM_TRAYICON: u32 = WM_USER + 101;
const WM_SYNC_TRAY_MODE: u32 = WM_USER + 102;
const TRAY_ICON_ID: u32 = 1001;
const TIMER_TRAY_SYNC: usize = 2001;
const TIMER_HIDE_TOAST: usize = 2002;

static LAST_TRAY_STATE: Mutex<(String, bool)> = Mutex::new((String::new(), false));
static LAST_TRAY_CONFIG_MTIME: Mutex<Option<std::time::SystemTime>> = Mutex::new(None);
static CURRENT_TRAY_HICON: Mutex<isize> = Mutex::new(0);

struct CachedGdiResources {
    measure_dc: HDC,
    fonts: std::collections::HashMap<(i32, bool), HFONT>,
    brushes: std::collections::HashMap<u32, HBRUSH>,
}

impl CachedGdiResources {
    fn new() -> Self {
        Self {
            measure_dc: HDC::default(),
            fonts: std::collections::HashMap::new(),
            brushes: std::collections::HashMap::new(),
        }
    }

    unsafe fn get_measure_dc(&mut self) -> HDC {
        if self.measure_dc.0.is_null() {
            self.measure_dc = CreateCompatibleDC(HDC::default());
        }
        self.measure_dc
    }

    unsafe fn get_font(&mut self, font_h: i32, bold: bool) -> HFONT {
        let key = (font_h, bold);
        if let Some(&f) = self.fonts.get(&key) {
            return f;
        }
        if self.fonts.len() >= 32 {
            for (_, old_f) in self.fonts.drain() {
                let _ = DeleteObject(old_f);
            }
        }
        let font_name: Vec<u16> = "Microsoft JhengHei UI".encode_utf16().chain(Some(0)).collect();
        let weight = if bold { FW_BOLD.0 as i32 } else { FW_NORMAL.0 as i32 };
        let f = CreateFontW(
            font_h,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            DEFAULT_PITCH.0 as u32,
            PCWSTR(font_name.as_ptr()),
        );
        if !f.0.is_null() {
            self.fonts.insert(key, f);
        }
        f
    }

    unsafe fn get_brush(&mut self, color: COLORREF) -> HBRUSH {
        if let Some(&b) = self.brushes.get(&color.0) {
            return b;
        }
        if self.brushes.len() >= 32 {
            for (_, old_b) in self.brushes.drain() {
                let _ = DeleteObject(old_b);
            }
        }
        let b = CreateSolidBrush(color);
        if !b.0.is_null() {
            self.brushes.insert(color.0, b);
        }
        b
    }
}

impl Drop for CachedGdiResources {
    fn drop(&mut self) {
        unsafe {
            for (_, f) in self.fonts.drain() {
                let _ = DeleteObject(f);
            }
            for (_, b) in self.brushes.drain() {
                let _ = DeleteObject(b);
            }
            if !self.measure_dc.0.is_null() {
                let _ = DeleteDC(self.measure_dc);
                self.measure_dc = HDC::default();
            }
        }
    }
}

type ClusterLayoutResult = (Vec<(usize, usize, usize, bool, i32)>, usize, i32, i32);
type CandMeasureResult = (Vec<(usize, String, i32)>, i32);

struct CachedLayoutMeasurements {
    cluster_px: std::collections::HashMap<(String, i32), i32>,
    cjk_unit_px: std::collections::HashMap<i32, i32>,
    last_comp_layout: Option<((String, i32, usize, Option<i32>), ClusterLayoutResult)>,
    last_cand_measure: Option<((Vec<String>, usize, usize, i32, i32, String, bool, bool), CandMeasureResult)>,
}

impl CachedLayoutMeasurements {
    fn new() -> Self {
        Self {
            cluster_px: std::collections::HashMap::new(),
            cjk_unit_px: std::collections::HashMap::new(),
            last_comp_layout: None,
            last_cand_measure: None,
        }
    }
}

thread_local! {
    static TLS_GDI_CACHE: std::cell::RefCell<CachedGdiResources> =
        std::cell::RefCell::new(CachedGdiResources::new());
    static TLS_LAYOUT_CACHE: std::cell::RefCell<CachedLayoutMeasurements> =
        std::cell::RefCell::new(CachedLayoutMeasurements::new());
}

unsafe fn cached_gdi_font(font_h: i32, bold: bool) -> HFONT {
    TLS_GDI_CACHE.with(|cell| cell.borrow_mut().get_font(font_h, bold))
}

unsafe fn cached_gdi_brush(color: COLORREF) -> HBRUSH {
    TLS_GDI_CACHE.with(|cell| cell.borrow_mut().get_brush(color))
}

unsafe fn cached_measure_text_px_with_font(text: &str, font_h: i32, bold: bool) -> Option<i32> {
    TLS_GDI_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        let dc = cache.get_measure_dc();
        if dc.0.is_null() {
            return None;
        }
        let font = cache.get_font(font_h, bold);
        let old_f = SelectObject(dc, font);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut sz = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &wide, &mut sz);
        SelectObject(dc, old_f);
        Some(sz.cx)
    })
}

pub fn resolve_mru_toggle_target(
    cur_mode: &str,
    last_mode: &str,
    normalized_enabled: &[String],
) -> Option<String> {
    let norm_cur = ruhi::engine::RuhiEngine::normalize_keyboard_mode(cur_mode);
    let norm_last = ruhi::engine::RuhiEngine::normalize_keyboard_mode(last_mode);
    let mut pool: Vec<String> = if normalized_enabled.is_empty() {
        vec![
            "hsu".to_string(),
            "japanese".to_string(),
            "korean".to_string(),
            "cangjie".to_string(),
            "array30".to_string(),
            "four_corner".to_string(),
            "longkan".to_string(),
            "standard".to_string(),
            "et26".to_string(),
            "pinyin".to_string(),
            "english".to_string(),
        ]
    } else {
        let mut p = Vec::new();
        for m in normalized_enabled {
            let nm = ruhi::engine::RuhiEngine::normalize_keyboard_mode(m);
            if !nm.is_empty() && !p.iter().any(|x| x == &nm) {
                p.push(nm);
            }
        }
        if p.len() >= 2 && !p.iter().any(|x| x == "english") {
            p.push("english".to_string());
        }
        p
    };
    if !norm_cur.is_empty() && !pool.iter().any(|x| x == &norm_cur) {
        pool.push(norm_cur.clone());
    }
    if !norm_last.is_empty()
        && norm_last != norm_cur
        && pool.iter().any(|x| x == &norm_last)
    {
        return Some(norm_last);
    }
    if norm_cur != "english" && pool.iter().any(|x| x == "english") {
        return Some("english".to_string());
    }
    pool.into_iter().find(|m| m != &norm_cur)
}

pub fn current_effective_ui_lang() -> &'static str {
    let cfg_lang = read_candidate_state(|s| s.ui_lang.clone())
        .unwrap_or_else(|_| "auto".to_string());
    crate::service::resolve_effective_ui_lang(&cfg_lang)
}

/// ModeRegistry 單一真相來源：將 TSF 語言列與系統匣選單命令 ID 對應為標準鍵盤模式代碼。
pub fn mode_code_from_menu_cmd_id(cmd: u32) -> Option<&'static str> {
    match cmd {
        2001 => Some("hsu"),
        2002 => Some("standard"),
        2003 => Some("et26"),
        2004 => Some("cangjie"),
        2005 => Some("japanese"),
        2006 => Some("english"),
        2007 => Some("array30"),
        2009 => Some("korean"),
        2010 => Some("four_corner"),
        2013 => Some("longkan"),
        2015 => Some("pinyin"),
        2016 => Some("auto"),
        _ => None,
    }
}

pub fn quick_edit_button_label(kind: &str, ui_lang: &str) -> Option<&'static str> {
    match kind {
        "templates" => {
            if ui_lang.starts_with("en") {
                Some("✏️ Edit Templates")
            } else if ui_lang.starts_with("ja") {
                Some("✏️ テンプレート編集")
            } else if ui_lang.starts_with("ko") {
                Some("✏️ 템플릿 편집")
            } else {
                Some("✏️ 編輯範本")
            }
        }
        "user_dict" => {
            if ui_lang.starts_with("en") {
                Some("✏️ Edit Lexicon")
            } else if ui_lang.starts_with("ja") {
                Some("✏️ ユーザー辞書編集")
            } else if ui_lang.starts_with("ko") {
                Some("✏️ 사용자 사전 편집")
            } else {
                Some("✏️ 編輯詞庫")
            }
        }
        _ => None,
    }
}

pub fn get_mode_badge_and_name_i18n(kb_mode: &str, is_caps: bool, ui_lang: &str) -> (&'static str, &'static str) {
    match ui_lang {
        "en-US" => {
            if is_caps {
                return ("EU", "Pan-European / Roman Mode");
            }
            match kb_mode.to_lowercase().as_str() {
                "auto" | "universal" | "smart" | "gold_auto" => ("AUTO", "Universal Auto-Detect"),
                "english" | "en" | "latin" | "western" | "euro" | "sanskrit" => ("EU", "Pan-European / Roman Mode"),
                "hsu" => ("HSU", "Hsu Bopomofo"),
                "japanese" | "jp" | "romaji" | "kana" => ("JA", "Japanese Romaji"),
                "korean" | "ko" | "hangul" | "romaja" => ("KO", "Korean Romaja"),
                "standard" | "daikien" | "dachen" | "bopomofo" => ("BPM", "Standard Bopomofo"),
                "cangjie" => ("CJ", "Cangjie"),
                "array30" | "ar30" => ("AR", "Array 30"),
                "four_corner" | "4corner" | "fc" => ("4C", "Four-Corner Numpad"),
                "longkan" | "lk" => ("LK", "Longkan Morpho-Phonetic 4-Code"),
                "et26" | "eten26" => ("ET", "Eten 26 Bopomofo"),
                "et41" => ("41", "Eten 41 Bopomofo"),
                "pinyin" | "py" | "hanyu" | "tongyong" | "hanyupinyin" | "tongyongpinyin" => ("PY", "Hanyu / Tongyong Pinyin"),
                _ => ("ZH", "Chinese Input"),
            }
        }
        "ja-JP" => {
            if is_caps {
                return ("欧", "汎欧州／ローマ字モード");
            }
            match kb_mode.to_lowercase().as_str() {
                "auto" | "universal" | "smart" | "gold_auto" => ("通", "汎用自動認識"),
                "english" | "en" | "latin" | "western" | "euro" | "sanskrit" => ("欧", "汎欧州／ローマ字モード"),
                "hsu" => ("許", "許氏双拼注音"),
                "japanese" | "jp" | "romaji" | "kana" => ("日", "日本語ローマ字"),
                "korean" | "ko" | "hangul" | "romaja" => ("韓", "韓国語ローマ字"),
                "standard" | "daikien" | "dachen" | "bopomofo" => ("注", "標準注音"),
                "cangjie" => ("倉", "倉頡入力"),
                "array30" | "ar30" => ("行", "行列 30"),
                "four_corner" | "4corner" | "fc" => ("四", "四角号碼（テンキー）"),
                "longkan" | "lk" => ("龍", "龍龕形音 4 碼"),
                "et26" | "eten26" => ("倚", "倚天 26 鍵"),
                "et41" => ("41", "倚天 41 鍵"),
                "pinyin" | "py" | "hanyu" | "tongyong" | "hanyupinyin" | "tongyongpinyin" => ("拼", "漢語／通用ピンイン"),
                _ => ("中", "中国語入力"),
            }
        }
        "ko-KR" => {
            if is_caps {
                return ("EU", "범유럽 / 로마자 모드");
            }
            match kb_mode.to_lowercase().as_str() {
                "auto" | "universal" | "smart" | "gold_auto" => ("통", "범용 자동 인식"),
                "english" | "en" | "latin" | "western" | "euro" | "sanskrit" => ("EU", "범유럽 / 로마자 모드"),
                "hsu" => ("許", "허씨 쌍핀 주음"),
                "japanese" | "jp" | "romaji" | "kana" => ("日", "일본어 로마자"),
                "korean" | "ko" | "hangul" | "romaja" => ("한", "한국어 로마자"),
                "standard" | "daikien" | "dachen" | "bopomofo" => ("注", "표준 주음"),
                "cangjie" => ("倉", "창힐 입력기"),
                "array30" | "ar30" => ("行", "행렬 30"),
                "four_corner" | "4corner" | "fc" => ("四", "사각호마 (숫자패드)"),
                "longkan" | "lk" => ("龍", "용감형음 4마"),
                "et26" | "eten26" => ("倚", "이천 26키"),
                "et41" => ("41", "이천 41키"),
                "pinyin" | "py" | "hanyu" | "tongyong" | "hanyupinyin" | "tongyongpinyin" => ("拼", "한어/통용 병음"),
                _ => ("中", "중국어 입력"),
            }
        }
        _ => {
            if is_caps {
                return ("歐", "泛歐／羅馬字模式");
            }
            match kb_mode.to_lowercase().as_str() {
                "auto" | "universal" | "smart" | "gold_auto" => ("通", "通用自動辨識"),
                "english" | "en" | "latin" | "western" | "euro" | "sanskrit" => ("歐", "泛歐／羅馬字模式"),
                "hsu" => ("許", "許氏雙拼注音"),
                "japanese" | "jp" | "romaji" | "kana" => ("日", "日文羅馬字"),
                "korean" | "ko" | "hangul" | "romaja" => ("韓", "韓文羅馬拼音"),
                "standard" | "daikien" | "dachen" | "bopomofo" => ("注", "標準大千注音"),
                "cangjie" => ("倉", "倉頡輸入法"),
                "array30" | "ar30" => ("行", "行列 30 輸入法"),
                "four_corner" | "4corner" | "fc" => ("四", "智慧型四角號碼 (4×5小鍵盤)"),
                "longkan" | "lk" => ("龍", "龍龕形音輸入法 (4碼)"),
                "et26" | "eten26" => ("倚", "倚天 26 鍵注音"),
                "et41" => ("41", "倚天 41 鍵注音"),
                "pinyin" | "py" | "hanyu" | "tongyong" | "hanyupinyin" | "tongyongpinyin" => ("拼", "漢語／通用拼音"),
                _ => ("中", "中文輸入"),
            }
        }
    }
}

pub fn get_mode_menu_items_i18n(ui_lang: &str) -> &'static [(u32, &'static str, &'static str)] {
    match ui_lang {
        "en-US" => &[
            (2016, "auto", "Universal Auto-Detect (AUTO)\tCtrl/Shift + CapsLock"),
            (2001, "hsu", "Hsu Bopomofo (HSU)\tCtrl/Shift + CapsLock"),
            (2005, "japanese", "Japanese Romaji (JA)\tCtrl/Shift + CapsLock"),
            (2009, "korean", "Korean (KO)\tCtrl/Shift + CapsLock"),
            (2004, "cangjie", "Cangjie (CJ)\tCtrl/Shift + CapsLock"),
            (2007, "array30", "Array 30 (AR)\tCtrl/Shift + CapsLock"),
            (2010, "four_corner", "Four-Corner 4x5 Numpad (4C)\tCtrl/Shift + CapsLock"),
            (2013, "longkan", "Longkan Morpho-Phonetic 4-Code (LK)\tCtrl/Shift + CapsLock"),
            (2002, "standard", "Standard Bopomofo (BPM)\tCtrl/Shift + CapsLock"),
            (2003, "et26", "Eten 26 Bopomofo (ET)\tCtrl/Shift + CapsLock"),
            (2015, "pinyin", "Hanyu / Tongyong Pinyin (PY)\tCtrl/Shift + CapsLock"),
        ],
        "ja-JP" => &[
            (2016, "auto", "汎用自動認識 (通)\tCtrl/Shift + CapsLock"),
            (2001, "hsu", "許氏双拼注音 (許)\tCtrl/Shift + CapsLock"),
            (2005, "japanese", "日本語ローマ字入力 (日)\tCtrl/Shift + CapsLock"),
            (2009, "korean", "韓国語入力 (韓)\tCtrl/Shift + CapsLock"),
            (2004, "cangjie", "倉頡入力 (倉)\tCtrl/Shift + CapsLock"),
            (2007, "array30", "行列 30 入力 (行)\tCtrl/Shift + CapsLock"),
            (2010, "four_corner", "スマート四角号碼 4×5 テンキー (四)\tCtrl/Shift + CapsLock"),
            (2013, "longkan", "龍龕形音 4 碼入力 (龍)\tCtrl/Shift + CapsLock"),
            (2002, "standard", "標準大千注音 (注)\tCtrl/Shift + CapsLock"),
            (2003, "et26", "倚天 26 鍵注音 (倚)\tCtrl/Shift + CapsLock"),
            (2015, "pinyin", "漢語／通用ピンイン (拼)\tCtrl/Shift + CapsLock"),
        ],
        "ko-KR" => &[
            (2016, "auto", "범용 자동 인식 (통)\tCtrl/Shift + CapsLock"),
            (2001, "hsu", "허씨 쌍핀 주음 (許)\tCtrl/Shift + CapsLock"),
            (2005, "japanese", "일본어 로마자 입력 (日)\tCtrl/Shift + CapsLock"),
            (2009, "korean", "한국어 입력 (한)\tCtrl/Shift + CapsLock"),
            (2004, "cangjie", "창힐 입력기 (倉)\tCtrl/Shift + CapsLock"),
            (2007, "array30", "행렬 30 입력기 (行)\tCtrl/Shift + CapsLock"),
            (2010, "four_corner", "스마트 사각호마 4×5 숫자패드 (四)\tCtrl/Shift + CapsLock"),
            (2013, "longkan", "용감형음 4마 입력기 (龍)\tCtrl/Shift + CapsLock"),
            (2002, "standard", "표준 주음 (注)\tCtrl/Shift + CapsLock"),
            (2003, "et26", "이천 26키 주음 (倚)\tCtrl/Shift + CapsLock"),
            (2015, "pinyin", "한어/통용 병음 (拼)\tCtrl/Shift + CapsLock"),
        ],
        _ => &[
            (2016, "auto", "✨ 通用自動辨識 (通)\tCtrl/Shift + CapsLock"),
            (2001, "hsu", "許氏雙拼注音 (許)\tCtrl/Shift + CapsLock"),
            (2005, "japanese", "日文羅馬字輸入 (日)\tCtrl/Shift + CapsLock"),
            (2009, "korean", "韓文輸入法 (韓)\tCtrl/Shift + CapsLock"),
            (2004, "cangjie", "倉頡輸入法 (倉)\tCtrl/Shift + CapsLock"),
            (2007, "array30", "行列 30 輸入法 (行)\tCtrl/Shift + CapsLock"),
            (2010, "four_corner", "智慧型四角號碼 4×5 小鍵盤 (四)\tCtrl/Shift + CapsLock"),
            (2013, "longkan", "龍龕形音 4 碼輸入法 (龍)\tCtrl/Shift + CapsLock"),
            (2002, "standard", "標準大千注音 (注)\tCtrl/Shift + CapsLock"),
            (2003, "et26", "倚天 26 鍵注音 (倚)\tCtrl/Shift + CapsLock"),
            (2015, "pinyin", "漢語／通用拼音 (拼)\tCtrl/Shift + CapsLock"),
        ],
    }
}

pub fn get_mode_badge_and_name(kb_mode: &str, is_caps: bool) -> (&'static str, &'static str) {
    get_mode_badge_and_name_i18n(kb_mode, is_caps, current_effective_ui_lang())
}

#[allow(dead_code)]
fn _legacy_get_mode_badge_and_name(kb_mode: &str, is_caps: bool) -> (&'static str, &'static str) {
    if is_caps {
        return ("歐", "泛歐／羅馬字模式");
    }
    match kb_mode.to_lowercase().as_str() {
        "english" | "en" | "latin" | "western" | "euro" | "sanskrit" => ("歐", "泛歐／羅馬字模式"),
        "hsu" => ("許", "許氏雙拼注音"),
        "japanese" | "jp" | "romaji" | "kana" => ("日", "日文羅馬字"),
        "korean" | "ko" | "hangul" | "romaja" => ("韓", "韓文羅馬拼音"),
        "standard" | "daikien" | "dachen" | "bopomofo" => ("注", "標準大千注音"),
        "cangjie" => ("倉", "倉頡輸入法"),
        "array30" | "ar30" => ("行", "行列 30 輸入法"),
        "et26" | "eten26" => ("倚", "倚天 26 鍵注音"),
        "et41" => ("41", "倚天 41 鍵注音"),
        "pinyin" => ("拼", "漢語拼音"),
        _ => ("中", "中文輸入"),
    }
}

/// 動態繪製 32x32 高解析度輸入狀態圖示（如「許」、「日」、「歐」、「行」、「倉」），供右下角工作列與系統匣即時顯示
pub unsafe fn create_mode_hicon(badge: &str, is_caps: bool) -> HICON {
    let size: i32 = 32;
    let screen_dc = GetDC(None);
    let mem_dc = CreateCompatibleDC(screen_dc);
    let _ = ReleaseDC(None, screen_dc);
    if mem_dc.0.is_null() {
        return LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
    }

    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = size;
    bmi.bmiHeader.biHeight = -size; // Top-down DIB
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB.0;

    let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
    let dib_res = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0);
    let dib_bmp = match dib_res {
        Ok(b) if !b.0.is_null() && !bits_ptr.is_null() => b,
        _ => {
            let _ = DeleteDC(mem_dc);
            return LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
        }
    };

    let old_bmp = SelectObject(mem_dc, dib_bmp);

    // 依輸入模式選擇鮮明易辨識的底色（COLORREF 格式為 0x00BBGGRR）
    let bg_color = if is_caps || badge == "歐" || badge == "英" {
        COLORREF(0x00EB6325) // 皇家藍 #2563EB（泛歐／羅馬字模式）
    } else {
        match badge {
            "日" => COLORREF(0x005E3FDB), // 櫻緋紅 #DB3F5E（日文模式，一眼區分）
            "行" | "倉" | "四" | "4C" | "龍" | "LK" => COLORREF(0x0088940D), // 青松綠 #0D9488（字形／形音模式）
            _ => COLORREF(0x00699605),    // 翠玉綠 #059669（許氏／注音模式）
        }
    };

    let full_rect = RECT { left: 0, top: 0, right: size, bottom: size };
    let bg_brush = CreateSolidBrush(bg_color);
    FillRect(mem_dc, &full_rect, bg_brush);
    let _ = DeleteObject(bg_brush);

    SetBkMode(mem_dc, TRANSPARENT);
    SetTextColor(mem_dc, COLORREF(0x00FFFFFF));

    let font_name: Vec<u16> = "Microsoft JhengHei UI".encode_utf16().chain(Some(0)).collect();
    let font_h = if badge.chars().count() > 1 { -18 } else { -24 };
    let font = CreateFontW(
        font_h, 0, 0, 0,
        FW_BOLD.0 as i32, 0, 0, 0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        DEFAULT_PITCH.0 as u32,
        PCWSTR(font_name.as_ptr()),
    );
    let old_font = SelectObject(mem_dc, font);

    let mut text_wide: Vec<u16> = badge.encode_utf16().chain(Some(0)).collect();
    let mut text_rect = RECT { left: 0, top: -1, right: size, bottom: size };
    DrawTextW(mem_dc, &mut text_wide, &mut text_rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

    SelectObject(mem_dc, old_font);
    let _ = DeleteObject(font);
    let _ = GdiFlush();

    // 修正 32-bit BGRA Alpha 通道並裁切圓角 (r = 5px)
    let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, (size * size * 4) as usize);
    let r: i32 = 5;
    for y in 0..size {
        for x in 0..size {
            let dx = if x < r { r - x } else if x >= size - r { x - (size - r - 1) } else { 0 };
            let dy = if y < r { r - y } else if y >= size - r { y - (size - r - 1) } else { 0 };
            let idx = ((y * size + x) * 4) as usize;
            if dx * dx + dy * dy > r * r + 1 {
                pixels[idx] = 0;
                pixels[idx + 1] = 0;
                pixels[idx + 2] = 0;
                pixels[idx + 3] = 0;
            } else {
                pixels[idx + 3] = 0xFF;
            }
        }
    }

    SelectObject(mem_dc, old_bmp);
    let _ = DeleteDC(mem_dc);

    let mask_bmp = CreateBitmap(size, size, 1, 1, None);
    let icon_info = ICONINFO {
        fIcon: BOOL::from(true),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask_bmp,
        hbmColor: dib_bmp,
    };
    let hicon = CreateIconIndirect(&icon_info).unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default());
    let _ = DeleteObject(dib_bmp);
    if !mask_bmp.0.is_null() {
        let _ = DeleteObject(mask_bmp);
    }
    hicon
}

pub unsafe fn purge_legacy_overflow_tray_icons() {
    let class_name = w!("RuhICandidateWindow");
    let mut child = HWND::default();
    for _ in 0..64 {
        if let Ok(found) = FindWindowExW(None, child, class_name, None) {
            if found.0.is_null() {
                break;
            }
            for uid in [TRAY_ICON_ID, 1, 0] {
                let mut nid = NOTIFYICONDATAW::default();
                nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = found;
                nid.uID = uid;
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            child = found;
        } else {
            break;
        }
    }
}

pub unsafe fn update_tray_icon_for_hwnd(hwnd: HWND, force: bool) {
    if !hwnd.0.is_null() && IsWindowVisible(hwnd).as_bool() {
        let fg_hwnd = GetForegroundWindow();
        if !fg_hwnd.0.is_null() {
            let mut fg_pid = 0u32;
            GetWindowThreadProcessId(fg_hwnd, Some(&mut fg_pid));
            let cur_pid = windows::Win32::System::Threading::GetCurrentProcessId();
            let is_cands_only = read_candidate_state(|s| s.is_candidates_only).unwrap_or(true);
            if fg_pid != 0 && fg_pid != cur_pid && !is_cands_only {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    let is_caps = (GetKeyState(VK_CAPITAL.0 as i32) as u16 & 0x0001) != 0;
    let paths = crate::service::RuhiPaths::resolve();
    let cur_mtime = std::fs::metadata(&paths.config)
        .ok()
        .and_then(|m| m.modified().ok());
    let need_disk_read = force || {
        let mut mguard = LAST_TRAY_CONFIG_MTIME.lock().unwrap_or_else(|e| e.into_inner());
        match (*mguard, cur_mtime) {
            (Some(prev), Some(cur)) if prev == cur => false,
            (None, None) => false,
            _ => {
                *mguard = cur_mtime;
                true
            }
        }
    };

    let cfg_mode = if need_disk_read && paths.config.exists() {
        std::fs::read_to_string(&paths.config)
            .ok()
            .and_then(|c| serde_json::from_str::<serde_json::Value>(c.trim_start_matches('\u{feff}')).ok())
            .and_then(|v| v.get("keyboard_mode").and_then(|m| m.as_str()).map(|s| s.to_string()))
    } else {
        None
    }
    .unwrap_or_else(|| {
        read_candidate_state(|s| s.keyboard_mode.clone())
            .unwrap_or_else(|_| "hsu".to_string())
    });

    let state_changed = {
        let last = LAST_TRAY_STATE.lock().unwrap_or_else(|e| e.into_inner());
        last.0 != cfg_mode || last.1 != is_caps
    };
    if !force && !state_changed {
        return;
    }

    let _ = write_candidate_state(|st| {
        st.keyboard_mode = cfg_mode.clone();
        st.is_caps_on = is_caps;
    });
    if !hwnd.0.is_null() && IsWindowVisible(hwnd).as_bool() {
        let _ = InvalidateRect(hwnd, None, false);
    }

    {
        let mut last = LAST_TRAY_STATE.lock().unwrap_or_else(|e| e.into_inner());
        *last = (cfg_mode.clone(), is_caps);
    }

    drop(CURRENT_TRAY_HICON.lock());
    crate::service::notify_langbar_mode_update();
}

pub fn broadcast_tray_update() {
    crate::service::notify_langbar_mode_update();
    unsafe {
        let class_name = w!("RuhICandidateWindow");
        let mut child = HWND::default();
        for _ in 0..32 {
            if let Ok(found) = FindWindowExW(None, child, class_name, None) {
                if found.0.is_null() {
                    break;
                }
                let _ = PostMessageW(found, WM_SYNC_TRAY_MODE, WPARAM(0), LPARAM(0));
                child = found;
            } else {
                break;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiTuneAction {
    UiScaleDown,
    UiScaleUp,
    OpacityDown,
    OpacityUp,
    DeskFontDown,
    DeskFontUp,
    CandFontDown,
    CandFontUp,
    MaxCharsDown,
    MaxCharsUp,
}

#[derive(Clone, Debug)]
pub struct CandidateState {
    pub candidates: Vec<String>,
    pub selected_index: usize,
    pub page_offset: usize,
    pub page_size: usize,
    pub quick_key_mode: String,
    pub is_dark_theme: bool,
    pub dpi_scale: f32,

    // 如喜輸入座擴充 (RuhI Input Desk)
    pub input_display_mode: String, // "inline_underline", "floating_follow", "floating_fixed"
    pub is_candidates_only: bool,   // true = 微軟新注音純候選字浮動卡片, false = 如喜三層輸入座
    pub orientation: String,        // "horizontal" 或 "vertical"
    pub composition_text: String,
    pub cursor_pos: usize,
    pub pending_syllable: String,
    pub is_cand_selecting: bool,
    pub target_char_idx: usize,
    pub target_range: (usize, usize),
    pub selection_range: (usize, usize),
    pub is_caps_on: bool,
    pub is_insert_mode: bool,
    pub font_size: f32,
    pub candidate_font_size: f32,
    pub desk_opacity: u32,
    pub fixed_x: i32,
    pub fixed_y: i32,
    pub last_caret_x: i32,
    pub last_caret_y: i32,
    pub keyboard_mode: String,
    pub enabled_keyboard_modes: Vec<String>,
    pub gear_rect: RECT,
    pub mode_rect: RECT,
    pub ui_tune_toggle_rect: RECT,
    pub show_ui_tuner_bar: bool,
    pub ui_tune_buttons: Vec<(RECT, UiTuneAction)>,
    pub max_composition_chars: usize,
    pub enable_array30_coach: bool,
    pub array30_coach_hint: String,
    pub is_array30_live_preview: bool,
    pub force_num_labels: bool,
    pub force_asdf_labels: bool,
    pub is_shift_down_popup: bool,
    pub shift_down_mode: String,
    pub shift_down_mode_buttons: Vec<(RECT, String)>,
    pub ui_lang: String,
    pub is_fullwidth: bool,
    pub quick_edit_kind: String,
    pub quick_edit_rect: RECT,
}

impl CandidateState {
    pub fn use_ten_digit_labels(&self) -> bool {
        if self.force_asdf_labels {
            return false;
        }
        let is_fc_mode = matches!(
            self.keyboard_mode.to_lowercase().as_str(),
            "four_corner" | "4corner" | "fc"
        );
        is_fc_mode || (self.force_num_labels && !self.is_cand_selecting)
    }

    pub fn effective_page_size(&self) -> usize {
        if self.use_ten_digit_labels() {
            10
        } else {
            9
        }
    }

    pub fn format_key_label(&self, page_offset: usize) -> String {
        let asdf_keys = ['a', 's', 'd', 'f', 'g', 'h', 'j', 'k', 'l'];
        if self.use_ten_digit_labels() {
            if page_offset == 9 {
                "0".to_string()
            } else {
                (page_offset + 1).to_string()
            }
        } else if self.force_asdf_labels || self.quick_key_mode == "asdf" {
            if page_offset < asdf_keys.len() {
                asdf_keys[page_offset].to_string()
            } else {
                " ".to_string()
            }
        } else {
            (page_offset + 1).to_string()
        }
    }
}

pub(crate) fn desk_border_colorref(is_dark: bool) -> u32 {
    ruhi::desk_ui::DeskThemePalette::for_theme(is_dark)
        .border
        .to_colorref_bgr()
}

static IS_DRAGGING: AtomicBool = AtomicBool::new(false);
static DRAG_MOVED: AtomicBool = AtomicBool::new(false);
static DRAG_START_CURSOR: Mutex<(i32, i32)> = Mutex::new((0, 0));
static DRAG_START_WINDOW: Mutex<(i32, i32)> = Mutex::new((0, 0));
static TEMP_DRAG_POS: Mutex<Option<(i32, i32)>> = Mutex::new(None);

fn current_temp_drag_pos() -> Option<(i32, i32)> {
    TEMP_DRAG_POS.lock().map(|g| *g).unwrap_or(None)
}

fn set_temp_drag_pos(pos: Option<(i32, i32)>) {
    if let Ok(mut g) = TEMP_DRAG_POS.lock() {
        *g = pos;
    }
}

pub(crate) fn evaluate_desk_drag_release(
    display_mode: &str,
    drag_behavior: &str,
    fixed_pos: (i32, i32),
    temp_drag_pos: Option<(i32, i32)>,
    moved: bool,
) -> (&'static str, (i32, i32), Option<(i32, i32)>, Option<(i32, i32, bool)>) {
    let decision = ruhi::desk_ui::evaluate_desk_drag_release(&ruhi::desk_ui::DeskDragReleaseInput {
        display_mode: display_mode.to_string(),
        drag_behavior: drag_behavior.to_string(),
        fixed_pos: Some(ruhi::desk_ui::DeskPos {
            x: fixed_pos.0,
            y: fixed_pos.1,
        }),
        temp_drag_pos: temp_drag_pos.map(|(x, y)| ruhi::desk_ui::DeskPos { x, y }),
        moved,
    });
    let norm_mode = ruhi::desk_ui::normalize_desk_display_mode(&decision.display_mode);
    let out_fixed = decision
        .fixed_pos
        .map(|p| (p.x, p.y))
        .unwrap_or(fixed_pos);
    let out_temp = decision.temp_drag_pos.map(|p| (p.x, p.y));
    let out_save = decision
        .save_action
        .map(|a| (a.x, a.y, a.switch_to_fixed));
    (norm_mode, out_fixed, out_temp, out_save)
}

fn finish_desk_drag() {
    let moved = DRAG_MOVED.swap(false, Ordering::SeqCst);
    let (mode, fixed_x, fixed_y) = read_candidate_state(|s| {
        (s.input_display_mode.clone(), s.fixed_x, s.fixed_y)
    })
    .unwrap_or_else(|_| ("smart_auto".to_string(), 350, 550));
    let beh = crate::service::current_desk_drag_behavior();
    let temp_pos = current_temp_drag_pos();
    let (_new_mode, _new_fixed, new_temp, save_action) =
        evaluate_desk_drag_release(&mode, beh, (fixed_x, fixed_y), temp_pos, moved);
    set_temp_drag_pos(new_temp);
    if let Some((sx, sy, switched)) = save_action {
        if switched {
            let _ = write_candidate_state(|s| {
                s.input_display_mode = "floating_fixed".to_string();
                s.fixed_x = sx;
                s.fixed_y = sy;
            });
        }
        save_desk_position_with_mode(sx, sy, switched);
    }
}

fn default_candidate_state() -> CandidateState {
    CandidateState {
        candidates: Vec::new(),
        selected_index: 0,
        page_offset: 0,
        page_size: 9,
        quick_key_mode: "asdf".to_string(),
        is_dark_theme: CandidateWindow::detect_dark_theme(),
        dpi_scale: 1.0,
        input_display_mode: "inline_underline".to_string(),
        is_candidates_only: false,
        orientation: "horizontal".to_string(),
        composition_text: String::new(),
        cursor_pos: 0,
        pending_syllable: String::new(),
        is_cand_selecting: false,
        target_char_idx: 0,
        target_range: (0, 0),
        selection_range: (0, 0),
        is_caps_on: false,
        is_insert_mode: true,
        font_size: 32.0,
        candidate_font_size: 24.0,
        desk_opacity: 95,
        fixed_x: 350,
        fixed_y: 550,
        last_caret_x: crate::service::CARET_UNPROBED,
        last_caret_y: crate::service::CARET_UNPROBED,
        keyboard_mode: "hsu".to_string(),
        enabled_keyboard_modes: vec!["hsu".to_string(), "japanese".to_string()],
        gear_rect: RECT::default(),
        mode_rect: RECT::default(),
        ui_tune_toggle_rect: RECT::default(),
        show_ui_tuner_bar: false,
        ui_tune_buttons: Vec::new(),
        max_composition_chars: 30,
        enable_array30_coach: false,
        array30_coach_hint: String::new(),
        is_array30_live_preview: false,
        force_num_labels: false,
        force_asdf_labels: false,
        is_shift_down_popup: false,
        shift_down_mode: "longkan".to_string(),
        shift_down_mode_buttons: Vec::new(),
        ui_lang: "auto".to_string(),
        is_fullwidth: false,
        quick_edit_kind: String::new(),
        quick_edit_rect: RECT::default(),
    }
}

thread_local! {
    // 審計確認：全體存取點均執行於所屬 UI STA 執行緒，且未跨任何會同步重入 WndProc 之 Win32 呼叫
    // （ShowWindow / SetWindowPos / InvalidateRect / UpdateWindow / TrackPopupMenu / MessageBoxW）持有借用；
    // 改採每執行緒 TLS RefCell + try_borrow 保護，並於同執行緒 CandidateWindow::drop 重置，兼顧零鎖競爭與跨視窗隔離。
    static TLS_CANDIDATE_STATE: std::cell::RefCell<CandidateState> =
        std::cell::RefCell::new(default_candidate_state());
    // 記錄本 DLL 模組之 TLS_CANDIDATE_STATE 已完成 WndProc 與組態綁定之 HWND（不變動任何 struct ABI 佈局）
    static TLS_BOUND_HWND: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

static SHIFT_DOWN_QUICK_SWITCH_CB: Mutex<
    Option<Box<dyn Fn(&str) -> Option<(Vec<String>, String)> + Send + Sync>>,
> = Mutex::new(None);

pub fn register_shift_down_quick_switch_handler<F>(handler: F)
where
    F: Fn(&str) -> Option<(Vec<String>, String)> + Send + Sync + 'static,
{
    if let Ok(mut guard) = SHIFT_DOWN_QUICK_SWITCH_CB.lock() {
        *guard = Some(Box::new(handler));
    }
}

pub(crate) fn read_candidate_state<R>(f: impl FnOnce(&CandidateState) -> R) -> std::result::Result<R, std::cell::BorrowError> {
    TLS_CANDIDATE_STATE.with(|cell| cell.try_borrow().map(|s| f(&*s)))
}

fn write_candidate_state<R>(f: impl FnOnce(&mut CandidateState) -> R) -> std::result::Result<R, std::cell::BorrowMutError> {
    TLS_CANDIDATE_STATE.with(|cell| cell.try_borrow_mut().map(|mut s| f(&mut *s)))
}

fn reset_candidate_state() {
    let fresh = default_candidate_state();
    let _ = write_candidate_state(|s| {
        *s = fresh;
    });
    TLS_BOUND_HWND.with(|c| c.set(0));
}

pub struct CandidateWindow {
    pub hwnd: HWND,
    tray_mutex: Option<HANDLE>,
    is_tray_registered: bool,
}

impl Drop for CandidateWindow {
    fn drop(&mut self) {
        unsafe {
            let is_owner_thread = self.hwnd.0.is_null()
                || GetWindowThreadProcessId(self.hwnd, None) == GetCurrentThreadId();
            let _ = KillTimer(self.hwnd, TIMER_TRAY_SYNC);
            let _ = KillTimer(self.hwnd, TIMER_HIDE_TOAST);
            if self.is_tray_registered {
                let mut nid = NOTIFYICONDATAW::default();
                nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = self.hwnd;
                nid.uID = TRAY_ICON_ID;
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            if !self.hwnd.0.is_null() && IsWindow(self.hwnd).as_bool() {
                let _ = SetWindowLongPtrW(self.hwnd, GWLP_WNDPROC, safe_teardown_wnd_proc as *const () as usize as isize);
                let _ = DestroyWindow(self.hwnd);
            }
            if let Some(h) = self.tray_mutex {
                let _ = windows::Win32::Foundation::CloseHandle(h);
            }
            if is_owner_thread {
                reset_candidate_state();
            }
        }
    }
}

unsafe extern "system" fn safe_teardown_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

impl CandidateWindow {
    pub fn new() -> Result<Self> {
        unsafe {
            let is_dark_theme = Self::detect_dark_theme();
            let instance = GetModuleHandleW(None)?;
            let class_name = w!("RuhICandidateWindow");

            // 清理同執行緒先前熱重載遺留之舊版 RuhICandidateWindow 視窗（避免舊 TIMER_TRAY_SYNC 持續觸發舊 DLL WndProc）
            let cur_tid = windows::Win32::System::Threading::GetCurrentThreadId();
            let mut prev_child = HWND::default();
            for _ in 0..32 {
                let found = FindWindowExW(None, prev_child, class_name, None).unwrap_or_default();
                if found.0.is_null() {
                    break;
                }
                let win_tid = GetWindowThreadProcessId(found, None);
                if win_tid == cur_tid {
                    let _ = KillTimer(found, TIMER_TRAY_SYNC);
                    let _ = SetWindowLongPtrW(found, GWLP_WNDPROC, safe_teardown_wnd_proc as *const () as usize as isize);
                    let _ = DestroyWindow(found);
                    prev_child = HWND::default();
                } else {
                    prev_child = found;
                }
            }

            let mut wc = WNDCLASSW::default();
            wc.style = CS_HREDRAW | CS_VREDRAW;
            wc.lpfnWndProc = Some(wnd_proc);
            wc.hInstance = instance.into();
            wc.hCursor = LoadCursorW(None, IDC_ARROW)?;
            wc.hbrBackground = HBRUSH(std::ptr::null_mut());
            wc.lpszClassName = class_name;
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
                class_name,
                w!("RuhICandidateWindow"),
                WS_POPUP,
                0, 0, 100, 100,
                None,
                None,
                instance,
                None,
            )?;

            let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, wnd_proc as *const () as usize as isize);

            let dpi = GetDpiForWindow(hwnd);
            let dpi_scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };

            let init_opacity = write_candidate_state(|state| {
                state.is_dark_theme = is_dark_theme;
                state.dpi_scale = dpi_scale;
                state.desk_opacity
            })
            .unwrap_or(95);
            apply_window_opacity(hwnd, init_opacity);
            crate::about_dialog::apply_dwm_window_theme_with_border(
                hwnd,
                is_dark_theme,
                Some(desk_border_colorref(is_dark_theme)),
            );
            TLS_BOUND_HWND.with(|c| c.set(hwnd.0 as isize));

            // 徹底移除舊版隱藏於「^」溢位匣之 Shell_NotifyIconW 圖示，將功能 100% 整合至右下角工作列 TSF 圖示本身
            purge_legacy_overflow_tray_icons();
            let _ = SetTimer(hwnd, TIMER_TRAY_SYNC, 500, None);
            crate::service::notify_langbar_mode_update();

            logger::log(&format!("CandidateWindow/InputDesk created: hwnd={:?}, dpi={}", hwnd, dpi_scale));
            Ok(Self { hwnd, tray_mutex: None, is_tray_registered: false })
        }
    }

    pub(crate) fn resolve_dark_theme(theme: &str) -> bool {
        if theme == "dark" {
            true
        } else if theme == "light" {
            false
        } else {
            Self::detect_dark_theme()
        }
    }

    fn apply_config_to_state(state: &mut CandidateState, cfg: &RuhiConfig, is_dark: bool, dpi_scale: Option<f32>) -> u32 {
        set_temp_drag_pos(None);
        if let Some(ds) = dpi_scale {
            state.dpi_scale = ds;
        }
        state.quick_key_mode = cfg.candidate_quick_key.clone();
        state.input_display_mode = cfg.input_display_mode.clone();
        state.keyboard_mode = cfg.keyboard_mode.clone();
        state.enabled_keyboard_modes = cfg.enabled_keyboard_modes.clone();
        state.font_size = (cfg.font_size as f32).clamp(16.0, 96.0);
        state.candidate_font_size = (cfg.candidate_font_size as f32).clamp(14.0, 72.0);
        state.desk_opacity = cfg.desk_opacity.clamp(20, 100);
        state.orientation = cfg.orientation.clone();
        state.fixed_x = cfg.desk_x;
        state.fixed_y = cfg.desk_y;
        state.max_composition_chars = cfg.max_composition_chars.clamp(8, 80);
        state.enable_array30_coach = cfg.enable_array30_coach;
        state.shift_down_mode = cfg.shift_down_mode.clone();
        state.ui_lang = cfg.ui_lang.clone();
        state.is_fullwidth = cfg.fullwidth_mode;
        state.is_dark_theme = is_dark;
        state.desk_opacity
    }

    /// 確保既有 HWND 之 GWLP_WNDPROC 與當前新載入 DLL 模組之 wnd_proc 及 TLS_CANDIDATE_STATE 保持同步（修復跨模組熱升級黑框分裂）
    pub fn ensure_bound_to_current_module(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        unsafe {
            if !IsWindow(self.hwnd).as_bool() {
                return;
            }
            if GetWindowThreadProcessId(self.hwnd, None) != GetCurrentThreadId() {
                return;
            }
            let expected_proc = wnd_proc as *const () as usize as isize;
            let cur_proc = GetWindowLongPtrW(self.hwnd, GWLP_WNDPROC);
            let hwnd_val = self.hwnd.0 as isize;
            let tls_bound = TLS_BOUND_HWND.with(|c| c.get());
            if cur_proc == expected_proc && tls_bound == hwnd_val {
                return;
            }

            let _ = SetWindowLongPtrW(self.hwnd, GWLP_WNDPROC, expected_proc);
            let dpi = GetDpiForWindow(self.hwnd);
            let dpi_scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };

            let paths = crate::service::RuhiPaths::resolve();
            let cfg = crate::service::load_ruhi_config(&paths);
            let is_dark = Self::resolve_dark_theme(&cfg.theme);

            let opacity = write_candidate_state(|state| {
                Self::apply_config_to_state(state, &cfg, is_dark, Some(dpi_scale))
            })
            .unwrap_or(95);
            apply_window_opacity(self.hwnd, opacity);
            crate::about_dialog::apply_dwm_window_theme_with_border(
                self.hwnd,
                is_dark,
                Some(desk_border_colorref(is_dark)),
            );
            TLS_BOUND_HWND.with(|c| c.set(hwnd_val));
            logger::log(&format!(
                "CandidateWindow rebound WndProc & TLS to current module: hwnd={:?}, dpi={}",
                self.hwnd, dpi_scale
            ));
        }
    }

    pub fn is_cursor_over(&self) -> bool {
        unsafe {
            if !IsWindowVisible(self.hwnd).as_bool() {
                return false;
            }
            let mut pt = POINT::default();
            let mut rect = RECT::default();
            if GetCursorPos(&mut pt).is_ok() && GetWindowRect(self.hwnd, &mut rect).is_ok() {
                pt.x >= rect.left && pt.x <= rect.right && pt.y >= rect.top && pt.y <= rect.bottom
            } else {
                false
            }
        }
    }

    pub fn apply_config(&mut self, cfg: &RuhiConfig) {
        self.ensure_bound_to_current_module();
        let dpi_scale_opt = if !self.hwnd.0.is_null() && unsafe { IsWindow(self.hwnd).as_bool() } {
            let d = unsafe { GetDpiForWindow(self.hwnd) };
            if d > 0 { Some(d as f32 / 96.0) } else { None }
        } else {
            None
        };
        let is_dark = Self::resolve_dark_theme(&cfg.theme);
        let opacity = write_candidate_state(|state| {
            Self::apply_config_to_state(state, cfg, is_dark, dpi_scale_opt)
        })
        .unwrap_or(95);
        unsafe {
            apply_window_opacity(self.hwnd, opacity);
            crate::about_dialog::apply_dwm_window_theme_with_border(
                self.hwnd,
                is_dark,
                Some(desk_border_colorref(is_dark)),
            );
        }
    }

    pub fn set_keyboard_mode(&mut self, mode: &str) {
        self.ensure_bound_to_current_module();
        let _ = write_candidate_state(|state| {
            state.keyboard_mode = mode.to_string();
        });
    }

    pub fn set_quick_key_mode(&mut self, mode: &str) {
        self.ensure_bound_to_current_module();
        let _ = write_candidate_state(|state| {
            state.quick_key_mode = mode.to_string();
        });
    }

    pub fn set_insert_mode(&mut self, is_insert: bool) {
        self.ensure_bound_to_current_module();
        let _ = write_candidate_state(|state| {
            state.is_insert_mode = is_insert;
        });
    }

    pub fn set_coach_hint(&mut self, hint: &str, is_array30_live_preview: bool) {
        self.set_coach_hint_with_label_mode(hint, is_array30_live_preview, false, false);
    }

    pub fn set_coach_hint_with_label_mode(
        &mut self,
        hint: &str,
        is_array30_live_preview: bool,
        force_num_labels: bool,
        force_asdf_labels: bool,
    ) {
        self.ensure_bound_to_current_module();
        let _ = write_candidate_state(|state| {
            state.array30_coach_hint = hint.to_string();
            state.is_array30_live_preview = is_array30_live_preview;
            state.force_num_labels = force_num_labels;
            state.force_asdf_labels = force_asdf_labels;
        });
    }

    pub fn set_shift_down_popup_state(&mut self, is_active: bool, mode: &str) {
        self.ensure_bound_to_current_module();
        let _ = write_candidate_state(|state| {
            state.is_shift_down_popup = is_active;
            if !mode.trim().is_empty() {
                state.shift_down_mode = mode.to_string();
            }
            if !is_active {
                state.shift_down_mode_buttons.clear();
            }
        });
    }

    pub fn set_quick_edit_kind(&mut self, kind: &str) {
        self.ensure_bound_to_current_module();
        let _ = write_candidate_state(|state| {
            state.quick_edit_kind = kind.to_string();
        });
    }

    /// 計算如喜輸入座 (RuhI Floating Input Desk) 視窗幾何位置與多行自適應尺寸
    /// 以 GDI 實際字型引擎測量單一字串之物理像素寬度
    pub fn measure_gdi_text_px(text: &str, font_px: f32) -> i32 {
        if text.is_empty() {
            return 0;
        }
        let font_h = -(font_px.round() as i32);
        unsafe {
            if let Some(cx) = cached_measure_text_px_with_font(text, font_h, false) {
                return cx;
            }
        }
        (text.chars().count() as f32 * font_px * 0.85).round() as i32
    }

    /// 以單一漢字（漢字寬度單位）為基準，將組字文字流拆分為字素叢集並計算各叢集之「所在行號、行首布林值、像素寬度」，
    /// 以及「總行數、單行最大實際像素寬度、單行漢字上限像素寬度」。
    /// 解決歐文半形字元在固定字元數換算下造成輸入座右側兩倍空白膨脹與提早折行之問題。
    pub fn layout_composition_clusters(comp_chars: &[char], font_px: f32, max_cjk_chars: usize) -> (Vec<(usize, usize, usize, bool, i32)>, usize, i32, i32) {
        Self::layout_composition_clusters_bounded(comp_chars, font_px, max_cjk_chars, None)
    }

    /// 以單一漢字（漢字寬度單位）為基準，將組字文字流拆分為字素叢集並計算各叢集之「所在行號、行首布林值、像素寬度」，
    /// 以及「總行數、單行最大實際像素寬度、單行漢字上限像素寬度」。
    /// 可傳入 `max_avail_px` 限制單行像素上限，防止超長句時待組注音碼超出可視視窗邊界。
    pub fn layout_composition_clusters_bounded(
        comp_chars: &[char],
        font_px: f32,
        max_cjk_chars: usize,
        max_avail_px: Option<i32>,
    ) -> (Vec<(usize, usize, usize, bool, i32)>, usize, i32, i32) {
        let is_combining = |c: char| -> bool { ('\u{0300}'..='\u{036F}').contains(&c) };
        let font_h = -(font_px.round() as i32);
        let comp_key_str: String = comp_chars.iter().collect();
        let layout_key = (comp_key_str, font_h, max_cjk_chars, max_avail_px);

        if let Some(hit) = TLS_LAYOUT_CACHE.with(|cell| {
            let cache = cell.borrow();
            cache
                .last_comp_layout
                .as_ref()
                .and_then(|(k, res)| if k == &layout_key { Some(res.clone()) } else { None })
        }) {
            return hit;
        }

        let res = TLS_LAYOUT_CACHE.with(|lcell| {
            let mut lcache = lcell.borrow_mut();
            TLS_GDI_CACHE.with(|gcell| unsafe {
                let mut gcache = gcell.borrow_mut();
                let mem_dc = gcache.get_measure_dc();
                let font = if !mem_dc.0.is_null() {
                    gcache.get_font(font_h, false)
                } else {
                    HFONT::default()
                };
                let old_f = if !mem_dc.0.is_null() {
                    SelectObject(mem_dc, font)
                } else {
                    HGDIOBJ::default()
                };

                let cjk_px = if let Some(&cached) = lcache.cjk_unit_px.get(&font_h) {
                    cached
                } else {
                    let measured = if !mem_dc.0.is_null() {
                        let sample: Vec<u16> = "漢".encode_utf16().collect();
                        let mut sz = SIZE::default();
                        let _ = GetTextExtentPoint32W(mem_dc, &sample, &mut sz);
                        sz.cx.max(font_px.round() as i32)
                    } else {
                        (font_px * 1.05).round() as i32
                    };
                    if lcache.cjk_unit_px.len() >= 32 {
                        lcache.cjk_unit_px.clear();
                    }
                    lcache.cjk_unit_px.insert(font_h, measured);
                    measured
                };

                let mut max_line_px = (max_cjk_chars.clamp(8, 80) as i32 * cjk_px).max(cjk_px * 6);
                if let Some(cap) = max_avail_px {
                    max_line_px = max_line_px.min(cap.max(cjk_px * 6));
                }

                let mut clusters = Vec::new();
                let mut cur_line = 0usize;
                let mut cur_line_px = 0i32;
                let mut max_used_px = 0i32;

                let mut i = 0usize;
                let mut wrapped_by_width = false;
                while i < comp_chars.len() {
                    if comp_chars[i] == '\n' {
                        let is_line_start = cur_line_px == 0;
                        clusters.push((i, i + 1, cur_line, is_line_start, 0));
                        cur_line += 1;
                        cur_line_px = 0;
                        i += 1;
                        continue;
                    }
                    let mut cluster_end = i + 1;
                    while cluster_end < comp_chars.len() && is_combining(comp_chars[cluster_end]) {
                        cluster_end += 1;
                    }
                    let cluster_str: String = comp_chars[i..cluster_end].iter().collect();
                    let cx = if !mem_dc.0.is_null() {
                        let cache_key = (cluster_str, font_h);
                        if let Some(&cached_cx) = lcache.cluster_px.get(&cache_key) {
                            cached_cx
                        } else {
                            let wide: Vec<u16> = cache_key.0.encode_utf16().collect();
                            let mut sz = SIZE::default();
                            let _ = GetTextExtentPoint32W(mem_dc, &wide, &mut sz);
                            if lcache.cluster_px.len() >= 1024 {
                                lcache.cluster_px.clear();
                            }
                            lcache.cluster_px.insert(cache_key, sz.cx);
                            sz.cx
                        }
                    } else {
                        (font_px * 0.6).round() as i32
                    };

                    let is_line_start = if cur_line_px > 0 && cur_line_px + cx > max_line_px {
                        cur_line += 1;
                        cur_line_px = 0;
                        wrapped_by_width = true;
                        true
                    } else {
                        cur_line_px == 0
                    };
                    cur_line_px += cx;
                    if cur_line_px > max_used_px {
                        max_used_px = cur_line_px;
                    }
                    clusters.push((i, cluster_end, cur_line, is_line_start, cx));
                    i = cluster_end;
                }

                if !mem_dc.0.is_null() {
                    SelectObject(mem_dc, old_f);
                }

                let num_lines = if clusters.is_empty() { 1 } else { cur_line + 1 };
                let min_6_cjk_px = cjk_px * 6;
                let effective_used_px = if wrapped_by_width {
                    max_line_px
                } else {
                    max_used_px.max(min_6_cjk_px)
                };
                (clusters, num_lines, effective_used_px, max_line_px)
            })
        });

        TLS_LAYOUT_CACHE.with(|cell| {
            cell.borrow_mut().last_comp_layout = Some((layout_key, res.clone()));
        });
        res
    }

    /// 測量當前分頁所有候選項目（如 `"a.候選詞"`）之各自像素寬度與單行總需求寬度
    pub fn measure_page_candidates_px(state: &CandidateState, cand_font_px: f32, page_sz: usize) -> (Vec<(usize, String, i32)>, i32) {
        let cur_page = state.selected_index / page_sz.max(1);
        let start_idx = cur_page * page_sz;
        let font_h = -(cand_font_px.round() as i32);
        let dpi_q = (state.dpi_scale * 100.0).round() as i32;
        let page_cands: Vec<String> = state
            .candidates
            .iter()
            .skip(start_idx)
            .take(page_sz)
            .cloned()
            .collect();
        let ten_digit = state.use_ten_digit_labels();
        let cand_key = (
            page_cands,
            start_idx,
            page_sz,
            font_h,
            dpi_q,
            state.quick_key_mode.clone(),
            ten_digit,
            state.force_asdf_labels,
        );

        if let Some(hit) = TLS_LAYOUT_CACHE.with(|cell| {
            let cache = cell.borrow();
            cache
                .last_cand_measure
                .as_ref()
                .and_then(|(k, res)| if k == &cand_key { Some(res.clone()) } else { None })
        }) {
            return hit;
        }

        let gap_px = (16.0 * state.dpi_scale).round() as i32;
        let mut items = Vec::with_capacity(cand_key.0.len());
        let mut single_row_total_px = (28.0 * state.dpi_scale).round() as i32;

        TLS_GDI_CACHE.with(|cell| unsafe {
            let mut cache = cell.borrow_mut();
            let mem_dc = cache.get_measure_dc();
            let font = if !mem_dc.0.is_null() {
                cache.get_font(font_h, false)
            } else {
                HFONT::default()
            };
            let old_f = if !mem_dc.0.is_null() {
                SelectObject(mem_dc, font)
            } else {
                HGDIOBJ::default()
            };

            for (page_offset, cand) in cand_key.0.iter().enumerate() {
                let actual_idx = start_idx + page_offset;
                let key_label = state.format_key_label(page_offset);
                let item_str = format!("{}.{}", key_label, cand);
                let cx = if !mem_dc.0.is_null() {
                    let wide: Vec<u16> = item_str.encode_utf16().collect();
                    let mut sz = SIZE::default();
                    let _ = GetTextExtentPoint32W(mem_dc, &wide, &mut sz);
                    sz.cx
                } else {
                    (item_str.chars().count() as f32 * cand_font_px * 0.85).round() as i32
                };
                single_row_total_px += cx + gap_px;
                items.push((actual_idx, item_str, cx));
            }

            if !mem_dc.0.is_null() {
                SelectObject(mem_dc, old_f);
            }
        });

        let result = (items, single_row_total_px);
        TLS_LAYOUT_CACHE.with(|cell| {
            cell.borrow_mut().last_cand_measure = Some((cand_key, result.clone()));
        });
        result
    }

    /// 當輸入座寬度確定後，計算候選欄需要幾行才可 100% 完整顯示所有候選詞（不截斷、不溢出邊界）
    pub fn count_candidate_rows(items: &[(usize, String, i32)], inner_cand_width: i32, dpi_scale: f32) -> usize {
        if items.is_empty() {
            return 1;
        }
        let left_start = (12.0 * dpi_scale).round() as i32;
        let right_limit = (inner_cand_width - (8.0 * dpi_scale).round() as i32).max(left_start + 60);
        let gap_px = (16.0 * dpi_scale).round() as i32;
        let mut rows = 1usize;
        let mut cur_x = left_start;
        for &(_, _, cx) in items {
            if cur_x > left_start && cur_x + cx + 6 > right_limit {
                rows += 1;
                cur_x = left_start;
            }
            cur_x += cx + gap_px;
        }
        rows
    }

    fn resolve_valid_caret_or_cursor(state: &CandidateState, caret_x: i32, caret_y: i32) -> (i32, i32) {
        if caret_x != crate::service::CARET_UNPROBED && caret_y != crate::service::CARET_UNPROBED {
            return (caret_x, caret_y);
        }
        if state.last_caret_x != crate::service::CARET_UNPROBED
            && state.last_caret_y != crate::service::CARET_UNPROBED
        {
            return (state.last_caret_x, state.last_caret_y);
        }
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_ok() {
            (pt.x, pt.y + 20)
        } else {
            (200, 300)
        }
    }

    pub fn compute_desk_geometry(state: &CandidateState, caret_x: i32, caret_y: i32) -> (i32, i32, i32, i32) {
        let dpi_scale = state.dpi_scale;
        let show_cand_bar = (state.is_cand_selecting || state.is_array30_live_preview) && !state.candidates.is_empty();
        let page_sz = state.effective_page_size();
        let font_h = (state.font_size * 0.9 * dpi_scale).clamp(14.0 * dpi_scale, 90.0 * dpi_scale);
        let cand_font_h = (state.candidate_font_size * 0.9 * dpi_scale).clamp(13.0 * dpi_scale, 68.0 * dpi_scale);

        let (resolved_cx, resolved_cy) = Self::resolve_valid_caret_or_cursor(state, caret_x, caret_y);
        let temp_pos = if state.input_display_mode == "floating_fixed" {
            None
        } else {
            current_temp_drag_pos()
        };
        let (ref_x, ref_y) = if state.input_display_mode == "floating_fixed" {
            (state.fixed_x, state.fixed_y)
        } else if let Some((tx, ty)) = temp_pos {
            (tx, ty)
        } else {
            (resolved_cx, resolved_cy)
        };
        let (screen_l, screen_t, screen_r, screen_b) = Self::get_monitor_work_area(ref_x, ref_y);
        let screen_avail_w = ((screen_r - screen_l) - 16).max(320) as f32;

        // 精確跨平台定位規格（對齊 Linux Input Desk）：
        // 1. 單行字數上限僅依使用者設定與完整工作區可用寬度計算，避免游標靠近螢幕右側時提早折行；
        //    實際視窗 X 座標於下方夾制步驟平滑向左推移，確保右側不溢出。
        let configured_max_chars = state.max_composition_chars.clamp(4, 80);
        let comp_avail_px = (screen_avail_w - 48.0 * dpi_scale).max(160.0 * dpi_scale) as i32;
        let fit_chars = ((comp_avail_px as f32) / (font_h * 1.02).max(1.0)).floor().max(4.0) as usize;
        let max_line_chars = configured_max_chars.min(fit_chars);
        let comp_chars: Vec<char> = state.composition_text.chars().collect();
        let (_clusters, num_lines, max_used_px, max_line_px) =
            Self::layout_composition_clusters_bounded(&comp_chars, font_h, max_line_chars, Some(comp_avail_px));

        let comp_w = (44.0 * dpi_scale) + (max_used_px as f32);
        let (cand_items, cand_single_row_px) = if show_cand_bar {
            Self::measure_page_candidates_px(state, cand_font_h, page_sz)
        } else {
            (Vec::new(), 0)
        };
        let cand_w = if show_cand_bar {
            let extra_quick_w = if state.is_shift_down_popup { 296.0 * dpi_scale } else { 0.0 };
            (cand_single_row_px as f32 + 24.0 * dpi_scale + extra_quick_w).min(screen_avail_w)
        } else {
            0.0
        };
        let coach_w = if !state.array30_coach_hint.is_empty() {
            let base_w = (Self::measure_gdi_text_px(&state.array30_coach_hint, 14.5 * dpi_scale) as f32) + (40.0 * dpi_scale);
            if let Some(btn_lbl) = quick_edit_button_label(&state.quick_edit_kind, &state.ui_lang) {
                let btn_w = (Self::measure_gdi_text_px(btn_lbl, 12.0 * dpi_scale) as f32) + (24.0 * dpi_scale);
                base_w + btn_w + (16.0 * dpi_scale)
            } else {
                base_w
            }
        } else {
            0.0
        };
        let tuner_w = if state.show_ui_tuner_bar {
            630.0 * dpi_scale
        } else {
            0.0
        };

        let min_width_px = (320.0 * dpi_scale).min(screen_avail_w);
        let max_w_limit = ((max_line_px as f32) + 48.0 * dpi_scale)
            .max(cand_w)
            .max(coach_w)
            .max(tuner_w)
            .max(min_width_px)
            .min(screen_avail_w);
        let width = comp_w
            .max(cand_w)
            .max(coach_w)
            .max(tuner_w)
            .clamp(min_width_px, max_w_limit) as i32;

        let pad_x = (8.0 * dpi_scale) as i32;
        let quick_bar_reserve = if state.is_shift_down_popup {
            (292.0 * dpi_scale) as i32
        } else {
            0
        };
        let inner_cand_w = (width - pad_x * 2 - quick_bar_reserve).max(200);
        let cand_rows = if show_cand_bar {
            Self::count_candidate_rows(&cand_items, inner_cand_w, dpi_scale)
        } else {
            1
        };

        let line_step_h = (font_h + 10.0 * dpi_scale).round() as i32;
        let row1_h = (num_lines as i32 * line_step_h) + (12.0 * dpi_scale) as i32; // 多行組字區高度
        let single_row1_h = line_step_h + (12.0 * dpi_scale) as i32;
        let cand_row_step_h = (cand_font_h + 10.0 * dpi_scale).round() as i32;
        let row2_h = if show_cand_bar {
            (cand_rows as i32 * cand_row_step_h) + (8.0 * dpi_scale) as i32 // 候選欄高度（支援多行折行自適應）
        } else {
            0
        };
        let row_coach_h = if !state.array30_coach_hint.is_empty() {
            (28.0 * dpi_scale) as i32
        } else {
            0
        };
        let row_tuner_h = if state.show_ui_tuner_bar {
            (30.0 * dpi_scale) as i32 // 輸入座內嵌即時調校列高度
        } else {
            0
        };
        let row3_h = (26.0 * dpi_scale) as i32; // 底部狀態列高度
        let height = row1_h + row2_h + row_coach_h + row_tuner_h + row3_h + (16.0 * dpi_scale) as i32;
        let single_line_height = single_row1_h + row2_h + row_coach_h + row_tuner_h + row3_h + (16.0 * dpi_scale) as i32;
        let extra_grow_h = (height - single_line_height).max(0);

        let caret_line_h = (28.0 * dpi_scale).round() as i32;
        let resolved = ruhi::desk_ui::resolve_desk_position(&ruhi::desk_ui::DeskPositionInput {
            display_mode: state.input_display_mode.clone(),
            fixed_pos: Some(ruhi::desk_ui::DeskPos {
                x: state.fixed_x,
                y: state.fixed_y,
            }),
            temp_drag_pos: temp_pos.map(|(x, y)| ruhi::desk_ui::DeskPos { x, y }),
            has_valid_caret: true,
            caret: ruhi::desk_ui::DeskRect {
                x: resolved_cx,
                y: resolved_cy - caret_line_h,
                w: 0,
                h: caret_line_h,
            },
            caret_gap: 0,
            extra_grow_h,
            monitor: ruhi::desk_ui::DeskRect {
                x: screen_l,
                y: screen_t,
                w: (screen_r - screen_l).max(320),
                h: (screen_b - screen_t).max(240),
            },
            win_w: width,
            win_h: height,
            max_comp_chars: configured_max_chars as i32,
            font_size: state.font_size.round() as i32,
        });

        (resolved.x, resolved.y, width, height)
    }

    /// 顯示如喜輸入座 (RuhI Floating Input Desk) — 支援多行自動換行、獨立字級、透明度與內嵌即時調校列
    pub fn show_desk(
        &mut self,
        comp_text: &str,
        cursor_pos: usize,
        _pending_syl: &str,
        candidates: &[String],
        selected: usize,
        is_cand_sel: bool,
        target_char_idx: usize,
        target_range: (usize, usize),
        selection_range: (usize, usize),
        is_caps_on: bool,
        caret_x: i32,
        caret_y: i32,
    ) {
        self.ensure_bound_to_current_module();
        let (final_x, final_y, width, height, opacity) = write_candidate_state(|state| {
            state.composition_text = comp_text.to_string();
            state.cursor_pos = cursor_pos;
            state.pending_syllable = String::new();
            state.candidates = candidates.to_vec();
            state.selected_index = selected;
            state.is_cand_selecting = is_cand_sel;
            state.target_char_idx = target_char_idx;
            state.target_range = target_range;
            state.selection_range = selection_range;
            state.is_caps_on = is_caps_on;
            state.is_candidates_only = false;
            if caret_x != crate::service::CARET_UNPROBED && caret_y != crate::service::CARET_UNPROBED {
                state.last_caret_x = caret_x;
                state.last_caret_y = caret_y;
            }
            let (fx, fy, w, h) = Self::compute_desk_geometry(state, caret_x, caret_y);
            (fx, fy, w, h, state.desk_opacity)
        })
        .unwrap_or((350, 550, 460, 96, 95));

        unsafe {
            apply_window_opacity(self.hwnd, opacity);
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                final_x, final_y, width, height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = InvalidateRect(self.hwnd, None, false);
            let _ = UpdateWindow(self.hwnd);
        }
    }

    fn get_monitor_work_area(x: i32, y: i32) -> (i32, i32, i32, i32) {
        let pt = POINT { x, y };
        let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(hmon, &mut mi) }.as_bool() {
            (mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom)
        } else {
            (0, 0, unsafe { GetSystemMetrics(SM_CXSCREEN) }, unsafe { GetSystemMetrics(SM_CYSCREEN) })
        }
    }

    /// 微軟新注音游標跟隨模式：僅在選字或開啟行列教練提示時彈出輕巧候選浮窗
    pub fn show_candidates_only(&mut self, candidates: &[String], selected: usize, x: i32, y: i32) {
        self.ensure_bound_to_current_module();
        let (dpi_scale, cand_font_size, orientation, coach_hint, page_sz, opacity, is_shift_down_popup, quick_edit_kind, ui_lang) = read_candidate_state(|s| {
            (
                s.dpi_scale,
                s.candidate_font_size,
                s.orientation.clone(),
                s.array30_coach_hint.clone(),
                s.effective_page_size(),
                s.desk_opacity,
                s.is_shift_down_popup,
                s.quick_edit_kind.clone(),
                s.ui_lang.clone(),
            )
        })
        .unwrap_or_else(|_| (1.0, 24.0, "horizontal".to_string(), String::new(), 9, 95, false, String::new(), "auto".to_string()));

        if candidates.is_empty() && coach_hint.is_empty() {
            self.hide();
            return;
        }

        let coach_w = if !coach_hint.is_empty() {
            let base_w = (coach_hint.chars().count() as f32 * 13.5 * dpi_scale) + (36.0 * dpi_scale);
            if let Some(btn_lbl) = quick_edit_button_label(&quick_edit_kind, &ui_lang) {
                let btn_w = (Self::measure_gdi_text_px(btn_lbl, 12.0 * dpi_scale) as f32) + (24.0 * dpi_scale);
                base_w + btn_w + (16.0 * dpi_scale)
            } else {
                base_w
            }
        } else {
            0.0
        };
        let coach_h = if !coach_hint.is_empty() {
            (28.0 * dpi_scale) as i32
        } else {
            0
        };
        let quick_bar_extra_w = if is_shift_down_popup { 296.0 * dpi_scale } else { 0.0 };

        let cur_page = selected / page_sz;
        let page_start = cur_page * page_sz;
        let page_end = (page_start + page_sz).min(candidates.len());
        let page_candidates = if page_start < candidates.len() {
            &candidates[page_start..page_end]
        } else {
            &[]
        };
        let display_count = page_candidates.len();

        let item_font_h = (cand_font_size * 0.9 * dpi_scale).clamp(13.0 * dpi_scale, 68.0 * dpi_scale);

        let (width, height) = if display_count == 0 {
            // 純行列 30 即時反查教練浮動小卡（微軟新注音底線模式下打字時即時浮現）
            let w = (coach_w.max(260.0 * dpi_scale).min(1040.0 * dpi_scale)) as i32;
            let h = (32.0 * dpi_scale) as i32;
            (w, h)
        } else if orientation == "vertical" {
            // 直向微軟新注音候選窗（以 GDI 實測最寬候選字詞寬度）
            let max_cand_px = page_candidates
                .iter()
                .map(|c| Self::measure_gdi_text_px(c, item_font_h))
                .max()
                .unwrap_or(60);
            let num_col_w = 32.0 * dpi_scale;
            let cand_col_w = (max_cand_px as f32 + 16.0 * dpi_scale).max(60.0 * dpi_scale);
            let pad_x = 12.0 * dpi_scale;
            let w = ((pad_x * 2.0 + num_col_w + cand_col_w + quick_bar_extra_w).max(coach_w).max(160.0 * dpi_scale).min(1280.0 * dpi_scale)) as i32;

            let item_h = (item_font_h + 12.0 * dpi_scale) as i32;
            let pad_y = (8.0 * dpi_scale) as i32;
            let has_more_pages = candidates.len() > page_sz;
            let footer_h = if has_more_pages { (24.0 * dpi_scale) as i32 } else { 0 };
            let h = pad_y * 2 + (display_count as i32 * item_h) + footer_h + coach_h;
            return self.finish_show_candidates_only(candidates, selected, page_start, w, h, x, y, dpi_scale, opacity);
        } else {
            // 橫向微軟新注音候選窗（以 GDI 實測所有候選詞寬度，與繪製時之 cur_x 步進 100% 同步）
            let mut total_w = 20.0 * dpi_scale;
            for c in page_candidates {
                let text_px = Self::measure_gdi_text_px(c, item_font_h) as f32;
                let item_w = (24.0 * dpi_scale) + text_px + (12.0 * dpi_scale);
                total_w += item_w + (6.0 * dpi_scale);
            }
            if candidates.len() > page_sz {
                total_w += 68.0 * dpi_scale; // 頁碼指示空間
            }
            total_w += quick_bar_extra_w;
            let (scr_l, _, scr_r, _) = Self::get_monitor_work_area(x, y);
            let max_scr_w = ((scr_r - scr_l) - 24).max(400) as f32;
            let w = (total_w.max(coach_w).max(220.0 * dpi_scale).min(max_scr_w)) as i32;
            let h = (item_font_h + 20.0 * dpi_scale) as i32 + coach_h;
            (w, h)
        };
        self.finish_show_candidates_only(candidates, selected, page_start, width, height, x, y, dpi_scale, opacity);
    }

    pub fn hide(&mut self) {
        set_temp_drag_pos(None);
        let _ = write_candidate_state(|state| {
            state.composition_text.clear();
            state.pending_syllable.clear();
            state.candidates.clear();
            state.selected_index = 0;
            state.page_offset = 0;
            state.is_cand_selecting = false;
            state.target_char_idx = 0;
            state.target_range = (0, 0);
            state.selection_range = (0, 0);
            state.array30_coach_hint.clear();
            state.is_array30_live_preview = false;
            state.force_num_labels = false;
            state.force_asdf_labels = false;
            state.is_shift_down_popup = false;
            state.shift_down_mode_buttons.clear();
            state.quick_edit_kind.clear();
            state.quick_edit_rect = RECT::default();
            state.is_candidates_only = true;
        });
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_HIDE_TOAST);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// 切換輸入模式或半全形時（無組字狀態下）短暫顯示 1.2 秒的狀態膠囊提示，讓使用者即時確認已切換至何種輸入狀態
    pub fn show_mode_toast(&mut self, mode_code: &str, is_caps: bool, x: i32, y: i32) {
        self.ensure_bound_to_current_module();
        let (badge, mode_name) = get_mode_badge_and_name(mode_code, is_caps);
        let is_fw = read_candidate_state(|s| s.is_fullwidth).unwrap_or(false);
        let width_tag = if is_fw { "全" } else { "半" };
        let toast = format!("如喜輸入狀態  ➔  【 {}  {} 】 {}", width_tag, badge, mode_name);
        let _ = write_candidate_state(|state| {
            state.keyboard_mode = mode_code.to_string();
            state.is_caps_on = is_caps;
            state.array30_coach_hint = toast;
            state.is_array30_live_preview = false;
            state.force_num_labels = false;
            state.force_asdf_labels = false;
            state.is_cand_selecting = false;
        });
        self.show_candidates_only(&[], 0, x, y);
        unsafe {
            let _ = SetTimer(self.hwnd, TIMER_HIDE_TOAST, 1200, None);
        }
    }

    fn finish_show_candidates_only(
        &mut self,
        candidates: &[String],
        selected: usize,
        page_start: usize,
        width: i32,
        height: i32,
        x: i32,
        y: i32,
        dpi_scale: f32,
        opacity: u32,
    ) {
        let (resolved_x, resolved_y) = write_candidate_state(|state| {
            state.candidates = candidates.to_vec();
            state.selected_index = selected;
            state.page_offset = page_start;
            state.is_candidates_only = true;
            state.composition_text.clear();
            if x != crate::service::CARET_UNPROBED && y != crate::service::CARET_UNPROBED {
                state.last_caret_x = x;
                state.last_caret_y = y;
            }
            Self::resolve_valid_caret_or_cursor(state, x, y)
        })
        .unwrap_or_else(|_| {
            if x != crate::service::CARET_UNPROBED && y != crate::service::CARET_UNPROBED {
                (x, y)
            } else {
                (200, 300)
            }
        });

        let (screen_l, screen_t, screen_r, screen_b) = Self::get_monitor_work_area(resolved_x, resolved_y);
        let min_x = screen_l + 8;
        let max_x = (screen_r - width - 8).max(min_x);
        let min_y = screen_t + 8;
        let max_y = (screen_b - height - 8).max(min_y);

        let final_x = resolved_x.clamp(min_x, max_x);
        let caret_down_y = resolved_y + (24.0 * dpi_scale) as i32;
        let final_y = if caret_down_y + height > screen_b - 12 {
            (resolved_y - height - 8).clamp(min_y, max_y)
        } else {
            caret_down_y.clamp(min_y, max_y)
        };

        unsafe {
            apply_window_opacity(self.hwnd, opacity);
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                final_x, final_y, width, height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = InvalidateRect(self.hwnd, None, false);
            let _ = UpdateWindow(self.hwnd);
        }
    }

    pub fn sync_selection_with_candidates(
        &mut self,
        candidates: &[String],
        index: usize,
        coach_hint: Option<&str>,
    ) {
        self.ensure_bound_to_current_module();
        let Ok((is_cands_only, need_relayout, cands_snapshot, last_x, last_y, dpi_scale)) =
            write_candidate_state(|state| {
                let page_sz = state.effective_page_size().max(1);
                let old_page = state.selected_index / page_sz;
                let new_page = index / page_sz;
                let was_empty = state.candidates.is_empty() && !candidates.is_empty();
                if !candidates.is_empty() && state.candidates != candidates {
                    state.candidates = candidates.to_vec();
                }
                state.selected_index = index;
                state.page_offset = new_page * page_sz;
                let coach_toggled = if let Some(h) = coach_hint {
                    let chg = state.array30_coach_hint.is_empty() != h.is_empty();
                    state.array30_coach_hint = h.to_string();
                    chg
                } else {
                    false
                };
                (
                    state.is_candidates_only,
                    was_empty || old_page != new_page || coach_toggled,
                    state.candidates.clone(),
                    state.last_caret_x,
                    state.last_caret_y,
                    state.dpi_scale,
                )
            })
        else {
            return;
        };

        if !is_cands_only {
            unsafe {
                relayout_and_repaint_window(self.hwnd);
            }
        } else if need_relayout && !cands_snapshot.is_empty() {
            let (cx, cy) = if last_x != crate::service::CARET_UNPROBED
                && last_y != crate::service::CARET_UNPROBED
            {
                (last_x, last_y)
            } else {
                let mut wr = RECT::default();
                if unsafe { GetWindowRect(self.hwnd, &mut wr).is_ok() } {
                    (wr.left, wr.top - (24.0 * dpi_scale) as i32)
                } else {
                    (200, 300)
                }
            };
            self.show_candidates_only(&cands_snapshot, index, cx, cy);
        } else {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
                let _ = UpdateWindow(self.hwnd);
            }
        }
    }

    pub fn set_selected(&mut self, index: usize) {
        self.sync_selection_with_candidates(&[], index, None);
    }

    pub fn set_selected_with_coach(&mut self, index: usize, coach_hint: &str) {
        self.sync_selection_with_candidates(&[], index, Some(coach_hint));
    }

    pub fn detect_dark_theme() -> bool {
        use windows::Win32::System::Registry::*;
        let mut hkey = HKEY::default();
        unsafe {
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                0,
                KEY_READ,
                &mut hkey,
            ) == ERROR_SUCCESS
            {
                let mut data: u32 = 0;
                let mut data_size = std::mem::size_of::<u32>() as u32;
                if RegQueryValueExW(
                    hkey,
                    w!("AppsUseLightTheme"),
                    None,
                    None,
                    Some(&mut data as *mut _ as *mut u8),
                    Some(&mut data_size),
                ) == ERROR_SUCCESS
                {
                    let _ = RegCloseKey(hkey);
                    return data == 0;
                }
                let _ = RegCloseKey(hkey);
            }
        }
        false
    }
}

pub unsafe fn apply_window_opacity(hwnd: HWND, opacity_pct: u32) {
    if hwnd.0.is_null() {
        return;
    }
    let clamped = opacity_pct.clamp(20, 100);
    let alpha = ((clamped * 255) / 100).clamp(50, 255) as u8;
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
    if (ex_style & (WS_EX_LAYERED.0 as i32)) == 0 {
        let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, ex_style | (WS_EX_LAYERED.0 as i32));
    }
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
}

pub fn save_desk_position_with_mode(x: i32, y: i32, switch_to_fixed: bool) {
    let paths = crate::service::RuhiPaths::resolve();
    let mut flat_targets = vec![
        paths.config.clone(),
        paths.sandbox_dir.join("scripts").join("config.json"),
        paths.sandbox_dir.join("dist").join("config.json"),
    ];
    flat_targets.dedup();

    for cfg_path in &flat_targets {
        if cfg_path.exists() {
            if let Ok(content) = std::fs::read_to_string(cfg_path) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}')) {
                    val["desk_x"] = serde_json::Value::from(x);
                    val["desk_y"] = serde_json::Value::from(y);
                    if switch_to_fixed {
                        val["input_display_mode"] = serde_json::Value::from("floating_fixed");
                    }
                    if let Ok(new_content) = serde_json::to_string_pretty(&val) {
                        let _ = std::fs::write(cfg_path, new_content);
                    }
                }
            }
        }
    }

    if switch_to_fixed {
        let mut studio_targets = vec![
            paths.sandbox_dir.join("settings_config.json"),
            paths.sandbox_dir.join("scripts").join("settings_config.json"),
            paths.sandbox_dir.join("dist").join("settings_config.json"),
        ];
        studio_targets.dedup();
        for st_path in &studio_targets {
            if st_path.exists() {
                if let Ok(content) = std::fs::read_to_string(st_path) {
                    if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}')) {
                        if let Some(app) = val.get_mut("appearance").and_then(|v| v.as_object_mut()) {
                            app.insert(
                                "input_display_mode".to_string(),
                                serde_json::Value::from("floating_fixed"),
                            );
                            if let Ok(new_content) = serde_json::to_string_pretty(&val) {
                                let _ = std::fs::write(st_path, new_content);
                            }
                        }
                    }
                }
            }
        }
        crate::service::invalidate_config_cache();
    }
}

pub fn save_desk_position(x: i32, y: i32) {
    save_desk_position_with_mode(x, y, false);
}

/// 將輸入座 UI 上直接調整之字體大小、候選字體大小、透明度與單行最大字數即時寫入 config.json 與 settings_config.json
pub fn save_ui_appearance_to_configs(
    font_size: u32,
    candidate_font_size: u32,
    desk_opacity: u32,
    max_composition_chars: usize,
) {
    let paths = crate::service::RuhiPaths::resolve();
    let mut flat_targets = vec![
        paths.config.clone(),
        paths.sandbox_dir.join("scripts").join("config.json"),
        paths.sandbox_dir.join("dist").join("config.json"),
    ];
    flat_targets.dedup();

    for cfg_path in &flat_targets {
        if cfg_path.exists() {
            if let Ok(content) = std::fs::read_to_string(cfg_path) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}')) {
                    val["font_size"] = serde_json::Value::from(font_size);
                    val["candidate_font_size"] = serde_json::Value::from(candidate_font_size);
                    val["desk_opacity"] = serde_json::Value::from(desk_opacity);
                    val["max_composition_chars"] = serde_json::Value::from(max_composition_chars);
                    if let Ok(new_content) = serde_json::to_string_pretty(&val) {
                        let _ = std::fs::write(cfg_path, new_content);
                    }
                }
            }
        }
    }

    let mut studio_targets = vec![
        paths.sandbox_dir.join("settings_config.json"),
        paths.sandbox_dir.join("scripts").join("settings_config.json"),
        paths.sandbox_dir.join("dist").join("settings_config.json"),
    ];
    studio_targets.dedup();

    for st_path in &studio_targets {
        if st_path.exists() {
            if let Ok(content) = std::fs::read_to_string(st_path) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}')) {
                    if let Some(app) = val.get_mut("appearance").and_then(|v| v.as_object_mut()) {
                        app.insert("font_size".to_string(), serde_json::Value::from(font_size));
                        app.insert("candidate_font_size".to_string(), serde_json::Value::from(candidate_font_size));
                        app.insert("desk_opacity".to_string(), serde_json::Value::from(desk_opacity));
                        app.insert("max_composition_chars".to_string(), serde_json::Value::from(max_composition_chars));
                        if let Ok(new_content) = serde_json::to_string_pretty(&val) {
                            let _ = std::fs::write(st_path, new_content);
                        }
                    }
                }
            }
        }
    }
    crate::service::invalidate_config_cache();
}

pub unsafe fn relayout_and_repaint_window(hwnd: HWND) {
    if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() {
        return;
    }
    let Ok((fx, fy, w, h, opacity, is_cands_only, is_empty_desk)) = read_candidate_state(|state| {
        let (x, y, width, height) = CandidateWindow::compute_desk_geometry(state, state.last_caret_x, state.last_caret_y);
        let empty = state.composition_text.is_empty() && state.candidates.is_empty() && state.array30_coach_hint.is_empty();
        (x, y, width, height, state.desk_opacity, state.is_candidates_only, empty)
    }) else {
        return;
    };
    if is_empty_desk {
        let _ = ShowWindow(hwnd, SW_HIDE);
        return;
    }
    apply_window_opacity(hwnd, opacity);
    if !is_cands_only {
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            fx, fy, w, h,
            SWP_NOACTIVATE,
        );
    }
    let _ = InvalidateRect(hwnd, None, false);
    let _ = UpdateWindow(hwnd);
}

pub unsafe fn apply_ui_tune_action(hwnd: HWND, action: UiTuneAction) {
    let new_vals = write_candidate_state(|st| {
        match action {
            UiTuneAction::UiScaleDown => {
                st.font_size = (st.font_size - 2.0).clamp(16.0, 96.0);
                st.candidate_font_size = (st.candidate_font_size - 2.0).clamp(14.0, 72.0);
            }
            UiTuneAction::UiScaleUp => {
                st.font_size = (st.font_size + 2.0).clamp(16.0, 96.0);
                st.candidate_font_size = (st.candidate_font_size + 2.0).clamp(14.0, 72.0);
            }
            UiTuneAction::OpacityDown => {
                st.desk_opacity = st.desk_opacity.saturating_sub(5).clamp(20, 100);
            }
            UiTuneAction::OpacityUp => {
                st.desk_opacity = (st.desk_opacity + 5).clamp(20, 100);
            }
            UiTuneAction::DeskFontDown => {
                st.font_size = (st.font_size - 2.0).clamp(16.0, 96.0);
            }
            UiTuneAction::DeskFontUp => {
                st.font_size = (st.font_size + 2.0).clamp(16.0, 96.0);
            }
            UiTuneAction::CandFontDown => {
                st.candidate_font_size = (st.candidate_font_size - 2.0).clamp(14.0, 72.0);
            }
            UiTuneAction::CandFontUp => {
                st.candidate_font_size = (st.candidate_font_size + 2.0).clamp(14.0, 72.0);
            }
            UiTuneAction::MaxCharsDown => {
                st.max_composition_chars = st.max_composition_chars.saturating_sub(2).clamp(8, 80);
            }
            UiTuneAction::MaxCharsUp => {
                st.max_composition_chars = (st.max_composition_chars + 2).clamp(8, 80);
            }
        }
        (
            st.font_size.round() as u32,
            st.candidate_font_size.round() as u32,
            st.desk_opacity,
            st.max_composition_chars,
        )
    })
    .ok();
    if let Some((fs, cfs, op, mc)) = new_vals {
        save_ui_appearance_to_configs(fs, cfs, op, mc);
        relayout_and_repaint_window(hwnd);
    }
}

pub unsafe fn find_existing_studio_hwnd() -> Option<HWND> {
    let exact_title = w!("RuhI（如喜）輸入法 — 現代化偏好設定中心");
    if let Ok(h) = FindWindowW(PCWSTR::null(), exact_title) {
        if !h.0.is_null() && IsWindow(h).as_bool() {
            return Some(h);
        }
    }

    unsafe extern "system" fn enum_studio_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut buf);
        if len > 0 {
            let title = String::from_utf16_lossy(&buf[..len as usize]);
            if title.starts_with("RuhI（如喜）輸入法 — 現代化偏好設定")
                || title.starts_with("RuhI Universal IME — Preferences")
                || title.starts_with("RuhI（如喜）入力システム — 環境設定")
                || title.starts_with("RuhI 범용 입력기 — 환경설정")
            {
                let out_ptr = lparam.0 as *mut HWND;
                if !out_ptr.is_null() {
                    *out_ptr = hwnd;
                }
                return BOOL::from(false);
            }
        }
        BOOL::from(true)
    }

    let mut found = HWND::default();
    let _ = EnumWindows(Some(enum_studio_proc), LPARAM(&mut found as *mut HWND as isize));
    if !found.0.is_null() && IsWindow(found).as_bool() {
        Some(found)
    } else {
        None
    }
}

pub unsafe fn activate_and_bring_to_front(hwnd: HWND) {
    if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
        return;
    }
    if IsIconic(hwnd).as_bool() {
        let _ = ShowWindow(hwnd, SW_RESTORE);
    } else {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }

    let fg_hwnd = GetForegroundWindow();
    let fg_tid = if !fg_hwnd.0.is_null() {
        GetWindowThreadProcessId(fg_hwnd, None)
    } else {
        0
    };
    let target_tid = GetWindowThreadProcessId(hwnd, None);
    let cur_tid = GetCurrentThreadId();

    let attached_fg = if fg_tid != 0 && fg_tid != cur_tid {
        AttachThreadInput(cur_tid, fg_tid, true).as_bool()
    } else {
        false
    };
    let attached_target = if target_tid != 0 && target_tid != cur_tid && target_tid != fg_tid {
        AttachThreadInput(cur_tid, target_tid, true).as_bool()
    } else {
        false
    };

    let _ = AllowSetForegroundWindow(ASFW_ANY);
    let _ = BringWindowToTop(hwnd);
    let _ = SetForegroundWindow(hwnd);
    let _ = SetActiveWindow(hwnd);
    let _ = SetFocus(hwnd);

    if attached_target {
        let _ = AttachThreadInput(cur_tid, target_tid, false);
    }
    if attached_fg {
        let _ = AttachThreadInput(cur_tid, fg_tid, false);
    }
}

fn write_studio_wakeup_signal_with_focus(
    paths: &crate::service::RuhiPaths,
    category: &str,
    focus: Option<&str>,
) {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(1);
    let mut map = serde_json::Map::new();
    map.insert("tab".to_string(), serde_json::json!(category));
    map.insert("category".to_string(), serde_json::json!(category));
    map.insert("ts".to_string(), serde_json::json!(ts));
    map.insert("timestamp".to_string(), serde_json::json!(ts));
    if let Some(f) = focus.map(str::trim).filter(|s| !s.is_empty()) {
        map.insert("focus".to_string(), serde_json::json!(f));
    }
    let payload = serde_json::Value::Object(map);
    if let Ok(json_str) = serde_json::to_string(&payload) {
        for target in [
            paths.sandbox_dir.join("settings_wakeup.json"),
            paths.sandbox_dir.join("studio_wakeup.json"),
            paths.sandbox_dir.join("dist").join("settings_wakeup.json"),
            paths.sandbox_dir.join("dist").join("studio_wakeup.json"),
            paths.sandbox_dir.join("scripts").join("settings_wakeup.json"),
            paths.sandbox_dir.join("scripts").join("studio_wakeup.json"),
        ] {
            let _ = std::fs::write(&target, &json_str);
        }
    }
}

fn write_studio_wakeup_signal(paths: &crate::service::RuhiPaths, category: &str) {
    write_studio_wakeup_signal_with_focus(paths, category, None);
}

/// 檢查當前宿主程序是否以高權限 (Elevated Administrator) 執行。
/// 若宿主程序具備高權限，一律禁止由 TSF 輸入法背景自動衍生子程序，徹底杜絕本機權限提升 (LPE) 風險。
fn is_current_process_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if windows::Win32::System::Threading::OpenProcessToken(
            windows::Win32::System::Threading::GetCurrentProcess(),
            windows::Win32::Security::TOKEN_QUERY,
            &mut token,
        )
        .is_err()
        {
            return false;
        }
        let mut elevation = windows::Win32::Security::TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = windows::Win32::Security::GetTokenInformation(
            token,
            windows::Win32::Security::TokenElevation,
            Some(&mut elevation as *mut _ as *mut core::ffi::c_void),
            std::mem::size_of::<windows::Win32::Security::TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        let _ = CloseHandle(token);
        ok.is_ok() && elevation.TokenIsElevated != 0
    }
}

fn resolve_trusted_studio_exe(paths: &crate::service::RuhiPaths) -> Option<std::path::PathBuf> {
    let mut candidates = vec![
        paths.sandbox_dir.join("ruhi-settings.exe"),
        paths.sandbox_dir.join("ruhi-studio.exe"),
    ];
    if cfg!(debug_assertions) {
        candidates.push(paths.sandbox_dir.join("scripts").join("ruhi-settings.exe"));
        candidates.push(paths.sandbox_dir.join("dist").join("ruhi-settings.exe"));
        candidates.push(
            paths
                .sandbox_dir
                .join("ruhi-settings")
                .join("target")
                .join("release")
                .join("ruhi-settings.exe"),
        );
        candidates.push(paths.sandbox_dir.join("scripts").join("ruhi-studio.exe"));
        candidates.push(paths.sandbox_dir.join("dist").join("ruhi-studio.exe"));
        candidates.push(
            paths
                .sandbox_dir
                .join("ruhi-studio")
                .join("target")
                .join("release")
                .join("ruhi-studio.exe"),
        );
    } else {
        // 支援開發樹內 scripts/ruhi_tsf.dll 之上一層根目錄或 dist/ 子目錄（均限於 DLL 自身所屬樹內，絕不讀取外部硬編碼路徑）
        if paths.sandbox_dir.join("ruhi_lexicon").is_dir() {
            candidates.push(paths.sandbox_dir.join("dist").join("ruhi-settings.exe"));
            candidates.push(
                paths
                    .sandbox_dir
                    .join("ruhi-settings")
                    .join("target")
                    .join("release")
                    .join("ruhi-settings.exe"),
            );
            candidates.push(paths.sandbox_dir.join("dist").join("ruhi-studio.exe"));
            candidates.push(
                paths
                    .sandbox_dir
                    .join("ruhi-studio")
                    .join("target")
                    .join("release")
                    .join("ruhi-studio.exe"),
            );
        }
    }
    candidates.into_iter().find(|p| p.exists() && p.is_file())
}

fn resolve_trusted_settings_exe(paths: &crate::service::RuhiPaths) -> Option<std::path::PathBuf> {
    let mut candidates = vec![paths.sandbox_dir.join("ruhi-settings.exe")];
    if cfg!(debug_assertions) || paths.sandbox_dir.join("ruhi_lexicon").is_dir() {
        candidates.push(paths.sandbox_dir.join("scripts").join("ruhi-settings.exe"));
        candidates.push(paths.sandbox_dir.join("dist").join("ruhi-settings.exe"));
        candidates.push(
            paths
                .sandbox_dir
                .join("ruhi-settings")
                .join("target")
                .join("release")
                .join("ruhi-settings.exe"),
        );
    }
    candidates.into_iter().find(|p| p.exists() && p.is_file())
}

fn launch_or_focus_studio(category: &str, pass_tuner_arg: bool) {
    let paths = crate::service::RuhiPaths::resolve();
    write_studio_wakeup_signal(&paths, category);

    unsafe {
        if let Some(existing_hwnd) = find_existing_studio_hwnd() {
            logger::log(&format!(
                "launch_or_focus_studio: waking existing ruhi-studio hwnd={:?}, category={}",
                existing_hwnd, category
            ));
            activate_and_bring_to_front(existing_hwnd);
            return;
        }
    }

    if let Some(rust_exe) = resolve_trusted_studio_exe(&paths) {
        logger::log(&format!(
            "launch_or_focus_studio: spawning native Rust {:?} (category={})",
            rust_exe, category
        ));
        let work_dir = if paths.sandbox_dir.is_dir() {
            paths.sandbox_dir.as_path()
        } else {
            rust_exe.parent().unwrap_or(&paths.sandbox_dir)
        };
        let lang = current_effective_ui_lang();
        let mut args: Vec<&str> = Vec::new();
        if pass_tuner_arg {
            args.push("--tuner");
        }
        args.push("--lang");
        args.push(lang);
        match spawn_process_no_inherit(&rust_exe, &args, work_dir) {
            Ok(pid) => {
                logger::log(&format!(
                    "launch_or_focus_studio: spawned child pid={} (bInheritHandles=FALSE)",
                    pid
                ));
            }
            Err(e) => {
                logger::log(&format!(
                    "launch_or_focus_studio: spawn failed for {:?}: {}",
                    rust_exe, e
                ));
            }
        }
        return;
    }

    logger::log("launch_or_focus_studio: ruhi-studio.exe not found in trusted installation path!");
}

/// 使用 Win32 `CreateProcessW` 並強制指定 `bInheritHandles = FALSE (0)` 啟動獨立子程序，
/// 徹底阻絕宿主應用程式（例如 `Notepad.exe`）之 `TabState` / `WindowState` 檔案鎖與執行緒控制代碼洩漏至子程序。
fn spawn_process_no_inherit_with_flags(
    exe: &std::path::Path,
    args: &[&str],
    work_dir: &std::path::Path,
    creation_flags: u32,
) -> std::result::Result<u32, String> {
    use std::os::windows::ffi::OsStrExt;

    #[repr(C)]
    struct StartupInfoW {
        cb: u32,
        lp_reserved: *mut u16,
        lp_desktop: *mut u16,
        lp_title: *mut u16,
        dw_x: u32,
        dw_y: u32,
        dw_x_size: u32,
        dw_y_size: u32,
        dw_x_count_chars: u32,
        dw_y_count_chars: u32,
        dw_fill_attribute: u32,
        dw_flags: u32,
        w_show_window: u16,
        cb_reserved2: u16,
        lp_reserved2: *mut u8,
        h_std_input: isize,
        h_std_output: isize,
        h_std_error: isize,
    }

    #[repr(C)]
    struct ProcessInformation {
        h_process: isize,
        h_thread: isize,
        dw_process_id: u32,
        dw_thread_id: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateProcessW(
            lp_application_name: *const u16,
            lp_command_line: *mut u16,
            lp_process_attributes: *const core::ffi::c_void,
            lp_thread_attributes: *const core::ffi::c_void,
            b_inherit_handles: i32,
            dw_creation_flags: u32,
            lp_environment: *const core::ffi::c_void,
            lp_current_directory: *const u16,
            lp_startup_info: *const StartupInfoW,
            lp_process_information: *mut ProcessInformation,
        ) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
        fn GetLastError() -> u32;
    }

    let mut cmd_str = format!("\"{}\"", exe.display());
    for a in args {
        cmd_str.push(' ');
        if a.contains(' ') || a.contains('"') {
            cmd_str.push('"');
            cmd_str.push_str(&a.replace('"', "\\\""));
            cmd_str.push('"');
        } else {
            cmd_str.push_str(a);
        }
    }

    let app_w: Vec<u16> = exe.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut cmd_w: Vec<u16> = std::ffi::OsStr::new(&cmd_str)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let dir_w: Vec<u16> = work_dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut si: StartupInfoW = unsafe { std::mem::zeroed() };
    si.cb = std::mem::size_of::<StartupInfoW>() as u32;
    let mut pi: ProcessInformation = unsafe { std::mem::zeroed() };

    let ok = unsafe {
        CreateProcessW(
            app_w.as_ptr(),
            cmd_w.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0, // bInheritHandles = FALSE: 嚴禁繼承任何宿主程序控制代碼
            creation_flags,
            std::ptr::null(),
            if work_dir.is_dir() {
                dir_w.as_ptr()
            } else {
                std::ptr::null()
            },
            &si,
            &mut pi,
        )
    };

    if ok == 0 {
        let err = unsafe { GetLastError() };
        return Err(format!("CreateProcessW failed with Win32 error {}", err));
    }

    unsafe {
        if pi.h_thread != 0 {
            CloseHandle(pi.h_thread);
        }
        if pi.h_process != 0 {
            CloseHandle(pi.h_process);
        }
    }
    Ok(pi.dw_process_id)
}

pub fn spawn_process_no_inherit(
    exe: &std::path::Path,
    args: &[&str],
    work_dir: &std::path::Path,
) -> std::result::Result<u32, String> {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x00000200;
    spawn_process_no_inherit_with_flags(exe, args, work_dir, CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
}

pub fn launch_quick_edit_file(target_path: &std::path::Path) -> std::result::Result<u32, String> {
    if is_current_process_elevated() {
        return Err("Quick-edit blocked: current process is elevated".to_string());
    }
    let notepad_exe = std::path::Path::new(r"C:\Windows\System32\notepad.exe");
    let target_str = target_path.to_string_lossy();
    let parent_dir = target_path.parent().unwrap_or_else(|| std::path::Path::new("C:\\"));
    // 傳 0，絕不傳 CREATE_NO_WINDOW，確保 Notepad 視窗正常顯示於桌面
    spawn_process_no_inherit_with_flags(notepad_exe, &[&target_str], parent_dir, 0)
}

/// 優先喚起或啟動 `ruhi-settings.exe` 並直接導向視覺化「自訂詞庫與縮略碼管理頁」定位指定詞彙；
/// 若未找到 `ruhi-settings.exe`，則優雅回退為以記事本開啟 `user_dict.tsv`。
pub fn launch_user_dict_manager_or_editor(
    paths: &crate::service::RuhiPaths,
    focus_word: Option<&str>,
) -> std::result::Result<u32, String> {
    if is_current_process_elevated() {
        return Err("User-dict manager launch blocked: current process is elevated".to_string());
    }

    write_studio_wakeup_signal_with_focus(paths, "UserDict", focus_word);

    unsafe {
        if let Some(existing_hwnd) = find_existing_studio_hwnd() {
            logger::log(&format!(
                "launch_user_dict_manager_or_editor: waking existing ruhi-settings hwnd={:?}, focus={:?}",
                existing_hwnd, focus_word
            ));
            activate_and_bring_to_front(existing_hwnd);
            return Ok(0);
        }
    }

    if let Some(settings_exe) = resolve_trusted_settings_exe(paths) {
        let work_dir = if paths.sandbox_dir.is_dir() {
            paths.sandbox_dir.as_path()
        } else {
            settings_exe.parent().unwrap_or(&paths.sandbox_dir)
        };
        let lang = current_effective_ui_lang();
        let mut args: Vec<&str> = vec!["--tab", "UserDict", "--lang", lang];
        if let Some(w) = focus_word.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--focus");
            args.push(w);
        }
        match spawn_process_no_inherit_with_flags(&settings_exe, &args, work_dir, 0) {
            Ok(pid) => {
                logger::log(&format!(
                    "launch_user_dict_manager_or_editor: spawned {:?} pid={}",
                    settings_exe, pid
                ));
                return Ok(pid);
            }
            Err(e) => {
                logger::log(&format!(
                    "launch_user_dict_manager_or_editor: spawn {:?} failed ({}); falling back to notepad",
                    settings_exe, e
                ));
            }
        }
    }

    let user_dict_file = if paths.user_dict.exists() {
        paths.user_dict.clone()
    } else {
        paths.sandbox_dir.join("user_dict.tsv")
    };
    launch_quick_edit_file(&user_dict_file)
}

pub fn launch_settings() {
    launch_or_focus_studio("Appearance", false);
}

pub fn launch_semantic_tuner() {
    launch_or_focus_studio("SemanticTuner", true);
}

static LAST_TELEMETRY_SPAWN_CHECK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// 背景靜默檢查是否已到達使用者設定之匿名改字雙句回傳週期或 Tailcat 自動同步週期 (`weekly` / `daily`)；
/// 若已到期且當前宿主程序非高權限 (Non-Elevated)，自動以無視窗模式 (`CREATE_NO_WINDOW`) 呼叫受信任安裝目錄下之 `ruhi-studio.exe`。
pub fn maybe_spawn_background_telemetry_upload(paths: &crate::service::RuhiPaths, cfg: &crate::service::RuhiConfig) {
    // 安全防禦：若當前宿主程序已提升權限 (Elevated Administrator)，一律禁止背景衍生子程序
    if is_current_process_elevated() {
        return;
    }

    // 排除終端機宿主與設定中心自身，徹底阻斷終端機衍生自我觸發迴路
    if let Ok(cur_exe) = std::env::current_exe() {
        let exe_lower = cur_exe
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(
            exe_lower.as_str(),
            "windowsterminal.exe"
                | "openconsole.exe"
                | "conhost.exe"
                | "cmd.exe"
                | "powershell.exe"
                | "pwsh.exe"
                | "ruhi-settings.exe"
                | "ruhi-studio.exe"
                | "curl.exe"
        ) {
            return;
        }
    }

    let now_ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    // 同一程序內每小時至多檢查一次，零效能損耗
    let prev_check = LAST_TELEMETRY_SPAWN_CHECK.load(std::sync::atomic::Ordering::Relaxed);
    if now_ts.saturating_sub(prev_check) < 3600 {
        return;
    }
    LAST_TELEMETRY_SPAWN_CHECK.store(now_ts, std::sync::atomic::Ordering::Relaxed);

    let interval_secs = match cfg.upload_schedule.as_str() {
        "daily" => 86_400u64,
        "weekly" => 604_800u64,
        _ => 86_400u64,
    };

    let mut need_upload = false;
    if cfg.telemetry_consent && matches!(cfg.upload_schedule.as_str(), "daily" | "weekly") {
        if now_ts.saturating_sub(cfg.last_upload_timestamp) >= interval_secs {
            let rev_file = paths.data_dir.join("pending_revisions.json");
            if let Ok(meta) = std::fs::metadata(&rev_file) {
                if meta.len() > 5 {
                    need_upload = true;
                }
            }
        }
    }

    let need_tailcat = cfg.tailcat_auto_sync
        && cfg.tailcat_update_mode != "manual"
        && now_ts.saturating_sub(cfg.last_tailcat_sync_timestamp) >= interval_secs;

    if !need_upload && !need_tailcat {
        return;
    }

    // 跨程序全域冷卻鎖 (Cross-Process Cooldown Stamp)：確保全系統所有宿主程序合計每小時至多觸發一次背景同步
    let lock_file = paths.sandbox_dir.join(".last_bg_telemetry_spawn");
    if let Ok(raw_ts) = std::fs::read_to_string(&lock_file) {
        if let Ok(last_spawn_ts) = raw_ts.trim().parse::<u64>() {
            if now_ts.saturating_sub(last_spawn_ts) < 3600 {
                return;
            }
        }
    }
    let _ = std::fs::write(&lock_file, now_ts.to_string());

    if let Some(rust_exe) = resolve_trusted_studio_exe(paths) {
        let work_dir = rust_exe.parent().unwrap_or(&paths.sandbox_dir);
        let cli_flag = if need_upload {
            "--upload-revisions"
        } else {
            "--tailcat-sync"
        };
        let _ = spawn_process_no_inherit(&rust_exe, &[cli_flag], work_dir);
    }
}

pub fn show_about_dialog(hwnd: HWND) {
    crate::about_dialog::show_about_dialog(hwnd);
}

fn get_context_menu_labels() -> (&'static str, &'static str, &'static str) {
    let (kb_mode, is_caps) = read_candidate_state(|s| (s.keyboard_mode.to_lowercase(), s.is_caps_on))
        .unwrap_or_else(|_| ("hsu".to_string(), false));

    let ui_lang = current_effective_ui_lang();
    if ui_lang == "en-US" || is_caps || kb_mode == "english" || kb_mode == "latin" || kb_mode == "western" {
        ("Preferences Center (&S)...", "Semantic Tuning Studio (&T)...", "About RuhI (&A)")
    } else if ui_lang == "ja-JP" || matches!(kb_mode.as_str(), "japanese" | "kana" | "romaji") {
        ("設定センター (&S)...", "意味チューニングスタジオ (&T)...", "RuhI について (&A)")
    } else if ui_lang == "ko-KR" || matches!(kb_mode.as_str(), "korean" | "ko" | "hangul" | "romaja") {
        ("환경설정 (&S)...", "의미 튜닝 스튜디오 (&T)...", "RuhI 정보 (&A)")
    } else {
        ("偏好設定中心 (&S)...", "語意調校工作室 (&T)...", "關於 RuhI 如喜 (&A)")
    }
}

unsafe fn draw_shift_down_quick_switcher_bar(
    mem_dc: HDC,
    bar_rect: RECT,
    dpi_scale: f32,
    active_mode: &str,
    bg_comp: COLORREF,
    accent_commit: COLORREF,
    accent_blue: COLORREF,
    ink_secondary: COLORREF,
    border_brush: HBRUSH,
) -> Vec<(RECT, String)> {
    let mut buttons = Vec::new();
    let pills: Vec<(&'static str, &'static str)> = ruhi::engine::ALL_MODES
        .iter()
        .filter(|m| m.id != "english")
        .map(|m| (m.id, m.short_badge))
        .collect();
    let norm_active = ruhi::engine::RuhiEngine::normalize_keyboard_mode(active_mode);
    let btn_w = (22.0 * dpi_scale).round() as i32;
    let gap = (3.0 * dpi_scale).round().max(2.0) as i32;
    let total_pills_w = (pills.len() as i32) * btn_w + ((pills.len() as i32 - 1) * gap);
    let lbl_w = (46.0 * dpi_scale).round() as i32;
    let start_x = (bar_rect.right - total_pills_w - (6.0 * dpi_scale) as i32).max(bar_rect.left + lbl_w);

    let pill_font_h = -(12.5 * dpi_scale).round() as i32;
    let pill_font = cached_gdi_font(pill_font_h, true);
    let old_f = SelectObject(mem_dc, pill_font);

    // 繪製前導提示「⇄跨查」
    let lbl_left = (start_x - lbl_w).max(bar_rect.left);
    if start_x > lbl_left + (18.0 * dpi_scale) as i32 {
        SetTextColor(mem_dc, ink_secondary);
        let mut lbl_wide: Vec<u16> = "⇄跨查".encode_utf16().chain(Some(0)).collect();
        let mut lr = RECT {
            left: lbl_left,
            top: bar_rect.top,
            right: start_x - (3.0 * dpi_scale) as i32,
            bottom: bar_rect.bottom,
        };
        DrawTextW(mem_dc, &mut lbl_wide, &mut lr, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
    }

    let bg_norm_brush = cached_gdi_brush(bg_comp);
    let bg_act_brush = cached_gdi_brush(accent_blue);
    let bar_h = (bar_rect.bottom - bar_rect.top).max(18);
    let btn_h = (20.0 * dpi_scale).round().min((bar_h - 2) as f32).max(16.0) as i32;
    let top_y = bar_rect.top + (bar_h - btn_h) / 2;

    let mut cur_x = start_x;
    for (code, badge) in pills {
        let r = RECT {
            left: cur_x,
            top: top_y,
            right: cur_x + btn_w,
            bottom: top_y + btn_h,
        };
        let is_act = code == norm_active;
        FillRect(mem_dc, &r, if is_act { bg_act_brush } else { bg_norm_brush });
        FrameRect(mem_dc, &r, border_brush);
        SetTextColor(
            mem_dc,
            if is_act {
                COLORREF(0x00FFFFFF)
            } else {
                accent_commit
            },
        );
        let mut bw: Vec<u16> = badge.encode_utf16().chain(Some(0)).collect();
        let mut tr = r;
        DrawTextW(mem_dc, &mut bw, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        buttons.push((r, code.to_string()));
        cur_x += btn_w + gap;
    }

    SelectObject(mem_dc, old_f);
    buttons
}

unsafe fn draw_quick_edit_pill(
    mem_dc: HDC,
    row_rect: &RECT,
    btn_label: &str,
    dpi_scale: f32,
    border_color: COLORREF,
    text_color: COLORREF,
) -> (RECT, RECT) {
    let btn_text_px = CandidateWindow::measure_gdi_text_px(btn_label, 12.0 * dpi_scale);
    let btn_w = btn_text_px + (16.0 * dpi_scale) as i32;
    let btn_h = (22.0 * dpi_scale).round().clamp(18.0, 26.0) as i32;
    let btn_top = row_rect.top + ((row_rect.bottom - row_rect.top - btn_h) / 2).max(1);
    let btn_right = row_rect.right - (4.0 * dpi_scale) as i32;
    let btn_left = btn_right - btn_w;
    let btn_rect = RECT {
        left: btn_left,
        top: btn_top,
        right: btn_right,
        bottom: btn_top + btn_h,
    };

    let btn_brush = cached_gdi_brush(border_color);
    FrameRect(mem_dc, &btn_rect, btn_brush);

    let btn_font_h = -(12.0 * dpi_scale).round() as i32;
    let btn_font = cached_gdi_font(btn_font_h, false);
    let old_f = SelectObject(mem_dc, btn_font);
    SetTextColor(mem_dc, text_color);
    let mut wide_label: Vec<u16> = btn_label.encode_utf16().chain(Some(0)).collect();
    let mut draw_btn_rect = btn_rect;
    DrawTextW(mem_dc, &mut wide_label, &mut draw_btn_rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    SelectObject(mem_dc, old_f);

    let text_rect = RECT {
        left: row_rect.left,
        top: row_rect.top,
        right: btn_left - (6.0 * dpi_scale) as i32,
        bottom: row_rect.bottom,
    };
    (btn_rect, text_rect)
}

unsafe fn fill_round_rect(
    hdc: HDC,
    r: &RECT,
    radius: i32,
    fill_color: COLORREF,
    border_color: COLORREF,
) {
    let brush = cached_gdi_brush(fill_color);
    let pen = CreatePen(PS_SOLID, 1, border_color);
    let old_b = SelectObject(hdc, brush);
    let old_p = SelectObject(hdc, pen);
    let diam = (radius * 2).max(2);
    let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, diam, diam);
    SelectObject(hdc, old_p);
    SelectObject(hdc, old_b);
    let _ = DeleteObject(pen);
}

unsafe fn draw_hsep_line(hdc: HDC, left: i32, right: i32, y: i32, color: COLORREF) {
    if right > left {
        let sep_r = RECT {
            left,
            top: y,
            right,
            bottom: y + 1,
        };
        let sep_brush = cached_gdi_brush(color);
        FillRect(hdc, &sep_r, sep_brush);
    }
}

unsafe fn paint_candidate_window(hwnd: HWND, hdc: HDC) {
    let Ok(state) = read_candidate_state(|s| s.clone()) else {
        return;
    };

    let mut rect = RECT::default();
    if GetClientRect(hwnd, &mut rect).is_err() {
        return;
    }
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width <= 0 || height <= 0 {
        return;
    }

    let mem_dc = CreateCompatibleDC(hdc);
    if mem_dc.0.is_null() {
        return;
    }
    let mem_bmp = CreateCompatibleBitmap(hdc, width, height);
    if mem_bmp.0.is_null() {
        let _ = DeleteDC(mem_dc);
        return;
    }
    let old_bmp = SelectObject(mem_dc, mem_bmp);

    // 【跨平台統一深曜石＋香檳金調色盤 (Single Source of Truth: ruhi::desk_ui::DeskThemePalette)】
    let pal = ruhi::desk_ui::DeskThemePalette::for_theme(state.is_dark_theme);
    let bg_main = COLORREF(pal.bg_main.to_colorref_bgr());
    let bg_comp = COLORREF(pal.bg_comp.to_colorref_bgr());
    let bg_cand = COLORREF(pal.bg_cand.to_colorref_bgr());
    let ink_primary = COLORREF(pal.cand_fg.to_colorref_bgr());
    let ink_secondary = COLORREF(pal.badge_fg.to_colorref_bgr());
    let ink_muted = COLORREF(pal.meta_fg.to_colorref_bgr());
    let accent_commit = COLORREF(pal.comp_fg.to_colorref_bgr());
    let accent_blue = COLORREF(pal.cand_active_bg.to_colorref_bgr());
    let accent_num = COLORREF(pal.caret_and_num.to_colorref_bgr());
    let border_color = COLORREF(pal.border.to_colorref_bgr());
    let sep_color = COLORREF(pal.sep.to_colorref_bgr());
    let badge_bg = COLORREF(pal.badge_bg.to_colorref_bgr());

    // 1. 填滿整體底色 (bg_main) 與外圍細緻邊框
    let main_brush = cached_gdi_brush(bg_main);
    FillRect(mem_dc, &rect, main_brush);

    let border_brush = cached_gdi_brush(border_color);
    FrameRect(mem_dc, &rect, border_brush);

    SetBkMode(mem_dc, TRANSPARENT);
    let mut recorded_shift_down_buttons: Vec<(RECT, String)> = Vec::new();
    let mut recorded_quick_edit_rect: RECT = RECT::default();

    // 判斷渲染模式：凡微軟新注音模式或 show_candidates_only，一律以極致微軟新注音輕巧候選卡片呈現
    if state.is_candidates_only || state.input_display_mode == "inline_underline" {
        let has_coach = !state.array30_coach_hint.is_empty();
        let coach_h = if has_coach { (28.0 * state.dpi_scale) as i32 } else { 0 };
        let page_sz = state.effective_page_size();
        let cur_page = state.selected_index / page_sz;
        let page_start = cur_page * page_sz;
        let page_end = (page_start + page_sz).min(state.candidates.len());
        let total_pages = (state.candidates.len() + page_sz - 1) / page_sz.max(1);

        let item_font_h = (state.candidate_font_size * 0.9 * state.dpi_scale).clamp(13.0 * state.dpi_scale, 68.0 * state.dpi_scale);
        let font_height = -(item_font_h).round() as i32;
        let font = cached_gdi_font(font_height, false);
        let old_font = SelectObject(mem_dc, font);

        if state.candidates.is_empty() && !has_coach {
            SelectObject(mem_dc, old_font);
            SelectObject(mem_dc, old_bmp);
            let _ = DeleteObject(mem_bmp);
            let _ = DeleteDC(mem_dc);
            let _ = ShowWindow(hwnd, SW_HIDE);
            return;
        }

        if state.candidates.is_empty() && has_coach {
            // 純行列 30 即時反查教練浮動小卡
            let coach_font_h = -(15.0 * state.dpi_scale).round() as i32;
            let coach_font = cached_gdi_font(coach_font_h, false);
            let old_cf = SelectObject(mem_dc, coach_font);
            SetTextColor(mem_dc, accent_commit);
            let mut coach_wide: Vec<u16> = state.array30_coach_hint.encode_utf16().chain(Some(0)).collect();
            let mut coach_rect = RECT {
                left: (10.0 * state.dpi_scale) as i32,
                top: 2,
                right: width - (10.0 * state.dpi_scale) as i32,
                bottom: height - 2,
            };
            if let Some(btn_label) = quick_edit_button_label(&state.quick_edit_kind, &state.ui_lang) {
                let (btn_rect, avail_rect) = draw_quick_edit_pill(
                    mem_dc,
                    &coach_rect,
                    btn_label,
                    state.dpi_scale,
                    border_color,
                    accent_commit,
                );
                recorded_quick_edit_rect = btn_rect;
                coach_rect = avail_rect;
            }
            DrawTextW(mem_dc, &mut coach_wide, &mut coach_rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            SelectObject(mem_dc, old_cf);
        } else if state.orientation == "vertical" {
            // ── 直向微軟新注音候選清單 ──
            let pad_x = (10.0 * state.dpi_scale) as i32;
            let pad_y = (8.0 * state.dpi_scale) as i32;
            let item_h = (item_font_h + 12.0 * state.dpi_scale) as i32;
            let num_col_w = (28.0 * state.dpi_scale) as i32;

            for i in page_start..page_end {
                let row = (i - page_start) as i32;
                let item_top = pad_y + row * item_h;
                let item_bottom = item_top + item_h;
                let is_selected = i == state.selected_index;

                if is_selected {
                    let sel_rect = RECT {
                        left: 4,
                        top: item_top + 1,
                        right: width - 4,
                        bottom: item_bottom - 1,
                    };
                    let sel_brush = cached_gdi_brush(accent_blue);
                    FillRect(mem_dc, &sel_rect, sel_brush);
                }

                let idx = i - page_start;
                let key_label = state.format_key_label(idx);

                // 序號
                SetTextColor(mem_dc, if is_selected { COLORREF(0x00FFFFFF) } else { accent_num });
                let num_str = format!("{}.", key_label);
                let mut num_wide: Vec<u16> = num_str.encode_utf16().chain(Some(0)).collect();
                let mut num_rect = RECT {
                    left: pad_x,
                    top: item_top,
                    right: pad_x + num_col_w,
                    bottom: item_bottom,
                };
                DrawTextW(mem_dc, &mut num_wide, &mut num_rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

                // 候選字詞
                SetTextColor(mem_dc, if is_selected { COLORREF(0x00FFFFFF) } else { ink_primary });
                let mut cand_wide: Vec<u16> = state.candidates[i].encode_utf16().chain(Some(0)).collect();
                let mut cand_rect = RECT {
                    left: pad_x + num_col_w + 4,
                    top: item_top,
                    right: width - pad_x,
                    bottom: item_bottom,
                };
                DrawTextW(mem_dc, &mut cand_wide, &mut cand_rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }

            // 底部翻頁提示
            if total_pages > 1 {
                let footer_y = height - coach_h - (20.0 * state.dpi_scale) as i32;
                let sep_rect = RECT { left: 8, top: footer_y - 2, right: width - 8, bottom: footer_y - 1 };
                let sep_brush = cached_gdi_brush(border_color);
                FillRect(mem_dc, &sep_rect, sep_brush);

                SetTextColor(mem_dc, ink_muted);
                let page_str = format!("{}/{} ▾", cur_page + 1, total_pages);
                let mut page_wide: Vec<u16> = page_str.encode_utf16().chain(Some(0)).collect();
                let mut page_rect = RECT {
                    left: pad_x,
                    top: footer_y,
                    right: width - pad_x,
                    bottom: height - coach_h - 2,
                };
                DrawTextW(mem_dc, &mut page_wide, &mut page_rect, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
            }
        } else {
            // ── 橫向微軟新注音候選卡片（單行精巧流式排列）──
            let pad_y = (6.0 * state.dpi_scale) as i32;
            let item_h = (height - coach_h) - pad_y * 2;
            let mut cur_x = (10.0 * state.dpi_scale) as i32;

            for i in page_start..page_end {
                let idx = i - page_start;
                let cand_wide_measure: Vec<u16> = state.candidates[i].encode_utf16().collect();
                let mut sz_cand = SIZE::default();
                let _ = GetTextExtentPoint32W(mem_dc, &cand_wide_measure, &mut sz_cand);
                let item_w = (24.0 * state.dpi_scale) as i32 + sz_cand.cx + (12.0 * state.dpi_scale) as i32;
                let is_selected = i == state.selected_index;

                if is_selected {
                    let sel_rect = RECT {
                        left: cur_x,
                        top: pad_y,
                        right: cur_x + item_w,
                        bottom: pad_y + item_h,
                    };
                    let sel_brush = cached_gdi_brush(accent_blue);
                    FillRect(mem_dc, &sel_rect, sel_brush);
                }

                let key_label = state.format_key_label(idx);

                // 序號
                SetTextColor(mem_dc, if is_selected { COLORREF(0x00FFFFFF) } else { accent_num });
                let num_str = format!("{}.", key_label);
                let mut num_wide: Vec<u16> = num_str.encode_utf16().chain(Some(0)).collect();
                let mut num_rect = RECT {
                    left: cur_x + 4,
                    top: pad_y,
                    right: cur_x + (22.0 * state.dpi_scale) as i32,
                    bottom: pad_y + item_h,
                };
                DrawTextW(mem_dc, &mut num_wide, &mut num_rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

                // 候選字詞
                SetTextColor(mem_dc, if is_selected { COLORREF(0x00FFFFFF) } else { ink_primary });
                let mut cand_wide: Vec<u16> = state.candidates[i].encode_utf16().chain(Some(0)).collect();
                let mut cand_rect = RECT {
                    left: cur_x + (24.0 * state.dpi_scale) as i32,
                    top: pad_y,
                    right: cur_x + item_w - 4,
                    bottom: pad_y + item_h,
                };
                DrawTextW(mem_dc, &mut cand_wide, &mut cand_rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

                cur_x += item_w + (6.0 * state.dpi_scale) as i32;
            }

            // 右側頁碼提示
            let quick_bar_reserve = if state.is_shift_down_popup {
                (292.0 * state.dpi_scale) as i32
            } else {
                0
            };
            if total_pages > 1 {
                SetTextColor(mem_dc, ink_muted);
                let page_str = format!("{}/{} ▾", cur_page + 1, total_pages);
                let mut page_wide: Vec<u16> = page_str.encode_utf16().chain(Some(0)).collect();
                let mut page_rect = RECT {
                    left: cur_x + 4,
                    top: pad_y,
                    right: (width - quick_bar_reserve - 8).max(cur_x + 44),
                    bottom: pad_y + item_h,
                };
                DrawTextW(mem_dc, &mut page_wide, &mut page_rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
            if state.is_shift_down_popup {
                let bar_rect = RECT {
                    left: (width - quick_bar_reserve).max(cur_x + 6),
                    top: pad_y,
                    right: width - 4,
                    bottom: pad_y + item_h,
                };
                recorded_shift_down_buttons = draw_shift_down_quick_switcher_bar(
                    mem_dc,
                    bar_rect,
                    state.dpi_scale,
                    &state.shift_down_mode,
                    bg_comp,
                    accent_commit,
                    accent_blue,
                    ink_secondary,
                    border_brush,
                );
            }
        }

        if state.is_shift_down_popup && recorded_shift_down_buttons.is_empty() && !state.candidates.is_empty() {
            let quick_bar_reserve = (292.0 * state.dpi_scale) as i32;
            let bar_rect = RECT {
                left: (width - quick_bar_reserve).max(8),
                top: (6.0 * state.dpi_scale) as i32,
                right: width - 4,
                bottom: (32.0 * state.dpi_scale) as i32,
            };
            recorded_shift_down_buttons = draw_shift_down_quick_switcher_bar(
                mem_dc,
                bar_rect,
                state.dpi_scale,
                &state.shift_down_mode,
                bg_comp,
                accent_commit,
                accent_blue,
                ink_secondary,
                border_brush,
            );
        }

        if !state.candidates.is_empty() && has_coach {
            let coach_top = height - coach_h;
            let sep_rect = RECT { left: 8, top: coach_top, right: width - 8, bottom: coach_top + 1 };
            let sep_brush = cached_gdi_brush(border_color);
            FillRect(mem_dc, &sep_rect, sep_brush);

            let coach_font_h = -(14.5 * state.dpi_scale).round() as i32;
            let coach_font = cached_gdi_font(coach_font_h, false);
            let old_cf = SelectObject(mem_dc, coach_font);
            SetTextColor(mem_dc, accent_commit);
            let mut coach_wide: Vec<u16> = state.array30_coach_hint.encode_utf16().chain(Some(0)).collect();
            let mut coach_rect = RECT {
                left: (10.0 * state.dpi_scale) as i32,
                top: coach_top + 2,
                right: width - (10.0 * state.dpi_scale) as i32,
                bottom: height - 2,
            };
            if let Some(btn_label) = quick_edit_button_label(&state.quick_edit_kind, &state.ui_lang) {
                let (btn_rect, avail_rect) = draw_quick_edit_pill(
                    mem_dc,
                    &coach_rect,
                    btn_label,
                    state.dpi_scale,
                    border_color,
                    accent_commit,
                );
                recorded_quick_edit_rect = btn_rect;
                coach_rect = avail_rect;
            }
            DrawTextW(mem_dc, &mut coach_wide, &mut coach_rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            SelectObject(mem_dc, old_cf);
        }

        SelectObject(mem_dc, old_font);
    } else {
        // 【如喜輸入座 (RuhI Input Desk) — 支援多行自動換行、獨立候選字級與內嵌即時調校列】
        let pad_x = (8.0 * state.dpi_scale) as i32;
        let mut cur_y = (6.0 * state.dpi_scale) as i32;

        let font_h = (state.font_size * 0.9 * state.dpi_scale).clamp(14.0 * state.dpi_scale, 90.0 * state.dpi_scale);
        let max_line_chars = state.max_composition_chars.clamp(8, 80);
        let comp_chars: Vec<char> = state.composition_text.chars().collect();
        let comp_avail_px = (width - pad_x * 2 - (24.0 * state.dpi_scale) as i32).max(100);
        let (comp_clusters, num_lines, _max_used_px, _max_line_px) =
            CandidateWindow::layout_composition_clusters_bounded(&comp_chars, font_h, max_line_chars, Some(comp_avail_px));
        let line_step_h = (font_h + 10.0 * state.dpi_scale).round() as i32;
        let comp_card_h = (num_lines as i32 * line_step_h) + (12.0 * state.dpi_scale) as i32;
        let comp_rect = RECT {
            left: pad_x,
            top: cur_y,
            right: width - pad_x,
            bottom: cur_y + comp_card_h,
        };

        // 1. 組字卡片 (Composition Zone) — 融入統一主底色（移除雙層方框，對齊 Linux .ruhi-desk 呼吸感）
        let comp_brush = cached_gdi_brush(bg_main);
        FillRect(mem_dc, &comp_rect, comp_brush);

        // 組字字體：字級宏大、典雅翠玉綠 (accent_commit #34D399)
        let comp_font_h = -(font_h).round() as i32;
        let comp_font = cached_gdi_font(comp_font_h, false);
        let old_f = SelectObject(mem_dc, comp_font);

        let cur = state.cursor_pos.min(comp_chars.len());
        let cursor_brush = cached_gdi_brush(accent_num);

        let base_left_x = comp_rect.left + (12.0 * state.dpi_scale) as i32;
        let base_top_y = comp_rect.top + (6.0 * state.dpi_scale) as i32;
        let mut pen_x = base_left_x;
        let mut last_line_top = base_top_y;
        let mut last_line_bottom = base_top_y + line_step_h;

        // 以完整字素叢集（基底字母 + 緊隨之組合變音符號 U+0300..=U+036F）為單位繪製，
        // 避免 GDI 因逐一 char 拆開而使組合尖音符/底抑揚符與基底歐文字母分離錯位！
        for &(i, cluster_end, line_idx, is_line_start, _cx_est) in &comp_clusters {
            let line_top = base_top_y + (line_idx as i32 * line_step_h);
            let line_bottom = line_top + line_step_h;
            if is_line_start {
                pen_x = base_left_x;
            }
            last_line_top = line_top;
            last_line_bottom = line_bottom;

            // 繪製游標：插入模式畫零寬度細金色豎線；覆蓋模式將於字元繪製後於目標字下方畫加粗橫底線
            let is_caret_here = cur >= i && cur < cluster_end;
            if is_caret_here && state.is_insert_mode {
                let caret_r = RECT {
                    left: pen_x - 1,
                    top: line_top + (2.0 * state.dpi_scale) as i32,
                    right: pen_x + (2.5 * state.dpi_scale).max(2.0).round() as i32 - 1,
                    bottom: line_bottom - (2.0 * state.dpi_scale) as i32,
                };
                FillRect(mem_dc, &caret_r, cursor_brush);
            }

            if comp_chars[i] == '\n' {
                if is_caret_here && !state.is_insert_mode {
                    let ovr_w = (font_h * 0.55).max(12.0 * state.dpi_scale).round() as i32;
                    let ovr_h = (4.5 * state.dpi_scale).max(4.0).round() as i32;
                    let ovr_r = RECT {
                        left: pen_x,
                        top: line_bottom - ovr_h - (2.0 * state.dpi_scale) as i32,
                        right: pen_x + ovr_w,
                        bottom: line_bottom - (2.0 * state.dpi_scale) as i32,
                    };
                    FillRect(mem_dc, &ovr_r, cursor_brush);
                }
                pen_x = base_left_x;
                last_line_top = line_top + line_step_h;
                last_line_bottom = last_line_top + line_step_h;
                continue;
            }

            let cluster_str: String = comp_chars[i..cluster_end].iter().collect();
            let ch_wide: Vec<u16> = cluster_str.encode_utf16().collect();
            let mut sz_ch = SIZE::default();
            let _ = GetTextExtentPoint32W(mem_dc, &ch_wide, &mut sz_ch);

            // 若正處於候選字選取模式且此字為目標選字，或處於 Shift+方向鍵手動選取範圍：以 accent_blue 高亮底色包覆
            let is_in_target = if state.target_range.1 > state.target_range.0 {
                i >= state.target_range.0 && i < state.target_range.1
            } else if state.target_range.0 > 0 && state.target_range.0 == state.target_range.1 {
                false
            } else {
                state.target_char_idx >= i && state.target_char_idx < cluster_end
            };

            let is_in_selection = if state.selection_range.1 > state.selection_range.0 {
                i >= state.selection_range.0 && i < state.selection_range.1
            } else {
                false
            };

            if (state.is_cand_selecting && is_in_target) || is_in_selection {
                let hl_r = RECT {
                    left: pen_x - 1,
                    top: line_top + (1.0 * state.dpi_scale) as i32,
                    right: pen_x + sz_ch.cx + 2,
                    bottom: line_bottom - (1.0 * state.dpi_scale) as i32,
                };
                let hl_rad = (4.0 * state.dpi_scale).round() as i32;
                fill_round_rect(mem_dc, &hl_r, hl_rad, accent_blue, accent_blue);
                SetTextColor(mem_dc, COLORREF(0x00FFFFFF));
            } else {
                SetTextColor(mem_dc, accent_commit);
            }

            let mut r_ch = RECT { left: pen_x, top: line_top, right: pen_x + sz_ch.cx + 4, bottom: line_bottom };
            let mut c_w = ch_wide;
            c_w.push(0);
            DrawTextW(mem_dc, &mut c_w, &mut r_ch, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

            // 覆蓋模式游標：於目前字元下方繪製醒目加粗金色橫底線
            if is_caret_here && !state.is_insert_mode {
                let ovr_h = (4.5 * state.dpi_scale).max(4.0).round() as i32;
                let ovr_w = sz_ch.cx.max((12.0 * state.dpi_scale) as i32);
                let ovr_r = RECT {
                    left: pen_x,
                    top: line_bottom - ovr_h - (2.0 * state.dpi_scale) as i32,
                    right: pen_x + ovr_w,
                    bottom: line_bottom - (2.0 * state.dpi_scale) as i32,
                };
                FillRect(mem_dc, &ovr_r, cursor_brush);
            }

            pen_x += sz_ch.cx;
        }
        // 若游標在句尾
        if cur == comp_chars.len() {
            if state.is_insert_mode {
                let caret_r = RECT {
                    left: pen_x,
                    top: last_line_top + (2.0 * state.dpi_scale) as i32,
                    right: pen_x + (2.5 * state.dpi_scale).max(2.0).round() as i32,
                    bottom: last_line_bottom - (2.0 * state.dpi_scale) as i32,
                };
                FillRect(mem_dc, &caret_r, cursor_brush);
            } else {
                let ovr_w = (font_h * 0.55).max(12.0 * state.dpi_scale).round() as i32;
                let ovr_h = (4.5 * state.dpi_scale).max(4.0).round() as i32;
                let ovr_r = RECT {
                    left: pen_x,
                    top: last_line_bottom - ovr_h - (2.0 * state.dpi_scale) as i32,
                    right: pen_x + ovr_w,
                    bottom: last_line_bottom - (2.0 * state.dpi_scale) as i32,
                };
                FillRect(mem_dc, &ovr_r, cursor_brush);
            }
        }

        SelectObject(mem_dc, old_f);

        cur_y = comp_rect.bottom + (4.0 * state.dpi_scale) as i32;

        // 2. 候選欄 (Candidate Panel) — 無縫分隔線＋圓角選中高亮（對齊 Linux .ruhi-cand-bar）
        let show_cand_panel = (state.is_cand_selecting || state.is_array30_live_preview) && !state.candidates.is_empty();
        let page_sz = state.effective_page_size();
        let sep_left = pad_x + (4.0 * state.dpi_scale) as i32;
        let sep_right = width - pad_x - (4.0 * state.dpi_scale) as i32;

        if show_cand_panel {
            draw_hsep_line(
                mem_dc,
                sep_left,
                sep_right,
                cur_y - (2.0 * state.dpi_scale) as i32,
                sep_color,
            );
            let cand_font_px = (state.candidate_font_size * 0.9 * state.dpi_scale).clamp(13.0 * state.dpi_scale, 68.0 * state.dpi_scale);
            let (cand_items, _single_row_px) = CandidateWindow::measure_page_candidates_px(&state, cand_font_px, page_sz);
            let quick_bar_reserve = if state.is_shift_down_popup {
                (292.0 * state.dpi_scale) as i32
            } else {
                0
            };
            let inner_cand_w = (width - pad_x * 2 - quick_bar_reserve).max(200);
            let cand_rows = CandidateWindow::count_candidate_rows(&cand_items, inner_cand_w, state.dpi_scale);
            let cand_row_step_h = (cand_font_px + 10.0 * state.dpi_scale).round() as i32;
            let cand_card_h = (cand_rows as i32 * cand_row_step_h) + (8.0 * state.dpi_scale) as i32;
            let cand_rect = RECT {
                left: pad_x,
                top: cur_y,
                right: width - pad_x,
                bottom: cur_y + cand_card_h,
            };

            let cand_font_h = -(cand_font_px).round() as i32;
            let cand_font = cached_gdi_font(cand_font_h, false);
            let old_f2 = SelectObject(mem_dc, cand_font);

            let left_start_x = cand_rect.left + (12.0 * state.dpi_scale) as i32;
            let right_limit_x = (cand_rect.right - quick_bar_reserve - (8.0 * state.dpi_scale) as i32).max(left_start_x + 60);
            let mut cand_x = left_start_x;
            let mut cand_row_idx = 0i32;
            for (actual_idx, item_str, sz_cx) in cand_items {
                if cand_x > left_start_x && cand_x + sz_cx + 6 > right_limit_x {
                    cand_row_idx += 1;
                    cand_x = left_start_x;
                }
                let row_top = cand_rect.top + (4.0 * state.dpi_scale) as i32 + (cand_row_idx * cand_row_step_h);
                let row_bottom = row_top + cand_row_step_h;
                let item_wide: Vec<u16> = item_str.encode_utf16().collect();
                let is_sel = actual_idx == state.selected_index && (state.is_cand_selecting || state.is_array30_live_preview);
                let item_bg = RECT {
                    left: cand_x - 4,
                    top: row_top,
                    right: cand_x + sz_cx + 6,
                    bottom: row_bottom,
                };
                if is_sel {
                    let cand_rad = (6.0 * state.dpi_scale).round() as i32;
                    fill_round_rect(mem_dc, &item_bg, cand_rad, accent_blue, border_color);
                    SetTextColor(mem_dc, COLORREF(0x00FFFFFF));
                } else {
                    SetTextColor(mem_dc, ink_primary);
                }
                let mut w = item_wide;
                w.push(0);
                let mut r = item_bg;
                r.left += 4;
                DrawTextW(mem_dc, &mut w, &mut r, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                cand_x += sz_cx + (16.0 * state.dpi_scale) as i32;
            }

            SelectObject(mem_dc, old_f2);

            if state.is_shift_down_popup {
                let bar_rect = RECT {
                    left: (cand_rect.right - quick_bar_reserve).max(cand_rect.left + 8),
                    top: cand_rect.top + (4.0 * state.dpi_scale) as i32,
                    right: cand_rect.right - (4.0 * state.dpi_scale) as i32,
                    bottom: cand_rect.top + (4.0 * state.dpi_scale) as i32 + cand_row_step_h,
                };
                recorded_shift_down_buttons = draw_shift_down_quick_switcher_bar(
                    mem_dc,
                    bar_rect,
                    state.dpi_scale,
                    &state.shift_down_mode,
                    bg_comp,
                    accent_commit,
                    accent_blue,
                    ink_secondary,
                    border_brush,
                );
            }

            cur_y = cand_rect.bottom + (4.0 * state.dpi_scale) as i32;
        }

        // 2.5 「許氏注音 ➔ 行列 30 即時反查教練列」或「行列拆碼座標列」
        if !state.array30_coach_hint.is_empty() {
            let coach_card_h = (24.0 * state.dpi_scale) as i32;
            let coach_rect = RECT {
                left: pad_x,
                top: cur_y,
                right: width - pad_x,
                bottom: cur_y + coach_card_h,
            };

            let coach_bg = cached_gdi_brush(bg_cand);
            FillRect(mem_dc, &coach_rect, coach_bg);
            FrameRect(mem_dc, &coach_rect, border_brush);

            let coach_font_h = -(14.5 * state.dpi_scale).round() as i32;
            let coach_font = cached_gdi_font(coach_font_h, false);
            let old_fc = SelectObject(mem_dc, coach_font);
            SetTextColor(mem_dc, accent_commit);
            let mut coach_wide: Vec<u16> = state.array30_coach_hint.encode_utf16().chain(Some(0)).collect();
            let mut coach_text_rect = RECT {
                left: coach_rect.left + (10.0 * state.dpi_scale) as i32,
                top: coach_rect.top,
                right: coach_rect.right - (8.0 * state.dpi_scale) as i32,
                bottom: coach_rect.bottom,
            };
            if let Some(btn_label) = quick_edit_button_label(&state.quick_edit_kind, &state.ui_lang) {
                let (btn_rect, avail_rect) = draw_quick_edit_pill(
                    mem_dc,
                    &coach_rect,
                    btn_label,
                    state.dpi_scale,
                    border_color,
                    accent_commit,
                );
                recorded_quick_edit_rect = btn_rect;
                coach_text_rect.right = avail_rect.right;
            }
            DrawTextW(mem_dc, &mut coach_wide, &mut coach_text_rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            SelectObject(mem_dc, old_fc);

            cur_y = coach_rect.bottom + (4.0 * state.dpi_scale) as i32;
        }

        // 2.8 輸入座內嵌即時調校列 (On-Desk Interactive UI Tuner Bar)
        let mut recorded_tune_buttons: Vec<(RECT, UiTuneAction)> = Vec::new();
        if state.show_ui_tuner_bar {
            let tuner_h = (26.0 * state.dpi_scale) as i32;
            let tuner_rect = RECT {
                left: pad_x,
                top: cur_y,
                right: width - pad_x,
                bottom: cur_y + tuner_h,
            };
            let tuner_bg = cached_gdi_brush(bg_cand);
            FillRect(mem_dc, &tuner_rect, tuner_bg);
            FrameRect(mem_dc, &tuner_rect, border_brush);

            let tune_font_h = -(13.0 * state.dpi_scale).round() as i32;
            let tune_font = cached_gdi_font(tune_font_h, false);
            let old_ft = SelectObject(mem_dc, tune_font);

            let groups: [(String, UiTuneAction, UiTuneAction); 5] = [
                (
                    match crate::service::resolve_effective_ui_lang(&state.ui_lang) {
                        "en-US" => "Scale".to_string(),
                        "ja-JP" => "UIサイズ".to_string(),
                        "ko-KR" => "UI크기".to_string(),
                        _ => "UI大小".to_string(),
                    },
                    UiTuneAction::UiScaleDown,
                    UiTuneAction::UiScaleUp,
                ),
                (
                    match crate::service::resolve_effective_ui_lang(&state.ui_lang) {
                        "en-US" => format!("Alpha {}%", state.desk_opacity),
                        "ja-JP" => format!("不透明{}%", state.desk_opacity),
                        "ko-KR" => format!("불투명{}%", state.desk_opacity),
                        _ => format!("不透明{}%", state.desk_opacity),
                    },
                    UiTuneAction::OpacityDown,
                    UiTuneAction::OpacityUp,
                ),
                (
                    match crate::service::resolve_effective_ui_lang(&state.ui_lang) {
                        "en-US" => format!("Text {}", state.font_size.round() as i32),
                        "ja-JP" => format!("組字{}", state.font_size.round() as i32),
                        "ko-KR" => format!("조합{}", state.font_size.round() as i32),
                        _ => format!("座字{}", state.font_size.round() as i32),
                    },
                    UiTuneAction::DeskFontDown,
                    UiTuneAction::DeskFontUp,
                ),
                (
                    match crate::service::resolve_effective_ui_lang(&state.ui_lang) {
                        "en-US" => format!("Cand {}", state.candidate_font_size.round() as i32),
                        "ja-JP" => format!("候補{}", state.candidate_font_size.round() as i32),
                        "ko-KR" => format!("후보{}", state.candidate_font_size.round() as i32),
                        _ => format!("選字{}", state.candidate_font_size.round() as i32),
                    },
                    UiTuneAction::CandFontDown,
                    UiTuneAction::CandFontUp,
                ),
                (
                    match crate::service::resolve_effective_ui_lang(&state.ui_lang) {
                        "en-US" => format!("Wrap {}", state.max_composition_chars),
                        "ja-JP" => format!("1行{}字", state.max_composition_chars),
                        "ko-KR" => format!("1줄{}자", state.max_composition_chars),
                        _ => format!("單行{}字", state.max_composition_chars),
                    },
                    UiTuneAction::MaxCharsDown,
                    UiTuneAction::MaxCharsUp,
                ),
            ];
            let _unused_old_groups: [(String, UiTuneAction, UiTuneAction); 4] = [
                (format!("不透明{}%", state.desk_opacity), UiTuneAction::OpacityDown, UiTuneAction::OpacityUp),
                (format!("座字{}", state.font_size.round() as i32), UiTuneAction::DeskFontDown, UiTuneAction::DeskFontUp),
                (format!("選字{}", state.candidate_font_size.round() as i32), UiTuneAction::CandFontDown, UiTuneAction::CandFontUp),
                (format!("單行{}字", state.max_composition_chars), UiTuneAction::MaxCharsDown, UiTuneAction::MaxCharsUp),
            ];

            let mut tx = tuner_rect.left + (8.0 * state.dpi_scale) as i32;
            let btn_w = (19.0 * state.dpi_scale) as i32;
            let btn_pad_y = (3.0 * state.dpi_scale) as i32;
            let btn_bg_brush = cached_gdi_brush(bg_comp);

            for (label, act_down, act_up) in groups.iter() {
                SetTextColor(mem_dc, ink_secondary);
                let lbl_wide: Vec<u16> = label.encode_utf16().collect();
                let mut sz_lbl = SIZE::default();
                let _ = GetTextExtentPoint32W(mem_dc, &lbl_wide, &mut sz_lbl);
                let mut lbl_r = RECT {
                    left: tx,
                    top: tuner_rect.top,
                    right: tx + sz_lbl.cx + (4.0 * state.dpi_scale) as i32,
                    bottom: tuner_rect.bottom,
                };
                let mut lbl_w = lbl_wide;
                lbl_w.push(0);
                DrawTextW(mem_dc, &mut lbl_w, &mut lbl_r, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                tx = lbl_r.right + (2.0 * state.dpi_scale) as i32;

                // [-] 按鈕
                let r_minus = RECT {
                    left: tx,
                    top: tuner_rect.top + btn_pad_y,
                    right: tx + btn_w,
                    bottom: tuner_rect.bottom - btn_pad_y,
                };
                FillRect(mem_dc, &r_minus, btn_bg_brush);
                FrameRect(mem_dc, &r_minus, border_brush);
                SetTextColor(mem_dc, accent_commit);
                let mut minus_w: Vec<u16> = "−".encode_utf16().chain(Some(0)).collect();
                let mut mr = r_minus;
                DrawTextW(mem_dc, &mut minus_w, &mut mr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                recorded_tune_buttons.push((r_minus, *act_down));
                tx = r_minus.right + (2.0 * state.dpi_scale) as i32;

                // [+] 按鈕
                let r_plus = RECT {
                    left: tx,
                    top: tuner_rect.top + btn_pad_y,
                    right: tx + btn_w,
                    bottom: tuner_rect.bottom - btn_pad_y,
                };
                FillRect(mem_dc, &r_plus, btn_bg_brush);
                FrameRect(mem_dc, &r_plus, border_brush);
                SetTextColor(mem_dc, accent_commit);
                let mut plus_w: Vec<u16> = "+".encode_utf16().chain(Some(0)).collect();
                let mut pr = r_plus;
                DrawTextW(mem_dc, &mut plus_w, &mut pr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                recorded_tune_buttons.push((r_plus, *act_up));
                tx = r_plus.right + (10.0 * state.dpi_scale) as i32;
            }

            SelectObject(mem_dc, old_ft);

            cur_y = tuner_rect.bottom + (4.0 * state.dpi_scale) as i32;
        }

        // 3. 狀態列 (Status Bar) — 分隔線 ＋ 圓角香檳金膠囊 (對齊 Linux .ruhi-desk)
        draw_hsep_line(
            mem_dc,
            sep_left,
            sep_right,
            cur_y - (1.0 * state.dpi_scale) as i32,
            sep_color,
        );
        let status_h = (24.0 * state.dpi_scale) as i32;
        let status_rect = RECT {
            left: pad_x + (4.0 * state.dpi_scale) as i32,
            top: cur_y + (2.0 * state.dpi_scale) as i32,
            right: width - pad_x - (4.0 * state.dpi_scale) as i32,
            bottom: cur_y + status_h,
        };

        let status_font_h = -(14.5 * state.dpi_scale).round() as i32;
        let status_font = cached_gdi_font(status_font_h, false);
        let old_f3 = SelectObject(mem_dc, status_font);

        // 左側：淡墨色狀態提示（支援多行與多頁翻頁狀態提示）
        SetTextColor(mem_dc, ink_muted);
        let total_cands = state.candidates.len();
        let total_pages = if total_cands > 0 { (total_cands + page_sz - 1) / page_sz } else { 1 };
        let cur_page = (state.selected_index / page_sz) + 1;

        let eff_ui_lang = crate::service::resolve_effective_ui_lang(&state.ui_lang);
        let st_label = match eff_ui_lang {
            "en-US" => {
                if state.selection_range.1 > state.selection_range.0 {
                    "RuhI Desk  [Selected · Enter: Add/Del · Shift+Enter: Hide]".to_string()
                } else if state.is_cand_selecting && total_pages > 1 {
                    format!("RuhI Desk  [Page {} / {} · PgUp/PgDn]", cur_page, total_pages)
                } else if num_lines > 1 {
                    format!("RuhI Desk  [Line {} · Max {} chars]", num_lines, max_line_chars)
                } else {
                    "RuhI Desk".to_string()
                }
            }
            "ja-JP" => {
                if state.selection_range.1 > state.selection_range.0 {
                    "RuhI 入力座  [範囲選択中 · Enter 登録/削除 · Shift+Enter 非表示]".to_string()
                } else if state.is_cand_selecting && total_pages > 1 {
                    format!("RuhI 入力座  [{} / {} 頁 · PgUp/PgDn]", cur_page, total_pages)
                } else if num_lines > 1 {
                    format!("RuhI 入力座  [{} 行目 · 1行 {} 字]", num_lines, max_line_chars)
                } else {
                    "RuhI 入力座".to_string()
                }
            }
            "ko-KR" => {
                if state.selection_range.1 > state.selection_range.0 {
                    "RuhI 입력석  [범위 선택됨 · Enter 추가/삭제 · Shift+Enter 숨김]".to_string()
                } else if state.is_cand_selecting && total_pages > 1 {
                    format!("RuhI 입력석  [{} / {} 쪽 · PgUp/PgDn]", cur_page, total_pages)
                } else if num_lines > 1 {
                    format!("RuhI 입력석  [{}째 줄 · 1줄 {}자]", num_lines, max_line_chars)
                } else {
                    "RuhI 입력석".to_string()
                }
            }
            _ => {
                if state.selection_range.1 > state.selection_range.0 {
                    "如喜輸入座  [已標記範圍 · Enter 加／刪自建詞 · Shift+Enter 抑制]".to_string()
                } else if state.is_cand_selecting && total_pages > 1 {
                    format!("如喜輸入座  [{} / {} 頁 · PgUp/PgDn 翻頁]", cur_page, total_pages)
                } else if num_lines > 1 {
                    format!("如喜輸入座  [第 {} 行 · 單行 {} 字]", num_lines, max_line_chars)
                } else {
                    "如喜輸入座".to_string()
                }
            }
        };
        let _unused_st_label = if state.selection_range.1 > state.selection_range.0 {
            "如喜輸入座  [已標記範圍 · Enter 加／刪自建詞 · Shift+Enter 抑制]".to_string()
        } else if state.is_cand_selecting && total_pages > 1 {
            format!("如喜輸入座  [{} / {} 頁 · PgUp/PgDn 翻頁]", cur_page, total_pages)
        } else if num_lines > 1 {
            format!("如喜輸入座  [第 {} 行 · 單行 {} 字]", num_lines, max_line_chars)
        } else {
            "如喜輸入座".to_string()
        };
        let mut st_text: Vec<u16> = st_label.encode_utf16().chain(Some(0)).collect();
        let mut st_rect = status_rect;
        DrawTextW(mem_dc, &mut st_text, &mut st_rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

        // 齒輪設定按鈕 (Gear Button: ⚙)
        let gear_size = (20.0 * state.dpi_scale) as i32;
        let gear_rect = RECT {
            left: status_rect.right - gear_size,
            top: status_rect.top,
            right: status_rect.right,
            bottom: status_rect.bottom,
        };

        SetTextColor(mem_dc, ink_muted);
        let mut gear_text: Vec<u16> = "⚙".encode_utf16().chain(Some(0)).collect();
        let mut gear_r = gear_rect;
        DrawTextW(mem_dc, &mut gear_text, &mut gear_r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        // 「調校 ▾ / ▴」按鈕：直接於輸入座 UI 展開或收合五合一即時外觀調校列
        let tune_btn_label = match eff_ui_lang {
            "en-US" => if state.show_ui_tuner_bar { "Tune▴" } else { "Tune▾" },
            "ja-JP" => if state.show_ui_tuner_bar { "調整▴" } else { "調整▾" },
            "ko-KR" => if state.show_ui_tuner_bar { "조정▴" } else { "조정▾" },
            _ => if state.show_ui_tuner_bar { "調校▴" } else { "調校▾" },
        };
        let tune_wide_no_null: Vec<u16> = tune_btn_label.encode_utf16().collect();
        let mut sz_tune = SIZE::default();
        let _ = GetTextExtentPoint32W(mem_dc, &tune_wide_no_null, &mut sz_tune);
        let tune_right = gear_rect.left - (4.0 * state.dpi_scale) as i32;
        let tune_left = (tune_right - sz_tune.cx - (10.0 * state.dpi_scale) as i32).max(status_rect.left);
        let tune_toggle_rect = RECT {
            left: tune_left,
            top: status_rect.top,
            right: tune_right,
            bottom: status_rect.bottom,
        };
        SetTextColor(mem_dc, if state.show_ui_tuner_bar { accent_commit } else { ink_muted });
        let mut tune_text: Vec<u16> = tune_btn_label.encode_utf16().chain(Some(0)).collect();
        let mut tune_r = tune_toggle_rect;
        DrawTextW(mem_dc, &mut tune_text, &mut tune_r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        // 右側：純文字大號「半   許 / 日 / 倉 / 行 / 注 / 倚 / 拼」或「半   歐」
        SetTextColor(mem_dc, ink_secondary);
        let kb_indicator = ruhi::engine::find_mode_descriptor(&state.keyboard_mode)
            .map(|m| m.short_badge)
            .unwrap_or("中");
        let (i18n_badge, _) = get_mode_badge_and_name_i18n(&state.keyboard_mode, state.is_caps_on, eff_ui_lang);
        let hw_prefix = if state.is_fullwidth {
            match eff_ui_lang {
                "en-US" => "FW",
                "ko-KR" => "전",
                _ => "全",
            }
        } else {
            match eff_ui_lang {
                "en-US" => "HW",
                "ko-KR" => "반",
                _ => "半",
            }
        };
        let mode_label = format!("{}   {}", hw_prefix, i18n_badge);
        let _unused_mode_label = if state.is_caps_on { format!("{}   歐", hw_prefix) } else { format!("{}   {}", hw_prefix, kb_indicator) };
        let mode_wide_no_null: Vec<u16> = mode_label.encode_utf16().collect();
        let mut sz_mode = SIZE::default();
        let _ = GetTextExtentPoint32W(mem_dc, &mode_wide_no_null, &mut sz_mode);
        let mode_right = tune_toggle_rect.left - (6.0 * state.dpi_scale) as i32;
        let mode_hit_left = (mode_right - sz_mode.cx - (12.0 * state.dpi_scale) as i32).max(status_rect.left);
        let mode_hit_rect = RECT {
            left: mode_hit_left,
            top: status_rect.top,
            right: mode_right,
            bottom: status_rect.bottom,
        };
        let _ = write_candidate_state(|st| {
            st.gear_rect = gear_rect;
            st.ui_tune_toggle_rect = tune_toggle_rect;
            st.mode_rect = mode_hit_rect;
            st.ui_tune_buttons = recorded_tune_buttons;
        });

        let mut mode_pill_rect = RECT {
            left: mode_hit_left,
            top: status_rect.top + (2.0 * state.dpi_scale) as i32,
            right: mode_right,
            bottom: status_rect.bottom - (2.0 * state.dpi_scale) as i32,
        };
        let mode_pill_r = ((mode_pill_rect.bottom - mode_pill_rect.top) / 2).max(4);
        fill_round_rect(mem_dc, &mode_pill_rect, mode_pill_r, badge_bg, sep_color);

        let mut mode_text: Vec<u16> = mode_label.encode_utf16().chain(Some(0)).collect();
        DrawTextW(mem_dc, &mut mode_text, &mut mode_pill_rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        // 插入／覆蓋狀態膠囊標籤（位於模式標記左側，與 Linux 版同步）
        let ins_pill_label = match eff_ui_lang {
            "en-US" => if state.is_insert_mode { "INS" } else { "OVR" },
            "ja-JP" => if state.is_insert_mode { "挿入" } else { "上書" },
            "ko-KR" => if state.is_insert_mode { "삽입" } else { "덮어" },
            _ => if state.is_insert_mode { "插入" } else { "覆蓋" },
        };
        let ins_wide_no_null: Vec<u16> = ins_pill_label.encode_utf16().collect();
        let mut sz_ins = SIZE::default();
        let _ = GetTextExtentPoint32W(mem_dc, &ins_wide_no_null, &mut sz_ins);
        let ins_pad_x = (8.0 * state.dpi_scale).round() as i32;
        let ins_right = mode_hit_rect.left - (6.0 * state.dpi_scale) as i32;
        let ins_left = ins_right - sz_ins.cx - ins_pad_x * 2;
        if ins_left > status_rect.left + (90.0 * state.dpi_scale) as i32 {
            let ins_rect = RECT {
                left: ins_left,
                top: status_rect.top + (2.0 * state.dpi_scale) as i32,
                right: ins_right,
                bottom: status_rect.bottom - (2.0 * state.dpi_scale) as i32,
            };
            let (pill_bg, pill_border, pill_fg) = if state.is_insert_mode {
                if state.is_dark_theme {
                    (COLORREF(0x0024201B), COLORREF(0x004A6E82), ink_muted)
                } else {
                    (COLORREF(0x00E8EEF2), border_color, ink_muted)
                }
            } else if state.is_dark_theme {
                // 覆蓋模式：暖橘警示膠囊（高辨識度）
                (COLORREF(0x00264270), COLORREF(0x004282EB), COLORREF(0x00AED3FF))
            } else {
                (COLORREF(0x00C8DDF7), COLORREF(0x002060C8), COLORREF(0x0000338A))
            };
            let ins_rad = ((ins_rect.bottom - ins_rect.top) / 2).max(4);
            fill_round_rect(mem_dc, &ins_rect, ins_rad, pill_bg, pill_border);
            SetTextColor(mem_dc, pill_fg);
            let mut ins_text: Vec<u16> = ins_pill_label.encode_utf16().chain(Some(0)).collect();
            let mut ins_r = ins_rect;
            DrawTextW(mem_dc, &mut ins_text, &mut ins_r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }

        SelectObject(mem_dc, old_f3);
    }

    let _ = write_candidate_state(|st| {
        st.shift_down_mode_buttons = recorded_shift_down_buttons;
        st.quick_edit_rect = recorded_quick_edit_rect;
    });

    // 複製到視窗 DC
    let _ = BitBlt(hdc, 0, 0, width, height, mem_dc, 0, 0, SRCCOPY);

    // 清理資源
    SelectObject(mem_dc, old_bmp);
    let _ = DeleteObject(mem_bmp);
    let _ = DeleteDC(mem_dc);
}

pub fn save_keyboard_mode(mode: &str) {
    save_keyboard_mode_with_last(mode, None);
}

pub fn save_keyboard_mode_with_last(mode: &str, last_mode: Option<&str>) {
    let _ = write_candidate_state(|state| {
        state.keyboard_mode = mode.to_string();
    });
    let paths = crate::service::RuhiPaths::resolve();
    let mut flat_targets = vec![
        paths.config.clone(),
        paths.sandbox_dir.join("scripts").join("config.json"),
        paths.sandbox_dir.join("dist").join("config.json"),
    ];
    flat_targets.dedup();

    let mut resolved_last: Option<String> = last_mode.map(|s| s.to_string());
    for cfg_path in &flat_targets {
        if cfg_path.exists() {
            if let Ok(content) = std::fs::read_to_string(cfg_path) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}')) {
                    if let Some(ref lm) = resolved_last {
                        val["last_keyboard_mode"] = serde_json::Value::from(lm.clone());
                    } else if let Some(prev) = val.get("keyboard_mode").and_then(|v| v.as_str()) {
                        if !prev.eq_ignore_ascii_case(mode) {
                            resolved_last = Some(prev.to_string());
                            val["last_keyboard_mode"] = serde_json::Value::from(prev.to_string());
                        }
                    }
                    val["keyboard_mode"] = serde_json::Value::from(mode);
                    if let Ok(new_content) = serde_json::to_string_pretty(&val) {
                        let _ = std::fs::write(cfg_path, new_content);
                    }
                }
            }
        }
    }

    let mut studio_targets = vec![
        paths.sandbox_dir.join("settings_config.json"),
        paths.sandbox_dir.join("scripts").join("settings_config.json"),
        paths.sandbox_dir.join("dist").join("settings_config.json"),
    ];
    studio_targets.dedup();
    for st_path in &studio_targets {
        if st_path.exists() {
            if let Ok(content) = std::fs::read_to_string(st_path) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}')) {
                    if let Some(kb) = val.get_mut("keyboard").and_then(|v| v.as_object_mut()) {
                        kb.insert("layout".to_string(), serde_json::Value::from(mode));
                        kb.insert("default_mode".to_string(), serde_json::Value::from(mode));
                        if let Some(ref lm) = resolved_last {
                            kb.insert("last_keyboard_mode".to_string(), serde_json::Value::from(lm.clone()));
                            kb.insert("last_mode".to_string(), serde_json::Value::from(lm.clone()));
                        }
                        if let Ok(new_content) = serde_json::to_string_pretty(&val) {
                            let _ = std::fs::write(st_path, new_content);
                        }
                    }
                }
            }
        }
    }

    crate::service::invalidate_config_cache();
    broadcast_tray_update();
}

pub fn save_shift_down_mode(mode: &str) {
    let norm = ruhi::engine::RuhiEngine::normalize_keyboard_mode(mode);
    let _ = write_candidate_state(|state| {
        state.shift_down_mode = norm.clone();
    });
    let paths = crate::service::RuhiPaths::resolve();
    let mut flat_targets = vec![
        paths.config.clone(),
        paths.sandbox_dir.join("scripts").join("config.json"),
        paths.sandbox_dir.join("dist").join("config.json"),
    ];
    flat_targets.dedup();
    for cfg_path in &flat_targets {
        if cfg_path.exists() {
            if let Ok(content) = std::fs::read_to_string(cfg_path) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}')) {
                    val["shift_down_mode"] = serde_json::Value::from(norm.clone());
                    if let Ok(new_content) = serde_json::to_string_pretty(&val) {
                        let _ = std::fs::write(cfg_path, new_content);
                    }
                }
            }
        }
    }

    let mut studio_targets = vec![
        paths.sandbox_dir.join("settings_config.json"),
        paths.sandbox_dir.join("scripts").join("settings_config.json"),
        paths.sandbox_dir.join("dist").join("settings_config.json"),
    ];
    studio_targets.dedup();
    for st_path in &studio_targets {
        if st_path.exists() {
            if let Ok(content) = std::fs::read_to_string(st_path) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}')) {
                    if let Some(kb) = val.get_mut("keyboard").and_then(|v| v.as_object_mut()) {
                        kb.insert("shift_down_mode".to_string(), serde_json::Value::from(norm.clone()));
                        if let Ok(new_content) = serde_json::to_string_pretty(&val) {
                            let _ = std::fs::write(st_path, new_content);
                        }
                    }
                }
            }
        }
    }

    crate::service::invalidate_config_cache();
    broadcast_tray_update();
}

pub(crate) fn mode_switch_hotkey_hint_i18n(mode_switch_key: &str, ui_lang: &str) -> &'static str {
    match crate::service::normalize_mode_switch_key(mode_switch_key) {
        "shift" => match ui_lang {
            "en-US" => "Tap Shift",
            "ja-JP" => "Shift 単押し",
            "ko-KR" => "Shift 단독",
            _ => "單按 Shift",
        },
        "capslock" => "CapsLock",
        _ => match ui_lang {
            "en-US" => "CapsLock / Hold Shift",
            "ja-JP" => "CapsLock／Shift 長押し",
            "ko-KR" => "CapsLock / Shift 길게",
            _ => "CapsLock／長按 Shift",
        },
    }
}

pub fn save_mode_switch_key(mode_switch_key: &str) {
    let norm = crate::service::normalize_mode_switch_key(mode_switch_key);
    let paths = crate::service::RuhiPaths::resolve();
    let mut flat_targets = vec![
        paths.config.clone(),
        paths.sandbox_dir.join("scripts").join("config.json"),
        paths.sandbox_dir.join("dist").join("config.json"),
    ];
    flat_targets.dedup();
    for cfg_path in &flat_targets {
        if cfg_path.exists() {
            if let Ok(content) = std::fs::read_to_string(cfg_path) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}')) {
                    val["mode_switch_key"] = serde_json::Value::from(norm);
                    if let Ok(new_content) = serde_json::to_string_pretty(&val) {
                        let _ = std::fs::write(cfg_path, new_content);
                    }
                }
            }
        }
    }

    let mut studio_targets = vec![
        paths.sandbox_dir.join("settings_config.json"),
        paths.sandbox_dir.join("scripts").join("settings_config.json"),
        paths.sandbox_dir.join("dist").join("settings_config.json"),
    ];
    studio_targets.dedup();
    for st_path in &studio_targets {
        if st_path.exists() {
            if let Ok(content) = std::fs::read_to_string(st_path) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}')) {
                    if let Some(kb) = val.get_mut("keyboard").and_then(|v| v.as_object_mut()) {
                        kb.insert("mode_switch_key".to_string(), serde_json::Value::from(norm));
                        if let Ok(new_content) = serde_json::to_string_pretty(&val) {
                            let _ = std::fs::write(st_path, new_content);
                        }
                    }
                }
            }
        }
    }

    crate::service::set_mode_switch_key_runtime(norm);
    crate::service::invalidate_config_cache();
    broadcast_tray_update();
}

pub fn save_capslock_switch_mode(capslock_switch: &str) {
    let paths = crate::service::RuhiPaths::resolve();
    let mut flat_targets = vec![
        paths.config.clone(),
        paths.sandbox_dir.join("scripts").join("config.json"),
        paths.sandbox_dir.join("dist").join("config.json"),
    ];
    flat_targets.dedup();
    for cfg_path in &flat_targets {
        if cfg_path.exists() {
            if let Ok(content) = std::fs::read_to_string(cfg_path) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}')) {
                    val["capslock_switch"] = serde_json::Value::from(capslock_switch);
                    if let Ok(new_content) = serde_json::to_string_pretty(&val) {
                        let _ = std::fs::write(cfg_path, new_content);
                    }
                }
            }
        }
    }

    let mut studio_targets = vec![
        paths.sandbox_dir.join("settings_config.json"),
        paths.sandbox_dir.join("scripts").join("settings_config.json"),
        paths.sandbox_dir.join("dist").join("settings_config.json"),
    ];
    studio_targets.dedup();
    for st_path in &studio_targets {
        if st_path.exists() {
            if let Ok(content) = std::fs::read_to_string(st_path) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}')) {
                    if let Some(kb) = val.get_mut("keyboard").and_then(|v| v.as_object_mut()) {
                        kb.insert("capslock_switch".to_string(), serde_json::Value::from(capslock_switch));
                        if let Ok(new_content) = serde_json::to_string_pretty(&val) {
                            let _ = std::fs::write(st_path, new_content);
                        }
                    }
                }
            }
        }
    }

    crate::service::invalidate_config_cache();
    broadcast_tray_update();
}

pub fn save_fullwidth_mode(fullwidth: bool) {
    let _ = write_candidate_state(|state| {
        state.is_fullwidth = fullwidth;
    });
    let paths = crate::service::RuhiPaths::resolve();
    let mut flat_targets = vec![
        paths.config.clone(),
        paths.sandbox_dir.join("scripts").join("config.json"),
        paths.sandbox_dir.join("dist").join("config.json"),
    ];
    flat_targets.dedup();
    for cfg_path in &flat_targets {
        if cfg_path.exists() {
            if let Ok(content) = std::fs::read_to_string(cfg_path) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}')) {
                    val["fullwidth_mode"] = serde_json::Value::from(fullwidth);
                    if let Ok(new_content) = serde_json::to_string_pretty(&val) {
                        let _ = std::fs::write(cfg_path, new_content);
                    }
                }
            }
        }
    }

    let mut studio_targets = vec![
        paths.sandbox_dir.join("settings_config.json"),
        paths.sandbox_dir.join("scripts").join("settings_config.json"),
        paths.sandbox_dir.join("dist").join("settings_config.json"),
    ];
    studio_targets.dedup();
    for st_path in &studio_targets {
        if st_path.exists() {
            if let Ok(content) = std::fs::read_to_string(st_path) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}')) {
                    if let Some(kb) = val.get_mut("keyboard").and_then(|v| v.as_object_mut()) {
                        kb.insert("fullwidth_mode".to_string(), serde_json::Value::from(fullwidth));
                        if let Ok(new_content) = serde_json::to_string_pretty(&val) {
                            let _ = std::fs::write(st_path, new_content);
                        }
                    }
                }
            }
        }
    }

    crate::service::invalidate_config_cache();
    broadcast_tray_update();
}

/// 滑鼠左鍵點擊右下角狀態圖示（許／英／日）或輸入座狀態徽章時，直接輪流切換至下一個輸入模式
pub fn cycle_next_keyboard_mode_global(pt_opt: Option<POINT>) {
    let paths = crate::service::RuhiPaths::resolve();
    let cfg = crate::service::load_ruhi_config(&paths);
    let mut cycle_list: Vec<String> = Vec::new();
    if cfg.enabled_keyboard_modes.is_empty() {
        cycle_list.push("hsu".to_string());
        cycle_list.push("japanese".to_string());
    } else {
        for m in &cfg.enabled_keyboard_modes {
            let norm = ruhi::engine::RuhiEngine::normalize_keyboard_mode(m);
            if !norm.is_empty() && !cycle_list.iter().any(|x| x == &norm) {
                cycle_list.push(norm);
            }
        }
    }
    if cycle_list.is_empty() {
        cycle_list.push("hsu".to_string());
        cycle_list.push("japanese".to_string());
    }
    if cycle_list.len() >= 2 && !cycle_list.iter().any(|m| m == "english") {
        cycle_list.push("english".to_string());
    }
    let cur_norm = ruhi::engine::RuhiEngine::normalize_keyboard_mode(&cfg.keyboard_mode);
    if cycle_list.len() <= 1 {
        let sole = cycle_list.first().cloned().unwrap_or(cur_norm);
        show_mode_toast_on_current_thread(&sole, pt_opt);
        return;
    }
    let next_mode = if let Some(pos) = cycle_list.iter().position(|m| m == &cur_norm) {
        cycle_list[(pos + 1) % cycle_list.len()].clone()
    } else {
        cycle_list.first().cloned().unwrap_or_else(|| "hsu".to_string())
    };
    save_keyboard_mode_with_last(&next_mode, Some(&cur_norm));
    show_mode_toast_on_current_thread(&next_mode, pt_opt);
}

/// 快速在最近使用的最後兩種輸入模式間對切（或依設定直通英數）；若僅單獨掛載一種模式則嚴格維持該單一模式
pub fn toggle_last_two_keyboard_modes_global(pt_opt: Option<POINT>) {
    let paths = crate::service::RuhiPaths::resolve();
    let cfg = crate::service::load_ruhi_config(&paths);
    let mut allowed: Vec<String> = Vec::new();
    if cfg.enabled_keyboard_modes.is_empty() {
        allowed.push("hsu".to_string());
        allowed.push("japanese".to_string());
    } else {
        for m in &cfg.enabled_keyboard_modes {
            let norm = ruhi::engine::RuhiEngine::normalize_keyboard_mode(m);
            if !norm.is_empty() && !allowed.iter().any(|x| x == &norm) {
                allowed.push(norm);
            }
        }
    }
    if allowed.len() >= 2 && !allowed.iter().any(|m| m == "english") {
        allowed.push("english".to_string());
    }
    let cur_norm = ruhi::engine::RuhiEngine::normalize_keyboard_mode(&cfg.keyboard_mode);
    let last_norm = ruhi::engine::RuhiEngine::normalize_keyboard_mode(&cfg.last_keyboard_mode);
    let target = if allowed.len() <= 1 {
        allowed.first().cloned().unwrap_or(cur_norm.clone())
    } else if cfg.capslock_switch == "english_direct" {
        if cur_norm == "english" {
            if !last_norm.is_empty() && last_norm != "english" && allowed.iter().any(|m| m == &last_norm) {
                last_norm
            } else {
                allowed
                    .iter()
                    .find(|m| m.as_str() != "english")
                    .cloned()
                    .unwrap_or_else(|| "english".to_string())
            }
        } else {
            "english".to_string()
        }
    } else if !last_norm.is_empty() && last_norm != cur_norm && allowed.iter().any(|m| m == &last_norm) {
        last_norm
    } else if cur_norm == "english" {
        allowed
            .iter()
            .find(|m| m.as_str() != "english")
            .cloned()
            .unwrap_or_else(|| "english".to_string())
    } else {
        "english".to_string()
    };
    save_keyboard_mode_with_last(&target, Some(&cur_norm));
    show_mode_toast_on_current_thread(&target, pt_opt);
}

fn show_mode_toast_on_current_thread(mode_code: &str, pt_opt: Option<POINT>) {
    unsafe {
        let mut pt = pt_opt.unwrap_or_default();
        if pt.x == 0 && pt.y == 0 {
            let _ = GetCursorPos(&mut pt);
        }
        let class_name = w!("RuhICandidateWindow");
        let mut child = HWND::default();
        for _ in 0..16 {
            if let Ok(found) = FindWindowExW(None, child, class_name, None) {
                if found.0.is_null() {
                    break;
                }
                if GetWindowThreadProcessId(found, None) == GetCurrentThreadId() {
                    let is_idle = read_candidate_state(|s| {
                        s.composition_text.is_empty() && s.candidates.is_empty()
                    })
                    .unwrap_or(true);
                    if is_idle {
                        let (badge, mode_name) = get_mode_badge_and_name(mode_code, false);
                        let is_fw = read_candidate_state(|s| s.is_fullwidth).unwrap_or(false);
                        let toast = match current_effective_ui_lang() {
                            "en-US" => format!("RuhI Mode  ➔  [ {}  {} ] {}", if is_fw { "FW" } else { "HW" }, badge, mode_name),
                            "ja-JP" => format!("RuhI 入力状態  ➔  【 {}  {} 】 {}", if is_fw { "全" } else { "半" }, badge, mode_name),
                            "ko-KR" => format!("RuhI 입력 상태  ➔  【 {}  {} 】 {}", if is_fw { "전" } else { "반" }, badge, mode_name),
                            _ => format!("如喜輸入狀態  ➔  【 {}  {} 】 {}", if is_fw { "全" } else { "半" }, badge, mode_name),
                        };
                        let (dpi_scale, opacity) = write_candidate_state(|state| {
                            state.keyboard_mode = mode_code.to_string();
                            state.is_caps_on = false;
                            state.array30_coach_hint = toast.clone();
                            state.is_array30_live_preview = false;
                            state.force_num_labels = false;
                            state.force_asdf_labels = false;
                            state.is_cand_selecting = false;
                            state.is_candidates_only = true;
                            state.candidates.clear();
                            state.composition_text.clear();
                            (state.dpi_scale, state.desk_opacity)
                        })
                        .unwrap_or((1.0, 95));
                        let w = (((toast.chars().count() as f32 * 13.5 * dpi_scale) + (36.0 * dpi_scale))
                            .clamp(260.0 * dpi_scale, 900.0 * dpi_scale)) as i32;
                        let h = (32.0 * dpi_scale) as i32;
                        let (sl, st_top, sr, sb) = CandidateWindow::get_monitor_work_area(pt.x, pt.y);
                        let fx = (pt.x - w / 2).clamp(sl + 8, (sr - w - 8).max(sl + 8));
                        let fy = (pt.y - h - 18).clamp(st_top + 8, (sb - h - 8).max(st_top + 8));
                        apply_window_opacity(found, opacity);
                        let _ = SetWindowPos(
                            found,
                            HWND_TOPMOST,
                            fx,
                            fy,
                            w,
                            h,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                        let _ = InvalidateRect(found, None, false);
                        let _ = SetTimer(found, TIMER_HIDE_TOAST, 1200, None);
                    } else {
                        relayout_and_repaint_window(found);
                    }
                    break;
                }
                child = found;
            } else {
                break;
            }
        }
    }
}

pub fn toggle_ui_tuner_bar_global() {
    let _ = write_candidate_state(|st| {
        st.show_ui_tuner_bar = !st.show_ui_tuner_bar;
    });
    unsafe {
        let class_name = w!("RuhICandidateWindow");
        let mut child = HWND::default();
        for _ in 0..16 {
            if let Ok(found) = FindWindowExW(None, child, class_name, None) {
                if found.0.is_null() {
                    break;
                }
                if GetWindowThreadProcessId(found, None) == GetCurrentThreadId() {
                    relayout_and_repaint_window(found);
                }
                child = found;
            } else {
                break;
            }
        }
    }
}

pub unsafe fn show_mode_switch_menu(hwnd: HWND) {
    show_taskbar_ri_menu(None);
    if !hwnd.0.is_null() && IsWindow(hwnd).as_bool() {
        relayout_and_repaint_window(hwnd);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PopupMenuThemePalette {
    pub bg: COLORREF,
    pub hover_bg: COLORREF,
    pub accent: COLORREF,
    pub text: COLORREF,
    pub shortcut: COLORREF,
    pub divider: COLORREF,
    pub chevron: COLORREF,
}

impl PopupMenuThemePalette {
    pub(crate) fn for_theme(is_dark: bool) -> Self {
        if is_dark {
            Self {
                bg: COLORREF(0x00221E1E),       // #1E1E22（與候選窗／關於對話框一致）
                hover_bg: COLORREF(0x00362E2E), // #2E2E36 懸停高亮底色
                accent: COLORREF(0x0099D334),   // #34D399 翠玉綠強調色
                text: COLORREF(0x00ECE8E8),     // #E8E8EC 主文字墨色
                shortcut: COLORREF(0x008A8080), // #80808A 快速鍵次要文字
                divider: COLORREF(0x00423A3A),  // #3A3A42 分隔線
                chevron: COLORREF(0x00B8B0B0),  // #B0B0B8 子選單箭頭
            }
        } else {
            Self {
                bg: COLORREF(0x00F0F5F7),       // #F7F5F0 宣紙淺色底
                hover_bg: COLORREF(0x00D9E3E8), // #E8E3D9 懸停高亮底色
                accent: COLORREF(0x00699605),   // #059669 翠玉深綠強調色
                text: COLORREF(0x00211D1C),     // #1C1D21 主文字墨色
                shortcut: COLORREF(0x00786E6A), // #6A6E78 快速鍵次要文字
                divider: COLORREF(0x00CDD7DD),  // #DDD7CD 分隔線
                chevron: COLORREF(0x00574D4A),  // #4A4D57 子選單箭頭
            }
        }
    }
}

pub(crate) fn split_menu_label_shortcut(raw: &str) -> (&str, Option<&str>) {
    match raw.split_once('\t') {
        Some((left, right)) if !right.is_empty() => (left, Some(right)),
        Some((left, _)) => (left, None),
        None => (raw, None),
    }
}

struct OwnerDrawMenuItem {
    left: String,
    shortcut: Option<String>,
    is_separator: bool,
    is_checked: bool,
    is_submenu: bool,
}

struct OwnerDrawMenuContext {
    palette: PopupMenuThemePalette,
    dpi_scale: f32,
    font: HFONT,
    items: Vec<OwnerDrawMenuItem>,
}

unsafe fn append_themed_menu_item(
    hmenu: HMENU,
    ctx: &mut OwnerDrawMenuContext,
    cmd_id: u32,
    raw_label: &str,
    checked: bool,
    submenu: Option<HMENU>,
) {
    let (left, shortcut) = split_menu_label_shortcut(raw_label);
    let idx = ctx.items.len();
    ctx.items.push(OwnerDrawMenuItem {
        left: left.to_string(),
        shortcut: shortcut.map(|s| s.to_string()),
        is_separator: false,
        is_checked: checked,
        is_submenu: submenu.is_some(),
    });
    let mut fmask = MIIM_ID | MIIM_FTYPE | MIIM_STATE | MIIM_DATA;
    let mut hsub = HMENU::default();
    if let Some(sub) = submenu {
        fmask |= MIIM_SUBMENU;
        hsub = sub;
    }
    let mii = MENUITEMINFOW {
        cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
        fMask: fmask,
        fType: MFT_OWNERDRAW,
        fState: if checked { MFS_CHECKED } else { MFS_ENABLED },
        wID: cmd_id,
        hSubMenu: hsub,
        dwItemData: idx,
        ..Default::default()
    };
    let count = GetMenuItemCount(hmenu).max(0) as u32;
    let _ = InsertMenuItemW(hmenu, count, true, &mii);
}

unsafe fn append_themed_menu_separator(hmenu: HMENU, ctx: &mut OwnerDrawMenuContext) {
    let idx = ctx.items.len();
    ctx.items.push(OwnerDrawMenuItem {
        left: String::new(),
        shortcut: None,
        is_separator: true,
        is_checked: false,
        is_submenu: false,
    });
    let mii = MENUITEMINFOW {
        cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_FTYPE | MIIM_DATA,
        fType: MFT_OWNERDRAW | MFT_SEPARATOR,
        dwItemData: idx,
        ..Default::default()
    };
    let count = GetMenuItemCount(hmenu).max(0) as u32;
    let _ = InsertMenuItemW(hmenu, count, true, &mii);
}

unsafe fn apply_themed_menu_info(hmenu: HMENU, bg_brush: HBRUSH) {
    let mi = MENUINFO {
        cbSize: std::mem::size_of::<MENUINFO>() as u32,
        fMask: MIM_STYLE | MIM_BACKGROUND | MIM_APPLYTOSUBMENUS,
        dwStyle: MNS_NOCHECK,
        cyMax: 0,
        hbrBack: bg_brush,
        dwContextHelpID: 0,
        dwMenuData: 0,
    };
    let _ = SetMenuInfo(hmenu, &mi);
}

unsafe extern "system" fn popup_menu_host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let res = catch_unwind(|| match msg {
        WM_MEASUREITEM => {
            let ctx_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const OwnerDrawMenuContext;
            let mis = lparam.0 as *mut MEASUREITEMSTRUCT;
            if ctx_ptr.is_null() || mis.is_null() {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            let mis_ref = &mut *mis;
            if mis_ref.CtlType != ODT_MENU {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            let ctx = &*ctx_ptr;
            let Some(item) = ctx.items.get(mis_ref.itemData) else {
                return LRESULT(0);
            };
            let s = ctx.dpi_scale.max(1.0);
            if item.is_separator {
                mis_ref.itemWidth = (180.0 * s).round() as u32;
                mis_ref.itemHeight = (9.0 * s).round().max(6.0) as u32;
                return LRESULT(1);
            }
            let mut left_w = 0i32;
            let mut right_w = 0i32;
            let hdc = GetDC(hwnd);
            if !hdc.0.is_null() {
                let old_font = SelectObject(hdc, ctx.font);
                let mut left_u16: Vec<u16> = item.left.encode_utf16().collect();
                if !left_u16.is_empty() {
                    let mut rc = RECT::default();
                    DrawTextW(
                        hdc,
                        &mut left_u16,
                        &mut rc,
                        DT_SINGLELINE | DT_CALCRECT | DT_HIDEPREFIX,
                    );
                    left_w = rc.right - rc.left;
                }
                if let Some(ref sc) = item.shortcut {
                    let mut sc_u16: Vec<u16> = sc.encode_utf16().collect();
                    if !sc_u16.is_empty() {
                        let mut rc = RECT::default();
                        DrawTextW(
                            hdc,
                            &mut sc_u16,
                            &mut rc,
                            DT_SINGLELINE | DT_CALCRECT | DT_NOPREFIX,
                        );
                        right_w = rc.right - rc.left;
                    }
                }
                let _ = SelectObject(hdc, old_font);
                let _ = ReleaseDC(hwnd, hdc);
            }
            let left_gutter = (32.0 * s).round() as i32;
            let sc_gap = if right_w > 0 { (24.0 * s).round() as i32 } else { 0 };
            let right_gutter = (30.0 * s).round() as i32;
            mis_ref.itemWidth = (left_gutter + left_w + sc_gap + right_w + right_gutter).max(160) as u32;
            mis_ref.itemHeight = (28.0 * s).round().max(22.0) as u32;
            LRESULT(1)
        }
        WM_DRAWITEM => {
            let ctx_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const OwnerDrawMenuContext;
            let dis = lparam.0 as *const DRAWITEMSTRUCT;
            if ctx_ptr.is_null() || dis.is_null() {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            let dis_ref = &*dis;
            if dis_ref.CtlType != ODT_MENU {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            let ctx = &*ctx_ptr;
            let Some(item) = ctx.items.get(dis_ref.itemData) else {
                return LRESULT(0);
            };
            let hdc = dis_ref.hDC;
            let rc = dis_ref.rcItem;
            let s = ctx.dpi_scale.max(1.0);
            let is_selected = (dis_ref.itemState.0 & ODS_SELECTED.0) != 0 && !item.is_separator;

            let bg_color = if is_selected { ctx.palette.hover_bg } else { ctx.palette.bg };
            let bg_brush = CreateSolidBrush(bg_color);
            let _ = FillRect(hdc, &rc, bg_brush);
            let _ = DeleteObject(bg_brush);

            if item.is_separator {
                let mid_y = (rc.top + rc.bottom) / 2;
                let line_rc = RECT {
                    left: rc.left + (10.0 * s).round() as i32,
                    top: mid_y,
                    right: rc.right - (10.0 * s).round() as i32,
                    bottom: mid_y + 1,
                };
                let div_brush = CreateSolidBrush(ctx.palette.divider);
                let _ = FillRect(hdc, &line_rc, div_brush);
                let _ = DeleteObject(div_brush);
                return LRESULT(1);
            }

            if is_selected {
                let bar_rc = RECT {
                    left: rc.left + (2.0 * s).round() as i32,
                    top: rc.top + (4.0 * s).round() as i32,
                    right: rc.left + (5.0 * s).round() as i32,
                    bottom: rc.bottom - (4.0 * s).round() as i32,
                };
                let acc_brush = CreateSolidBrush(ctx.palette.accent);
                let _ = FillRect(hdc, &bar_rc, acc_brush);
                let _ = DeleteObject(acc_brush);
            }

            let old_bk = SetBkMode(hdc, TRANSPARENT);
            let old_font = SelectObject(hdc, ctx.font);

            if item.is_checked {
                SetTextColor(hdc, ctx.palette.accent);
                let mut check_rc = RECT {
                    left: rc.left + (6.0 * s).round() as i32,
                    top: rc.top,
                    right: rc.left + (28.0 * s).round() as i32,
                    bottom: rc.bottom,
                };
                let mut chk: Vec<u16> = "✓".encode_utf16().collect();
                DrawTextW(hdc, &mut chk, &mut check_rc, DT_SINGLELINE | DT_VCENTER | DT_CENTER);
            }

            let text_left = rc.left + (30.0 * s).round() as i32;
            let chevron_strip = (24.0 * s).round() as i32;
            let text_right = rc.right - if item.is_submenu { chevron_strip + (4.0 * s).round() as i32 } else { (12.0 * s).round() as i32 };

            SetTextColor(hdc, ctx.palette.text);
            let mut left_rc = RECT {
                left: text_left,
                top: rc.top,
                right: text_right,
                bottom: rc.bottom,
            };
            let mut left_u16: Vec<u16> = item.left.encode_utf16().collect();
            if !left_u16.is_empty() {
                DrawTextW(
                    hdc,
                    &mut left_u16,
                    &mut left_rc,
                    DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_HIDEPREFIX,
                );
            }

            if let Some(ref sc) = item.shortcut {
                SetTextColor(hdc, ctx.palette.shortcut);
                let mut sc_rc = RECT {
                    left: text_left,
                    top: rc.top,
                    right: text_right,
                    bottom: rc.bottom,
                };
                let mut sc_u16: Vec<u16> = sc.encode_utf16().collect();
                if !sc_u16.is_empty() {
                    DrawTextW(
                        hdc,
                        &mut sc_u16,
                        &mut sc_rc,
                        DT_SINGLELINE | DT_VCENTER | DT_RIGHT | DT_NOPREFIX,
                    );
                }
            }

            if item.is_submenu {
                SetTextColor(hdc, if is_selected { ctx.palette.accent } else { ctx.palette.chevron });
                let mut chev_rc = RECT {
                    left: rc.right - chevron_strip,
                    top: rc.top,
                    right: rc.right - (4.0 * s).round() as i32,
                    bottom: rc.bottom,
                };
                let mut chev: Vec<u16> = "›".encode_utf16().collect();
                DrawTextW(hdc, &mut chev, &mut chev_rc, DT_SINGLELINE | DT_VCENTER | DT_CENTER);
                // 排除右側箭頭區域，避免 Windows 預設黑色子選單三角符號覆寫深色主題繪圖
                let _ = ExcludeClipRect(hdc, rc.right - chevron_strip, rc.top, rc.right, rc.bottom);
            }

            let _ = SelectObject(hdc, old_font);
            if old_bk != 0 {
                SetBkMode(hdc, BACKGROUND_MODE(old_bk as _));
            }
            LRESULT(1)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    });
    res.unwrap_or(LRESULT(0))
}

/// 統一由右下角工作列 TSF 圖示（RI / 許 / 英 / 日）或輸入座喚起完整功能選單。
/// 自動於當前執行緒建立輕量無 WS_EX_NOACTIVATE 之宿主視窗承載 TrackPopupMenu，
/// 並依目前深淺色主題繪製一致性調色盤（`#1E1E22` 深色／`#F7F5F0` 淺色與翠玉綠高亮），
/// 徹底解決跨程序 HWND 導致選單不彈出或背景維持傳統灰白外觀之問題。
pub unsafe fn show_taskbar_ri_menu(pt_opt: Option<POINT>) {
    let mut pt = pt_opt.unwrap_or_default();
    if pt.x == 0 && pt.y == 0 {
        if GetCursorPos(&mut pt).is_err() {
            return;
        }
    }
    let hw_caps = (GetKeyState(VK_CAPITAL.0 as i32) as u16 & 0x0001) != 0;
    let paths = crate::service::RuhiPaths::resolve();
    let latest_cfg = crate::service::load_ruhi_config(&paths);
    let is_dark = CandidateWindow::resolve_dark_theme(&latest_cfg.theme);
    let (cur_kb, enabled_modes, cur_fs, cur_cfs, cur_op, cur_mc, cur_tuner_bar) = write_candidate_state(|s| {
        s.is_caps_on = false;
        s.is_dark_theme = is_dark;
        s.keyboard_mode = latest_cfg.keyboard_mode.clone();
        s.enabled_keyboard_modes = latest_cfg.enabled_keyboard_modes.clone();
        s.font_size = (latest_cfg.font_size as f32).clamp(16.0, 96.0);
        s.candidate_font_size = (latest_cfg.candidate_font_size as f32).clamp(14.0, 72.0);
        s.desk_opacity = latest_cfg.desk_opacity.clamp(20, 100);
        s.max_composition_chars = latest_cfg.max_composition_chars.clamp(8, 80);
        (
            s.keyboard_mode.to_lowercase(),
            s.enabled_keyboard_modes.clone(),
            s.font_size.round() as u32,
            s.candidate_font_size.round() as u32,
            s.desk_opacity,
            s.max_composition_chars,
            s.show_ui_tuner_bar,
        )
    })
    .unwrap_or_else(|_| {
        (
            latest_cfg.keyboard_mode.to_lowercase(),
            latest_cfg.enabled_keyboard_modes.clone(),
            latest_cfg.font_size,
            latest_cfg.candidate_font_size,
            latest_cfg.desk_opacity,
            latest_cfg.max_composition_chars,
            false,
        )
    });

    let instance = GetModuleHandleW(None).unwrap_or_default();
    let host_class = w!("RuhIPopupMenuHost");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(popup_menu_host_wnd_proc),
        hInstance: instance.into(),
        lpszClassName: host_class,
        ..Default::default()
    };
    let _ = RegisterClassW(&wc);

    let host_hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        host_class,
        w!("RuhIPopupMenuHost"),
        WS_POPUP,
        pt.x,
        pt.y,
        1,
        1,
        None,
        None,
        instance,
        None,
    ).unwrap_or_default();

    let mut cur_thread_cw = HWND::default();
    {
        let class_name = w!("RuhICandidateWindow");
        let mut child = HWND::default();
        for _ in 0..16 {
            if let Ok(found) = FindWindowExW(None, child, class_name, None) {
                if found.0.is_null() {
                    break;
                }
                if GetWindowThreadProcessId(found, None) == GetCurrentThreadId() {
                    cur_thread_cw = found;
                    break;
                }
                child = found;
            } else {
                break;
            }
        }
    }

    let menu_owner = if !host_hwnd.0.is_null() { host_hwnd } else { cur_thread_cw };
    if menu_owner.0.is_null() {
        return;
    }

    let dpi = GetDpiForWindow(menu_owner);
    let dpi_scale = if dpi > 0 { (dpi as f32) / 96.0 } else { 1.0 }.clamp(1.0, 3.0);
    let palette = PopupMenuThemePalette::for_theme(is_dark);
    let bg_brush = CreateSolidBrush(palette.bg);
    let font_name: Vec<u16> = "Microsoft JhengHei UI".encode_utf16().chain(Some(0)).collect();
    let menu_font = CreateFontW(
        -(14.0 * dpi_scale).round() as i32,
        0,
        0,
        0,
        FW_NORMAL.0 as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        PCWSTR(font_name.as_ptr()),
    );

    let mut menu_ctx = OwnerDrawMenuContext {
        palette,
        dpi_scale,
        font: menu_font,
        items: Vec::with_capacity(64),
    };

    if let Ok(hmenu) = CreatePopupMenu() {
        if !hmenu.0.is_null() {
            let menu_ui_lang = crate::service::resolve_effective_ui_lang(&latest_cfg.ui_lang);
            let items = get_mode_menu_items_i18n(menu_ui_lang);
            let normalized_enabled: Vec<String> = enabled_modes
                .iter()
                .map(|m| ruhi::engine::RuhiEngine::normalize_keyboard_mode(m))
                .filter(|m| !m.is_empty())
                .collect();
            let normalized_cur = ruhi::engine::RuhiEngine::normalize_keyboard_mode(&cur_kb);
            let cur_mode_id = ruhi::engine::find_mode_descriptor(&cur_kb)
                .map(|d| d.id)
                .unwrap_or(normalized_cur.as_str());
            for &(id, mode_code, label) in items {
                if !normalized_enabled.is_empty()
                    && !normalized_enabled.iter().any(|m| m == mode_code)
                    && normalized_cur != mode_code
                {
                    continue;
                }
                let is_active = cur_kb == mode_code || cur_mode_id == mode_code;
                append_themed_menu_item(hmenu, &mut menu_ctx, id, label, is_active, None);
            }

            let is_en_active = matches!(cur_kb.as_str(), "english" | "en" | "latin" | "western" | "euro" | "sanskrit");
            let show_english_item = normalized_enabled.is_empty()
                || normalized_enabled.len() >= 2
                || normalized_enabled.iter().any(|m| m == "english")
                || is_en_active;
            if show_english_item {
                append_themed_menu_separator(hmenu, &mut menu_ctx);
            }
            let is_direct_en_caps = latest_cfg.capslock_switch == "english_direct";
            let is_none_caps = latest_cfg.capslock_switch == "none";
            let ms_key = crate::service::current_mode_switch_key();
            let ms_hint = mode_switch_hotkey_hint_i18n(ms_key, menu_ui_lang);
            if show_english_item {
                let en_label = match menu_ui_lang {
                    "en-US" => if is_direct_en_caps { format!("Pan-European / Roman (EU)\t{}", ms_hint) } else { "Pan-European / Roman (EU)\tCtrl/Shift + CapsLock".to_string() },
                    "ja-JP" => if is_direct_en_caps { format!("汎欧州／ローマ字モード (欧)\t{}", ms_hint) } else { "汎欧州／ローマ字モード (欧)\tCtrl/Shift + CapsLock".to_string() },
                    "ko-KR" => if is_direct_en_caps { format!("범유럽 / 로마자 모드 (EU)\t{}", ms_hint) } else { "범유럽 / 로마자 모드 (EU)\tCtrl/Shift + CapsLock".to_string() },
                    _ => if is_direct_en_caps { format!("泛歐／羅馬字模式 (歐)\t{}", ms_hint) } else { "泛歐／羅馬字模式 (歐)\tCtrl/Shift + CapsLock".to_string() },
                };
                append_themed_menu_item(hmenu, &mut menu_ctx, 2006, &en_label, is_en_active, None);
            }

            let (cur_badge, _) = get_mode_badge_and_name_i18n(&latest_cfg.keyboard_mode, false, menu_ui_lang);
            let last_code_opt = resolve_mru_toggle_target(
                &latest_cfg.keyboard_mode,
                &latest_cfg.last_keyboard_mode,
                &normalized_enabled,
            );

            let has_multiple_modes = normalized_enabled.is_empty() || normalized_enabled.len() >= 2;
            if !is_direct_en_caps && (!is_none_caps || ms_key == "shift") && has_multiple_modes {
                if let Some(ref last_code) = last_code_opt {
                    let (last_badge, _) = get_mode_badge_and_name_i18n(last_code, false, menu_ui_lang);
                    let mru_label = match menu_ui_lang {
                        "en-US" => format!("Quick Toggle Last Two Modes ({} ⇄ {})\t{}", cur_badge, last_badge, ms_hint),
                        "ja-JP" => format!("直近 2 モードの高速切替 ({} ⇄ {})\t{}", cur_badge, last_badge, ms_hint),
                        "ko-KR" => format!("최근 두 입력 모드 빠른 전환 ({} ⇄ {})\t{}", cur_badge, last_badge, ms_hint),
                        _ => format!("最後兩種輸入模式快速切換 ({} ⇄ {})\t{}", cur_badge, last_badge, ms_hint),
                    };
                    append_themed_menu_item(hmenu, &mut menu_ctx, 2008, &mru_label, false, None);
                }
            }

            // CapsLock 按鍵功能快速設定子選單 (2011 / 2012 / 2014)
            if let Ok(caps_cfg_menu) = CreatePopupMenu() {
                let mru_pair_suffix = last_code_opt
                    .as_deref()
                    .map(|lc| {
                        let (lb, _) = get_mode_badge_and_name_i18n(lc, false, menu_ui_lang);
                        format!(" ({} ⇄ {})", cur_badge, lb)
                    })
                    .unwrap_or_default();
                let (opt_direct_str, opt_mru_str, opt_none_str) = match menu_ui_lang {
                    "en-US" => (
                        "Pan-European / Roman (EU)\tCapsLock direct to EU mode".to_string(),
                        format!("Quick Toggle Last Two Modes{}\tCapsLock toggle", mru_pair_suffix),
                        "Passthrough OS CapsLock\tNo mode switch (ideal for single-mode)".to_string(),
                    ),
                    "ja-JP" => (
                        "汎欧州／ローマ字モード (欧)\tCapsLock 単押しで直行".to_string(),
                        format!("直近 2 モードの高速切替{}\tCapsLock 単押しで切替", mru_pair_suffix),
                        "システム標準 CapsLock のみ\tモード切替無効（単一モード推奨）".to_string(),
                    ),
                    "ko-KR" => (
                        "범유럽 / 로마자 모드 (EU)\tCapsLock 단독으로 직행".to_string(),
                        format!("최근 두 입력 모드 빠른 전환{}\tCapsLock 단독 전환", mru_pair_suffix),
                        "시스템 기본 CapsLock 유지\t전환 안 함 (단일 모드 권장)".to_string(),
                    ),
                    _ => (
                        "泛歐／羅馬字模式 (歐)\t單按 CapsLock 直通泛歐模式".to_string(),
                        format!("最後兩種輸入模式快速切換{}\t單按 CapsLock 對切", mru_pair_suffix),
                        "不接管／還原系統原生大寫鎖定 CapsLock（單一模式推薦）".to_string(),
                    ),
                };
                append_themed_menu_item(caps_cfg_menu, &mut menu_ctx, 2011, &opt_direct_str, is_direct_en_caps, None);
                append_themed_menu_item(caps_cfg_menu, &mut menu_ctx, 2012, &opt_mru_str, !is_direct_en_caps && !is_none_caps, None);
                append_themed_menu_item(caps_cfg_menu, &mut menu_ctx, 2014, &opt_none_str, is_none_caps, None);
                apply_themed_menu_info(caps_cfg_menu, bg_brush);
                let sub_title = match menu_ui_lang {
                    "en-US" => if is_none_caps {
                        "CapsLock Behavior: OS Native CapsLock..."
                    } else if is_direct_en_caps {
                        "CapsLock Behavior: Pan-European (EU)..."
                    } else {
                        "CapsLock Behavior: Quick Toggle Last Two Modes..."
                    },
                    "ja-JP" => if is_none_caps {
                        "CapsLock 設定：システム標準大文字ロック..."
                    } else if is_direct_en_caps {
                        "CapsLock 設定：汎欧州／ローマ字モード (欧)..."
                    } else {
                        "CapsLock 設定：直近 2 モードの高速切替..."
                    },
                    "ko-KR" => if is_none_caps {
                        "CapsLock 설정: 시스템 기본 CapsLock..."
                    } else if is_direct_en_caps {
                        "CapsLock 설정: 범유럽 / 로마자 모드 (EU)..."
                    } else {
                        "CapsLock 설정: 최근 두 입력 모드 빠른 전환..."
                    },
                    _ => if is_none_caps {
                        "CapsLock 按鍵設定：不接管（原生大小寫鎖定）..."
                    } else if is_direct_en_caps {
                        "CapsLock 按鍵設定：泛歐／羅馬字模式 (歐)..."
                    } else {
                        "CapsLock 按鍵設定：最後兩種輸入模式快速切換..."
                    },
                };
                append_themed_menu_item(hmenu, &mut menu_ctx, 0, sub_title, false, Some(caps_cfg_menu));
            }

            // 中英／模式切換觸發鍵子選單 (2021 / 2022 / 2023)
            if let Ok(ms_menu) = CreatePopupMenu() {
                let (opt_both, opt_caps, opt_shift, ms_title) = match menu_ui_lang {
                    "en-US" => (
                        "CapsLock + Hold Shift (350ms)\tRecommended (RDP/VNC safe)",
                        "CapsLock Only\tNever trigger on Shift",
                        "Tap Shift\tPassthrough OS CapsLock",
                        format!("Mode Switch Trigger: {}...", ms_hint),
                    ),
                    "ja-JP" => (
                        "CapsLock ＋ Shift 長押し (350ms)\t推奨 (リモートデスクトップ対応)",
                        "CapsLock のみ\tShift では切り替えない",
                        "Shift 単押し\tシステム CapsLock を維持",
                        format!("モード切替トリガー：{}...", ms_hint),
                    ),
                    "ko-KR" => (
                        "CapsLock + Shift 길게 누르기 (350ms)\t권장 (원격 데스크톱 호환)",
                        "CapsLock 단독\tShift로 전환 안 함",
                        "Shift 단독\t시스템 CapsLock 유지",
                        format!("모드 전환 트리거: {}...", ms_hint),
                    ),
                    _ => (
                        "CapsLock ＋ 長按 Shift (350ms)\t推薦（相容遠端桌面）",
                        "僅 CapsLock\t單按或長按 Shift 皆不觸發",
                        "單按 Shift\t放行系統原生大小寫鎖定 CapsLock",
                        format!("模式切換觸發鍵：{}...", ms_hint),
                    ),
                };
                append_themed_menu_item(ms_menu, &mut menu_ctx, 2021, opt_both, ms_key == "capslock_and_long_shift", None);
                append_themed_menu_item(ms_menu, &mut menu_ctx, 2022, opt_caps, ms_key == "capslock", None);
                append_themed_menu_item(ms_menu, &mut menu_ctx, 2023, opt_shift, ms_key == "shift", None);
                apply_themed_menu_info(ms_menu, bg_brush);
                append_themed_menu_item(hmenu, &mut menu_ctx, 0, &ms_title, false, Some(ms_menu));
            }

            append_themed_menu_separator(hmenu, &mut menu_ctx);

            // ── 輸入座 UI 快速外觀調校子選單 ──
            let toggle_bar_str = match menu_ui_lang {
                "en-US" => "Show Inline Tuner Bar (Tune ▾)\tClick [-]/[+] to adjust",
                "ja-JP" => "入力座内の調整バーを表示 (調整 ▾)\t[-]/[+] で即時調整",
                "ko-KR" => "입력석 내장 조정 바 표시 (조정 ▾)\t[-]/[+] 클릭으로 조정",
                _ => "顯示輸入座內嵌調校列 (調校 ▾)\t直接點擊 [-]/[+] 調整",
            };
            append_themed_menu_item(hmenu, &mut menu_ctx, 3001, toggle_bar_str, cur_tuner_bar, None);

            // 1. 不透明度子選單 (3100 + pct)
            if let Ok(op_menu) = CreatePopupMenu() {
                for &pct in &[100u32, 95, 90, 85, 80, 70, 60, 50, 40] {
                    let lbl = format!("{} %", pct);
                    append_themed_menu_item(op_menu, &mut menu_ctx, 3100 + pct, &lbl, cur_op == pct, None);
                }
                apply_themed_menu_info(op_menu, bg_brush);
                let op_title_str = match menu_ui_lang {
                    "en-US" => format!("Desk Opacity (Current {}%)...", cur_op),
                    "ja-JP" => format!("入力座の不透明度 (現在 {}%)...", cur_op),
                    "ko-KR" => format!("입력석 불투명도 (현재 {}%)...", cur_op),
                    _ => format!("輸入座不透明度 (目前 {}%)...", cur_op),
                };
                append_themed_menu_item(hmenu, &mut menu_ctx, 0, &op_title_str, false, Some(op_menu));
            }

            // 2. 輸入座字體大小子選單 (3300 + px)
            if let Ok(fs_menu) = CreatePopupMenu() {
                for &px in &[20u32, 24, 28, 32, 36, 40, 48, 56, 64, 72, 84, 96] {
                    let lbl = format!("{} px", px);
                    append_themed_menu_item(fs_menu, &mut menu_ctx, 3300 + px, &lbl, cur_fs == px, None);
                }
                apply_themed_menu_info(fs_menu, bg_brush);
                let fs_title_str = match menu_ui_lang {
                    "en-US" => format!("Desk Font Size (Current {} px)...", cur_fs),
                    "ja-JP" => format!("入力座の文字サイズ (現在 {} px)...", cur_fs),
                    "ko-KR" => format!("입력석 글꼴 크기 (현재 {} px)...", cur_fs),
                    _ => format!("輸入座字體大小 (目前 {} px)...", cur_fs),
                };
                append_themed_menu_item(hmenu, &mut menu_ctx, 0, &fs_title_str, false, Some(fs_menu));
            }

            // 3. 候選字體大小子選單 (3500 + px)
            if let Ok(cfs_menu) = CreatePopupMenu() {
                for &px in &[16u32, 18, 20, 22, 24, 28, 32, 36, 42, 48, 60, 72] {
                    let lbl = format!("{} px", px);
                    append_themed_menu_item(cfs_menu, &mut menu_ctx, 3500 + px, &lbl, cur_cfs == px, None);
                }
                apply_themed_menu_info(cfs_menu, bg_brush);
                let cfs_title_str = match menu_ui_lang {
                    "en-US" => format!("Candidate Font Size (Current {} px)...", cur_cfs),
                    "ja-JP" => format!("候補の文字サイズ (現在 {} px)...", cur_cfs),
                    "ko-KR" => format!("후보 글꼴 크기 (현재 {} px)...", cur_cfs),
                    _ => format!("候選字體大小 (目前 {} px)...", cur_cfs),
                };
                append_themed_menu_item(hmenu, &mut menu_ctx, 0, &cfs_title_str, false, Some(cfs_menu));
            }

            // 4. 輸入座單行最大字數子選單 (3700 + chars)
            if let Ok(mc_menu) = CreatePopupMenu() {
                for &ch_cnt in &[12usize, 16, 20, 25, 30, 35, 40, 48, 50, 60, 80] {
                    let lbl_str = match menu_ui_lang {
                        "en-US" => format!("{} CJK units per line (auto-wrap)", ch_cnt),
                        "ja-JP" => format!("1行 {} 字 (自動折り返し)", ch_cnt),
                        "ko-KR" => format!("1줄 {}자 (자동 줄바꿈)", ch_cnt),
                        _ => format!("單行 {} 字 (超過自動換行)", ch_cnt),
                    };
                    append_themed_menu_item(mc_menu, &mut menu_ctx, (3700 + ch_cnt) as u32, &lbl_str, cur_mc == ch_cnt, None);
                }
                apply_themed_menu_info(mc_menu, bg_brush);
                let mc_title_str = match menu_ui_lang {
                    "en-US" => format!("Max Width per Line (Current {})...", cur_mc),
                    "ja-JP" => format!("1行の最大文字数 (現在 {} 字)...", cur_mc),
                    "ko-KR" => format!("1줄 최대 글자 수 (현재 {}자)...", cur_mc),
                    _ => format!("輸入座單行最大字數 (目前 {} 字)...", cur_mc),
                };
                append_themed_menu_item(hmenu, &mut menu_ctx, 0, &mc_title_str, false, Some(mc_menu));
            }

            append_themed_menu_separator(hmenu, &mut menu_ctx);
            let (lbl_settings, _lbl_tuner, lbl_about) = get_context_menu_labels();
            append_themed_menu_item(hmenu, &mut menu_ctx, 1001, lbl_settings, false, None);
            append_themed_menu_separator(hmenu, &mut menu_ctx);
            append_themed_menu_item(hmenu, &mut menu_ctx, 1002, lbl_about, false, None);
            apply_themed_menu_info(hmenu, bg_brush);

            SetWindowLongPtrW(menu_owner, GWLP_USERDATA, (&menu_ctx as *const OwnerDrawMenuContext) as isize);
            let _ = SetForegroundWindow(menu_owner);
            let cmd = TrackPopupMenu(
                hmenu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                menu_owner,
                None,
            );
            let _ = PostMessageW(menu_owner, WM_NULL, WPARAM(0), LPARAM(0));
            SetWindowLongPtrW(menu_owner, GWLP_USERDATA, 0);
            let _ = DestroyMenu(hmenu);

            let cmd_id = cmd.0 as usize;
            logger::log(&format!("show_taskbar_ri_menu selected cmd_id={}", cmd_id));
            if cmd_id == 2008 {
                toggle_last_two_keyboard_modes_global(Some(pt));
                if hw_caps {
                    crate::service::trigger_synthetic_caps_toggle();
                }
                if !cur_thread_cw.0.is_null() {
                    let _ = InvalidateRect(cur_thread_cw, None, false);
                }
            } else if cmd_id == 2011 {
                save_capslock_switch_mode("english_direct");
            } else if cmd_id == 2012 {
                save_capslock_switch_mode("chinese_english");
            } else if cmd_id == 2014 {
                save_capslock_switch_mode("none");
            } else if cmd_id == 2021 {
                save_mode_switch_key("capslock_and_long_shift");
            } else if cmd_id == 2022 {
                save_mode_switch_key("capslock");
            } else if cmd_id == 2023 {
                save_mode_switch_key("shift");
            }
            if let Some(m) = mode_code_from_menu_cmd_id(cmd_id as u32) {
                save_keyboard_mode(m);
                if hw_caps {
                    crate::service::trigger_synthetic_caps_toggle();
                }
                broadcast_tray_update();
                if !cur_thread_cw.0.is_null() {
                    let _ = InvalidateRect(cur_thread_cw, None, false);
                }
            } else if cmd_id == 3001 {
                toggle_ui_tuner_bar_global();
            } else if (3120..=3200).contains(&cmd_id) {
                let pct = (cmd_id - 3100) as u32;
                let vals = write_candidate_state(|st| {
                    st.desk_opacity = pct.clamp(20, 100);
                    (st.font_size.round() as u32, st.candidate_font_size.round() as u32, st.desk_opacity, st.max_composition_chars)
                })
                .ok();
                if let Some((fs, cfs, op, mc)) = vals {
                    save_ui_appearance_to_configs(fs, cfs, op, mc);
                    if !cur_thread_cw.0.is_null() {
                        relayout_and_repaint_window(cur_thread_cw);
                    }
                }
            } else if (3316..=3396).contains(&cmd_id) {
                let px = (cmd_id - 3300) as u32;
                let vals = write_candidate_state(|st| {
                    st.font_size = (px as f32).clamp(16.0, 96.0);
                    (st.font_size.round() as u32, st.candidate_font_size.round() as u32, st.desk_opacity, st.max_composition_chars)
                })
                .ok();
                if let Some((fs, cfs, op, mc)) = vals {
                    save_ui_appearance_to_configs(fs, cfs, op, mc);
                    if !cur_thread_cw.0.is_null() {
                        relayout_and_repaint_window(cur_thread_cw);
                    }
                }
            } else if (3514..=3572).contains(&cmd_id) {
                let px = (cmd_id - 3500) as u32;
                let vals = write_candidate_state(|st| {
                    st.candidate_font_size = (px as f32).clamp(14.0, 72.0);
                    (st.font_size.round() as u32, st.candidate_font_size.round() as u32, st.desk_opacity, st.max_composition_chars)
                })
                .ok();
                if let Some((fs, cfs, op, mc)) = vals {
                    save_ui_appearance_to_configs(fs, cfs, op, mc);
                    if !cur_thread_cw.0.is_null() {
                        relayout_and_repaint_window(cur_thread_cw);
                    }
                }
            } else if (3708..=3780).contains(&cmd_id) {
                let mc_new = cmd_id - 3700;
                let vals = write_candidate_state(|st| {
                    st.max_composition_chars = mc_new.clamp(8, 80);
                    (st.font_size.round() as u32, st.candidate_font_size.round() as u32, st.desk_opacity, st.max_composition_chars)
                })
                .ok();
                if let Some((fs, cfs, op, mc)) = vals {
                    save_ui_appearance_to_configs(fs, cfs, op, mc);
                    if !cur_thread_cw.0.is_null() {
                        relayout_and_repaint_window(cur_thread_cw);
                    }
                }
            } else if cmd_id == 1001 {
                launch_settings();
            } else if cmd_id == 1002 {
                show_about_dialog(cur_thread_cw);
            }
        }
    }

    if !menu_font.0.is_null() {
        let _ = DeleteObject(menu_font);
    }
    if !bg_brush.0.is_null() {
        let _ = DeleteObject(bg_brush);
    }
    if !host_hwnd.0.is_null() {
        let _ = DestroyWindow(host_hwnd);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let result = catch_unwind(|| {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !hdc.0.is_null() {
                    paint_candidate_window(hwnd, hdc);
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_TRAY_SYNC {
                    update_tray_icon_for_hwnd(hwnd, false);
                    return LRESULT(0);
                } else if wparam.0 == TIMER_HIDE_TOAST {
                    let _ = KillTimer(hwnd, TIMER_HIDE_TOAST);
                    let should_hide = write_candidate_state(|st| {
                        if st.composition_text.is_empty() && st.candidates.is_empty() {
                            st.array30_coach_hint.clear();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(true);
                    if should_hide {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_ERASEBKGND => {
                LRESULT(1)
            }
            WM_MOUSEACTIVATE => {
                // 鐵律：防止點擊輸入座奪取編輯視窗焦點，避免 TSF OnSetFocus(None) 誤判視窗失焦而關閉輸入座！
                LRESULT(MA_NOACTIVATE as isize)
            }
            WM_SETCURSOR => {
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok() && ScreenToClient(hwnd, &mut pt).as_bool() {
                    let is_clickable = read_candidate_state(|s| {
                        let on_gear = pt.x >= s.gear_rect.left && pt.x <= s.gear_rect.right &&
                                      pt.y >= s.gear_rect.top && pt.y <= s.gear_rect.bottom;
                        let on_tune_toggle = pt.x >= s.ui_tune_toggle_rect.left && pt.x <= s.ui_tune_toggle_rect.right &&
                                             pt.y >= s.ui_tune_toggle_rect.top && pt.y <= s.ui_tune_toggle_rect.bottom;
                        let on_mode = pt.x >= s.mode_rect.left && pt.x <= s.mode_rect.right &&
                                      pt.y >= s.mode_rect.top && pt.y <= s.mode_rect.bottom;
                        let on_tune_btn = s.show_ui_tuner_bar && s.ui_tune_buttons.iter().any(|(r, _)| {
                            pt.x >= r.left && pt.x <= r.right && pt.y >= r.top && pt.y <= r.bottom
                        });
                        let on_shift_down_btn = s.is_shift_down_popup && s.shift_down_mode_buttons.iter().any(|(r, _)| {
                            pt.x >= r.left && pt.x <= r.right && pt.y >= r.top && pt.y <= r.bottom
                        });
                        let on_quick_edit = !s.quick_edit_kind.is_empty() &&
                                            pt.x >= s.quick_edit_rect.left && pt.x <= s.quick_edit_rect.right &&
                                            pt.y >= s.quick_edit_rect.top && pt.y <= s.quick_edit_rect.bottom;
                        on_gear || on_tune_toggle || on_mode || on_tune_btn || on_shift_down_btn || on_quick_edit
                    })
                    .unwrap_or(false);
                    if is_clickable {
                        let _ = SetCursor(LoadCursorW(None, IDC_HAND).unwrap_or_default());
                        return LRESULT(1);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                if delta != 0 {
                    let is_ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                    let is_alt = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
                    if is_alt {
                        apply_ui_tune_action(
                            hwnd,
                            if delta > 0 { UiTuneAction::OpacityUp } else { UiTuneAction::OpacityDown },
                        );
                        return LRESULT(0);
                    } else if is_ctrl {
                        apply_ui_tune_action(
                            hwnd,
                            if delta > 0 { UiTuneAction::UiScaleUp } else { UiTuneAction::UiScaleDown },
                        );
                        return LRESULT(0);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONDOWN => {
                let mouse_x = (lparam.0 & 0xFFFF) as i16 as i32;
                let mouse_y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let (is_gear, is_tune_toggle, is_mode, is_quick_edit, quick_edit_kind, hit_tune_act, hit_shift_down_mode) = read_candidate_state(|s| {
                    let g = mouse_x >= s.gear_rect.left && mouse_x <= s.gear_rect.right &&
                            mouse_y >= s.gear_rect.top && mouse_y <= s.gear_rect.bottom;
                    let tt = mouse_x >= s.ui_tune_toggle_rect.left && mouse_x <= s.ui_tune_toggle_rect.right &&
                             mouse_y >= s.ui_tune_toggle_rect.top && mouse_y <= s.ui_tune_toggle_rect.bottom;
                    let m = mouse_x >= s.mode_rect.left && mouse_x <= s.mode_rect.right &&
                            mouse_y >= s.mode_rect.top && mouse_y <= s.mode_rect.bottom;
                    let qe = !s.quick_edit_kind.is_empty() &&
                             mouse_x >= s.quick_edit_rect.left && mouse_x <= s.quick_edit_rect.right &&
                             mouse_y >= s.quick_edit_rect.top && mouse_y <= s.quick_edit_rect.bottom;
                    let qe_kind = s.quick_edit_kind.clone();
                    let act = if s.show_ui_tuner_bar {
                        s.ui_tune_buttons.iter().find_map(|(r, a)| {
                            if mouse_x >= r.left && mouse_x <= r.right && mouse_y >= r.top && mouse_y <= r.bottom {
                                Some(*a)
                            } else {
                                None
                            }
                        })
                    } else {
                        None
                    };
                    let sd_mode = if s.is_shift_down_popup {
                        s.shift_down_mode_buttons.iter().find_map(|(r, mode_code)| {
                            if mouse_x >= r.left && mouse_x <= r.right && mouse_y >= r.top && mouse_y <= r.bottom {
                                Some(mode_code.clone())
                            } else {
                                None
                            }
                        })
                    } else {
                        None
                    };
                    (g, tt, m, qe, qe_kind, act, sd_mode)
                })
                .unwrap_or_else(|_| (false, false, false, false, String::new(), None, None));

                if is_quick_edit {
                    if is_current_process_elevated() {
                        crate::logger::log("CandidateWindow: quick_edit blocked in elevated process");
                        return LRESULT(0);
                    }
                    let paths = crate::service::RuhiPaths::resolve();
                    let target_path = match quick_edit_kind.as_str() {
                        "templates" => Some(paths.templates),
                        "user_dict" => Some(paths.user_dict),
                        _ => None,
                    };
                    if let Some(target) = target_path {
                        if !target.exists() {
                            if let Some(parent) = target.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            let _ = std::fs::OpenOptions::new().write(true).create_new(true).open(&target);
                        }
                        if let Err(e) = launch_quick_edit_file(&target) {
                            crate::logger::log(&format!("CandidateWindow: launch_quick_edit_file failed: {}", e));
                        }
                    }
                    return LRESULT(0);
                }

                if let Some(clicked_mode) = hit_shift_down_mode {
                    save_shift_down_mode(&clicked_mode);
                    let switched_payload = if let Ok(cb_guard) = SHIFT_DOWN_QUICK_SWITCH_CB.lock() {
                        if let Some(cb) = &*cb_guard {
                            cb(&clicked_mode)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    let _ = write_candidate_state(|st| {
                        st.shift_down_mode = clicked_mode;
                        if let Some((new_cands, new_coach)) = switched_payload {
                            st.candidates = new_cands;
                            st.selected_index = 0;
                            st.page_offset = 0;
                            st.array30_coach_hint = new_coach;
                        }
                    });
                    relayout_and_repaint_window(hwnd);
                    return LRESULT(0);
                }
                if let Some(act) = hit_tune_act {
                    apply_ui_tune_action(hwnd, act);
                    return LRESULT(0);
                }
                if is_tune_toggle {
                    let _ = write_candidate_state(|st| {
                        st.show_ui_tuner_bar = !st.show_ui_tuner_bar;
                    });
                    relayout_and_repaint_window(hwnd);
                    return LRESULT(0);
                }
                if is_gear {
                    launch_settings();
                    return LRESULT(0);
                }
                if is_mode {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    cycle_next_keyboard_mode_global(Some(pt));
                    return LRESULT(0);
                }

                let mode = read_candidate_state(|s| s.input_display_mode.clone()).unwrap_or_default();
                if mode == "floating_fixed" || mode == "floating_follow" || mode == "smart_auto" {
                    // 鐵律：嚴禁調用 SendMessageW(WM_NCLBUTTONDOWN, HTCAPTION)！
                    // 原因：WM_NCLBUTTONDOWN 會強制奪取視窗焦點 (NCACTIVATE) 並進入 Win32 模態拖曳迴圈，
                    // 在輸入座有組字內容時，會導致宿主進程 (如 Chromium/Antigravity/Electron) 的 IME 狀態機陷入死鎖凍結！
                    // 正解：改用無焦點非阻塞式純手動座標追蹤 (SWP_NOACTIVATE)，保證宿主視窗永不失焦，零死鎖。
                    let mut cursor_pt = POINT::default();
                    let mut win_rect = RECT::default();
                    if GetCursorPos(&mut cursor_pt).is_ok() && GetWindowRect(hwnd, &mut win_rect).is_ok() {
                        if let Ok(mut start_cur) = DRAG_START_CURSOR.lock() {
                            *start_cur = (cursor_pt.x, cursor_pt.y);
                        }
                        if let Ok(mut start_win) = DRAG_START_WINDOW.lock() {
                            *start_win = (win_rect.left, win_rect.top);
                        }
                        DRAG_MOVED.store(false, Ordering::SeqCst);
                        IS_DRAGGING.store(true, Ordering::SeqCst);
                        let _ = SetCapture(hwnd);
                    }
                    return LRESULT(0);
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if IS_DRAGGING.load(Ordering::SeqCst) {
                    let mut cursor_pt = POINT::default();
                    if GetCursorPos(&mut cursor_pt).is_ok() {
                        let (start_cx, start_cy) = DRAG_START_CURSOR.lock().map(|g| *g).unwrap_or((0, 0));
                        let (start_wx, start_wy) = DRAG_START_WINDOW.lock().map(|g| *g).unwrap_or((0, 0));
                        let dx = cursor_pt.x - start_cx;
                        let dy = cursor_pt.y - start_cy;
                        if dx.abs() >= 2 || dy.abs() >= 2 {
                            DRAG_MOVED.store(true, Ordering::SeqCst);
                        }
                        if DRAG_MOVED.load(Ordering::SeqCst) {
                            let new_x = start_wx + dx;
                            let new_y = start_wy + dy;

                            // 鐵律：使用 SWP_NOACTIVATE 保證絕不搶奪焦點，杜絕目標視窗與 TSF 凍結死鎖
                            let _ = SetWindowPos(
                                hwnd,
                                None,
                                new_x,
                                new_y,
                                0,
                                0,
                                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                            );

                            let is_fixed_mode = read_candidate_state(|s| s.input_display_mode == "floating_fixed")
                                .unwrap_or(false);
                            if is_fixed_mode {
                                let _ = write_candidate_state(|state| {
                                    state.fixed_x = new_x;
                                    state.fixed_y = new_y;
                                });
                            } else {
                                set_temp_drag_pos(Some((new_x, new_y)));
                            }
                        }
                    }
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONUP => {
                if IS_DRAGGING.swap(false, Ordering::SeqCst) {
                    let _ = ReleaseCapture();
                    finish_desk_drag();
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CAPTURECHANGED => {
                if IS_DRAGGING.swap(false, Ordering::SeqCst) {
                    finish_desk_drag();
                }
                LRESULT(0)
            }

            WM_USER..=0x7FFF => {
                if msg == WM_SYNC_TRAY_MODE {
                    update_tray_icon_for_hwnd(hwnd, true);
                    return LRESULT(0);
                }
                if msg == WM_TRAYICON {
                    let event = (lparam.0 & 0xFFFF) as u32;
                    match event {
                        WM_LBUTTONDBLCLK => {
                            launch_settings();
                        }
                        WM_LBUTTONUP | WM_RBUTTONUP => {
                            let _ = SetForegroundWindow(hwnd);
                            show_mode_switch_menu(hwnd);
                        }
                        _ => {}
                    }
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_RBUTTONUP => {
                show_mode_switch_menu(hwnd);
                LRESULT(0)
            }
            WM_EXITSIZEMOVE => {
                let mode = read_candidate_state(|s| s.input_display_mode.clone()).unwrap_or_default();
                if mode == "floating_fixed" {
                    let mut rect = RECT::default();
                    if GetWindowRect(hwnd, &mut rect).is_ok() {
                        let _ = write_candidate_state(|state| {
                            state.fixed_x = rect.left;
                            state.fixed_y = rect.top;
                        });
                        save_desk_position(rect.left, rect.top);
                    }
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_DPICHANGED => {
                let dpi = (wparam.0 & 0xFFFF) as f32;
                let _ = write_candidate_state(|state| {
                    state.dpi_scale = (dpi / 96.0).max(0.5);
                });
                if lparam.0 != 0 {
                    let suggested = &*(lparam.0 as *const RECT);
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                }
                relayout_and_repaint_window(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    });

    result.unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_mru_toggle_target_no_phantom_hsu_fallback() {
        let single_cj = vec!["cangjie".to_string()];
        assert_eq!(resolve_mru_toggle_target("cangjie", "hsu", &single_cj), None);

        let jp_ko = vec!["japanese".to_string(), "korean".to_string()];
        assert_eq!(
            resolve_mru_toggle_target("japanese", "hsu", &jp_ko),
            Some("english".to_string())
        );
        assert_eq!(
            resolve_mru_toggle_target("english", "hsu", &jp_ko),
            Some("japanese".to_string())
        );
        assert_eq!(
            resolve_mru_toggle_target("korean", "japanese", &jp_ko),
            Some("japanese".to_string())
        );
    }

    #[test]
    fn test_compute_desk_geometry_negative_caret_and_tuner_height() {
        let state = CandidateState {
            candidates: Vec::new(),
            selected_index: 0,
            page_offset: 0,
            page_size: 9,
            quick_key_mode: "asdf".to_string(),
            is_dark_theme: false,
            dpi_scale: 1.0,
            input_display_mode: "floating_follow".to_string(),
            is_candidates_only: false,
            orientation: "horizontal".to_string(),
            composition_text: "測試".to_string(),
            cursor_pos: 0,
            pending_syllable: String::new(),
            is_cand_selecting: false,
            target_char_idx: 0,
            target_range: (0, 0),
            selection_range: (0, 0),
            is_caps_on: false,
            is_insert_mode: true,
            font_size: 32.0,
            candidate_font_size: 24.0,
            desk_opacity: 95,
            fixed_x: 350,
            fixed_y: 550,
            last_caret_x: crate::service::CARET_UNPROBED,
            last_caret_y: crate::service::CARET_UNPROBED,
            keyboard_mode: "hsu".to_string(),
            enabled_keyboard_modes: vec!["hsu".to_string()],
            gear_rect: RECT::default(),
            mode_rect: RECT::default(),
            ui_tune_toggle_rect: RECT::default(),
            show_ui_tuner_bar: true,
            ui_tune_buttons: Vec::new(),
            max_composition_chars: 30,
            enable_array30_coach: false,
            array30_coach_hint: String::new(),
            is_array30_live_preview: false,
            force_num_labels: false,
            force_asdf_labels: false,
            is_shift_down_popup: false,
            shift_down_mode: "longkan".to_string(),
            shift_down_mode_buttons: Vec::new(),
            ui_lang: "auto".to_string(),
            is_fullwidth: false,
            quick_edit_kind: String::new(),
            quick_edit_rect: RECT::default(),
        };

        assert_eq!(CandidateWindow::resolve_valid_caret_or_cursor(&state, -1280, -340), (-1280, -340));
        assert_eq!(CandidateWindow::resolve_valid_caret_or_cursor(&state, 0, 0), (0, 0));

        let (_fx, _fy, w, h) = CandidateWindow::compute_desk_geometry(&state, -1280, -340);
        assert!(w > 0 && h > 0);

        let mut no_tuner = state.clone();
        no_tuner.show_ui_tuner_bar = false;
        let (_, _, _, h_no_tuner) = CandidateWindow::compute_desk_geometry(&no_tuner, 350, 550);
        assert!(h > h_no_tuner);

        let mut long_comp = state;
        long_comp.show_ui_tuner_bar = false;
        long_comp.composition_text = "今天天氣真好我們一起去散步吧".to_string();
        long_comp.max_composition_chars = 30;
        let (scr_l, scr_t, scr_r, _scr_b) = CandidateWindow::get_monitor_work_area(0, 0);
        let (_lx, _ly, w_left, h_left) =
            CandidateWindow::compute_desk_geometry(&long_comp, scr_l + 60, scr_t + 120);
        let (rx, _ry, w_right, h_right) =
            CandidateWindow::compute_desk_geometry(&long_comp, scr_r - 120, scr_t + 120);
        assert_eq!(w_left, w_right);
        assert_eq!(h_left, h_right);
        assert!(rx + w_right <= scr_r - 8);
    }

    #[test]
    fn test_tls_candidate_state_isolation_reentrancy_and_reset() {
        reset_candidate_state();
        write_candidate_state(|st| {
            st.keyboard_mode = "cangjie".to_string();
            st.composition_text = "日月".to_string();
            // 驗證可重入保護：已持有可變借用期間再次 try_borrow 必須安全返回 Err 而非恐慌
            assert!(read_candidate_state(|s| s.keyboard_mode.clone()).is_err());
            assert!(write_candidate_state(|_| ()).is_err());
        })
        .unwrap();

        assert_eq!(
            read_candidate_state(|s| (s.keyboard_mode.clone(), s.composition_text.clone())).unwrap(),
            ("cangjie".to_string(), "日月".to_string())
        );

        // 驗證跨執行緒 TLS 完全隔離
        let other = std::thread::spawn(|| {
            read_candidate_state(|s| (s.keyboard_mode.clone(), s.composition_text.clone())).unwrap()
        })
        .join()
        .unwrap();
        assert_eq!(other, ("hsu".to_string(), String::new()));

        reset_candidate_state();
        assert_eq!(
            read_candidate_state(|s| (s.keyboard_mode.clone(), s.composition_text.clone())).unwrap(),
            ("hsu".to_string(), String::new())
        );
    }

    #[test]
    fn test_candidate_window_hot_reload_wndproc_and_tls_rebind_261118() {
        let mut cw = CandidateWindow::new().expect("create hidden CandidateWindow");
        let expected_proc = wnd_proc as *const () as usize as isize;
        assert_eq!(unsafe { GetWindowLongPtrW(cw.hwnd, GWLP_WNDPROC) }, expected_proc);

        unsafe {
            let _ = SetWindowLongPtrW(
                cw.hwnd,
                GWLP_WNDPROC,
                safe_teardown_wnd_proc as *const () as usize as isize,
            );
        }
        reset_candidate_state();

        let cands = vec!["容".to_string(), "蓉".to_string(), "融".to_string()];
        cw.show_candidates_only(&cands, 0, 240, 240);

        assert_eq!(unsafe { GetWindowLongPtrW(cw.hwnd, GWLP_WNDPROC) }, expected_proc);
        assert_eq!(TLS_BOUND_HWND.with(|c| c.get()), cw.hwnd.0 as isize);
        assert_eq!(
            read_candidate_state(|s| (s.candidates.clone(), s.selected_index, s.is_candidates_only)).unwrap(),
            (cands, 0, true)
        );

        cw.hide();
        drop(cw);
    }

    #[test]
    fn test_write_studio_wakeup_signal_with_focus_payload() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_cw_wakeup_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let p = |name: &str| tmp_dir.join(name);
        let paths = crate::service::RuhiPaths {
            data_dir: tmp_dir.clone(),
            sandbox_dir: tmp_dir.clone(),
            core_lexicon: p("lexicon_core.tsv"),
            mcbopomofo: p("lexicon_mcbopomofo.tsv"),
            moe: p("lexicon_moe.tsv"),
            domain: p("lexicon_domain.tsv"),
            user_dict: p("user_dict.tsv"),
            transitions: p("transitions_user.tsv"),
            symbols: p("symbols.tsv"),
            config: p("config.json"),
            english: p("lexicon_english.tsv"),
            array30: p("array30.tsv"),
            four_corner: p("four_corner.tsv"),
            longkan: p("longkan.tsv"),
            deleted_dict: p("deleted_dict.tsv"),
            rules_json: p("user_semantic_rules.json"),
            templates: p("templates.tsv"),
        };

        write_studio_wakeup_signal_with_focus(&paths, "UserDict", Some("CorelDRAW"));
        let wakeup_file = tmp_dir.join("settings_wakeup.json");
        assert!(wakeup_file.is_file());
        let raw = std::fs::read_to_string(&wakeup_file).unwrap();
        let val: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(val["category"], "UserDict");
        assert_eq!(val["tab"], "UserDict");
        assert_eq!(val["focus"], "CorelDRAW");
        assert_eq!(val["ts"].as_u64().unwrap_or(0) > 0, true);

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_popup_menu_theme_palette_and_shortcut_split_261206() {
        let dark = PopupMenuThemePalette::for_theme(true);
        assert_eq!(dark.bg, COLORREF(0x00221E1E));
        assert_eq!(dark.accent, COLORREF(0x0099D334));
        assert_eq!(dark.text, COLORREF(0x00ECE8E8));

        let light = PopupMenuThemePalette::for_theme(false);
        assert_eq!(light.bg, COLORREF(0x00F0F5F7));
        assert_eq!(light.accent, COLORREF(0x00699605));
        assert_eq!(light.text, COLORREF(0x00211D1C));

        assert_eq!(
            split_menu_label_shortcut("泛歐／羅馬字模式 (歐)\tCtrl/Shift + CapsLock"),
            ("泛歐／羅馬字模式 (歐)", Some("Ctrl/Shift + CapsLock"))
        );
        assert_eq!(
            split_menu_label_shortcut("偏好設定中心 (&S)..."),
            ("偏好設定中心 (&S)...", None)
        );
    }

    #[test]
    fn test_desk_drag_release_and_border_colorref_parity() {
        assert_eq!(desk_border_colorref(true), 0x005285A3);
        assert_eq!(desk_border_colorref(false), 0x003E86B0);

        assert_eq!(
            crate::service::normalize_desk_drag_behavior("switch_to_fixed"),
            "switch_to_fixed"
        );
        assert_eq!(
            crate::service::normalize_desk_drag_behavior("pin_on_drag"),
            "switch_to_fixed"
        );
        assert_eq!(
            crate::service::normalize_desk_drag_behavior("unknown"),
            "temp_nudge"
        );

        assert_eq!(
            evaluate_desk_drag_release("smart_auto", "temp_nudge", (100, 100), Some((620, 410)), true),
            ("smart_auto", (100, 100), Some((620, 410)), None)
        );
        assert_eq!(
            evaluate_desk_drag_release("smart_auto", "switch_to_fixed", (100, 100), Some((620, 410)), true),
            ("floating_fixed", (620, 410), None, Some((620, 410, true)))
        );
        assert_eq!(
            evaluate_desk_drag_release("floating_follow", "switch_to_fixed", (100, 100), Some((700, 500)), true),
            ("floating_fixed", (700, 500), None, Some((700, 500, true)))
        );
        assert_eq!(
            evaluate_desk_drag_release("inline_underline", "switch_to_fixed", (100, 100), Some((620, 410)), true),
            ("inline_underline", (100, 100), Some((620, 410)), None)
        );
        assert_eq!(
            evaluate_desk_drag_release("floating_fixed", "temp_nudge", (620, 410), None, true),
            ("floating_fixed", (620, 410), None, Some((620, 410, false)))
        );
        assert_eq!(
            evaluate_desk_drag_release("smart_auto", "switch_to_fixed", (100, 100), Some((620, 410)), false),
            ("smart_auto", (100, 100), Some((620, 410)), None)
        );
    }
}
