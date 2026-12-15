//! DanyWhere: an output device's mute through Core Audio, read and set at
//! once rather than through two osascript calls (about 0.22 s each,
//! measured on 2026-12-11), so a dictation's mute comes before its
//! microphone opens without delaying it (`dictation_start`). The device is
//! known by its UID, so the sound goes back to the device that was muted
//! even when another output is the default by then. A default output
//! without a main mute that can be read and set (some HDMI and USB
//! outputs) is reached through osascript instead, which knows only the
//! default output.

use std::ffi::c_void;
use std::process::Command;
use std::ptr::NonNull;

use objc2_core_audio::{
    kAudioDevicePropertyDeviceUID, kAudioDevicePropertyMute,
    kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyElementMain,
    kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject,
    AudioObjectGetPropertyData, AudioObjectHasProperty, AudioObjectID, AudioObjectPropertyAddress,
    AudioObjectSetPropertyData,
};
use objc2_core_foundation::{CFRetained, CFString};

use super::osascript_mute;
use crate::recorder::input_level::system::macos::device_of;

/// The system's default output device, if there is one.
fn default_device() -> Option<AudioObjectID> {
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

/// A device's UID.
fn uid_of(device: AudioObjectID) -> Option<String> {
    let address = AudioObjectPropertyAddress {
        mSelector: kAudioDevicePropertyDeviceUID,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut uid: *const CFString = std::ptr::null();
    let mut size = std::mem::size_of::<*const CFString>() as u32;
    // SAFETY: `address`, `size` and `uid` live for the call; the answer is
    // a CFStringRef, a pointer's size, which the caller owns.
    let status = unsafe {
        AudioObjectGetPropertyData(
            device,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut uid).cast::<c_void>(),
        )
    };
    if status != 0 {
        return None;
    }
    // SAFETY: a CFStringRef Core Audio handed over with +1 retain count,
    // released when the `CFRetained` drops.
    let uid = unsafe { CFRetained::from_raw(NonNull::new(uid.cast_mut())?) };
    let uid = uid.to_string();
    (!uid.is_empty()).then_some(uid)
}

/// The main mute of a device's output.
fn mute_address() -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: kAudioDevicePropertyMute,
        mScope: kAudioObjectPropertyScopeOutput,
        mElement: kAudioObjectPropertyElementMain,
    }
}

fn has_mute(device: AudioObjectID) -> bool {
    let address = mute_address();
    // SAFETY: `address` lives for the call.
    unsafe { AudioObjectHasProperty(device, NonNull::from(&address)) }
}

fn read_device(device: AudioObjectID) -> Option<bool> {
    if !has_mute(device) {
        return None;
    }
    let address = mute_address();
    let mut muted: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: as in `default_device`; the mute is a `u32`.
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

/// The default output: by its UID where Core Audio reads its main mute,
/// else through osascript where that reads one.
pub(super) fn default_output() -> Option<String> {
    if let Some(device) = default_device() {
        if read_device(device).is_some() {
            if let Some(uid) = uid_of(device) {
                return Some(format!("coreaudio:{uid}"));
            }
        }
    }
    read_osascript().map(|_| "osascript:default".to_string())
}

/// Whether the device of `uid` is muted; `None`: it is away, or has no
/// main mute.
pub(super) fn read(uid: &str) -> Option<bool> {
    read_device(device_of(uid)?)
}

/// Mutes or unmutes the device of `uid`; whether it could.
pub(super) fn set(uid: &str, mute: bool) -> bool {
    let Some(device) = device_of(uid) else {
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

pub(super) fn read_osascript() -> Option<bool> {
    let out = Command::new("osascript")
        .args(["-e", "output muted of (get volume settings)"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    osascript_mute(&String::from_utf8_lossy(&out.stdout))
}

pub(super) fn set_osascript(mute: bool) -> bool {
    let script = format!("set volume output muted {mute}");
    Command::new("osascript")
        .args(["-e", &script])
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}
