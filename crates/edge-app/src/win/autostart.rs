//! "Start with Windows", through the user's Run key. Needs no administrator rights.

use windows::core::{w, Error, Result, PCWSTR};
use windows::Win32::Foundation::E_FAIL;

use super::registry;

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Task Manager and Windows Settings record that a start-up app is switched off.
const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const NAME: PCWSTR = w!("Edge Slider");

/// Starts without opening the settings window.
pub const TRAY_ARG: &str = "--tray";

fn command() -> Result<String> {
    let exe = std::env::current_exe().map_err(|e| Error::new(E_FAIL, e.to_string()))?;
    Ok(format!("\"{}\" {TRAY_ARG}", exe.display()))
}

/// True if Windows will start this very exe, so a moved or older copy counts as off.
pub fn enabled() -> bool {
    let registered = registry::text(RUN, NAME).zip(command().ok()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(&b));
    // An odd first byte means "switched off in Task Manager".
    registered && registry::first_byte(APPROVED, NAME).is_none_or(|b| b % 2 == 0)
}

pub fn set(on: bool) -> Result<()> {
    if registry::first_byte(APPROVED, NAME).is_some() {
        registry::delete(APPROVED, NAME)?;
    }
    if on {
        registry::set_text(RUN, NAME, &command()?)
    } else if registry::text(RUN, NAME).is_some() {
        registry::delete(RUN, NAME)
    } else {
        Ok(())
    }
}
