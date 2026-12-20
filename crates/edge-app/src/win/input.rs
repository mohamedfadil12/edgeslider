//! Precision touchpad input via Raw Input (HID usage page 0x0D, usage 0x05).
//!
//! Registration is done here. Turning a HID report into a [`Frame`] is what the
//! Day 1 touch logger already does: port its parser into [`parse_report`].

use edge_core::Frame;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RID_INPUT, RIDEV_INPUTSINK, RIM_TYPEHID,
};

const HID_PAGE_DIGITIZER: u16 = 0x0D;
const HID_USAGE_TOUCHPAD: u16 = 0x05;

/// Ask Windows to send touchpad reports to `hwnd` as WM_INPUT, even in the background.
pub fn register(hwnd: HWND) -> windows::core::Result<()> {
    let dev = RAWINPUTDEVICE {
        usUsagePage: HID_PAGE_DIGITIZER,
        usUsage: HID_USAGE_TOUCHPAD,
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: hwnd,
    };
    unsafe { RegisterRawInputDevices(&[dev], std::mem::size_of::<RAWINPUTDEVICE>() as u32) }
}

/// Read a WM_INPUT message and return the touch frame it carries.
pub fn read(lparam: LPARAM) -> Option<Frame> {
    let handle = HRAWINPUT(lparam.0 as _);
    let header = std::mem::size_of::<RAWINPUTHEADER>() as u32;
    let mut size = 0u32;
    unsafe { GetRawInputData(handle, RID_INPUT, None, &mut size, header) };
    if size == 0 {
        return None;
    }
    // u64 storage keeps the RAWINPUT struct aligned.
    let mut buf = vec![0u64; (size as usize).div_ceil(8)];
    let got = unsafe { GetRawInputData(handle, RID_INPUT, Some(buf.as_mut_ptr().cast()), &mut size, header) };
    if got != size {
        return None;
    }
    let raw = unsafe { &*(buf.as_ptr() as *const RAWINPUT) };
    if raw.header.dwType != RIM_TYPEHID.0 {
        return None;
    }
    let hid = unsafe { &raw.data.hid };
    let len = (hid.dwSizeHid * hid.dwCount) as usize;
    let reports = unsafe { std::slice::from_raw_parts(hid.bRawData.as_ptr(), len) };
    parse_report(raw.header.hDevice, hid.dwSizeHid as usize, reports)
}

/// TODO(Day 1 port): decode the report with the logger's HidP_* code
/// (preparsed data from GetRawInputDeviceInfoW(RIDI_PREPARSEDDATA); per link
/// collection: tip switch, contact id, X, Y; plus the contact count). Normalize
/// X and Y to 0..1 with each value cap's logical min/max, keep only contacts
/// whose tip switch is down, and handle hybrid-mode reports that split one
/// frame across several reports (wait until `contact count` contacts arrived).
fn parse_report(_device: HANDLE, _report_size: usize, _reports: &[u8]) -> Option<Frame> {
    None
}
