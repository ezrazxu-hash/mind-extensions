use std::{thread::sleep, time::Duration};
use tauri::{PhysicalPosition, WebviewWindow};
use windows::{
    core::BSTR,
    Win32::{
        Foundation::{HWND as WinHwnd, POINT as WinPoint, RECT as WinRect},
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
                COINIT_MULTITHREADED,
            },
            Variant::VARIANT,
        },
        UI::Accessibility::{
            CUIAutomation, IUIAutomation, IUIAutomationCondition, IUIAutomationElement,
            IUIAutomationInvokePattern, IUIAutomationTextPattern, IUIAutomationTextPattern2,
            IUIAutomationTreeWalker, IUIAutomationValuePattern, PropertyConditionFlags_IgnoreCase,
            TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_ComboBoxControlTypeId,
            UIA_ControlTypePropertyId, UIA_DocumentControlTypeId,
            UIA_EditControlTypeId, UIA_HyperlinkControlTypeId,
            UIA_InvokePatternId, UIA_MenuItemControlTypeId, UIA_NamePropertyId,
            UIA_TextPattern2Id, UIA_TextPatternId, UIA_ValuePatternId,
        },
    },
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, POINT, RECT},
    System::{DataExchange::GetClipboardSequenceNumber, Threading::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[link(name = "oleaut32")]
extern "system" {
    fn SafeArrayDestroy(psa: *const std::ffi::c_void) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        hwnd: isize,
        lp_operation: *const u16,
        lp_file: *const u16,
        lp_parameters: *const u16,
        lp_directory: *const u16,
        n_show_cmd: i32,
    ) -> isize;
}

pub fn open_url(url: &str) -> Result<(), &'static str> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return Err("INVALID");
    }
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:"))
    {
        return Err("INVALID");
    }
    let op: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = trimmed.encode_utf16().chain(std::iter::once(0)).collect();
    let res = unsafe {
        ShellExecuteW(
            0,
            op.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if res <= 32 {
        return Err("OPEN_URL_FAILED");
    }
    Ok(())
}

#[derive(Default, Clone, Copy, PartialEq)]
pub struct Target {
    hwnd: isize,
    pid: u32,
    has_caret: bool,
    cursor: Option<(i32, i32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppKind {
    PdfGear,
    TerminalOrIde,
    Browser,
    OtherGui,
}

fn cursor_pos() -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    (unsafe { GetCursorPos(&mut pt) } != 0).then_some((pt.x, pt.y))
}

fn window_class_lower(hwnd: isize) -> Option<String> {
    if hwnd == 0 {
        return None;
    }
    let mut class = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd as _, class.as_mut_ptr(), class.len() as i32) };
    (len > 0).then(|| String::from_utf16_lossy(&class[..len as usize]).to_ascii_lowercase())
}

fn process_stem(pid: u32) -> Option<String> {
    unsafe {
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        Some(std::path::Path::new(&path).file_stem()?.to_str()?.to_owned())
    }
}

fn classify_app(class_lower: Option<&str>, focus_class_lower: Option<&str>, stem_lower: Option<&str>) -> AppKind {
    if class_lower.is_some_and(|c| c.starts_with("hwndwrapper[pdfgear.exe;"))
        || stem_lower == Some("pdfgear")
    {
        return AppKind::PdfGear;
    }
    let is_term_class = |c: &str| {
        c == "consolewindowclass"
            || c == "cascadia_hosting_window_class"
            || c == "mintty"
            || c == "putty"
            || c == "virtualconsoleclass"
            || c.contains("wezterm")
            || c.contains("alacritty")
            || c.contains("xterm")
    };
    if class_lower.is_some_and(is_term_class) || focus_class_lower.is_some_and(is_term_class) {
        return AppKind::TerminalOrIde;
    }
    if let Some(s) = stem_lower {
        if matches!(
            s,
            "cmd"
                | "powershell"
                | "pwsh"
                | "conhost"
                | "openconsole"
                | "windowsterminal"
                | "wt"
                | "mintty"
                | "wezterm-gui"
                | "wezterm"
                | "alacritty"
                | "kitty"
                | "kitty_portable"
                | "tabby"
                | "hyper"
                | "warp"
                | "rio"
                | "ghostty"
                | "putty"
                | "xshell"
                | "xterminal"
                | "windterm"
                | "mobaxterm"
                | "securecrt"
                | "finalshell"
                | "electerm"
                | "termius"
                | "royalts"
                | "mremoteng"
                | "cmder"
                | "conemu"
                | "conemu64"
                | "code"
                | "code - insiders"
                | "vscodium"
                | "cursor"
                | "windsurf"
                | "antigravity"
                | "trae"
                | "zed"
                | "positron"
                | "lapce"
                | "fleet"
                | "devenv"
                | "idea64"
                | "idea"
                | "pycharm64"
                | "pycharm"
                | "webstorm64"
                | "webstorm"
                | "goland64"
                | "clion64"
                | "rustrover64"
                | "rider64"
                | "phpstorm64"
                | "rubymine64"
                | "datagrip64"
                | "studio64"
                | "sublime_text"
                | "nvim-qt"
                | "neovide"
                | "gvim"
                | "emacs"
        ) {
            return AppKind::TerminalOrIde;
        }
        if matches!(
            s,
            "chrome"
                | "msedge"
                | "firefox"
                | "brave"
                | "vivaldi"
                | "opera"
                | "arc"
                | "zen"
                | "waterfox"
                | "floorp"
                | "librewolf"
                | "thorium"
                | "chromium"
                | "centbrowser"
                | "360chrome"
                | "360se"
                | "qqbrowser"
                | "sogouexplorer"
                | "quark"
                | "ucbrowser"
                | "maxthon"
                | "theworld"
                | "twinkstar"
                | "liebao"
                | "wechatappex"
                | "msedgewebview2"
                | "webviewhost"
                | "feishu"
                | "lark"
                | "dingtalk"
                | "notion"
                | "yuque"
        ) {
            return AppKind::Browser;
        }
    }
    if class_lower.is_some_and(|c| c.starts_with("chrome_widgetwin_") || c == "mozillawindowclass")
    {
        return AppKind::Browser;
    }
    AppKind::OtherGui
}

