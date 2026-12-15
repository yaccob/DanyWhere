//! DanyWhere: a microphone's input level through Core Audio, as the
//! output's mute (`output_mute::system`): the device by its UID (what the
//! recorder's id `coreaudio:<UID>` names), its `kAudioDevicePropertyVolumeScalar`
//! in the input scope: the main element where the device has one that can
//! be set, else each channel's (elements 1, 2, …). A device with neither
//! (many USB microphones) has no level.

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_core_audio::{
    kAudioDevicePropertyVolumeScalar, kAudioHardwarePropertyTranslateUIDToDevice,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal,
    kAudioObjectPropertyScopeInput, kAudioObjectSystemObject, AudioObjectGetPropertyData,
    AudioObjectHasProperty, AudioObjectID, AudioObjectIsPropertySettable,
    AudioObjectPropertyAddress, AudioObjectSetPropertyData,
};
use objc2_core_foundation::CFString;

/// Channels past this are not looked for.
const MOST_CHANNELS: u32 = 32;

/// The device whose UID is `uid`, if there is one (also the output
/// whose mute `output_mute` gives back).
pub(crate) fn device_of(uid: &str) -> Option<AudioObjectID> {
    let address = AudioObjectPropertyAddress {
        mSelector: kAudioHardwarePropertyTranslateUIDToDevice,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let uid = CFString::from_str(uid);
    let qualifier: *const CFString = &*uid;
    let mut device: AudioObjectID = 0;
    let mut size = std::mem::size_of::<AudioObjectID>() as u32;
    // SAFETY: `address`, `qualifier` (a CFStringRef, which `uid` keeps
    // alive), `size` and `device` live for the call; the qualifier's size
    // is a pointer's, the answer a `u32`, the size `size` says.
    let status = unsafe {
        AudioObjectGetPropertyData(
            kAudioObjectSystemObject as AudioObjectID,
            NonNull::from(&address),
            std::mem::size_of::<*const CFString>() as u32,
            (&qualifier as *const *const CFString).cast::<c_void>(),
            NonNull::from(&mut size),
            NonNull::from(&mut device).cast::<c_void>(),
        )
    };
    (status == 0 && device != 0).then_some(device)
}

fn volume_address(element: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: kAudioDevicePropertyVolumeScalar,
        mScope: kAudioObjectPropertyScopeInput,
        mElement: element,
    }
}

/// Whether `device` has a volume at `element` that can be set.
fn settable(device: AudioObjectID, element: u32) -> bool {
    let address = volume_address(element);
    // SAFETY: `address` lives for the call.
    if !unsafe { AudioObjectHasProperty(device, NonNull::from(&address)) } {
        return false;
    }
    // Core Foundation's `Boolean`, a `u8`.
    let mut settable: u8 = 0;
    // SAFETY: `address` and `settable` live for the call.
    let status = unsafe {
        AudioObjectIsPropertySettable(
            device,
            NonNull::from(&address),
            NonNull::from(&mut settable),
        )
    };
    status == 0 && settable != 0
}

/// The elements whose volume is the device's level: the main one, or the
/// channels'.
fn elements(device: AudioObjectID) -> Vec<u32> {
    if settable(device, kAudioObjectPropertyElementMain) {
        return vec![kAudioObjectPropertyElementMain];
    }
    (1..=MOST_CHANNELS)
        .take_while(|&element| settable(device, element))
        .collect()
}

fn read_element(device: AudioObjectID, element: u32) -> Option<f32> {
    let address = volume_address(element);
    let mut level: f32 = 0.0;
    let mut size = std::mem::size_of::<f32>() as u32;
    // SAFETY: as in `device_of`; the volume is an `f32`.
    let status = unsafe {
        AudioObjectGetPropertyData(
            device,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut level).cast::<c_void>(),
        )
    };
    (status == 0).then_some(level)
}

fn set_element(device: AudioObjectID, element: u32, level: f32) -> bool {
    let address = volume_address(element);
    // SAFETY: `address` and `level` live for the call; the volume is an
    // `f32`.
    let status = unsafe {
        AudioObjectSetPropertyData(
            device,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            std::mem::size_of::<f32>() as u32,
            NonNull::from(&level).cast::<c_void>(),
        )
    };
    status == 0
}

pub(super) fn read(uid: &str) -> Option<Vec<f32>> {
    let device = device_of(uid)?;
    let elements = elements(device);
    if elements.is_empty() {
        return None;
    }
    elements
        .into_iter()
        .map(|element| read_element(device, element))
        .collect()
}

pub(super) fn set(uid: &str, levels: &[f32]) -> bool {
    let Some(device) = device_of(uid) else {
        return false;
    };
    let elements = elements(device);
    elements.len() == levels.len()
        && elements
            .into_iter()
            .zip(levels)
            .all(|(element, &level)| set_element(device, element, level))
}
