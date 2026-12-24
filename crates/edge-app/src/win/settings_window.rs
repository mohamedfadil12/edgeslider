//! The settings window: turns Windows messages into [`panel`] events and repaints.
//!
//! The window state is never borrowed while the app acts on an [`Intent`], because
//! that can send messages straight back to this window.

use std::cell::RefCell;

use edge_core::panel::{hit, Control, Intent, Key, Panel, HEIGHT, TITLE_HEIGHT};
use windows::core::{w, Result, BOOL};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, InvalidateRect, MonitorFromPoint, ScreenToClient, ValidateRect, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::paint::{window_size, Painter};
use super::{theme, tray};

/// Levels can change outside the app (keyboard keys, other apps), so look regularly.
const REFRESH_TIMER: usize = 1;
const REFRESH_MS: u32 = 1000;

struct Window {
    hwnd: HWND,
    panel: Panel,
    painter: Painter,
    /// Pixels per layout unit.
    scale: f32,
}

thread_local! {
    static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Window) -> T) -> Option<T> {
    WINDOW.with(|w| w.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Open the window, or bring it to the front.
pub fn show() -> Result<()> {
    unsafe {
        if let Some(hwnd) = with(|w| w.hwnd) {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
            return Ok(());
        }
        let painter = Painter::new()?;
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: tray::icon(tray::APP_ICON, GetSystemMetrics(SM_CXICON)).unwrap_or_default(),
            lpszClassName: w!("EdgeSliderSettings"),
            ..Default::default()
        };
        RegisterClassW(&class); // fails harmlessly after the first time

        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class.lpszClassName,
            w!("Edge Slider"),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            // On the monitor in use, so the first DPI reading is the right one.
            at.x, at.y, 1, 1,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let small = tray::icon(tray::APP_ICON, GetSystemMetrics(SM_CXSMICON)).unwrap_or_default();
        SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(small.0 as isize)));

        let area = work_area(hwnd, at);
        let scale = scale_for(GetDpiForWindow(hwnd), &area);
        WINDOW.with(|w| *w.borrow_mut() = Some(Window { hwnd, panel: Panel::default(), painter, scale }));
        style_frame(hwnd);
        let (width, height) = window_size(scale);
        let x = area.left + (area.right - area.left - width) / 2;
        let y = area.top + (area.bottom - area.top - height) / 2;
        SetWindowPos(hwnd, None, x, y, width, height, SWP_NOZORDER | SWP_FRAMECHANGED)?;
        SetTimer(Some(hwnd), REFRESH_TIMER, REFRESH_MS, None);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        Ok(())
    }
}

/// Repaint after something changed.
pub fn changed() {
    if let Some(hwnd) = with(|w| w.hwnd) {
        let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
    }
}

/// Windows switched between light and dark, or changed its contrast theme.
pub fn theme_changed() {
    if let Some(hwnd) = with(|w| w.hwnd) {
        style_frame(hwnd);
        changed();
    }
}

fn work_area(hwnd: HWND, at: POINT) -> RECT {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        if GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
            return info.rcWork;
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        r
    }
}

/// Normal display scaling, or less if the window would not fit on the screen.
fn scale_for(dpi: u32, area: &RECT) -> f32 {
    let fit = (area.bottom - area.top) as f32 / HEIGHT;
    let wanted = dpi as f32 / 96.0;
    if fit > 0.3 { wanted.min(fit) } else { wanted }
}

/// Windows 11 draws the rounded corners, border and shadow; older versions ignore this.
fn style_frame(hwnd: HWND) {
    let dark = BOOL::from(theme::dark_apps());
    let border = COLORREF(if dark.as_bool() { 0x3B3533 } else { 0xD6D2D0 });
    let corners = DWMWCP_ROUND;
    unsafe {
        let set = |attribute, value: *const core::ffi::c_void| {
            let _ = DwmSetWindowAttribute(hwnd, attribute, value, 4);
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast());
        set(DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const corners).cast());
        set(DWMWA_BORDER_COLOR, (&raw const border).cast());
        // One hidden pixel of frame keeps the shadow on a window that draws its own title bar.
        let margins = MARGINS { cyBottomHeight: 1, ..Default::default() };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    }
}

