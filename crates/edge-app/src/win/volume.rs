//! Master volume of the default playback device, via Windows Core Audio.

use edge_core::LevelControl;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

pub struct Volume;

impl Volume {
    /// Looked up on every call so a switch to headphones is picked up.
    fn endpoint() -> windows::core::Result<IAudioEndpointVolume> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
            device.Activate(CLSCTX_ALL, None)
        }
    }
}

impl LevelControl for Volume {
    fn get(&mut self) -> Result<f32, String> {
        unsafe { Self::endpoint().and_then(|ep| ep.GetMasterVolumeLevelScalar()) }
            .map(|v| v * 100.0)
            .map_err(|e| format!("read volume: {e}"))
    }

    fn set(&mut self, percent: u8) -> Result<(), String> {
        unsafe {
            Self::endpoint().and_then(|ep| {
                ep.SetMasterVolumeLevelScalar(percent as f32 / 100.0, std::ptr::null())
            })
        }
        .map_err(|e| format!("set volume: {e}"))
    }
}
