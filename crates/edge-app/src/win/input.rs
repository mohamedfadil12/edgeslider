//! Precision touchpad input via Raw Input (HID usage page 0x0D, usage 0x05).
//!
//! The HID descriptor is read once per device with the HidP_* API to find each
//! contact slot (one link collection per finger); reports are then decoded into
//! [`edge_core::touchpad::Report`]s and assembled into frames there.

use std::cell::RefCell;
use std::collections::HashMap;

use edge_core::touchpad::{Axis, FrameAssembler, RawContact, Report};
use edge_core::Frame;
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidP_GetCaps, HidP_GetUsageValue, HidP_GetUsages, HidP_GetValueCaps, HidP_Input, HIDP_CAPS,
    HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, GetRawInputDeviceList, RegisterRawInputDevices, HRAWINPUT, RAWINPUT,
    RAWINPUTDEVICE, RAWINPUTDEVICELIST, RAWINPUTHEADER, RIDEV_INPUTSINK, RIDI_DEVICEINFO, RIDI_PREPARSEDDATA,
    RID_DEVICE_INFO, RID_INPUT, RIM_TYPEHID,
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

/// Whether a Precision Touchpad is connected.
pub fn present() -> bool {
    let entry = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut count = 0u32;
    unsafe { GetRawInputDeviceList(None, &mut count, entry) };
    let mut list = vec![RAWINPUTDEVICELIST::default(); count as usize];
    let got = unsafe { GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut count, entry) };
    if got == u32::MAX {
        return true; // the list changed or can't be read: don't raise a false alarm
    }
    list[..got as usize].iter().filter(|d| d.dwType == RIM_TYPEHID).any(|d| {
        let mut size = std::mem::size_of::<RID_DEVICE_INFO>() as u32;
        let mut info = RID_DEVICE_INFO { cbSize: size, ..Default::default() };
        let data = Some((&raw mut info).cast());
        let read = unsafe { GetRawInputDeviceInfoW(Some(d.hDevice), RIDI_DEVICEINFO, data, &mut size) };
        let hid = unsafe { info.Anonymous.hid };
        read != u32::MAX && hid.usUsagePage == HID_PAGE_DIGITIZER && hid.usUsage == HID_USAGE_TOUCHPAD
    })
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

/// Decode the reports of one WM_INPUT message (there can be several).
fn parse_report(device: HANDLE, report_size: usize, reports: &[u8]) -> Option<Frame> {
    DEVICES.with(|devices| {
        let mut devices = devices.borrow_mut();
        let dev = devices
            .entry(device.0 as isize)
            .or_insert_with(|| Touchpad::open(device).inspect_err(|e| eprintln!("touchpad: {e}")).ok());
        let dev = dev.as_mut()?;
        let mut frame = None;
        for report in reports.chunks_exact(report_size.max(1)) {
            if let Some(f) = dev.read(report) {
                frame = Some(f);
            }
        }
        frame
    })
}

thread_local! {
    /// Per-device layout, keyed by Raw Input device handle. `None` = not a usable touchpad.
    static DEVICES: RefCell<HashMap<isize, Option<Touchpad>>> = RefCell::new(HashMap::new());
}

const PAGE_GENERIC: u16 = 0x01;
const USAGE_X: u16 = 0x30;
const USAGE_Y: u16 = 0x31;
const USAGE_TIP: u16 = 0x42;
const USAGE_CONTACT_ID: u16 = 0x51;
const USAGE_CONTACT_COUNT: u16 = 0x54;

/// Where a touchpad keeps each value in its reports, read once from its HID descriptor.
struct Touchpad {
    /// Preparsed data; u64 storage keeps it aligned.
    preparsed: Vec<u64>,
    /// One link collection per contact slot.
    slots: Vec<u16>,
    count_link: u16,
    assembler: FrameAssembler,
}

