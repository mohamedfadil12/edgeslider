//! Built-in display brightness via WMI (root\WMI, WmiMonitorBrightness*).
//!
//! WMI calls take tens of milliseconds, so `set` only posts the target to a
//! worker thread, which skips stale values and applies the newest one.
//! External monitors do not support this class; they would need DDC/CI.

use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use edge_core::LevelControl;
use windows::core::{w, BSTR, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::{VariantClear, VariantToString, VariantToUInt32, VARENUM, VARIANT, VT_I4, VT_UI1};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};

/// After quick changes the display can settle on the second-to-last value, so the
/// final one is sent again once the finger has been still this long. Measured on
/// the test laptop: sending it again after only 100 ms was not reliable.
const CONFIRM_AFTER: Duration = Duration::from_millis(400);

pub struct Brightness {
    wmi: Wmi,
    worker: Sender<u8>,
}

impl Brightness {
    /// Call on a thread where COM is initialized.
    pub fn new() -> Result<Self, String> {
        let wmi = Wmi::connect().map_err(|e| format!("connect to WMI: {e}"))?;
        let (tx, rx) = channel::<u8>();
        thread::spawn(move || {
            let wmi = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
                .ok()
                .and_then(|_| Wmi::connect());
            let wmi = match wmi {
                Ok(w) => w,
                Err(e) => return eprintln!("brightness worker: {e}"),
            };
            let apply = |percent| {
                if let Err(e) = wmi.set_brightness(percent) {
                    eprintln!("set brightness: {e}");
                }
            };
            while let Ok(mut target) = rx.recv() {
                loop {
                    while let Ok(newer) = rx.try_recv() {
                        target = newer;
                    }
                    apply(target);
                    match rx.recv_timeout(CONFIRM_AFTER) {
                        Ok(newer) => target = newer,
                        Err(RecvTimeoutError::Timeout) => {
                            apply(target);
                            break;
                        }
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
        });
        Ok(Self { wmi, worker: tx })
    }
}

impl LevelControl for Brightness {
    fn get(&mut self) -> Result<f32, String> {
        self.wmi.brightness().map(f32::from).map_err(|e| format!("read brightness: {e}"))
    }

    fn set(&mut self, percent: u8) -> Result<(), String> {
        self.worker.send(percent).map_err(|_| "brightness worker stopped".to_string())
    }
}

struct Wmi {
    svc: IWbemServices,
}

impl Wmi {
    fn connect() -> windows::core::Result<Self> {
        unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let svc = locator.ConnectServer(
                &BSTR::from("ROOT\\WMI"),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                0,
                &BSTR::new(),
                None,
            )?;
            CoSetProxyBlanket(
                &svc,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )?;
            Ok(Self { svc })
        }
    }

    /// First object returned by a WQL query.
    fn first(&self, query: &str) -> windows::core::Result<IWbemClassObject> {
        unsafe {
            let rows = self.svc.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(query),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )?;
            let mut out = [None];
            let mut n = 0;
            rows.Next(WBEM_INFINITE, &mut out, &mut n).ok()?;
            out[0].take().ok_or_else(|| {
                windows::core::Error::new(
                    windows::Win32::Foundation::E_NOTIMPL,
                    "no built-in display supports WMI brightness",
                )
            })
        }
    }

    fn brightness(&self) -> windows::core::Result<u8> {
        let row = self.first("SELECT CurrentBrightness FROM WmiMonitorBrightness")?;
        let mut v = VARIANT::default();
        unsafe {
            row.Get(w!("CurrentBrightness"), 0, &mut v, None, None)?;
            let value = VariantToUInt32(&v);
            let _ = VariantClear(&mut v);
            Ok(value?.min(100) as u8)
        }
    }

    fn set_brightness(&self, percent: u8) -> windows::core::Result<()> {
        unsafe {
            let methods = self.first("SELECT * FROM WmiMonitorBrightnessMethods")?;
            let mut path = VARIANT::default();
            methods.Get(w!("__PATH"), 0, &mut path, None, None)?;
            let mut buf = [0u16; 1024];
            let read = VariantToString(&path, &mut buf);
            let _ = VariantClear(&mut path);
            read?;
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let path = BSTR::from_wide(&buf[..end]);

            let mut class = None;
            self.svc.GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), Default::default(), None, Some(&mut class), None)?;
            let class: IWbemClassObject = class.unwrap();
            let mut sig = None;
            class.GetMethod(w!("WmiSetBrightness"), 0, &mut sig, std::ptr::null_mut())?;
            let args = sig.unwrap().SpawnInstance(0)?;
            // WMI wants uint32 as VT_I4 and uint8 as VT_UI1.
            args.Put(w!("Timeout"), 0, &variant(VT_I4, |v| v.lVal = 0), 0)?;
            args.Put(w!("Brightness"), 0, &variant(VT_UI1, |v| v.bVal = percent), 0)?;
            self.svc.ExecMethod(&path, &BSTR::from("WmiSetBrightness"), Default::default(), None, &args, None, None)?;
            Ok(())
        }
    }
}

/// A plain-number VARIANT (no heap data, so no VariantClear needed).
fn variant(vt: VARENUM, set: impl FnOnce(&mut windows::Win32::System::Variant::VARIANT_0_0_0)) -> VARIANT {
    let mut v = VARIANT::default();
    unsafe {
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = vt;
        set(&mut inner.Anonymous);
    }
    v
}
