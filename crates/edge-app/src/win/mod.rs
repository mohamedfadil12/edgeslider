//! Tray app: a hidden window receives touchpad Raw Input and tray-icon messages.

mod brightness;
mod input;
mod volume;

use std::cell::RefCell;

use edge_core::{Changed, Config, Controller, EdgeSlider};
use windows::core::{w, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use brightness::Brightness;
use volume::Volume;

const WM_TRAY: u32 = WM_APP + 1;
const MENU_PAUSE: usize = 1;
const MENU_QUIT: usize = 2;

struct App {
    controller: Controller<Brightness, Volume>,
    paused: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub fn run() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };

    let brightness = Brightness::new().map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e))?;
    let controller = Controller::new(EdgeSlider::new(Config::default()), brightness, Volume);
    APP.with(|a| *a.borrow_mut() = Some(App { controller, paused: false }));

    let hwnd = create_window()?;
    input::register(hwnd)?;
    let tray = tray_icon(hwnd)?;
    unsafe { Shell_NotifyIconW(NIM_ADD, &tray).ok()? };

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = Shell_NotifyIconW(NIM_DELETE, &tray);
    }
    Ok(())
}

fn create_window() -> Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("EdgeSliderWindow"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        // Never shown; a real (not message-only) window so the tray menu can take focus.
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("EdgeSliderWindow"),
            w!("Edge Slider"),
            WS_OVERLAPPED,
            0, 0, 0, 0,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
}

fn tray_icon(hwnd: HWND) -> Result<NOTIFYICONDATAW> {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: unsafe { LoadIconW(None, IDI_APPLICATION)? },
        ..Default::default()
    };
    set_tip(&mut nid, "Edge Slider: left edge brightness, right edge volume");
    Ok(nid)
}

fn set_tip(nid: &mut NOTIFYICONDATAW, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().take(nid.szTip.len() - 1).collect();
    nid.szTip[..wide.len()].copy_from_slice(&wide);
    nid.szTip[wide.len()] = 0;
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_INPUT => {
            if let Some(frame) = input::read(lparam) {
                APP.with(|a| {
                    if let Some(app) = a.borrow_mut().as_mut().filter(|app| !app.paused) {
                        match app.controller.feed(&frame) {
                            Ok(Some(Changed::Brightness(p))) => log(&format!("brightness {p}%")),
                            Ok(Some(Changed::Volume(p))) => log(&format!("volume {p}%")),
                            Ok(None) => {}
                            Err(e) => log(&e),
                        }
                    }
                });
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_TRAY => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                show_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wparam.0 & 0xFFFF {
                MENU_PAUSE => APP.with(|a| {
                    if let Some(app) = a.borrow_mut().as_mut() {
                        app.paused = !app.paused;
                    }
                }),
                MENU_QUIT => unsafe { let _ = DestroyWindow(hwnd); },
                _ => {}
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn show_menu(hwnd: HWND) {
    let paused = APP.with(|a| a.borrow().as_ref().is_some_and(|app| app.paused));
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let pause_flags = if paused { MF_STRING | MF_CHECKED } else { MF_STRING };
        let _ = AppendMenuW(menu, pause_flags, MENU_PAUSE, w!("Pause"));
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("Quit"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // Required so the menu closes when the user clicks elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
    }
}

fn log(text: &str) {
    // Debug builds have a console; release builds drop this.
    if cfg!(debug_assertions) {
        eprintln!("{text}");
    }
}
