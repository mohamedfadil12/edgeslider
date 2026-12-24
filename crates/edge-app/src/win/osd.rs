//! Shows Windows' own volume / brightness pop-up, the one the keyboard keys show.
//!
//! Windows only shows it for key presses, not when an app changes the level. The
//! shell has an undocumented interface that opens it on request; the pop-up then
//! follows the level by itself. If a Windows update removes the interface, slides
//! keep working and only the pop-up is lost.

use std::sync::mpsc::{channel, Sender};
use std::thread;
use std::time::{Duration, Instant};

use windows::core::{interface, IUnknown, Interface, Result, GUID, HRESULT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IServiceProvider, CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED,
};

const IMMERSIVE_SHELL: GUID = GUID::from_u128(0xC2F03A33_21F5_47FA_B4BB_156362A2F239);

#[interface("41F9D2FB-7834-4AB6-8B1B-73E74064B465")]
unsafe trait IFlyoutDisplay: IUnknown {
    fn show_flyout(&self, kind: i32, reserved: u32) -> HRESULT;
}

/// Values are the shell's flyout numbers on Windows 11.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum Flyout {
    Volume = 0,
    Brightness = 3,
}

/// Asking again keeps the pop-up open; no need to do it on every 1% step.
const REFRESH: Duration = Duration::from_millis(400);

pub struct Osd {
    worker: Sender<Flyout>,
}

impl Osd {
    /// Calls into the shell run on their own thread, so a busy shell never stalls a slide.
    pub fn new() -> Self {
        let (worker, rx) = channel();
        thread::spawn(move || {
            if let Err(e) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok() {
                return eprintln!("pop-up: {e}");
            }
            let mut display = None;
            let mut last: Option<(Flyout, Instant)> = None;
            while let Ok(flyout) = rx.recv() {
                if last.is_some_and(|(f, at)| f == flyout && at.elapsed() < REFRESH) {
                    continue;
                }
                last = Some((flyout, Instant::now()));
                if let Err(e) = show(&mut display, flyout) {
                    eprintln!("show {flyout:?} pop-up: {e}");
                }
            }
        });
        Self { worker }
    }

    pub fn show(&self, flyout: Flyout) {
        let _ = self.worker.send(flyout);
    }
}

/// Reuses the connection to the shell, and reconnects once if Explorer has restarted.
fn show(display: &mut Option<IFlyoutDisplay>, flyout: Flyout) -> Result<()> {
    if let Some(d) = display.as_ref() {
        if unsafe { d.show_flyout(flyout as i32, 0) }.is_ok() {
            return Ok(());
        }
        *display = None;
    }
    let shell: IServiceProvider = unsafe { CoCreateInstance(&IMMERSIVE_SHELL, None, CLSCTX_LOCAL_SERVER)? };
    let d: IFlyoutDisplay = unsafe { shell.QueryService(&IFlyoutDisplay::IID)? };
    unsafe { d.show_flyout(flyout as i32, 0) }.ok()?;
    *display = Some(d);
    Ok(())
}