fn send_ctrl_combo(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> bool {
    let key = |vk, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let keys = [
        key(VK_CONTROL, 0),
        key(vk, flags),
        key(vk, flags | KEYEVENTF_KEYUP),
        key(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    unsafe { SendInput(4, keys.as_ptr(), size_of::<INPUT>() as i32) == 4 }
}

fn gui_thread_info(hwnd: HWND) -> Option<(u32, GUITHREADINFO)> {
    if hwnd.is_null() {
        return None;
    }
    let mut pid = 0;
    let tid = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if tid == 0 {
        return None;
    }
    let mut gui = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    (unsafe { GetGUIThreadInfo(tid, &mut gui) } != 0).then_some((pid, gui))
}

impl Target {
    fn is_text_class(hwnd: isize) -> bool {
        let Some(name) = window_class_lower(hwnd) else {
            return false;
        };
        name == "edit"
            || name.contains("richedit")
            || name.contains("scintilla")
            || name == "consolewindowclass"
            || name == "cascadia_hosting_window_class"
    }
    pub fn can_paste(self) -> bool {
        self.has_caret && self.hwnd != 0 && self.pid != std::process::id()
    }
    pub fn detect_caret(&mut self) {
        if self.hwnd == 0 || self.pid == std::process::id() {
            self.has_caret = false;
            return;
        }
        if self.has_caret {
            return;
        }
        self.has_caret = uia_has_editable_focus();
    }
    pub fn paste(self) -> bool {
        if !self.can_paste() {
            return false;
        }
        let pause = Duration::from_millis(15);
        // Wait for focus to return to the target window.
        let mut focused = false;
        for i in 0..30 {
            if unsafe { GetForegroundWindow() } as isize == self.hwnd {
                focused = true;
                break;
            }
            if i == 0 || i == 10 {
                self.restore();
            }
            sleep(pause);
        }
        if !focused {
            return false;
        }
        // Wait for shortcut / Enter keys to be released before sending Ctrl+V.
        let modifiers = [
            VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_RETURN, VK_V,
        ];
        let mut released = 0;
        for _ in 0..40 {
            if unsafe { GetForegroundWindow() } as isize != self.hwnd {
                return false;
            }
            if modifiers
                .iter()
                .any(|&key| unsafe { GetAsyncKeyState(key.into()) < 0 })
            {
                released = 0;
                sleep(pause);
                continue;
            }
            released += 1;
            if released >= 2 {
                break;
            }
            sleep(pause);
        }
        // Give Electron/Chromium/modern apps a brief moment to settle internal input focus.
        sleep(Duration::from_millis(60));
        if unsafe { GetForegroundWindow() } as isize != self.hwnd {
            return false;
        }
        send_ctrl_combo(VK_V, 0)
    }
    fn kind(self) -> AppKind {
        let class_lower = window_class_lower(self.hwnd);
        let focus_class_lower = gui_thread_info(self.hwnd as _)
            .and_then(|(_, gui)| window_class_lower(gui.hwndFocus as isize));
        let stem_lower = process_stem(self.pid).map(|s| s.to_ascii_lowercase());
        classify_app(
            class_lower.as_deref(),
            focus_class_lower.as_deref(),
            stem_lower.as_deref(),
        )
    }
    fn same_window(self, other: Self) -> bool {
        self.hwnd != 0 && self.hwnd == other.hwnd && self.pid == other.pid
    }
    fn wait_clipboard_change(self, seq: u32, ticks: usize, pause: Duration) -> Result<bool, &'static str> {
        for _ in 0..ticks {
            sleep(pause);
            if !self.same_window(Self::current()) {
                return Err("窗口已切换，未保存");
            }
            let current = unsafe { GetClipboardSequenceNumber() };
            if current != 0 && current != seq {
                // Allow multi-format clipboard writers to finish CloseClipboard.
                sleep(Duration::from_millis(12));
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn try_ctrl_key(
        self,
        vk: VIRTUAL_KEY,
        flags: KEYBD_EVENT_FLAGS,
        ticks: usize,
        pause: Duration,
    ) -> Result<bool, &'static str> {
        let seq = unsafe { GetClipboardSequenceNumber() };
        if !send_ctrl_combo(vk, flags) {
            return Err("未保存：无法复制选区，请手动复制");
        }
        self.wait_clipboard_change(seq, ticks, pause)
    }
    fn try_page_copy_button(self, pause: Duration) -> Result<bool, &'static str> {
        let Some(seq) = page_copy::invoke(self) else { return Ok(false) };
        self.wait_clipboard_change(seq, 26, pause)
    }
    pub fn copy_selection(self) -> shinian::Result<()> {
        let pause = Duration::from_millis(15);
        let kind = self.kind();
        if kind == AppKind::Browser {
            uia_warm_web_target(self.hwnd, self.cursor.or_else(cursor_pos));
        }
        let modifiers = [
            VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_INSERT, VK_C,
        ];
        let mut released = 0;
        for _ in 0..120 {
            sleep(pause);
            if !self.same_window(Self::current()) {
                return Err("窗口已切换，未保存");
            }
            if modifiers
                .iter()
                .any(|&key| unsafe { GetAsyncKeyState(key.into()) < 0 })
            {
                released = 0;
                continue;
            }
            // Give the foreground application time to process the shortcut's key-up.
            released += 1;
            if released < 3 {
                continue;
            }
            match kind {
                AppKind::PdfGear => {
                    if self.try_ctrl_key(VK_C, 0, 80, pause)? {
                        return Ok(());
                    }
                }
                AppKind::TerminalOrIde => {
                    // Keep Ctrl+Insert only so we never send SIGINT (^C) to terminals.
                    if self.try_ctrl_key(VK_INSERT, KEYEVENTF_EXTENDEDKEY, 80, pause)? {
                        return Ok(());
                    }
                }
                AppKind::OtherGui => {
                    if self.try_ctrl_key(VK_INSERT, KEYEVENTF_EXTENDEDKEY, 16, pause)? {
                        return Ok(());
                    }
                    if self.try_ctrl_key(VK_C, 0, 50, pause)? {
                        return Ok(());
                    }
                }
                AppKind::Browser => {
                    if self.try_ctrl_key(VK_INSERT, KEYEVENTF_EXTENDEDKEY, 10, pause)? {
                        return Ok(());
                    }
                    if self.try_ctrl_key(VK_C, 0, 16, pause)? {
                        return Ok(());
                    }
                    if self.try_page_copy_button(pause)? {
                        return Ok(());
                    }
                }
            }
            return Err("未保存：未复制到选区，请检查选择");
        }
        Err("未保存：请松开快捷键后重试")
    }
    pub fn current() -> Self {
        let hwnd = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        let mut has_caret = false;
        if let Some((p, gui)) = gui_thread_info(hwnd) {
            pid = p;
            let caret_rect =
                gui.rcCaret.right > gui.rcCaret.left || gui.rcCaret.bottom > gui.rcCaret.top;
            has_caret = !gui.hwndCaret.is_null()
                || (gui.flags & GUI_CARETBLINKING) != 0
                || caret_rect
                || Self::is_text_class(gui.hwndFocus as isize);
        } else if !hwnd.is_null() {
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        }
        if !hwnd.is_null() && !has_caret {
            has_caret = Self::is_text_class(hwnd as isize);
        }
        Self {
            hwnd: hwnd as _,
            pid,
            has_caret,
            cursor: cursor_pos(),
        }
    }
    pub fn name(self) -> Option<String> {
        let name = process_stem(self.pid)?;
        Some(
            match name.as_str() {
                "Code" => "VS Code",
                "chrome" => "Chrome",
                "msedge" => "Edge",
                "explorer" => return None,
                other => other,
            }
            .to_owned(),
        )
    }
    pub fn restore(self) {
        unsafe {
            let mut pid = 0;
            if self.hwnd != 0
                && GetWindowThreadProcessId(self.hwnd as _, &mut pid) != 0
                && pid == self.pid
            {
                SetForegroundWindow(self.hwnd as _);
            }
        }
    }
}

mod page_copy;

struct ComApartment(bool);
impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.0 { unsafe { CoUninitialize() }; }
    }
}

fn with_uia<T>(f: impl FnOnce(&IUIAutomation) -> windows::core::Result<T>) -> Option<T> {
    unsafe {
        let _apartment = ComApartment(CoInitializeEx(None, COINIT_MULTITHREADED).is_ok());
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        f(&uia).ok()
    }
}

fn with_focused_uia<T>(f: impl FnOnce(IUIAutomationElement) -> windows::core::Result<T>) -> Option<T> {
    with_uia(|uia| unsafe { f(uia.GetFocusedElement()?) })
}

fn uia_warm_web_target(hwnd: isize, cursor: Option<(i32, i32)>) {
    let _ = with_uia(|uia| unsafe {
        if let Some((x, y)) = cursor {
            let hwnd_at = WindowFromPoint(POINT { x, y });
            if !hwnd_at.is_null() && GetAncestor(hwnd_at, GA_ROOT) as isize == hwnd {
                let _ = uia.ElementFromPoint(WinPoint { x, y });
            }
        }
        let _ = uia.GetFocusedElement();
        Ok(())
    });
}

fn uia_has_editable_focus() -> bool {
    with_focused_uia(|elem| unsafe {
        if !elem.CurrentIsEnabled()?.as_bool() {
            return Ok(false);
        }
        let vp_readonly = elem
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .ok()
            .and_then(|vp| vp.CurrentIsReadOnly().ok())
            .map(|b| b.as_bool());
        if vp_readonly == Some(true) {
            return Ok(false);
        }
        if let Ok(tp2) = elem.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id) {
            let mut active = Default::default();
            if tp2.GetCaretRange(&mut active).is_ok() && active.as_bool() {
                return Ok(true);
            }
        }
        let ct = elem.CurrentControlType()?;
        Ok(ct == UIA_EditControlTypeId
            || (vp_readonly == Some(false)
                && (ct == UIA_DocumentControlTypeId || ct == UIA_ComboBoxControlTypeId)))
    })
    .unwrap_or(false)
}
fn uia_selection_anchor() -> Option<(i32, i32)> {
    with_focused_uia(|elem| unsafe {
        let tp = elem.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)?;
        let ranges = tp.GetSelection()?;
        let len = ranges.Length()?;
        if len <= 0 {
            return Ok(None);
        }
        let range = ranges.GetElement(len - 1)?;
        let sa = range.GetBoundingRectangles()?;
        if sa.is_null() {
            return Ok(None);
        }
        let count = (*sa).rgsabound[0].cElements as usize;
        let mut anchor = None;
        if count >= 4 && !(*sa).pvData.is_null() {
            let vals = std::slice::from_raw_parts((*sa).pvData as *const f64, count);
            // Take the last non-empty bounding rect [left, top, width, height]
            let mut i = (count / 4) * 4;
            while i >= 4 {
                i -= 4;
                let (l, t, w, h) = (vals[i], vals[i + 1], vals[i + 2], vals[i + 3]);
                if w > 0.5 && h > 0.5 && l.is_finite() && t.is_finite() {
                    anchor = Some(((l + w).round() as i32 + 10, t.round() as i32 - 10));
                    break;
                }
            }
        }
        SafeArrayDestroy(sa as *const std::ffi::c_void);
        Ok(anchor)
    })
    .flatten()
}