/// Run a panel event, then let the app act on what it asked for.
fn event(hwnd: HWND, f: impl FnOnce(&mut Panel, f32, &edge_core::panel::View) -> Option<Intent>) {
    let view = super::view();
    let intent = with(|w| f(&mut w.panel, w.scale, &view)).flatten();
    match intent {
        Some(Intent::Close) => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        Some(intent) => super::perform(intent),
        None => {}
    }
    changed();
}

fn point(lparam: LPARAM) -> (f32, f32) {
    // Signed: the mouse can be dragged above or left of the window.
    ((lparam.0 & 0xFFFF) as i16 as f32, (lparam.0 >> 16 & 0xFFFF) as i16 as f32)
}

fn key(wparam: WPARAM) -> Option<Key> {
    Some(match VIRTUAL_KEY(wparam.0 as u16) {
        VK_TAB => Key::Tab { back: unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0 },
        VK_SPACE | VK_RETURN => Key::Activate,
        VK_ESCAPE => Key::Escape,
        VK_UP | VK_RIGHT => Key::Step(1),
        VK_DOWN | VK_LEFT => Key::Step(-1),
        VK_PRIOR => Key::Step(10),
        VK_NEXT => Key::Step(-10),
        VK_HOME => Key::Min,
        VK_END => Key::Max,
        _ => return None,
    })
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let default = || unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    match msg {
        // The whole window is ours to draw; keep only Windows' border and shadow.
        WM_NCCALCSIZE if wparam.0 != 0 => LRESULT(0),
        // -1 stops Windows from drawing its classic title bar over ours.
        WM_NCACTIVATE => unsafe { DefWindowProcW(hwnd, msg, wparam, LPARAM(-1)) },
        WM_NCHITTEST => {
            let (x, y) = point(lparam);
            let mut p = POINT { x: x as i32, y: y as i32 };
            let _ = unsafe { ScreenToClient(hwnd, &mut p) };
            let scale = with(|w| w.scale).unwrap_or(1.0);
            let (x, y) = (p.x as f32 / scale, p.y as f32 / scale);
            let on_close = hit(x, y, &super::view()) == Some(Control::Close);
            LRESULT(if y < TITLE_HEIGHT && !on_close { HTCAPTION } else { HTCLIENT } as isize)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let view = super::view();
            let mut r = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut r) };
            let painted = with(|w| w.painter.paint(hwnd, (r.right as u32, r.bottom as u32), w.scale, &view, &w.panel));
            if let Some(Err(e)) = painted {
                super::log(&format!("draw settings: {e}"));
            }
            let _ = unsafe { ValidateRect(Some(hwnd), None) };
            LRESULT(0)
        }
        WM_SIZE => {
            let (width, height) = (lparam.0 as u32 & 0xFFFF, lparam.0 as u32 >> 16);
            if width > 0 && height > 0 {
                with(|w| w.painter.resize(width, height, w.scale));
            }
            changed();
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let suggested = unsafe { *(lparam.0 as *const RECT) };
            let at = POINT { x: suggested.left, y: suggested.top };
            let scale = scale_for(wparam.0 as u32 & 0xFFFF, &work_area(hwnd, at));
            with(|w| w.scale = scale);
            let (width, height) = window_size(scale);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = unsafe { SetWindowPos(hwnd, None, at.x, at.y, width, height, flags) };
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            unsafe { SetCapture(hwnd) };
            let (x, y) = point(lparam);
            event(hwnd, |p, s, v| p.mouse_down(x / s, y / s, v));
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = unsafe { TrackMouseEvent(&mut track) };
            let (x, y) = point(lparam);
            event(hwnd, |p, s, v| p.mouse_move(x / s, y / s, v));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = point(lparam);
            event(hwnd, |p, s, v| p.mouse_up(x / s, y / s, v));
            let _ = unsafe { ReleaseCapture() };
            LRESULT(0)
        }
        WM_MOUSELEAVE | WM_CAPTURECHANGED => {
            event(hwnd, |p, _, _| {
                p.mouse_leave();
                None
            });
            LRESULT(0)
        }
        WM_KEYDOWN => match key(wparam) {
            Some(k) => {
                event(hwnd, |p, _, v| p.key(k, v));
                LRESULT(0)
            }
            None => default(),
        },
        WM_TIMER => {
            super::refresh();
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = unsafe { KillTimer(Some(hwnd), REFRESH_TIMER) };
            WINDOW.with(|w| {
                if let Ok(mut w) = w.try_borrow_mut() {
                    *w = None;
                }
            });
            LRESULT(0)
        }
        _ => default(),
    }
}
