use std::{thread::sleep, time::Duration};
use tauri::{PhysicalPosition, WebviewWindow};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{DataExchange::GetClipboardSequenceNumber, Threading::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Default, Clone, Copy, PartialEq)]
pub struct Target {
    hwnd: isize,
    pid: u32,
}
impl Target {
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
    pub fn copy_selection(self) -> shinian::Result<()> {
        let pause = Duration::from_millis(15);
        let modifiers = [
            VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_INSERT, VK_C,
        ];
        let mut released = 0;
        for _ in 0..120 {
            sleep(pause);
            if self.hwnd == 0 || self != Self::current() {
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
                if self != Self::current() {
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
            if !hwnd.is_null() {
                GetWindowThreadProcessId(hwnd, &mut pid);
            }
            Self {
                hwnd: hwnd as _,
                pid,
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
