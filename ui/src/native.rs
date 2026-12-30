use crate::Palette;
use eframe::egui::{Color32, Context};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    io,
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::mpsc,
    thread,
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    Graphics::Dwm::*,
    System::Threading::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_SHIFT};

pub fn window(cc: &eframe::CreationContext<'_>) -> isize {
    if let Ok(handle) = cc.window_handle()
        && let RawWindowHandle::Win32(raw) = handle.as_raw()
    {
        raw.hwnd.get()
    } else {
        0
    }
}

pub(super) fn titlebar(hwnd: isize, t: Palette) {
    if hwnd == 0 {
        return;
    }
    let colorref = |c: Color32| u32::from_le_bytes([c.r(), c.g(), c.b(), 0]);
    for (attr, color) in [
        (DWMWA_CAPTION_COLOR, t.base),
        (DWMWA_TEXT_COLOR, t.ink),
        (DWMWA_BORDER_COLOR, t.line),
    ] {
        let value = colorref(color);
        unsafe {
            DwmSetWindowAttribute(
                hwnd as _,
                attr as u32,
                (&raw const value).cast(),
                size_of_val(&value) as u32,
            );
        }
    }
}

pub fn activate(hwnd: isize) -> bool {
    let h = hwnd as *mut _;
    unsafe {
        if IsIconic(h) != 0 {
            ShowWindowAsync(h, SW_RESTORE);
        }
        SetForegroundWindow(h) != 0
    }
}

pub fn executable(pid: u32) -> Option<PathBuf> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&path[..len as usize])))
    }
}

pub fn reveal(path: &Path) -> io::Result<()> {
    if !path.exists() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let mut open = std::process::Command::new("explorer.exe");
    if !path.is_dir() {
        open.arg("/select,");
    }
    open.arg(path).spawn().map(|_| ())
}

pub struct Hotkey {
    id: u32,
    events: mpsc::Receiver<isize>,
}

impl Hotkey {
    pub fn register(ctx: &Context, hwnd: isize, modifiers: u32, key: u32) -> io::Result<Self> {
        let (startup, ready) = mpsc::sync_channel(1);
        let (send, events) = mpsc::sync_channel(4);
        let ctx = ctx.clone();
        thread::Builder::new()
            .name("Shortcut".into())
            .spawn(move || unsafe {
                if RegisterHotKey(null_mut(), 1, modifiers | MOD_NOREPEAT, key) == 0 {
                    let _ = startup.send(Err(io::Error::last_os_error()));
                    return;
                }
                let mut msg = MSG::default();
                PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                if startup.send(Ok(GetCurrentThreadId())).is_ok() {
                    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                        if msg.message == WM_HOTKEY && msg.wParam == 1 {
                            let _ = send.try_send(GetForegroundWindow() as isize);
                            activate(hwnd);
                            ctx.request_repaint();
                        }
                    }
                }
                UnregisterHotKey(null_mut(), 1);
            })?;
        let id = ready.recv().map_err(io::Error::other)??;
        Ok(Self { id, events })
    }

    pub fn take(&self) -> Option<isize> {
        self.events.try_iter().last()
    }
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        unsafe {
            PostThreadMessageW(self.id, WM_QUIT, 0, 0);
        }
    }
}

pub fn message(name: &str, text: &str) {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(text).as_ptr(),
            wide(name).as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}
