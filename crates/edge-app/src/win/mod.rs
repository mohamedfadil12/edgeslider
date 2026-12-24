//! Tray app: a hidden window receives touchpad Raw Input and tray-icon messages;
//! the settings window opens from the tray.

mod autostart;
mod brightness;
mod input;
mod osd;
mod paint;
mod registry;
mod settings_window;
mod store;
mod theme;
mod tray;
mod volume;

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use edge_core::panel::{Intent, View};
use edge_core::{Changed, Controller, EdgeSlider, LevelControl, Settings, Settling};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use brightness::Brightness;
use osd::{Flyout, Osd};
use tray::Tray;
use volume::Volume;

const CLASS: PCWSTR = w!("EdgeSliderWindow");
const WM_TRAY: u32 = WM_APP + 1;
const WM_SHOW_SETTINGS: u32 = WM_APP + 2;

struct App {
    /// Brightness is missing on computers without a built-in screen.
    controller: Controller<Option<Settling<Brightness>>, Volume>,
    osd: Osd,
    tray: Tray,
    /// What the settings window shows, kept up to date while it is open.
    view: View,
}

/// Hold the cursor only while touch reports keep coming, so a lost "lifted"
/// report can never leave the cursor frozen.
const CLAIM_TIMEOUT: Duration = Duration::from_millis(250);

/// How long Windows may keep reporting an older brightness after quick changes.
const BRIGHTNESS_SETTLE: Duration = Duration::from_millis(1500);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static LAST_FRAME: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Sent by Explorer when it restarts and has lost every tray icon.
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

/// Run `f` on the app. Skipped if the app is busy: calls into Windows can deliver
/// messages before they return.
fn with_app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

