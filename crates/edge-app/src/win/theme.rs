//! Light, dark and high-contrast colours, following Windows.

use windows::core::{w, PCSTR, PCWSTR};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Gdi::{
    GetSysColor, COLOR_BTNFACE, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, SYS_COLOR_INDEX,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

use super::registry;

const PERSONALIZE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

/// Whether the taskbar is dark, which decides the tray icon's colour.
pub fn dark_taskbar() -> bool {
    registry::number(PERSONALIZE, w!("SystemUsesLightTheme")) != Some(1)
}

pub fn dark_apps() -> bool {
    registry::number(PERSONALIZE, w!("AppsUseLightTheme")) == Some(0)
}

fn high_contrast() -> bool {
    let mut hc = HIGHCONTRASTW { cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let flags = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    let read = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some((&raw mut hc).cast()), flags) };
    read.is_ok() && hc.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// Lets the tray menu follow dark mode. Windows has no public call for this in
/// classic apps, so it is looked up by number and skipped if it is missing.
pub fn allow_dark_menus() {
    const SET_PREFERRED_APP_MODE: usize = 135;
    const ALLOW_DARK: i32 = 1;
    unsafe {
        let Ok(uxtheme) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        if let Some(f) = GetProcAddress(uxtheme, PCSTR(SET_PREFERRED_APP_MODE as *const u8)) {
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set(ALLOW_DARK);
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub background: D2D1_COLOR_F,
    pub ink: D2D1_COLOR_F,
    pub muted: D2D1_COLOR_F,
    /// Unfilled part of a slider, and the outline of a switch that is off.
    pub track: D2D1_COLOR_F,
    pub on_ink: D2D1_COLOR_F,
    pub hover: D2D1_COLOR_F,
    pub pad: D2D1_COLOR_F,
    pub on_pad: D2D1_COLOR_F,
    pub pad_muted: D2D1_COLOR_F,
    /// Labels and bars on the pad while paused.
    pub pad_off: D2D1_COLOR_F,
    /// Empty bars and the swap button.
    pub pad_raised: D2D1_COLOR_F,
    pub pad_raised_hover: D2D1_COLOR_F,
    pub brightness: D2D1_COLOR_F,
    pub volume: D2D1_COLOR_F,
    /// High contrast has one background, so the pad and its parts need outlines.
    pub outlines: bool,
}

pub const PAD: D2D1_COLOR_F = rgb(0x141518);
pub const BRIGHTNESS: D2D1_COLOR_F = rgb(0xFFB020);
pub const VOLUME: D2D1_COLOR_F = rgb(0x4C8DFF);

pub const fn rgb(hex: u32) -> D2D1_COLOR_F {
    const fn part(v: u32) -> f32 {
        (v & 0xFF) as f32 / 255.0
    }
    D2D1_COLOR_F { r: part(hex >> 16), g: part(hex >> 8), b: part(hex), a: 1.0 }
}

pub fn palette() -> Palette {
    if high_contrast() {
        return contrast();
    }
    let light = Palette {
        background: rgb(0xFAFAFB),
        ink: PAD,
        muted: rgb(0x5A5D64),
        track: rgb(0x8A8D94),
        on_ink: rgb(0xFFFFFF),
        hover: rgb(0xECEDEF),
        pad: PAD,
        on_pad: rgb(0xFFFFFF),
        pad_muted: rgb(0xB4B7BE),
        pad_off: rgb(0x8A8D94),
        pad_raised: rgb(0x2A2C31),
        pad_raised_hover: rgb(0x3A3D44),
        brightness: BRIGHTNESS,
        volume: VOLUME,
        outlines: false,
    };
    if !dark_apps() {
        return light;
    }
    Palette {
        background: rgb(0x1D1E22),
        ink: rgb(0xF4F4F5),
        muted: rgb(0xA9ACB4),
        track: rgb(0x7B7F88),
        on_ink: PAD,
        hover: rgb(0x2A2C31),
        pad: rgb(0x0C0D0F),
        ..light
    }
}

fn contrast() -> Palette {
    let sys = |index: SYS_COLOR_INDEX| {
        let bgr = unsafe { GetSysColor(index) };
        rgb((bgr & 0xFF) << 16 | (bgr & 0xFF00) | (bgr >> 16 & 0xFF))
    };
    let (window, text, face) = (sys(COLOR_WINDOW), sys(COLOR_WINDOWTEXT), sys(COLOR_BTNFACE));
    Palette {
        background: window,
        ink: text,
        muted: text,
        track: text,
        on_ink: window,
        hover: face,
        pad: window,
        on_pad: text,
        pad_muted: text,
        pad_off: sys(COLOR_GRAYTEXT),
        pad_raised: window,
        pad_raised_hover: face,
        brightness: sys(COLOR_HIGHLIGHT),
        volume: sys(COLOR_HIGHLIGHT),
        outlines: true,
    }
}
