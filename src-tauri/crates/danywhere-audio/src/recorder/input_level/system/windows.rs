//! DanyWhere: a microphone's input level through the capture endpoint's
//! `IAudioEndpointVolume`, as the output's mute (`output_mute::system`)
//! reaches the render endpoint: the endpoint by its id (what the recorder's id
//! `wasapi:<endpoint id>` names, `IMMDeviceEnumerator::GetDevice`), each
//! channel's scalar volume, 0.0 to 1.0 as the sound settings show it.

use windows::core::HSTRING;
use windows::Win32::{
    Media::Audio::{Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator},
    System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED},
};

/// The endpoint's volume.
fn volume_of(id: &str) -> Option<IAudioEndpointVolume> {
    // SAFETY: COM calls on this thread, which is initialized for them
    // first (nothing if it was already); every interface is released
    // when dropped.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = devices.GetDevice(&HSTRING::from(id)).ok()?;
        device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok()
    }
}

pub(super) fn read(id: &str) -> Option<Vec<f32>> {
    let volume = volume_of(id)?;
    // SAFETY: as in `volume_of`.
    unsafe {
        let channels = volume.GetChannelCount().ok()?;
        if channels == 0 {
            return None;
        }
        (0..channels)
            .map(|channel| volume.GetChannelVolumeLevelScalar(channel).ok())
            .collect()
    }
}

pub(super) fn set(id: &str, levels: &[f32]) -> bool {
    let Some(volume) = volume_of(id) else {
        return false;
    };
    // SAFETY: as in `volume_of`.
    unsafe {
        let Ok(channels) = volume.GetChannelCount() else {
            return false;
        };
        channels as usize == levels.len()
            && levels.iter().enumerate().all(|(channel, &level)| {
                volume
                    .SetChannelVolumeLevelScalar(channel as u32, level, std::ptr::null())
                    .is_ok()
            })
    }
}
