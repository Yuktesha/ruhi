/// RuhI (如喜) Windows TSF Edit Session
use std::sync::{Arc, Mutex};
use windows_core::*;
use windows::Win32::UI::TextServices::*;

pub enum EditSessionAction {
    UpdateComposition {
        text: String,
        cursor_pos: usize,
        selection: Option<(usize, usize)>,
        is_commit: bool,
        expected_edit_gen: u64,
        expected_focus_gen: u64,
    },
    ProbeCaret,
    ProbeInputScope {
        is_password: Arc<std::sync::atomic::AtomicBool>,
    },
    ProbeSurroundingPrefix {
        out_prefix: Arc<Mutex<Option<String>>>,
    },
    EndComposition,
}

#[implement(ITfEditSession)]
pub struct RuhiEditSession {
    context: ITfContext,
    action: EditSessionAction,
    composition_holder: Arc<Mutex<Option<ITfComposition>>>,
    sink: ITfCompositionSink,
}

impl RuhiEditSession {
    pub fn new(
        context: ITfContext,
        action: EditSessionAction,
        composition_holder: Arc<Mutex<Option<ITfComposition>>>,
        sink: ITfCompositionSink,
    ) -> Self {
        Self {
            context,
            action,
            composition_holder,
            sink,
        }
    }
}

impl ITfEditSession_Impl for RuhiEditSession_Impl {
    fn DoEditSession(&self, ec: u32) -> Result<()> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.do_edit_session_inner(ec)
        })).unwrap_or_else(|_| Err(windows::Win32::Foundation::E_FAIL.into()))
    }
}

impl RuhiEditSession {
    /// 將 UTF-16 文字寫入目標 `ITfRange`，並確保游標折疊定位於送出段落之正結尾：
    /// 1. 預先設定 `(TF_GRAVITY_BACKWARD, TF_GRAVITY_FORWARD)`，使空選取區 `[P, P]` 末端錨點隨插入文字自然前推；
    /// 2. 針對支援 `ITfRangeACP` 之宿主（Windows 11 Notepad `RichEditD2DPT`、RichEdit、Win32 `Edit`），
    ///    驗證折疊後 ACP 是否精確等於 `start_acp + text_wide.len()`，防止多行 `InsertEOP` 將游標留在段落開頭；
    /// 3. 若單行控制項截斷換行或字數上限導致 `SetSelection` 回傳錯誤，自動以 `ShiftEnd` 夾限至合法文件尾端重試。
    unsafe fn commit_into_range_and_collapse_to_end(
        ec: u32,
        context: &ITfContext,
        range: &ITfRange,
        text_wide: &[u16],
        nl_kind: crate::service::HostNewlineKind,
    ) {
        let range_acp_opt = range.cast::<ITfRangeACP>().ok();
        let orig_start_acp = range_acp_opt.as_ref().and_then(|r_acp| {
            let mut acp = 0i32;
            let mut cch = 0i32;
            if r_acp.GetExtent(&mut acp, &mut cch).is_ok() {
                Some(acp)
            } else {
                None
            }
        });

        let _ = range.SetGravity(ec, TF_GRAVITY_BACKWARD, TF_GRAVITY_FORWARD);
        let _ = range.SetText(ec, 0, text_wide);
        let _ = range.Collapse(ec, TF_ANCHOR_END);

        if !text_wide.is_empty() {
            if let (Some(start_acp), Some(r_acp)) = (orig_start_acp, range_acp_opt.as_ref()) {
                let expected_end = start_acp.saturating_add(text_wide.len() as i32);
                let mut cur_acp = 0i32;
                let mut cur_cch = 0i32;
                if r_acp.GetExtent(&mut cur_acp, &mut cur_cch).is_ok() {
                    let exact_acp_host = matches!(
                        nl_kind,
                        crate::service::HostNewlineKind::RichEditCr
                            | crate::service::HostNewlineKind::Win32EditCrlf
                    );
                    if (exact_acp_host && (cur_acp != expected_end || cur_cch != 0))
                        || cur_acp <= start_acp
                    {
                        let _ = r_acp.SetExtent(expected_end, 0);
                    }
                }
            }
        }

        let mut commit_sel = [TF_SELECTION {
            range: std::mem::ManuallyDrop::new(range.Clone().ok()),
            style: TF_SELECTIONSTYLE {
                ase: TF_AE_NONE,
                fInterimChar: windows::Win32::Foundation::BOOL(0),
            },
        }];
        let sel_res = context.SetSelection(ec, &commit_sel);
        std::mem::ManuallyDrop::drop(&mut commit_sel[0].range);

        if sel_res.is_err() && !text_wide.is_empty() {
            if let (Some(start_acp), Some(r_acp)) = (orig_start_acp, range_acp_opt.as_ref()) {
                if r_acp.SetExtent(start_acp, 0).is_ok() {
                    let mut shifted = 0i32;
                    let _ = range.ShiftEnd(ec, text_wide.len() as i32, &mut shifted, std::ptr::null());
                    let _ = range.Collapse(ec, TF_ANCHOR_END);
                    let mut fallback_sel = [TF_SELECTION {
                        range: std::mem::ManuallyDrop::new(range.Clone().ok()),
                        style: TF_SELECTIONSTYLE {
                            ase: TF_AE_NONE,
                            fInterimChar: windows::Win32::Foundation::BOOL(0),
                        },
                    }];
                    let _ = context.SetSelection(ec, &fallback_sel);
                    std::mem::ManuallyDrop::drop(&mut fallback_sel[0].range);
                }
            }
        }
    }

