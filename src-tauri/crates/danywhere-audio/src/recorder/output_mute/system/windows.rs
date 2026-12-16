//! DanyWhere: an output's mute through the render endpoint's
//! `IAudioEndpointVolume`, the endpoint known by its id
//! (`IMMDevice::GetId`, found again with `IMMDeviceEnumerator::GetDevice`),
//! so the sound goes back to the endpoint that was muted even when another
//! one is the default by then. An endpoint that isn't active (unplugged,
//! disabled) is away.

use windows::core::HSTRING;
use windows::Win32::{
    Media::Audio::{
        eMultimedia, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
        MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
    },
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
    },
};

fn enumerator() -> Option<IMMDeviceEnumerator> {
    // SAFETY: COM on this thread, initialized first (nothing if it was
    // already, by Tauri or an earlier call); the enumerator is released
    // when dropped.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()
    }
}

/// The default render endpoint's id.
pub(super) fn default_output() -> Option<String> {
    let devices = enumerator()?;
    // SAFETY: COM calls as in `enumerator`; the id's memory is COM's and
    // freed with `CoTaskMemFree` once copied.
    unsafe {
        let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
        let id = device.GetId().ok()?;
        let text = id.to_string().ok();
        CoTaskMemFree(Some(id.0 as *const _));
        text.filter(|id| !id.is_empty())
            .map(|id| format!("wasapi:{id}"))
    }
}

/// The endpoint's volume, while it is active.
fn volume_of(id: &str) -> Option<IAudioEndpointVolume> {
    let devices = enumerator()?;
    // SAFETY: COM calls as in `enumerator`.
    unsafe {
        let device = devices.GetDevice(&HSTRING::from(id)).ok()?;
        if device.GetState().ok()? != DEVICE_STATE_ACTIVE {
            return None;
        }
        device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok()
    }
}

pub(super) fn read(id: &str) -> Option<bool> {
    let volume = volume_of(id)?;
    // SAFETY: as in `volume_of`.
    unsafe { Some(volume.GetMute().ok()?.as_bool()) }
}

pub(super) fn set(id: &str, muted: bool) -> bool {
    let Some(volume) = volume_of(id) else {
        return false;
    };
    // SAFETY: as in `volume_of`; no event context.
    unsafe { volume.SetMute(muted, std::ptr::null()).is_ok() }
}