pub fn run() -> Result<()> {
    let quiet = std::env::args().any(|a| a == autostart::TRAY_ARG);
    // Two copies would both follow every slide, so a second start only opens the settings.
    if let Ok(running) = unsafe { FindWindowW(CLASS, None) } {
        if !quiet {
            unsafe {
                let mut process = 0;
                GetWindowThreadProcessId(running, Some(&mut process));
                let _ = AllowSetForegroundWindow(process);
                PostMessageW(Some(running), WM_SHOW_SETTINGS, WPARAM(0), LPARAM(0))?;
            }
        }
        return Ok(());
    }

    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    theme::allow_dark_menus();

    let brightness = Brightness::new().inspect_err(|e| log(e)).ok().map(|b| Settling::new(b, BRIGHTNESS_SETTLE));
    let settings = store::load();
    let controller = Controller::new(EdgeSlider::new(settings.config()), brightness, Volume);

    let hwnd = create_window()?;
    input::register(hwnd)?;
    // Low-level hooks are called on this thread through its message loop.
    let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0)? };
    let view =
        View { settings, brightness: None, volume: None, paused: false, touchpad: true, autostart: false };
    let mut app = App { controller, osd: Osd::new(), tray: Tray::new(hwnd, WM_TRAY), view };
    TASKBAR_CREATED.set(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    // Right after sign-in the taskbar may not exist yet; TaskbarCreated adds the icon then.
    if let Err(e) = app.tray.add(false) {
        log(&format!("tray icon: {e}"));
    }
    APP.with(|a| *a.borrow_mut() = Some(app));
    if !quiet {
        open_settings();
    }

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        with_app(|app| app.tray.remove());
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
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        // Never shown; a real (not message-only) window so the tray menu can take focus.
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS,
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

impl App {
    fn feed(&mut self, frame: &edge_core::Frame) {
        if self.view.paused {
            return;
        }
        match self.controller.feed(frame) {
            Ok(Some(Changed::Brightness(p))) => {
                self.view.brightness = Some(p);
                self.osd.show(Flyout::Brightness);
                log(&format!("brightness {p}%"));
            }
            Ok(Some(Changed::Volume(p))) => {
                self.view.volume = Some(p);
                self.osd.show(Flyout::Volume);
                log(&format!("volume {p}%"));
            }
            Ok(None) => return,
            Err(e) => return log(&e),
        }
        settings_window::changed();
    }

    fn set_paused(&mut self, paused: bool) {
        self.view.paused = paused;
        self.controller.slider.reset();
        self.tray.update(paused);
    }

    fn set_settings(&mut self, settings: Settings) {
        self.view.settings = settings;
        self.controller.slider.set_config(settings.config());
        if let Err(e) = store::save(&settings) {
            log(&format!("save settings: {e}"));
        }
    }

    fn refresh_levels(&mut self) {
        let percent = |level: std::result::Result<f32, String>| level.ok().map(|l| l.round() as u8);
        self.view.brightness = percent(self.controller.brightness.get());
        self.view.volume = percent(self.controller.volume.get());
    }
}

/// What the settings window should show now.
fn view() -> View {
    thread_local! {
        static LAST: Cell<Option<View>> = const { Cell::new(None) };
    }
    if let Some(view) = with_app(|app| app.view) {
        LAST.set(Some(view));
    }
    LAST.get().unwrap_or(View {
        settings: Settings::default(),
        brightness: None,
        volume: None,
        paused: false,
        touchpad: true,
        autostart: false,
    })
}

/// Carry out what the user did in the settings window.
fn perform(intent: Intent) {
    with_app(|app| {
        let result = match intent {
            Intent::SetBrightness(p) => app.controller.brightness.set(p).map(|()| app.view.brightness = Some(p)),
            Intent::SetVolume(p) => app.controller.volume.set(p).map(|()| app.view.volume = Some(p)),
            Intent::SetSettings(s) => {
                app.set_settings(s);
                Ok(())
            }
            Intent::SetAutostart(on) => {
                let set = autostart::set(on).map_err(|e| format!("start with Windows: {e}"));
                app.view.autostart = autostart::enabled();
                set
            }
            Intent::SetPaused(paused) => {
                app.set_paused(paused);
                Ok(())
            }
            Intent::FindTouchpad => {
                app.view.touchpad = input::present();
                Ok(())
            }
            Intent::Close => Ok(()),
        };
        if let Err(e) = result {
            log(&e);
        }
    });
}

fn open_settings() {
    with_app(|app| {
        app.refresh_levels();
        app.view.touchpad = input::present();
        app.view.autostart = autostart::enabled();
    });
    if let Err(e) = settings_window::show() {
        log(&format!("open settings: {e}"));
    }
}

/// Pick up changes made outside the app, for the open settings window.
fn refresh() {
    // Reading brightness takes a moment, so never do it while the touchpad is in use.
    if LAST_FRAME.get().is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
        return;
    }
    let before = view();
    with_app(|app| {
        app.refresh_levels();
        app.view.touchpad = input::present();
        app.view.autostart = autostart::enabled();
    });
    if view() != before {
        settings_window::changed();
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_INPUT => {
            if let Some(frame) = input::read(lparam) {
                LAST_FRAME.set(Some(Instant::now()));
                with_app(|app| app.feed(&frame));
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_TRAY => {
            match (lparam.0 & 0xFFFF) as u32 {
                WM_LBUTTONUP => open_settings(),
                WM_RBUTTONUP | WM_CONTEXTMENU => tray::show_menu(hwnd, view().paused),
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wparam.0 & 0xFFFF {
                tray::MENU_PAUSE => {
                    with_app(|app| app.set_paused(!app.view.paused));
                    settings_window::changed();
                }
                tray::MENU_SETTINGS => open_settings(),
                tray::MENU_QUIT => unsafe {
                    let _ = DestroyWindow(hwnd);
                },
                _ => {}
            }
            LRESULT(0)
        }
        WM_SHOW_SETTINGS => {
            open_settings();
            LRESULT(0)
        }
        // Light or dark mode, or a contrast theme.
        WM_SETTINGCHANGE => {
            with_app(|app| app.tray.update(app.view.paused));
            settings_window::theme_changed();
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ if msg != 0 && msg == TASKBAR_CREATED.get() => {
            with_app(|app| {
                let _ = app.tray.add(app.view.paused);
            });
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
                app.as_ref().is_some_and(|app| !app.view.paused && app.controller.slider.claims_pointer())
            })
        })
}

fn log(text: &str) {
    // Debug builds have a console; release builds drop this.
    if cfg!(debug_assertions) {
        eprintln!("{text}");
    }
}
