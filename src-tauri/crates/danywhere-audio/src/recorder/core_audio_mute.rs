//! DanyWhere: the default output device's mute through Core Audio, read and
//! set at once rather than through two osascript calls (about 0.22 s each,
//! measured on 2026-12-11), so a dictation's mute comes before its
//! microphone opens without delaying it (`dictation_start`). `None` and
//! `false` where the device has no main mute that can be read or set (some
//! HDMI and USB outputs): the caller falls back to osascript.

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_core_audio::{
    kAudioDevicePropertyMute, kAudioHardwarePropertyDefaultOutputDevice,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal,
    kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject, AudioObjectGetPropertyData,
    AudioObjectHasProperty, AudioObjectID, AudioObjectPropertyAddress, AudioObjectSetPropertyData,
};

/// The system's default output device, if there is one.
fn default_output() -> Option<AudioObjectID> {
    let address = AudioObjectPropertyAddress {
        mSelector: kAudioHardwarePropertyDefaultOutputDevice,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut device: AudioObjectID = 0;
    let mut size = std::mem::size_of::<AudioObjectID>() as u32;
    // SAFETY: `address` and `size` live for the call; `device` is a
    // `u32`, the size `size` says.
    let status = unsafe {
        AudioObjectGetPropertyData(
            kAudioObjectSystemObject as AudioObjectID,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut device).cast::<c_void>(),
        )
    };
    (status == 0 && device != 0).then_some(device)
}

/// The main mute of a device's output.
fn mute_address() -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: kAudioDevicePropertyMute,
        mScope: kAudioObjectPropertyScopeOutput,
        mElement: kAudioObjectPropertyElementMain,
    }
}

/// Whether the default output is muted; `None`: no device, or no main
/// mute on it.
pub(super) fn read() -> Option<bool> {
    let device = default_output()?;
    let address = mute_address();
    // SAFETY: `address` lives for the call.
    if !unsafe { AudioObjectHasProperty(device, NonNull::from(&address)) } {
        return None;
    }
    let mut muted: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: as in `default_output`; the mute is a `u32`.
    let status = unsafe {
        AudioObjectGetPropertyData(
            device,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut muted).cast::<c_void>(),
        )
    };
    (status == 0).then_some(muted != 0)
}

/// Mutes or unmutes the default output; whether it could.
pub(super) fn set(mute: bool) -> bool {
    let Some(device) = default_output() else {
        return false;
    };
    let address = mute_address();
    let value = u32::from(mute);
    // SAFETY: `address` and `value` live for the call; the mute is a `u32`.
    let status = unsafe {
        AudioObjectSetPropertyData(
            device,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            std::mem::size_of::<u32>() as u32,
            NonNull::from(&value).cast::<c_void>(),
        )
    };
    status == 0
}