fn caret_anchor() -> Option<(i32, i32)> {
    let (_, gui) = gui_thread_info(unsafe { GetForegroundWindow() })?;
    if gui.hwndCaret.is_null()
        || (gui.rcCaret.right <= gui.rcCaret.left && gui.rcCaret.bottom <= gui.rcCaret.top)
    {
        return None;
    }
    let mut win_rect = RECT::default();
    (unsafe { GetWindowRect(gui.hwndCaret, &mut win_rect) } != 0).then_some((
        win_rect.left + gui.rcCaret.right + 10,
        win_rect.top + gui.rcCaret.top - 10,
    ))
}

pub fn flash_anchor(use_selection: bool) -> Option<(i32, i32)> {
    if use_selection {
        if let Some(pt) = uia_selection_anchor() {
            return Some(pt);
        }
        if let Some(pt) = caret_anchor() {
            return Some(pt);
        }
    }
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt) != 0 {
            return Some((pt.x + 14, pt.y - 26));
        }
    }
    None
}

pub fn position_near_point(w: &WebviewWindow, anchor: Option<(i32, i32)>) -> tauri::Result<()> {
    let Some((ax, ay)) = anchor else {
        return position(w, true);
    };
    if let Some(m) = w.monitor_from_point(ax as f64, ay as f64)? {
        let area = m.work_area();
        let size = w.outer_size()?;
        let min_x = area.position.x + 8;
        let min_y = area.position.y + 8;
        let max_x = (area.position.x + area.size.width as i32 - size.width as i32 - 8).max(min_x);
        let max_y = (area.position.y + area.size.height as i32 - size.height as i32 - 8).max(min_y);
        let x = ax.clamp(min_x, max_x);
        let y = ay.clamp(min_y, max_y);
        w.set_position(PhysicalPosition::new(x, y))?;
    } else {
        position(w, true)?;
    }
    Ok(())
}

