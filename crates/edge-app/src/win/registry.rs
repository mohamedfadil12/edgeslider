//! Small helpers for values under HKEY_CURRENT_USER.

use windows::core::{Result, HSTRING, PCWSTR};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, REG_SZ, RRF_RT_REG_BINARY,
    RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};

fn read(key: PCWSTR, name: PCWSTR, kind: REG_ROUTINE_FLAGS, buf: &mut [u16]) -> Option<usize> {
    let mut size = std::mem::size_of_val(buf) as u32;
    let data = Some(buf.as_mut_ptr().cast());
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, kind, None, data, Some(&mut size)) }.ok().ok()?;
    Some(size as usize)
}

pub fn number(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut buf = [0u16; 2];
    read(key, name, RRF_RT_REG_DWORD, &mut buf)?;
    Some(buf[0] as u32 | (buf[1] as u32) << 16)
}

pub fn text(key: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 1024];
    let size = read(key, name, RRF_RT_REG_SZ, &mut buf)?;
    Some(String::from_utf16_lossy(&buf[..size / 2]).trim_end_matches('\0').to_string())
}

/// First byte of a binary value.
pub fn first_byte(key: PCWSTR, name: PCWSTR) -> Option<u8> {
    let mut buf = [0u16; 64];
    read(key, name, RRF_RT_REG_BINARY, &mut buf)?;
    Some(buf[0] as u8)
}

pub fn set_text(key: PCWSTR, name: PCWSTR, value: &str) -> Result<()> {
    let value = HSTRING::from(value);
    let bytes = (value.len() as u32 + 1) * 2; // with the closing zero
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ.0, Some(value.as_ptr().cast()), bytes) }.ok()
}

pub fn delete(key: PCWSTR, name: PCWSTR) -> Result<()> {
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) }.ok()
}