impl Touchpad {
    fn open(device: HANDLE) -> Result<Self, String> {
        let mut size = 0u32;
        unsafe { GetRawInputDeviceInfoW(Some(device), RIDI_PREPARSEDDATA, None, &mut size) };
        if size == 0 {
            return Err("no HID descriptor".into());
        }
        let mut preparsed = vec![0u64; (size as usize).div_ceil(8)];
        let got = unsafe {
            GetRawInputDeviceInfoW(Some(device), RIDI_PREPARSEDDATA, Some(preparsed.as_mut_ptr().cast()), &mut size)
        };
        if got == u32::MAX || got == 0 {
            return Err("cannot read HID descriptor".into());
        }
        let pp = PHIDP_PREPARSED_DATA(preparsed.as_ptr() as isize);

        let mut caps = HIDP_CAPS::default();
        if unsafe { HidP_GetCaps(pp, &mut caps) } != HIDP_STATUS_SUCCESS {
            return Err("HidP_GetCaps failed".into());
        }
        let mut n = caps.NumberInputValueCaps;
        let mut values = vec![HIDP_VALUE_CAPS::default(); n as usize];
        if unsafe { HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut n, pp) } != HIDP_STATUS_SUCCESS {
            return Err("HidP_GetValueCaps failed".into());
        }

        let (mut x, mut y, mut count_link, mut slots) = (None, None, None, Vec::new());
        for v in &values[..n as usize] {
            let usage = unsafe { if v.IsRange != 0 { v.Anonymous.Range.UsageMin } else { v.Anonymous.NotRange.Usage } };
            let axis = Axis::new(v.LogicalMin, v.LogicalMax);
            match (v.UsagePage, usage) {
                (PAGE_GENERIC, USAGE_X) => {
                    x.get_or_insert(axis);
                    slots.push(v.LinkCollection);
                }
                (PAGE_GENERIC, USAGE_Y) => {
                    y.get_or_insert(axis);
                }
                (HID_PAGE_DIGITIZER, USAGE_CONTACT_COUNT) => count_link = Some(v.LinkCollection),
                _ => {}
            }
        }
        slots.sort_unstable();
        slots.dedup();
        match (x, y, count_link) {
            (Some(x), Some(y), Some(count_link)) if !slots.is_empty() => {
                eprintln!("touchpad: {} contact slots, x {:?}, y {:?}", slots.len(), x, y);
                Ok(Self { preparsed, slots, count_link, assembler: FrameAssembler::new(x, y) })
            }
            _ => Err("not a precision touchpad (missing X, Y or contact count)".into()),
        }
    }

    fn read(&mut self, report: &[u8]) -> Option<Frame> {
        let pp = PHIDP_PREPARSED_DATA(self.preparsed.as_ptr() as isize);
        let value = |page: u16, link: u16, usage: u16| -> Option<u32> {
            let mut v = 0u32;
            let ok = unsafe { HidP_GetUsageValue(HidP_Input, page, Some(link), usage, &mut v, pp, report) };
            (ok == HIDP_STATUS_SUCCESS).then_some(v)
        };
        let contact_count = value(HID_PAGE_DIGITIZER, self.count_link, USAGE_CONTACT_COUNT)?;

        // HidP_GetUsages wants a mutable report.
        let mut copy = report.to_vec();
        let mut slots = Vec::with_capacity(self.slots.len());
        for &link in &self.slots {
            let mut usages = [0u16; 16];
            let mut len = usages.len() as u32;
            let ok = unsafe {
                HidP_GetUsages(HidP_Input, HID_PAGE_DIGITIZER, Some(link), usages.as_mut_ptr(), &mut len, pp, &mut copy)
            };
            let tip = ok == HIDP_STATUS_SUCCESS && usages[..len as usize].contains(&USAGE_TIP);
            slots.push(RawContact {
                id: value(HID_PAGE_DIGITIZER, link, USAGE_CONTACT_ID).unwrap_or(0),
                tip,
                // Touchpad coordinates are non-negative, so the raw value fits.
                x: value(PAGE_GENERIC, link, USAGE_X).unwrap_or(0) as i32,
                y: value(PAGE_GENERIC, link, USAGE_Y).unwrap_or(0) as i32,
            });
        }
        self.assembler.push(&Report { contact_count, slots })
    }
}
