use std::{thread::sleep, time::Duration};
use tauri::{PhysicalPosition, WebviewWindow};
use windows::Win32::{
    System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED},
    UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationTextPattern2, IUIAutomationValuePattern,
        UIA_ComboBoxControlTypeId, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
        UIA_TextPattern2Id, UIA_ValuePatternId,
    },
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{DataExchange::GetClipboardSequenceNumber, Threading::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Default, Clone, Copy, PartialEq)]
pub struct Target {
    hwnd: isize,
    pid: u32,
    has_caret: bool,
}
impl Target {
    fn is_text_class(hwnd: isize) -> bool {
        if hwnd == 0 {
            return false;
        }
        let mut class = [0u16; 256];
        let len = unsafe { GetClassNameW(hwnd as _, class.as_mut_ptr(), class.len() as i32) };
        if len <= 0 {
            return false;
        }
        let name = String::from_utf16_lossy(&class[..len as usize]).to_ascii_lowercase();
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
            key(VK_V, 0),
            key(VK_V, KEYEVENTF_KEYUP),
            key(VK_CONTROL, KEYEVENTF_KEYUP),
        ];
        unsafe { SendInput(4, keys.as_ptr(), size_of::<INPUT>() as i32) == 4 }
    }
    // PDFgear uses Ctrl+C. Keep Ctrl+Insert elsewhere to avoid interrupting terminals.
    fn copy_key(self) -> (VIRTUAL_KEY, KEYBD_EVENT_FLAGS) {
        let mut class = [0; 256];
        let len = unsafe { GetClassNameW(self.hwnd as _, class.as_mut_ptr(), class.len() as i32) };
        let name = String::from_utf16_lossy(&class[..len as usize]);
        if name
            .to_ascii_lowercase()
            .starts_with("hwndwrapper[pdfgear.exe;")
        {
            (VK_C, 0)
        } else {
            (VK_INSERT, KEYEVENTF_EXTENDEDKEY)
        }
    }
    fn same_window(self, other: Self) -> bool {
        self.hwnd != 0 && self.hwnd == other.hwnd && self.pid == other.pid
    }
    pub fn copy_selection(self) -> shinian::Result<()> {
        let pause = Duration::from_millis(15);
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
            let (vk, flags) = self.copy_key();
            let keys = [
                key(VK_CONTROL, 0),
                key(vk, flags),
                key(vk, flags | KEYEVENTF_KEYUP),
                key(VK_CONTROL, KEYEVENTF_KEYUP),
            ];
            let seq = unsafe { GetClipboardSequenceNumber() };
            if unsafe { SendInput(4, keys.as_ptr(), size_of::<INPUT>() as i32) } != 4 {
                return Err("未保存：无法复制选区，请手动复制");
            }
            for _ in 0..80 {
                sleep(pause);
                if !self.same_window(Self::current()) {
                    return Err("窗口已切换，未保存");
                }
                let current = unsafe { GetClipboardSequenceNumber() };
                if current != 0 && current != seq {
                    return Ok(());
                }
            }
            return Err("未保存：未复制到选区，请检查选择");
        }
        Err("未保存：请松开快捷键后重试")
    }
    pub fn current() -> Self {
        unsafe {
            let hwnd = GetForegroundWindow();
            let mut pid = 0;
            let mut has_caret = false;
            if !hwnd.is_null() {
                let tid = GetWindowThreadProcessId(hwnd, &mut pid);
                let mut gui = GUITHREADINFO {
                    cbSize: size_of::<GUITHREADINFO>() as u32,
                    ..Default::default()
                };
                if tid != 0 && GetGUIThreadInfo(tid, &mut gui) != 0 {
                    let caret_rect = gui.rcCaret.right > gui.rcCaret.left
                        || gui.rcCaret.bottom > gui.rcCaret.top;
                    has_caret = !gui.hwndCaret.is_null()
                        || (gui.flags & GUI_CARETBLINKING) != 0
                        || caret_rect
                        || Self::is_text_class(gui.hwndFocus as isize);
                }
                if !has_caret {
                    has_caret = Self::is_text_class(hwnd as isize);
                }
            }
            Self {
                hwnd: hwnd as _,
                pid,
                has_caret,
            }
        }
    }
    pub fn name(self) -> Option<String> {
        unsafe {
            if self.pid == std::process::id() {
                return None;
            }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, self.pid);
            if process.is_null() {
                return None;
            }
            let mut buf = [0; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(process);
            if ok == 0 {
                return None;
            }
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            let name = std::path::Path::new(&path).file_stem()?.to_str()?;
            Some(
                match name {
                    "Code" => "VS Code",
                    "chrome" => "Chrome",
                    "msedge" => "Edge",
                    "explorer" => return None,
                    _ => name,
                }
                .to_owned(),
            )
        }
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
fn uia_has_editable_focus() -> bool {
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let should_uninit = init.is_ok();
        let result = (|| -> windows::core::Result<bool> {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let elem = uia.GetFocusedElement()?;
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
            if let Ok(tp2) = elem.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
            {
                let mut active = Default::default();
                if tp2.GetCaretRange(&mut active).is_ok() && active.as_bool() {
                    return Ok(true);
                }
            }
            let ct = elem.CurrentControlType()?;
            if ct == UIA_EditControlTypeId {
                return Ok(true);
            }
            if vp_readonly == Some(false)
                && (ct == UIA_DocumentControlTypeId || ct == UIA_ComboBoxControlTypeId)
            {
                return Ok(true);
            }
            Ok(false)
        })()
        .unwrap_or(false);
        if should_uninit {
            CoUninitialize();
        }
        result
    }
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