    fn do_edit_session_inner(&self, ec: u32) -> Result<()> {
        match &self.action {
            EditSessionAction::UpdateComposition {
                text,
                cursor_pos,
                selection,
                is_commit,
                expected_edit_gen,
                expected_focus_gen,
            } => {
                let holder_ptr = Arc::as_ptr(&self.composition_holder) as usize;
                if !crate::service::is_composition_epoch_valid(
                    holder_ptr,
                    *expected_edit_gen,
                    *expected_focus_gen,
                    *is_commit,
                ) {
                    return Ok(());
                }
                let nl_kind = crate::service::context_host_newline_kind(&self.context);
                let normalized_text: String;
                let effective_text: &str = if *is_commit && (text.contains('\n') || text.contains('\r')) {
                    normalized_text = crate::service::normalize_commit_newlines_for_kind(text, nl_kind);
                    &normalized_text
                } else if !*is_commit
                    && nl_kind == crate::service::HostNewlineKind::RichEditCr
                    && text.contains('\n')
                    && !text.contains('\r')
                {
                    normalized_text = text.replace('\n', "\r");
                    &normalized_text
                } else {
                    text.as_str()
                };
                let text_wide: Vec<u16> = effective_text.encode_utf16().collect();

                if *is_commit {
                    let comp_to_end = {
                        let mut comp_lock = self.composition_holder.lock().unwrap_or_else(|e| e.into_inner());
                        comp_lock.take()
                    };

                    if let Some(comp) = comp_to_end {
                        unsafe {
                            if let Ok(range) = comp.GetRange() {
                                Self::commit_into_range_and_collapse_to_end(
                                    ec,
                                    &self.context,
                                    &range,
                                    &text_wide,
                                    nl_kind,
                                );
                            }
                            let _ = comp.EndComposition(ec);
                        }
                    } else {
                        // 直接上屏提交至游標位置（免除創建臨時 Composition，兼容 Modern Notepad 與 AppContainer）
                        if !text_wide.is_empty() {
                            let mut selections = [TF_SELECTION::default(); 1];
                            let mut fetched = 0u32;
                            unsafe {
                                if self.context.GetSelection(ec, TF_DEFAULT_SELECTION, &mut selections, &mut fetched).is_ok() && fetched > 0 {
                                    if let Some(range) = &*selections[0].range {
                                        Self::commit_into_range_and_collapse_to_end(
                                            ec,
                                            &self.context,
                                            range,
                                            &text_wide,
                                            nl_kind,
                                        );
                                    }
                                    std::mem::ManuallyDrop::drop(&mut selections[0].range);
                                }
                            }
                        }
                    }
                } else {
                    // 行內組字模式 (inline_underline)
                    // 1. Ensure active composition exists (釋放鎖後再執行後續操作，避免回調死鎖)
                    let active_comp = {
                        let mut comp_lock = self.composition_holder.lock().unwrap_or_else(|e| e.into_inner());
                        if comp_lock.is_none() {
                            let mut selections = [TF_SELECTION::default(); 1];
                            let mut fetched = 0u32;
                            unsafe {
                                if self.context.GetSelection(ec, TF_DEFAULT_SELECTION, &mut selections, &mut fetched).is_ok() && fetched > 0 {
                                    if let Some(range) = &*selections[0].range {
                                        if let Ok(context_comp) = self.context.cast::<ITfContextComposition>() {
                                            if let Ok(comp) = context_comp.StartComposition(ec, range, &self.sink) {
                                                *comp_lock = Some(comp);
                                            }
                                        }
                                    }
                                    std::mem::ManuallyDrop::drop(&mut selections[0].range);
                                }
                            }
                        }
                        comp_lock.clone()
                    };

                    // 2. Update text in composition
                    if let Some(comp) = active_comp {
                        unsafe {
                            if let Ok(range) = comp.GetRange() {
                                let _ = range.SetText(ec, 0, &text_wide);

                                // 注入 TSF GUID_PROP_ATTRIBUTE 顯示屬性，確保 WinUI 3 Notepad 與全系統正確渲染組字底線
                                static ATOM_RUHI_ATTR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                                let mut atom = ATOM_RUHI_ATTR.load(std::sync::atomic::Ordering::Relaxed);
                                if atom == 0 {
                                    if let Ok(cat_mgr) = windows::Win32::System::Com::CoCreateInstance::<_, ITfCategoryMgr>(
                                        &CLSID_TF_CategoryMgr,
                                        None,
                                        windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
                                    ) {
                                        if let Ok(a) = cat_mgr.RegisterGUID(&crate::guid::GUID_RUHI_DISPLAY_ATTR) {
                                            atom = a;
                                            ATOM_RUHI_ATTR.store(atom, std::sync::atomic::Ordering::Relaxed);
                                        }
                                    }
                                }
                                if atom != 0 {
                                    if let Ok(prop) = self.context.GetProperty(&crate::guid::GUID_PROP_ATTRIBUTE) {
                                        if let Ok(attr_range) = range.Clone() {
                                            let var = windows_core::VARIANT::from(atom as i32);
                                            let _ = prop.SetValue(ec, &attr_range, &var);
                                        }
                                    }
                                }

                                // 在輸入緩衝區中精確定位光標與選取區 (Set Caret / Selection)
                                if let Ok(caret_range) = range.Clone() {
                                    let text_chars: Vec<char> = text.chars().collect();
                                    let (has_sel, u16_start, u16_end, active_at_start) = if let Some((s, e)) = *selection {
                                        if s < e && e <= text_chars.len() {
                                            let s_u16: usize = text_chars.iter().take(s).map(|c| c.len_utf16()).sum();
                                            let e_u16: usize = text_chars.iter().take(e).map(|c| c.len_utf16()).sum();
                                            (true, s_u16, e_u16, *cursor_pos == s)
                                        } else {
                                            (false, 0, 0, false)
                                        }
                                    } else {
                                        (false, 0, 0, false)
                                    };

                                    if has_sel && u16_start < u16_end && u16_end <= text_wide.len() {
                                        let _ = caret_range.Collapse(ec, TF_ANCHOR_START);
                                        let mut s1 = 0i32;
                                        let _ = caret_range.ShiftEnd(ec, u16_start as i32, &mut s1, std::ptr::null());
                                        let _ = caret_range.Collapse(ec, TF_ANCHOR_END);
                                        let mut s2 = 0i32;
                                        let _ = caret_range.ShiftEnd(ec, (u16_end - u16_start) as i32, &mut s2, std::ptr::null());

                                        // 為選取範圍覆寫 TSF TF_ATTR_TARGET_CONVERTED 高亮顯示屬性（確保 LibreOffice Writer 行內預編輯呈現鮮明藍底白字標記）
                                        static ATOM_RUHI_SEL_ATTR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                                        let mut sel_atom = ATOM_RUHI_SEL_ATTR.load(std::sync::atomic::Ordering::Relaxed);
                                        if sel_atom == 0 {
                                            if let Ok(cat_mgr) = windows::Win32::System::Com::CoCreateInstance::<_, ITfCategoryMgr>(
                                                &CLSID_TF_CategoryMgr,
                                                None,
                                                windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
                                            ) {
                                                if let Ok(a) = cat_mgr.RegisterGUID(&crate::guid::GUID_RUHI_SELECTION_DISPLAY_ATTR) {
                                                    sel_atom = a;
                                                    ATOM_RUHI_SEL_ATTR.store(sel_atom, std::sync::atomic::Ordering::Relaxed);
                                                }
                                            }
                                        }
                                        if sel_atom != 0 {
                                            if let Ok(prop) = self.context.GetProperty(&crate::guid::GUID_PROP_ATTRIBUTE) {
                                                if let Ok(sel_attr_range) = caret_range.Clone() {
                                                    let var = windows_core::VARIANT::from(sel_atom as i32);
                                                    let _ = prop.SetValue(ec, &sel_attr_range, &var);
                                                }
                                            }
                                        }

                                        // 利用 TSF 標準 ITfContextView 取得當前應用程式的光標螢幕坐標
                                        if let Ok(view) = self.context.GetActiveView() {
                                            if let Ok(probe_range) = caret_range.Clone() {
                                                let _ = probe_range.Collapse(ec, if active_at_start { TF_ANCHOR_START } else { TF_ANCHOR_END });
                                                let mut rc = windows::Win32::Foundation::RECT::default();
                                                let mut f_clipped = windows::Win32::Foundation::BOOL(0);
                                                if view.GetTextExt(ec, &probe_range, &mut rc, &mut f_clipped).is_ok() {
                                                    if rc.left != 0 || rc.top != 0 || rc.right != 0 {
                                                        crate::service::set_last_caret_pos(rc.left, rc.bottom + 4);
                                                    }
                                                }
                                            }
                                        }

                                        let mut caret_sel = [TF_SELECTION {
                                            range: std::mem::ManuallyDrop::new(Some(caret_range)),
                                            style: TF_SELECTIONSTYLE {
                                                ase: if active_at_start { TF_AE_START } else { TF_AE_END },
                                                fInterimChar: windows::Win32::Foundation::BOOL(0),
                                            },
                                        }];
                                        let _ = self.context.SetSelection(ec, &caret_sel);
                                        std::mem::ManuallyDrop::drop(&mut caret_sel[0].range);
                                    } else {
                                        if caret_range.Collapse(ec, TF_ANCHOR_START).is_ok() {
                                            let mut shifted = 0i32;
                                            let text_len = text.chars().count();
                                            let clamped_char_pos = (*cursor_pos).min(text_len);
                                            let u16_shift: usize = text.chars().take(clamped_char_pos).map(|c| c.len_utf16()).sum();
                                            let target_shift = u16_shift as i32;
                                            let _ = caret_range.ShiftEnd(ec, target_shift, &mut shifted, std::ptr::null());
                                            let _ = caret_range.Collapse(ec, TF_ANCHOR_END);
                                        }

                                        // 利用 TSF 標準 ITfContextView 取得當前應用程式的光標螢幕坐標
                                        if let Ok(view) = self.context.GetActiveView() {
                                            let mut rc = windows::Win32::Foundation::RECT::default();
                                            let mut f_clipped = windows::Win32::Foundation::BOOL(0);
                                            let mut probed = false;
                                            // 若 caret_range 為長度 0 之折疊點，部分編輯器（如 Notepad RichEdit）會回傳 TF_E_NOLAYOUT
                                            // 故先以延伸 1 字元探測邊界盒，若已在末尾則反向探測 1 字元
                                            if let Ok(probe_range) = caret_range.Clone() {
                                                let mut s = 0i32;
                                                let _ = probe_range.ShiftEnd(ec, 1, &mut s, std::ptr::null());
                                                if s > 0 && view.GetTextExt(ec, &probe_range, &mut rc, &mut f_clipped).is_ok() {
                                                    if rc.left != 0 || rc.top != 0 || rc.bottom != 0 {
                                                        crate::service::set_last_caret_pos(rc.left, rc.bottom + 4);
                                                        probed = true;
                                                    }
                                                }
                                            }
                                            if !probed {
                                                if let Ok(probe_range) = caret_range.Clone() {
                                                    let mut s = 0i32;
                                                    let _ = probe_range.ShiftStart(ec, -1, &mut s, std::ptr::null());
                                                    if s != 0 && view.GetTextExt(ec, &probe_range, &mut rc, &mut f_clipped).is_ok() {
                                                        if rc.left != 0 || rc.top != 0 || rc.bottom != 0 {
                                                            crate::service::set_last_caret_pos(rc.right, rc.bottom + 4);
                                                            probed = true;
                                                        }
                                                    }
                                                }
                                            }
                                            if !probed && view.GetTextExt(ec, &caret_range, &mut rc, &mut f_clipped).is_ok() {
                                                if rc.left != 0 || rc.top != 0 || rc.right != 0 {
                                                    crate::service::set_last_caret_pos(rc.left, rc.bottom + 4);
                                                }
                                            }
                                        }

                                        let mut caret_sel = [TF_SELECTION {
                                            range: std::mem::ManuallyDrop::new(Some(caret_range)),
                                            style: TF_SELECTIONSTYLE {
                                                ase: TF_AE_NONE,
                                                fInterimChar: windows::Win32::Foundation::BOOL(0),
                                            },
                                        }];
                                        let _ = self.context.SetSelection(ec, &caret_sel);
                                        std::mem::ManuallyDrop::drop(&mut caret_sel[0].range);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            EditSessionAction::ProbeCaret => {
                // 純只讀探測光標坐標，零副作用，絕不在宿主環境創建空白 Composition
                let comp_opt = self.composition_holder.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let probed_range = if let Some(comp) = comp_opt.as_ref() {
                    unsafe { comp.GetRange().ok() }
                } else {
                    let mut selections = [TF_SELECTION::default(); 1];
                    let mut fetched = 0u32;
                    unsafe {
                        if self.context.GetSelection(ec, TF_DEFAULT_SELECTION, &mut selections, &mut fetched).is_ok() && fetched > 0 {
                            let r = (*selections[0].range).clone();
                            std::mem::ManuallyDrop::drop(&mut selections[0].range);
                            r
                        } else {
                            None
                        }
                    }
                };

                if let Some(range) = probed_range {
                    if let Ok(view) = unsafe { self.context.GetActiveView() } {
                        let mut rc = windows::Win32::Foundation::RECT::default();
                        let mut f_clipped = windows::Win32::Foundation::BOOL(0);
                        let mut probed = false;

                        // 1. 優先直接探測當前 Selection Range（微軟 TSF 標準：Collapsed Range 會直接返回實體 Caret 像素矩形！）
                        // 這能精確捕捉空行、換行、滑鼠隨處點擊的即時座標，絕不因向左移位而跳回上一行！
                        if unsafe { view.GetTextExt(ec, &range, &mut rc, &mut f_clipped) }.is_ok() {
                            if rc.left != 0 || rc.top != 0 || rc.bottom != 0 {
                                crate::logger::log(&format!("ProbeCaret direct range TextExt: ({}, {})", rc.left, rc.bottom + 4));
                                crate::service::set_last_caret_pos(rc.left, rc.bottom + 4);
                                probed = true;
                            }
                        }

                        // 2. 備援：若直接探測無果，嘗試向後延伸 1 字元
                        if !probed {
                            if let Ok(probe_range) = unsafe { range.Clone() } {
                                let mut s = 0i32;
                                let _ = unsafe { probe_range.ShiftEnd(ec, 1, &mut s, std::ptr::null()) };
                                if s > 0 && unsafe { view.GetTextExt(ec, &probe_range, &mut rc, &mut f_clipped) }.is_ok() {
                                    if rc.left != 0 || rc.top != 0 || rc.bottom != 0 {
                                        crate::logger::log(&format!("ProbeCaret ShiftEnd TextExt: ({}, {})", rc.left, rc.bottom + 4));
                                        crate::service::set_last_caret_pos(rc.left, rc.bottom + 4);
                                        probed = true;
                                    }
                                }
                            }
                        }

                        // 3. 備援：若仍無果，嘗試向前延伸 1 字元
                        if !probed {
                            if let Ok(probe_range) = unsafe { range.Clone() } {
                                let mut s = 0i32;
                                let _ = unsafe { probe_range.ShiftStart(ec, -1, &mut s, std::ptr::null()) };
                                if s != 0 && unsafe { view.GetTextExt(ec, &probe_range, &mut rc, &mut f_clipped) }.is_ok() {
                                    if rc.left != 0 || rc.top != 0 || rc.bottom != 0 {
                                        crate::logger::log(&format!("ProbeCaret ShiftStart TextExt: ({}, {})", rc.right, rc.bottom + 4));
                                        crate::service::set_last_caret_pos(rc.right, rc.bottom + 4);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            EditSessionAction::ProbeInputScope { is_password } => {
                // 透過 TSF GUID_PROP_INPUTSCOPE 讀取當前游標範圍之 InputScope（支援 Chrome、Edge、WPF、UWP 密碼框與 PIN 框）
                let mut selections = [TF_SELECTION::default(); 1];
                let mut fetched = 0u32;
                unsafe {
                    if self.context.GetSelection(ec, TF_DEFAULT_SELECTION, &mut selections, &mut fetched).is_ok() && fetched > 0 {
                        let range_opt = (*selections[0].range).clone();
                        std::mem::ManuallyDrop::drop(&mut selections[0].range);
                        if let Some(range) = range_opt {
                            if let Ok(prop) = self.context.GetProperty(&crate::guid::GUID_PROP_INPUTSCOPE) {
                                if let Ok(var) = prop.GetValue(ec, &range) {
                                    // VARIANT layout: offset 0 = vt (u16), offset 8 = punkVal (*mut c_void)
                                    let var_ptr = &var as *const windows_core::VARIANT as *const u8;
                                    let vt = *(var_ptr as *const u16);
                                    if vt == 13 {
                                        // VT_UNKNOWN = 13
                                        let punk_ptr = *(var_ptr.add(8) as *const *mut core::ffi::c_void);
                                        if !punk_ptr.is_null() {
                                            #[repr(C)]
                                            struct ITfInputScopeVtbl {
                                                query_interface: unsafe extern "system" fn(*mut core::ffi::c_void, *const GUID, *mut *mut core::ffi::c_void) -> HRESULT,
                                                add_ref: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32,
                                                release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32,
                                                get_input_scopes: unsafe extern "system" fn(*mut core::ffi::c_void, *mut *mut i32, *mut u32) -> HRESULT,
                                            }
                                            let unk_vtbl = *(punk_ptr as *const *const ITfInputScopeVtbl);
                                            let mut scope_iface: *mut core::ffi::c_void = std::ptr::null_mut();
                                            if ((*unk_vtbl).query_interface)(
                                                punk_ptr,
                                                &crate::guid::IID_ITF_INPUT_SCOPE,
                                                &mut scope_iface,
                                            )
                                            .is_ok()
                                                && !scope_iface.is_null()
                                            {
                                                let scope_vtbl = *(scope_iface as *const *const ITfInputScopeVtbl);
                                                let mut p_scopes: *mut i32 = std::ptr::null_mut();
                                                let mut count: u32 = 0;
                                                if ((*scope_vtbl).get_input_scopes)(scope_iface, &mut p_scopes, &mut count).is_ok()
                                                    && !p_scopes.is_null()
                                                {
                                                    let scopes = std::slice::from_raw_parts(p_scopes, count as usize);
                                                    // IS_PASSWORD = 32, IS_ALPHANUMERIC_PIN = 64, IS_NUMERIC_PIN = 65, IS_ALPHANUMERIC_PIN_SET = 66
                                                    if scopes.iter().any(|&s| matches!(s, 32 | 64 | 65 | 66)) {
                                                        is_password.store(true, std::sync::atomic::Ordering::Relaxed);
                                                    }
                                                    windows::Win32::System::Com::CoTaskMemFree(Some(p_scopes as *const core::ffi::c_void));
                                                }
                                                ((*scope_vtbl).release)(scope_iface);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            EditSessionAction::ProbeSurroundingPrefix { out_prefix } => {
                // 純只讀探測游標前文字（透過原始 ITfRangeVtbl::GetText 避免不同 windows-rs 版本簽名差異）
                let mut selections = [TF_SELECTION::default(); 1];
                let mut fetched = 0u32;
                unsafe {
                    if self
                        .context
                        .GetSelection(ec, TF_DEFAULT_SELECTION, &mut selections, &mut fetched)
                        .is_ok()
                        && fetched > 0
                    {
                        let range_opt = (*selections[0].range).clone();
                        std::mem::ManuallyDrop::drop(&mut selections[0].range);
                        if let Some(range) = range_opt {
                            if let Ok(probe_range) = range.Clone() {
                                if probe_range.Collapse(ec, TF_ANCHOR_START).is_ok() {
                                    let mut shifted = 0i32;
                                    let _ = probe_range.ShiftStart(
                                        ec,
                                        -96,
                                        &mut shifted,
                                        std::ptr::null(),
                                    );
                                    if shifted < 0 {
                                        #[repr(C)]
                                        struct ITfRangeGetTextVtbl {
                                            query_interface: unsafe extern "system" fn(
                                                *mut core::ffi::c_void,
                                                *const GUID,
                                                *mut *mut core::ffi::c_void,
                                            ) -> HRESULT,
                                            add_ref: unsafe extern "system" fn(
                                                *mut core::ffi::c_void,
                                            ) -> u32,
                                            release: unsafe extern "system" fn(
                                                *mut core::ffi::c_void,
                                            ) -> u32,
                                            get_text: unsafe extern "system" fn(
                                                *mut core::ffi::c_void,
                                                u32,
                                                u32,
                                                *mut u16,
                                                u32,
                                                *mut u32,
                                            ) -> HRESULT,
                                        }
                                        let range_raw =
                                            windows_core::Interface::as_raw(&probe_range)
                                                as *mut core::ffi::c_void;
                                        if !range_raw.is_null() {
                                            let vtbl =
                                                *(range_raw as *const *const ITfRangeGetTextVtbl);
                                            let mut buf = [0u16; 192];
                                            let mut fetched_chars = 0u32;
                                            let hr = ((*vtbl).get_text)(
                                                range_raw,
                                                ec,
                                                0,
                                                buf.as_mut_ptr(),
                                                buf.len() as u32,
                                                &mut fetched_chars,
                                            );
                                            if hr.is_ok() && fetched_chars > 0 {
                                                let take =
                                                    (fetched_chars as usize).min(buf.len());
                                                let text = String::from_utf16_lossy(&buf[..take]);
                                                if let Ok(mut slot) = out_prefix.lock() {
                                                    *slot = Some(text);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            EditSessionAction::EndComposition => {
                let comp_to_end = {
                    let mut comp_lock = self.composition_holder.lock().unwrap_or_else(|e| e.into_inner());
                    comp_lock.take()
                };
                if let Some(comp) = comp_to_end {
                    unsafe {
                        // 結束未完成組字時，必須先將組字區段文字清空，否則 TSF 會直接將未結算的殘留字上屏！
                        if let Ok(range) = comp.GetRange() {
                            let _ = range.SetText(ec, 0, &[]);
                        }
                        let _ = comp.EndComposition(ec);
                    }
                }
            }
        }
        Ok(())
    }
}
