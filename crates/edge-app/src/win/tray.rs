//! The icon next to the clock and its menu.

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::theme;

pub const MENU_PAUSE: usize = 1;
pub const MENU_SETTINGS: usize = 2;
pub const MENU_QUIT: usize = 3;

// Resource numbers in app.rc.
pub const APP_ICON: u16 = 1;
const ON_DARK: u16 = 2;
const ON_LIGHT: u16 = 3;
const PAUSED_DARK: u16 = 4;
const PAUSED_LIGHT: u16 = 5;

/// An icon from this exe at the given size in pixels. Shared, so it needs no clean-up.
pub fn icon(id: u16, size: i32) -> Result<HICON> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let name = PCWSTR(id as usize as *const u16);
        let handle = LoadImageW(Some(instance.into()), name, IMAGE_ICON, size, size, LR_SHARED)?;
        Ok(HICON(handle.0))
    }
}

pub struct Tray {
    data: NOTIFYICONDATAW,
}

impl Tray {
    pub fn new(hwnd: HWND, message: u32) -> Self {
        let data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: message,
            ..Default::default()
        };
        Self { data }
    }

    /// Also called again when Explorer restarts, which clears every tray icon.
    pub fn add(&mut self, paused: bool) -> Result<()> {
        self.fill(paused);
        unsafe { Shell_NotifyIconW(NIM_ADD, &self.data).ok() }
    }

    pub fn update(&mut self, paused: bool) {
        self.fill(paused);
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &self.data) };
    }

    pub fn remove(&self) {
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &self.data) };
    }

    fn fill(&mut self, paused: bool) {
        let id = match (paused, theme::dark_taskbar()) {
            (false, true) => ON_DARK,
            (false, false) => ON_LIGHT,
            (true, true) => PAUSED_DARK,
            (true, false) => PAUSED_LIGHT,
        };
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) };
        self.data.hIcon = icon(id, size).or_else(|_| unsafe { LoadIconW(None, IDI_APPLICATION) }).unwrap_or_default();
        let tip = if paused { "Edge Slider: paused" } else { "Edge Slider: on" };
        self.data.szTip = [0; 128];
        for (to, from) in self.data.szTip.iter_mut().zip(tip.encode_utf16()) {
            *to = from;
        }
    }
}

pub fn show_menu(hwnd: HWND, paused: bool) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let pause = if paused { w!("Resume") } else { w!("Pause") };
        let _ = AppendMenuW(menu, MF_STRING, MENU_PAUSE, pause);
        let _ = AppendMenuW(menu, MF_STRING, MENU_SETTINGS, w!("Settings"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("Quit"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // Required so the menu closes when the user clicks elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
    }
}