pub fn position(w: &WebviewWindow, bottom: bool) -> tauri::Result<()> {
    let mut rect = Default::default();
    unsafe {
        GetWindowRect(GetForegroundWindow(), &mut rect);
    }
    if let Some(m) = w.monitor_from_point(
        ((rect.left + rect.right) / 2) as _,
        ((rect.top + rect.bottom) / 2) as _,
    )? {
        let area = m.work_area();
        let size = w.outer_size()?;
        let x = (area.size.width as i32 - size.width as i32) / 2;
        let dy = area.size.height as i32 - size.height as i32;
        let y = if bottom { dy - 65 } else { dy / 2 };
        w.set_position(PhysicalPosition::new(
            area.position.x + x,
            area.position.y + y,
        ))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::page_copy::{is_copy_action_label,is_selection_toolbar_sibling_label};

    #[test]
    fn classify_app_separates_terminals_ides_browsers_and_pdfgear() {
        assert_eq!(
            classify_app(Some("hwndwrapper[pdfgear.exe;;123]"), None, Some("pdfgear")),
            AppKind::PdfGear
        );
        assert_eq!(
            classify_app(Some("chrome_widgetwin_1"), None, Some("chrome")),
            AppKind::Browser
        );
        assert_eq!(
            classify_app(Some("chrome_widgetwin_1"), None, Some("msedge")),
            AppKind::Browser
        );
        // Electron IDEs also use Chrome_WidgetWin_1 but embed terminals, so they must stay TerminalOrIde.
        assert_eq!(
            classify_app(Some("chrome_widgetwin_1"), None, Some("code")),
            AppKind::TerminalOrIde
        );
        assert_eq!(
            classify_app(Some("chrome_widgetwin_1"), None, Some("cursor")),
            AppKind::TerminalOrIde
        );
        assert_eq!(
            classify_app(Some("cascadia_hosting_window_class"), None, Some("windowsterminal")),
            AppKind::TerminalOrIde
        );
        assert_eq!(
            classify_app(Some("consolewindowclass"), None, Some("powershell")),
            AppKind::TerminalOrIde
        );
        assert_eq!(
            classify_app(Some("opusapp"), None, Some("winword")),
            AppKind::OtherGui
        );
    }

    #[test]
    fn copy_action_labels_match_selection_copy_and_reject_code_or_link_copy() {
        for ok in ["复制", "  复制  ", "复制文本", "复制(C)", "复制（Ctrl+C）", "Copy", "Copy text"] {
            assert!(is_copy_action_label(ok), "expected copy label: {ok}");
        }
        for bad in [
            "",
            "复制全文",
            "复制代码",
            "复制链接",
            "复制网址",
            "复制地址",
            "复制书名",
            "Copy code",
            "Copy link",
            "Copy URL",
            "目录",
        ] {
            assert!(!is_copy_action_label(bad), "expected non-selection copy label: {bad}");
        }
    }

    #[test]
    fn selection_toolbar_siblings_recognize_weread_and_reject_chat_actions() {
        for ok in ["马克笔", "波浪线", "写想法", "AI 问书", "Ai 问书", "删除划线", "高亮", "批注", "Highlight"] {
            assert!(
                is_selection_toolbar_sibling_label(ok),
                "expected selection toolbar sibling: {ok}"
            );
        }
        for bad in ["复制", "朗读", "重新生成", "分享", "查询", "搜索", "好回复"] {
            assert!(
                !is_selection_toolbar_sibling_label(bad),
                "expected non-annotation sibling: {bad}"
            );
        }
    }
}
