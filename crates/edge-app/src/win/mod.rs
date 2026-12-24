//! Tray app: a hidden window receives touchpad Raw Input and tray-icon messages.

mod brightness;
mod input;
mod osd;
mod volume;

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use edge_core::{Changed, Config, Controller, EdgeSlider, Settling};
use windows::core::{w, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use brightness::Brightness;
use osd::{Flyout, Osd};
use volume::Volume;

const WM_TRAY: u32 = WM_APP + 1;
const MENU_PAUSE: usize = 1;
const MENU_QUIT: usize = 2;

struct App {
    controller: Controller<Settling<Brightness>, Volume>,
    osd: Osd,
    paused: bool,
}

/// Hold the cursor only while touch reports keep coming, so a lost "lifted"
/// report can never leave the cursor frozen.
const CLAIM_TIMEOUT: Duration = Duration::from_millis(250);

/// How long Windows may keep reporting an older brightness after quick changes.
const BRIGHTNESS_SETTLE: Duration = Duration::from_millis(1500);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static LAST_FRAME: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub fn run() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };

    let brightness = Brightness::new().map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e))?;
    let brightness = Settling::new(brightness, BRIGHTNESS_SETTLE);
    let controller = Controller::new(EdgeSlider::new(Config::default()), brightness, Volume);
    APP.with(|a| *a.borrow_mut() = Some(App { controller, osd: Osd::new(), paused: false }));

    let hwnd = create_window()?;
    input::register(hwnd)?;
    // Low-level hooks are called on this thread through its message loop.
    let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0)? };
    let tray = tray_icon(hwnd)?;
    unsafe { Shell_NotifyIconW(NIM_ADD, &tray).ok()? };

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = Shell_NotifyIconW(NIM_DELETE, &tray);
        let _ = UnhookWindowsHookEx(hook);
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
                LAST_FRAME.set(Some(Instant::now()));
                APP.with(|a| {
                    if let Some(app) = a.borrow_mut().as_mut().filter(|app| !app.paused) {
                        match app.controller.feed(&frame) {
                            Ok(Some(Changed::Brightness(p))) => {
                                app.osd.show(Flyout::Brightness);
                                log(&format!("brightness {p}%"));
                            }
                            Ok(Some(Changed::Volume(p))) => {
                                app.osd.show(Flyout::Volume);
                                log(&format!("volume {p}%"));
                            }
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

/// Swallow cursor moves while a finger is on an edge, so sliding doesn't drag the pointer.
extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && wparam.0 == WM_MOUSEMOVE as usize && pointer_claimed() {
        return LRESULT(1);
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn pointer_claimed() -> bool {
    let fresh = LAST_FRAME.get().is_some_and(|t| t.elapsed() < CLAIM_TIMEOUT);
    // try_borrow: the hook can run while WM_INPUT holds APP (COM calls pump messages).
    fresh
        && APP.with(|a| {
            a.try_borrow().is_ok_and(|app| {
                app.as_ref().is_some_and(|app| !app.paused && app.controller.slider.claims_pointer())
            })
        })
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
