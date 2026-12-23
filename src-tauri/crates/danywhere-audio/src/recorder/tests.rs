use super::*;
use handy_recorder::testing::{FakeError, FakeMic};

// DanyWhere: lifting the mute while recording for the instruction
// sound, as pure steps of `MuteState`; the manager runs them under one
// lock, so an end of the recording between lifting and putting back
// decides in one order or the other, never in between.

/// Our mute is on; the system was not muted before.
fn muted() -> MuteState {
    MuteState {
        did_mute: true,
        prev_muted: Some(false),
        lifted: false,
    }
}

#[test]
fn a_lifted_mute_restores_the_sound_and_comes_back_after_it() {
    let mut state = muted();
    assert!(state.lift(), "the sound is restored for the sound");
    assert!(!state.lift(), "lifted once");
    assert!(state.put_back(), "muted again after it");
    assert!(!state.put_back(), "put back once");
    assert!(state.end(), "the end restores the sound");
}

#[test]
fn a_recording_that_ends_during_the_sound_leaves_the_system_unmuted() {
    let mut state = muted();
    assert!(state.lift());
    assert!(
        !state.end(),
        "the sound is restored already; nothing to do at the end"
    );
    assert!(!state.put_back(), "no mute once the recording ended");
    assert!(!state.did_mute);
}

#[test]
fn without_our_mute_nothing_is_lifted_or_put_back() {
    let mut state = MuteState::default();
    assert!(!state.lift());
    assert!(!state.put_back());
    assert!(!state.end());
}

#[test]
fn a_new_mute_forgets_a_lift_of_the_recording_before() {
    let mut state = muted();
    assert!(state.lift());
    assert!(!state.end());
    // The next recording mutes (`mute_for_recording`); the old sound's put back
    // comes late.
    state.did_mute = true;
    state.lifted = false;
    assert!(!state.put_back(), "the new mute is not touched");
    assert!(state.end());
}

// DanyWhere: the manager over a fake microphone (`AudioHost`).

#[test]
fn a_recording_gives_back_what_the_microphone_sent() {
    let mic = fake_microphone::mic();
    let rm = fake_microphone::manager(&mic, fake_microphone::settings());
    let readiness = rm
        .try_start_recording("transcribe", VadPolicy::Disabled, None)
        .expect("the recording starts");
    assert!(rm.is_recording());
    let speech = fake_microphone::speech(24_000);
    fake_microphone::play(&mic, &speech);
    assert!(readiness.wait(), "the first audio makes it ready");

    assert_eq!(fake_microphone::stop(&rm, &mic, "transcribe"), Some(speech));
    assert!(!rm.is_recording());
    // On demand, the microphone closes with the recording.
    assert!(!mic.is_streaming());
}

#[test]
fn a_microphone_without_access_fails_the_start_with_its_notice() {
    let mic = fake_microphone::mic();
    mic.fail_next_open(FakeError::PermissionDenied);
    let rm = fake_microphone::manager(&mic, fake_microphone::settings());
    let error = rm
        .try_start_recording("transcribe", VadPolicy::Disabled, None)
        .err()
        .expect("the start fails");
    assert_eq!(
        recording_notice_code(&error),
        NoticeCode::MicPermissionDenied
    );
    assert!(!rm.is_recording());
}

#[test]
fn a_stop_before_any_audio_ends_the_wait_for_readiness() {
    let mic = fake_microphone::mic();
    let rm = fake_microphone::manager(&mic, fake_microphone::settings());
    let readiness = rm
        .try_start_recording("transcribe", VadPolicy::Disabled, None)
        .expect("the recording starts");
    assert_eq!(
        fake_microphone::stop(&rm, &mic, "transcribe"),
        Some(Vec::new())
    );
    assert!(!readiness.wait(), "no audio came, so it never got ready");
}

/// A recorder error, without touching a device: the request is rejected
/// before one is opened.
fn recorder_error() -> handy_recorder::Error {
    let config = RecorderConfig {
        sample_rate: Some(0),
        ..RecorderConfig::speech()
    };
    match Recorder::<CaptureSink>::open(config) {
        Err(error) => error,
        Ok(_) => panic!("a 0 Hz output rate should be rejected"),
    }
}

#[test]
fn recorder_errors_are_classified_through_added_context() {
    let error = recorder_error();
    assert_eq!(error.kind(), ErrorKind::UnsupportedFormat);

    let wrapped = anyhow::Error::new(error).context("Failed to start recorder");
    assert_eq!(
        wrapped
            .downcast_ref::<handy_recorder::Error>()
            .map(handy_recorder::Error::kind),
        Some(ErrorKind::UnsupportedFormat)
    );
    assert_eq!(recording_notice_code(&wrapped), NoticeCode::RecordingFailed);
}

#[test]
fn errors_from_outside_the_recorder_are_unknown() {
    assert_eq!(
        recording_notice_code(&anyhow::anyhow!("Already recording")),
        NoticeCode::RecordingFailed
    );
}

#[test]
fn microphone_config_maps_the_selected_channel() {
    let all = microphone_config(None, None, false, 480);
    assert_eq!(all.channels, Channels::MixToMono);
    assert_eq!(all.sample_rate, Some(16_000));
    assert_eq!(all.frames_per_chunk, Some(480));

    let second = microphone_config(Some("id".into()), Some(1), false, 256);
    assert_eq!(second.channels, Channels::Only(1));
    assert_eq!(second.device.as_deref(), Some("id"));
    assert_eq!(second.frames_per_chunk, Some(256));
}

#[test]
fn microphone_config_takes_the_headset_only_in_airpods_mode() {
    assert!(!microphone_config(None, None, false, 480).take_headset);
    assert!(microphone_config(None, None, true, 480).take_headset);
}

// DanyWhere: which microphone a recording opens, among several fake
// ones (`fake_microphone::Microphones`).

const BUILT_IN: &str = "MacBook Pro Microphone";
const USB: &str = "USB Mic";
const DESK: &str = "Desk Mic";

/// The Mac's own microphone as the default, and a USB microphone.
fn built_in_and_usb() -> (fake_microphone::Microphones, FakeMic, FakeMic) {
    let microphones = fake_microphone::Microphones::with_default("built-in", BUILT_IN);
    let usb = microphones.plug("usb-7", USB, 1);
    let built_in = microphones.default_mic();
    (microphones, built_in, usb)
}

fn selecting(microphone: Option<&str>) -> AppSettings {
    let mut settings = fake_microphone::settings();
    settings.selected_microphone = microphone.map(str::to_string);
    settings
}

fn ids(expected: &[Option<&str>]) -> Vec<Option<String>> {
    expected.iter().map(|id| id.map(str::to_string)).collect()
}

fn start(rm: &AudioRecordingManager) {
    rm.try_start_recording("transcribe", VadPolicy::Disabled, None)
        .expect("the recording starts");
}

/// Waits until `done` holds, for 5 s at most.
fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Sends speech from `mic` and stops the recording: whether what came
/// out is what `mic` sent.
fn finish(rm: &AudioRecordingManager, mic: &FakeMic) -> bool {
    let speech = fake_microphone::speech(24_000);
    fake_microphone::play(mic, &speech);
    fake_microphone::stop(rm, mic, "transcribe") == Some(speech)
}

/// The values of a dictation's own profile that records from
/// `microphone` and, if `mutes`, mutes the system's sound.
fn own_profile(microphone: Option<&str>, mutes: bool) -> ProfileValues {
    let mut settings = selecting(microphone);
    settings.mute_while_recording = mutes;
    ProfileValues::from_settings(&settings)
}

#[test]
fn a_recording_with_its_own_profile_opens_that_profiles_microphone() {
    let (microphones, built_in, usb) = built_in_and_usb();
    let rm = microphones.manager(selecting(None));
    rm.try_start_recording(
        "transcribe",
        VadPolicy::Disabled,
        Some(own_profile(Some(USB), false)),
    )
    .expect("the recording starts");
    assert_eq!(microphones.opened(), ids(&[Some("usb-7")]));
    assert!(finish(&rm, &usb), "the profile's microphone recorded");

    // The next recording, without a profile of its own, takes the
    // stored microphone again.
    start(&rm);
    assert_eq!(microphones.opened(), ids(&[Some("usb-7"), None]));
    assert!(finish(&rm, &built_in), "the stored microphone recorded");
}

#[test]
fn a_recording_mutes_as_its_own_profile_says_until_it_ends() {
    let (microphones, built_in, _) = built_in_and_usb();
    let rm = microphones.manager(selecting(None));
    assert!(!rm.mutes_while_recording());
    rm.try_start_recording(
        "transcribe",
        VadPolicy::Disabled,
        Some(own_profile(None, true)),
    )
    .expect("the recording starts");
    assert!(rm.mutes_while_recording(), "the profile's switch");
    assert!(finish(&rm, &built_in));
    assert!(!rm.mutes_while_recording(), "the stored switch again");
}

#[test]
fn a_recording_that_fails_to_start_keeps_no_profile() {
    let (microphones, _, _) = built_in_and_usb();
    microphones.unplug(USB);
    let rm = microphones.manager(selecting(None));
    microphones
        .default_mic()
        .fail_next_open(FakeError::PermissionDenied);
    assert!(rm
        .try_start_recording(
            "transcribe",
            VadPolicy::Disabled,
            Some(own_profile(None, true)),
        )
        .is_err());
    assert!(!rm.mutes_while_recording());
}

#[test]
fn a_selected_microphone_is_opened_by_its_id() {
    let (microphones, _, usb) = built_in_and_usb();
    let rm = microphones.manager(selecting(Some(USB)));
    start(&rm);
    assert_eq!(microphones.opened(), ids(&[Some("usb-7")]));
    assert!(
        finish(&rm, &usb),
        "the recording came from the USB microphone"
    );
    assert!(microphones.forgotten().is_empty());
}

#[test]
fn a_missing_selected_microphone_records_from_the_default_and_is_forgotten() {
    let (microphones, built_in, _) = built_in_and_usb();
    microphones.unplug(USB);
    let rm = microphones.manager(selecting(Some(USB)));
    start(&rm);
    assert_eq!(microphones.times_listed(), 1);
    assert_eq!(microphones.opened(), ids(&[None]));
    assert!(finish(&rm, &built_in));
    assert_eq!(microphones.forgotten(), [USB]);
}

#[test]
fn a_failing_default_keeps_the_missing_microphone_selected() {
    let (microphones, built_in, _) = built_in_and_usb();
    microphones.unplug(USB);
    built_in.fail_next_open(FakeError::DeviceNotAvailable);
    let rm = microphones.manager(selecting(Some(USB)));
    let error = rm
        .try_start_recording("transcribe", VadPolicy::Disabled, None)
        .err()
        .expect("the start fails");
    assert_eq!(recording_notice_code(&error), NoticeCode::NoMicrophone);
    assert_eq!(microphones.times_listed(), 1);
    assert!(
        microphones.forgotten().is_empty(),
        "a fallback that failed keeps the choice"
    );
}

#[test]
fn a_list_that_fails_records_from_the_default_and_keeps_the_selection() {
    let (microphones, built_in, _) = built_in_and_usb();
    microphones.fail_listing();
    let rm = microphones.manager(selecting(Some(USB)));
    start(&rm);
    assert_eq!(microphones.times_listed(), 1);
    assert_eq!(microphones.opened(), ids(&[None]));
    assert!(finish(&rm, &built_in));
    assert!(
        microphones.forgotten().is_empty(),
        "the list may fail only for a moment"
    );
}

#[test]
fn the_clamshell_microphone_is_used_while_the_lid_is_closed() {
    let (microphones, _, _) = built_in_and_usb();
    let desk = microphones.plug("desk-3", DESK, 1);
    microphones.close_lid();
    let mut settings = selecting(Some(USB));
    settings.clamshell_microphone = Some(DESK.to_string());
    let rm = microphones.manager(settings);
    start(&rm);
    assert_eq!(microphones.opened(), ids(&[Some("desk-3")]));
    assert!(finish(&rm, &desk));
}

#[test]
fn with_the_lid_open_the_selected_microphone_is_used() {
    let (microphones, _, usb) = built_in_and_usb();
    microphones.plug("desk-3", DESK, 1);
    let mut settings = selecting(Some(USB));
    settings.clamshell_microphone = Some(DESK.to_string());
    let rm = microphones.manager(settings);
    start(&rm);
    assert_eq!(microphones.times_lid_asked(), 1);
    assert_eq!(microphones.opened(), ids(&[Some("usb-7")]));
    assert!(finish(&rm, &usb));
}

#[test]
fn the_lid_is_asked_about_only_with_a_clamshell_microphone_set() {
    let (microphones, _, usb) = built_in_and_usb();
    microphones.close_lid();
    let rm = microphones.manager(selecting(Some(USB)));
    start(&rm);
    assert_eq!(microphones.opened(), ids(&[Some("usb-7")]));
    assert_eq!(microphones.times_lid_asked(), 0);
    assert!(finish(&rm, &usb));
}

#[test]
fn a_missing_clamshell_microphone_records_from_the_default_not_the_selected_one() {
    // Today's behaviour: with the lid closed and the clamshell
    // microphone gone, the system default stands in, though the
    // selected microphone is there. Both choices are kept.
    let (microphones, built_in, _) = built_in_and_usb();
    microphones.close_lid();
    let mut settings = selecting(Some(USB));
    settings.clamshell_microphone = Some(DESK.to_string());
    let rm = microphones.manager(settings);
    start(&rm);
    assert_eq!(microphones.times_listed(), 1);
    assert_eq!(microphones.opened(), ids(&[None]));
    assert!(finish(&rm, &built_in));
    assert!(microphones.forgotten().is_empty());
}

#[test]
fn the_system_default_chosen_for_the_closed_lid_opens_without_a_search_by_name() {
    // "Default" is the device lists' name for the system's default, not a
    // device's: with the lid closed the default opens, not the selected
    // microphone, and no list is read for a device of that name.
    for stored in ["Default", "default"] {
        let (microphones, built_in, _) = built_in_and_usb();
        microphones.close_lid();
        let mut settings = selecting(Some(USB));
        settings.clamshell_microphone = Some(stored.to_string());
        let rm = microphones.manager(settings);
        start(&rm);
        assert_eq!(microphones.opened(), ids(&[None]), "{stored}");
        assert_eq!(microphones.times_listed(), 0, "{stored}");
        assert!(finish(&rm, &built_in));
        assert!(microphones.forgotten().is_empty());
    }
}

#[test]
fn the_system_default_of_the_closed_lid_leaves_the_open_one_alone() {
    let (microphones, _, usb) = built_in_and_usb();
    let mut settings = selecting(Some(USB));
    settings.clamshell_microphone = Some("Default".to_string());
    let rm = microphones.manager(settings);
    start(&rm);
    assert_eq!(microphones.opened(), ids(&[Some("usb-7")]));
    assert!(finish(&rm, &usb));
}

#[test]
fn a_found_microphone_opens_again_without_a_new_list() {
    let (microphones, _, usb) = built_in_and_usb();
    let rm = microphones.manager(selecting(Some(USB)));
    for _ in 0..2 {
        start(&rm);
        assert!(finish(&rm, &usb));
    }
    assert_eq!(microphones.opened(), ids(&[Some("usb-7"), Some("usb-7")]));
    assert_eq!(microphones.times_listed(), 1);
}

#[test]
fn an_unplugged_microphone_is_looked_up_again_and_the_default_stands_in() {
    let (microphones, built_in, usb) = built_in_and_usb();
    let rm = microphones.manager(selecting(Some(USB)));
    start(&rm);
    assert!(finish(&rm, &usb));
    microphones.unplug(USB);
    start(&rm);
    // The id found before fails, so it lists again and takes the default.
    assert_eq!(
        microphones.opened(),
        ids(&[Some("usb-7"), Some("usb-7"), None])
    );
    assert_eq!(microphones.times_listed(), 2);
    assert!(finish(&rm, &built_in));
    assert_eq!(microphones.forgotten(), [USB]);
}

#[test]
fn a_microphone_without_the_selected_channel_records_all_channels_mixed() {
    // The list says two channels, the device takes one: the second
    // channel, chosen there, isn't there when the stream opens.
    let microphones = fake_microphone::Microphones::with_default("built-in", BUILT_IN);
    let usb = microphones.plug("usb-7", USB, 2);
    let mut settings = selecting(Some(USB));
    settings.selected_channel = Some(1);
    let rm = microphones.manager(settings);
    start(&rm);
    assert_eq!(microphones.opened(), ids(&[Some("usb-7"), Some("usb-7")]));
    assert_eq!(
        microphones.channels_asked(),
        [Channels::Only(1), Channels::MixToMono]
    );
    assert!(finish(&rm, &usb));
}

/// A manager over `microphones` that keeps the USB microphone open.
fn always_on_usb(microphones: &fake_microphone::Microphones) -> AudioRecordingManager {
    let mut settings = selecting(Some(USB));
    settings.always_on_microphone = true;
    microphones.manager(settings)
}

/// Records speech from `mic`, fails `mic` and stops: what the stop gives
/// back. The speech is `fake_microphone::speech(24_000)`.
///
/// handy-recorder applies a start on its delivery thread; a failure
/// recorded before that ends the recording at once, empty (`late_start`).
/// So the failure comes once the recording has its first audio, and the
/// stop once the failed stream is released: a stop ahead of the failure
/// would end the recording as usual and leave the next start a stream
/// that is about to fail.
fn fail_while_recording(rm: &AudioRecordingManager, mic: &FakeMic) -> Option<Vec<f32>> {
    let readiness = rm
        .try_start_recording("transcribe", VadPolicy::Disabled, None)
        .expect("the recording starts");
    fake_microphone::play(mic, &fake_microphone::speech(24_000));
    assert!(readiness.wait(), "the recording got the audio");
    assert!(mic.report_error(FakeError::DeviceNotAvailable));
    wait_until("the failed stream is released", || !mic.is_streaming());
    fake_microphone::stop(rm, mic, "transcribe")
}

#[test]
fn a_microphone_that_fails_while_recording_keeps_the_audio_before_it_and_opens_again() {
    let (microphones, _, usb) = built_in_and_usb();
    let rm = always_on_usb(&microphones);
    assert_eq!(
        microphones.opened(),
        ids(&[Some("usb-7")]),
        "always on: opened at once"
    );
    assert_eq!(
        fail_while_recording(&rm, &usb),
        Some(fake_microphone::speech(24_000))
    );
    start(&rm);
    assert_eq!(
        microphones.opened(),
        ids(&[Some("usb-7"), Some("usb-7")]),
        "the failed stream opened again"
    );
    assert!(finish(&rm, &usb));
}

// DanyWhere: an always-on microphone that can't be opened at the start
// (none plugged in, access refused) doesn't stop the app from starting
// (review finding 8); the first recording opens it, or reports why not.
#[test]
fn an_always_on_microphone_that_cannot_open_at_the_start_opens_for_the_first_recording() {
    let mic = fake_microphone::mic();
    let mut settings = fake_microphone::settings();
    settings.always_on_microphone = true;
    let mut host = fake_microphone::host(&mic, settings);
    let refusing = Arc::new(AtomicBool::new(true));
    let open = Arc::clone(&host.open_recorder);
    let still_refusing = Arc::clone(&refusing);
    host.open_recorder = Arc::new(move |config, handler| {
        if still_refusing.load(Ordering::Acquire) {
            // A device the fake doesn't know fails as one that isn't there.
            fake_microphone::mic().open(
                RecorderConfig {
                    device: Some("not-plugged-in".into()),
                    ..config
                },
                Some(handler),
                Duration::from_secs(2),
            )
        } else {
            open(config, handler)
        }
    });

    let rm = AudioRecordingManager::with_host(host, Arc::new(|_| {}))
        .expect("the app starts without the microphone");

    refusing.store(false, Ordering::Release);
    start(&rm);
    assert!(finish(&rm, &mic));
}

// DanyWhere: a recording that broke off before it was stopped says how
// (`last_recording_fault`), so the dictation doesn't end as if nothing
// was said (review of 2026-12-05, finding 13).

#[test]
fn a_microphone_that_fails_while_recording_is_reported_and_the_next_recording_is_not() {
    let (microphones, _, usb) = built_in_and_usb();
    let rm = always_on_usb(&microphones);
    assert_eq!(
        fail_while_recording(&rm, &usb).map(|samples| samples.len()),
        Some(24_000),
        "the audio before the failure is kept"
    );
    assert_eq!(
        rm.last_recording_fault(),
        Some(RecordingFault::MicrophoneLost)
    );
    start(&rm);
    assert!(finish(&rm, &usb));
    assert_eq!(rm.last_recording_fault(), None, "ended as asked");
}

#[test]
fn a_stop_that_fails_is_reported_and_gives_back_nothing() {
    // The live feed hangs on the sink's thread, so the stop's request
    // never gets an answer (handy-recorder gives up after 2 s here).
    let mic = fake_microphone::mic();
    let entered = Arc::new(AtomicBool::new(false));
    let released = Arc::new(AtomicBool::new(false));
    let mut settings = fake_microphone::settings();
    // Always on: the stop leaves the stream open, so it doesn't wait for
    // the hung thread a second time.
    settings.always_on_microphone = true;
    let rm = {
        let (entered, released) = (Arc::clone(&entered), Arc::clone(&released));
        AudioRecordingManager::with_host(
            fake_microphone::host(&mic, settings),
            Arc::new(move |_frame: &[f32]| {
                entered.store(true, Ordering::Release);
                while !released.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }),
        )
        .expect("a manager over the fake microphone")
    };
    start(&rm);
    fake_microphone::play(&mic, &fake_microphone::speech(1_600));
    wait_until("the sink hangs in the live feed", || {
        entered.load(Ordering::Acquire)
    });

    let stopped = rm.stop_recording("transcribe", rm.cancel_generation());
    released.store(true, Ordering::Release);
    assert_eq!(stopped, Some(Vec::new()), "the recording is lost");
    assert_eq!(rm.last_recording_fault(), Some(RecordingFault::StopFailed));
}

#[test]
fn a_recording_stopped_as_asked_has_no_fault() {
    let mic = fake_microphone::mic();
    let rm = fake_microphone::manager(&mic, fake_microphone::settings());
    start(&rm);
    assert!(finish(&rm, &mic));
    assert_eq!(rm.last_recording_fault(), None);
}

// DanyWhere: another microphone chosen in the settings while a recording
// runs (`set_selected_microphone`, which stores the choice and then calls
// `update_selected_device`): the recording goes on with its microphone,
// and the next one opens the new one.

/// The Mac's own microphone and a USB one, with settings the test changes
/// as the settings page would; `always_on` keeps the stream open.
fn switching(
    always_on: bool,
) -> (
    fake_microphone::Microphones,
    FakeMic,
    FakeMic,
    Arc<Mutex<AppSettings>>,
    AudioRecordingManager,
) {
    let (microphones, built_in, usb) = built_in_and_usb();
    let mut settings = selecting(None);
    settings.always_on_microphone = always_on;
    let settings = Arc::new(Mutex::new(settings));
    let rm = microphones.manager_with(Arc::clone(&settings));
    (microphones, built_in, usb, settings, rm)
}

/// Chooses `microphone` while a recording runs, as the settings page does.
fn choose_while_recording(
    settings: &Arc<Mutex<AppSettings>>,
    rm: &AudioRecordingManager,
    microphone: &str,
) {
    settings.lock().unwrap().selected_microphone = Some(microphone.to_string());
    rm.update_selected_device()
        .expect("the choice is taken; it applies once the recording ends");
}

#[test]
fn a_microphone_chosen_while_recording_leaves_the_recording_whole() {
    for always_on in [false, true] {
        let (_, built_in, _, settings, rm) = switching(always_on);
        let readiness = rm
            .try_start_recording("transcribe", VadPolicy::Disabled, None)
            .expect("the recording starts");
        let before = fake_microphone::speech(24_000);
        fake_microphone::play(&built_in, &before);
        assert!(readiness.wait(), "the recording got the audio");

        choose_while_recording(&settings, &rm, USB);
        assert!(rm.is_recording(), "always_on={always_on}: still recording");
        let still_open = built_in.is_streaming();
        // What the user says after choosing: blocks the microphone takes.
        let after = fake_microphone::speech(8_000);
        let taken = after
            .chunks(160)
            .filter(|block| built_in.push(block))
            .count();

        let stopped = fake_microphone::stop(&rm, &built_in, "transcribe");
        assert_eq!(
            (stopped.as_ref().map(Vec::len), taken * 160, still_open),
            (Some(before.len() + after.len()), after.len(), true),
            "always_on={always_on}: (samples given back, samples taken after \
             the choice, the recording's microphone still open)"
        );
        assert_eq!(stopped, Some([before, after].concat()));
    }
}

#[test]
fn a_microphone_chosen_while_recording_is_opened_for_the_next_recording() {
    for always_on in [false, true] {
        let (microphones, built_in, usb, settings, rm) = switching(always_on);
        start(&rm);
        choose_while_recording(&settings, &rm, USB);
        assert_eq!(
            microphones.opened(),
            ids(&[None]),
            "always_on={always_on}: nothing opened during the recording"
        );
        assert!(finish(&rm, &built_in), "always_on={always_on}");

        start(&rm);
        assert_eq!(
            microphones.opened(),
            ids(&[None, Some("usb-7")]),
            "always_on={always_on}: the next recording opens the new one"
        );
        assert!(finish(&rm, &usb), "always_on={always_on}");
    }
}

#[test]
fn a_microphone_chosen_while_idle_opens_at_once_when_always_on() {
    let (microphones, _, usb, settings, rm) = switching(true);
    settings.lock().unwrap().selected_microphone = Some(USB.to_string());
    rm.update_selected_device().expect("the microphone changes");
    assert_eq!(microphones.opened(), ids(&[None, Some("usb-7")]));
    assert!(usb.is_streaming());
    start(&rm);
    assert!(finish(&rm, &usb));
}

// DanyWhere: cutting a recording in two while the microphone runs
// (`split_recording`), for the spoken instruction.

mod split {
    use super::*;
    use crate::audio_toolkit::vad::VadFrame;
    use std::sync::atomic::AtomicUsize;

    /// Samples per chunk: the frame of the fake host's detector
    /// (Earshot), which the microphone is opened with.
    const CHUNK: usize = 256;
    const BINDING: &str = "transcribe";

    /// The `i`-th sample of a ramp: every value differs, none is zero,
    /// each is exact in f32.
    fn ramp_at(i: usize) -> f32 {
        (i + 1) as f32 / 65_536.0
    }

    fn ramp(range: std::ops::Range<usize>) -> Vec<f32> {
        range.map(ramp_at).collect()
    }

    /// A manager over `host` whose live feed is written down.
    fn feeding(host: AudioHost) -> (AudioRecordingManager, Arc<Mutex<Vec<f32>>>) {
        let fed = Arc::new(Mutex::new(Vec::new()));
        let feed = Arc::clone(&fed);
        let rm = AudioRecordingManager::with_host(
            host,
            Arc::new(move |frame: &[f32]| feed.lock().unwrap().extend_from_slice(frame)),
        )
        .expect("a manager over the fake microphone");
        (rm, fed)
    }

    /// A manager over `mic` with the test settings, its live feed
    /// written down.
    fn manager(mic: &FakeMic) -> (AudioRecordingManager, Arc<Mutex<Vec<f32>>>) {
        feeding(fake_microphone::host(mic, fake_microphone::settings()))
    }

    /// Waits until the live feed has `samples` samples: the sink has
    /// had them (without VAD every sample is fed).
    fn wait_fed(fed: &Arc<Mutex<Vec<f32>>>, samples: usize) {
        wait_until("the sink got the audio", || {
            fed.lock().unwrap().len() >= samples
        });
    }

    fn start(rm: &AudioRecordingManager, policy: VadPolicy) -> RecordingReadiness {
        rm.try_start_recording(BINDING, policy, None)
            .expect("the recording starts")
    }

    #[test]
    fn the_split_gives_the_first_section_and_the_stop_the_second() {
        let mic = fake_microphone::mic();
        let (rm, fed) = manager(&mic);
        start(&rm, VadPolicy::Disabled);
        let first_len = CHUNK * 70;
        fake_microphone::play(&mic, &ramp(0..first_len));
        wait_fed(&fed, first_len);

        let first = rm.split_recording(BINDING).expect("the recording is cut");
        assert_eq!(first.samples, ramp(0..first_len));
        assert!(!first.input_silent);
        assert!(rm.is_recording(), "the recording goes on");

        let total = first_len + 17_000;
        fake_microphone::play(&mic, &ramp(first_len..total));
        assert_eq!(
            fake_microphone::stop(&rm, &mic, BINDING),
            Some(ramp(first_len..total))
        );
    }

    /// The app ends in the middle of a recording (`take_at_exit`): its
    /// audio is handed over whichever shortcut began it, once.
    #[test]
    fn at_the_app_s_end_the_running_recording_is_handed_over() {
        let mic = fake_microphone::mic();
        let (rm, fed) = manager(&mic);
        assert_eq!(rm.take_at_exit(), None, "nothing records");
        start(&rm, VadPolicy::Disabled);
        let cut = CHUNK * 70;
        fake_microphone::play(&mic, &ramp(0..cut));
        wait_fed(&fed, cut);
        rm.split_recording(BINDING).expect("the recording is cut");
        let total = cut + 17_000;
        fake_microphone::play(&mic, &ramp(cut..total));

        assert_eq!(
            fake_microphone::while_streaming(&mic, || rm.take_at_exit()),
            Some(ramp(cut..total)),
            "what was recorded since the cut"
        );
        assert!(!rm.is_recording());
        assert_eq!(rm.take_at_exit(), None);
        assert_eq!(rm.stop_recording(BINDING, rm.cancel_generation()), None);
    }

    #[test]
    fn no_sample_is_lost_or_doubled_while_the_microphone_sends_through_the_cut() {
        let mic = fake_microphone::mic();
        let (rm, fed) = manager(&mic);
        start(&rm, VadPolicy::Disabled);
        let split_done = Arc::new(AtomicBool::new(false));

        // The device's audio thread: 10 ms blocks, on and on, until well
        // after the cut.
        let pusher = {
            let mic = mic.clone();
            let split_done = Arc::clone(&split_done);
            std::thread::spawn(move || {
                let (mut sent, mut after_cut) = (0, 0);
                while after_cut < 120 && sent < 60_000 {
                    assert!(mic.push(&ramp(sent..sent + 160)));
                    sent += 160;
                    if split_done.load(Ordering::Acquire) {
                        after_cut += 1;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                sent
            })
        };
        wait_fed(&fed, 16_000);
        let first = rm.split_recording(BINDING).expect("the recording is cut");
        split_done.store(true, Ordering::Release);
        let sent = pusher.join().expect("the audio thread");
        let second = fake_microphone::stop(&rm, &mic, BINDING).expect("the second section");

        assert!(first.samples.len() >= 16_000 && second.len() >= 16_000);
        let mut both = first.samples.clone();
        both.extend_from_slice(&second);
        assert_eq!(
            both.len(),
            sent,
            "{} + {} samples",
            first.samples.len(),
            second.len()
        );
        assert!(
            both == ramp(0..sent),
            "the two sections are the ramp without a gap or a repeat"
        );
    }

    /// Speech where a frame's mean level is above 0.1, under a
    /// recording's real smoothing (pre-roll, onset, hangover); counts
    /// the frames it was given.
    struct LevelVad {
        frames: Arc<AtomicUsize>,
    }

    impl VoiceActivityDetector for LevelVad {
        fn push_frame<'a>(&'a mut self, frame: &'a [f32]) -> anyhow::Result<VadFrame<'a>> {
            self.frames.fetch_add(1, Ordering::AcqRel);
            let level = frame.iter().map(|s| s.abs()).sum::<f32>() / frame.len() as f32;
            Ok(if level > 0.1 {
                VadFrame::Speech(frame)
            } else {
                VadFrame::Noise
            })
        }

        fn frame_samples(&self) -> usize {
            CHUNK
        }
    }

    /// A manager over `mic` whose recordings run through [`LevelVad`],
    /// and the count of frames it saw.
    fn with_level_vad(
        mic: &FakeMic,
    ) -> (
        AudioRecordingManager,
        Arc<Mutex<Vec<f32>>>,
        Arc<AtomicUsize>,
    ) {
        let frames = Arc::new(AtomicUsize::new(0));
        let mut host = fake_microphone::host(mic, fake_microphone::settings());
        let seen = Arc::clone(&frames);
        host.create_vad = Arc::new(move || {
            Ok(capture_vad(smooth(Box::new(LevelVad {
                frames: Arc::clone(&seen),
            }))))
        });
        let (rm, fed) = feeding(host);
        (rm, fed, frames)
    }

    /// Three times a quarter second of speech-like sound, each followed
    /// by two seconds of silence: longer than VAD's pre-roll and
    /// hangover together, so some of it is dropped.
    fn speech_and_pauses() -> Vec<f32> {
        (0..3 * PERIOD)
            .map(|i| {
                if i % PERIOD < 4_000 {
                    0.5 * (((i % 100) as f32 / 50.0) - 1.0)
                } else {
                    0.0
                }
            })
            .collect()
    }

    const PERIOD: usize = 36_000;

    /// Plays `audio` and waits, every half second of it, until the
    /// detector had it: the device's ring holds two seconds.
    fn play_through(mic: &FakeMic, audio: &[f32], frames: &AtomicUsize, before: usize) {
        for (i, part) in audio.chunks(8_000).enumerate() {
            fake_microphone::play(mic, part);
            let played = before + i * 8_000 + part.len();
            wait_until("the detector had the audio", || {
                frames.load(Ordering::Acquire) >= played / CHUNK
            });
        }
    }

    #[test]
    fn with_vad_the_two_sections_hold_what_one_recording_would() {
        let audio = speech_and_pauses();

        let mic = fake_microphone::mic();
        let (rm, _, frames) = with_level_vad(&mic);
        start(&rm, VadPolicy::Offline);
        play_through(&mic, &audio, &frames, 0);
        let whole = fake_microphone::stop(&rm, &mic, BINDING).expect("the recording");
        assert!(
            whole.len() >= WHISPER_SAMPLE_RATE && whole.len() < audio.len(),
            "VAD kept some and dropped some: {} of {}",
            whole.len(),
            audio.len()
        );

        // Cut while the speech's onset is still pending, in the middle
        // of speech, and in the hangover after it.
        for cut_at in [PERIOD + 700, PERIOD + 2_000, PERIOD + 6_000] {
            let mic = fake_microphone::mic();
            let (rm, fed, frames) = with_level_vad(&mic);
            start(&rm, VadPolicy::Offline);
            play_through(&mic, &audio[..cut_at], &frames, 0);
            let first = rm.split_recording(BINDING).expect("the recording is cut");
            play_through(&mic, &audio[cut_at..], &frames, cut_at);
            let second = fake_microphone::stop(&rm, &mic, BINDING).expect("the second");

            // A section shorter than a second comes padded; what VAD
            // let through before the cut is what the live feed got.
            let kept = fed.lock().unwrap().clone();
            assert!(!kept.is_empty(), "cut at {cut_at}: the text kept speech");
            assert_eq!(first.samples[..kept.len()], kept[..], "cut at {cut_at}");
            assert!(first.samples[kept.len()..].iter().all(|&s| s == 0.0));
            let mut both = kept;
            both.extend_from_slice(&second);
            assert_eq!(both, whole, "cut at {cut_at}");
        }
    }

    #[test]
    fn the_live_stream_gets_only_the_first_section() {
        let mic = fake_microphone::mic();
        let (rm, fed) = manager(&mic);
        start(&rm, VadPolicy::Disabled);
        fake_microphone::play(&mic, &ramp(0..CHUNK * 70));
        wait_fed(&fed, CHUNK * 70);
        let first = rm.split_recording(BINDING).expect("the recording is cut");
        fake_microphone::play(&mic, &ramp(CHUNK * 70..CHUNK * 150));
        let second = fake_microphone::stop(&rm, &mic, BINDING).expect("the second");

        assert_eq!(second.len(), CHUNK * 80);
        assert_eq!(*fed.lock().unwrap(), first.samples);
    }

    #[test]
    fn the_cut_leaves_the_microphone_open_the_mute_alone_and_the_start_current() {
        let mic = fake_microphone::mic();
        let (rm, fed) = manager(&mic);
        let readiness = start(&rm, VadPolicy::Disabled);
        fake_microphone::play(&mic, &ramp(0..CHUNK * 70));
        wait_fed(&fed, CHUNK * 70);
        // As if the output had been muted for the recording; a system
        // muted before stays muted, so nothing here touches the Mac.
        *rm.mute_state.lock().unwrap() = MuteState {
            did_mute: true,
            prev_muted: Some(true),
            ..Default::default()
        };

        assert!(rm.split_recording(BINDING).is_some());
        let mute = *rm.mute_state.lock().unwrap();
        assert!(mute.did_mute, "the output stays muted");
        assert_eq!(mute.prev_muted, Some(true));
        assert!(mic.is_streaming(), "the microphone stays open");
        assert!(rm.is_recording());
        assert!(
            rm.is_recording_readiness_current(readiness.generation()),
            "the recording that started is still the one running"
        );
        fake_microphone::play(&mic, &ramp(0..CHUNK));
        assert!(fake_microphone::stop(&rm, &mic, BINDING).is_some());
    }

    #[test]
    fn cancelling_after_the_cut_discards_the_second_section() {
        let mic = fake_microphone::mic();
        let (rm, fed) = manager(&mic);
        start(&rm, VadPolicy::Disabled);
        fake_microphone::play(&mic, &ramp(0..CHUNK * 70));
        wait_fed(&fed, CHUNK * 70);
        assert!(rm.split_recording(BINDING).is_some());
        fake_microphone::play(&mic, &ramp(0..CHUNK * 10));

        rm.cancel_recording();
        assert!(!rm.is_recording());
        assert_eq!(rm.stop_recording(BINDING, rm.cancel_generation()), None);
        assert!(!mic.is_streaming(), "on demand, the microphone closes");
    }

    #[test]
    fn a_second_section_without_audio_stops_empty() {
        let mic = fake_microphone::mic();
        let (rm, fed) = manager(&mic);
        start(&rm, VadPolicy::Disabled);
        fake_microphone::play(&mic, &ramp(0..CHUNK * 70));
        wait_fed(&fed, CHUNK * 70);
        assert!(rm.split_recording(BINDING).is_some());
        assert_eq!(fake_microphone::stop(&rm, &mic, BINDING), Some(Vec::new()));
    }

    #[test]
    fn only_a_running_recording_of_that_shortcut_is_cut_and_only_once() {
        let mic = fake_microphone::mic();
        let (rm, fed) = manager(&mic);
        assert_eq!(rm.split_recording(BINDING), None, "nothing records");

        start(&rm, VadPolicy::Disabled);
        fake_microphone::play(&mic, &ramp(0..CHUNK * 70));
        wait_fed(&fed, CHUNK * 70);
        assert_eq!(rm.split_recording("other"), None, "another shortcut's");
        assert!(rm.split_recording(BINDING).is_some());
        assert_eq!(rm.split_recording(BINDING), None, "cut once already");
        assert!(fake_microphone::stop(&rm, &mic, BINDING).is_some());
        assert_eq!(rm.split_recording(BINDING), None, "stopped");
    }

    #[test]
    fn a_short_first_section_is_padded_as_a_short_recording_is() {
        let mic = fake_microphone::mic();
        let (rm, fed) = manager(&mic);
        start(&rm, VadPolicy::Disabled);
        fake_microphone::play(&mic, &ramp(0..CHUNK * 20));
        wait_fed(&fed, CHUNK * 20);
        let first = rm.split_recording(BINDING).expect("the recording is cut");
        assert_eq!(first.samples.len(), WHISPER_SAMPLE_RATE * 5 / 4);
        assert_eq!(first.samples[..CHUNK * 20], ramp(0..CHUNK * 20)[..]);
        assert!(first.samples[CHUNK * 20..].iter().all(|&s| s == 0.0));
        assert!(fake_microphone::stop(&rm, &mic, BINDING).is_some());
    }

    #[test]
    fn each_section_reports_digital_silence_of_its_own() {
        let mic = fake_microphone::mic();
        let (rm, fed) = manager(&mic);
        start(&rm, VadPolicy::Disabled);
        fake_microphone::play(&mic, &vec![0.0; CHUNK * 70]);
        wait_fed(&fed, CHUNK * 70);
        let first = rm.split_recording(BINDING).expect("the recording is cut");
        assert!(first.input_silent, "the text had only zeros");

        fake_microphone::play(&mic, &ramp(0..CHUNK * 70));
        assert!(fake_microphone::stop(&rm, &mic, BINDING).is_some());
        assert!(!rm.last_input_silent(), "the instruction had sound");
    }
}

mod arrival_gaps;
mod input_level;
mod late_start;
mod output_mute;

// DanyWhere: the mute of a dictation comes before its microphone opens
// (`dictation_start`, user 2026-12-11, question 262) and lasts until the
// recording ends.

/// A manager over `mic` whose system output is `output`; muting while
/// recording switched on.
fn muting_manager(mic: &FakeMic, output: &fake_microphone::FakeOutput) -> AudioRecordingManager {
    let mut settings = fake_microphone::settings();
    settings.mute_while_recording = true;
    let host = AudioHost {
        output_mute: output.port(),
        ..fake_microphone::host(mic, settings)
    };
    AudioRecordingManager::with_host(host, Arc::new(|_| {})).expect("a manager")
}

#[test]
fn a_mute_before_the_microphone_opens_lasts_until_the_recording_ends() {
    let mic = fake_microphone::mic();
    let output = fake_microphone::FakeOutput::default();
    let rm = muting_manager(&mic, &output);
    rm.mute_for_recording();
    assert!(output.is_muted(), "muted with the microphone still closed");
    rm.try_start_recording("transcribe", VadPolicy::Disabled, None)
        .expect("the recording starts");
    assert!(output.is_muted(), "opening the microphone keeps the mute");
    // Over a second, so the recording comes back unpadded.
    let speech = fake_microphone::speech(24_000);
    fake_microphone::play(&mic, &speech);
    assert_eq!(fake_microphone::stop(&rm, &mic, "transcribe"), Some(speech));
    assert_eq!(
        output.changes(),
        vec![true, false],
        "muted once, restored once"
    );
}

#[test]
fn a_mute_taken_back_before_the_microphone_opened_restores_the_sound() {
    let mic = fake_microphone::mic();
    let output = fake_microphone::FakeOutput::default();
    let rm = muting_manager(&mic, &output);
    rm.mute_for_recording();
    rm.remove_mute();
    assert_eq!(output.changes(), vec![true, false]);
}

#[test]
fn a_mute_of_an_output_muted_before_leaves_it_muted() {
    let mic = fake_microphone::mic();
    let output = fake_microphone::FakeOutput::muted_before();
    let rm = muting_manager(&mic, &output);
    rm.mute_for_recording();
    rm.try_start_recording("transcribe", VadPolicy::Disabled, None)
        .expect("the recording starts");
    fake_microphone::play(&mic, &fake_microphone::speech(12_000));
    let _ = fake_microphone::stop(&rm, &mic, "transcribe");
    rm.remove_mute();
    assert!(output.is_muted(), "the user's own mute stays");
    assert_eq!(output.changes(), vec![true]);
}

#[test]
fn a_second_mute_of_the_same_recording_changes_nothing() {
    let mic = fake_microphone::mic();
    let output = fake_microphone::FakeOutput::default();
    let rm = muting_manager(&mic, &output);
    rm.mute_for_recording();
    rm.mute_for_recording();
    rm.remove_mute();
    assert_eq!(output.changes(), vec![true, false]);
}

/// DanyWhere: the recorder's lines of a recording a tap-through key's press
/// started secretly (`danywhere_core::tapped_key_log`): held, none reaches
/// the log on any level, and a tap forgets them; a hold writes them out.
#[test]
fn the_lines_of_a_tapped_keys_recording_are_held() {
    use danywhere_core::{log_capture, tapped_key_log};
    log_capture::start();
    let mic = fake_microphone::mic();
    let rm = fake_microphone::manager(&mic, fake_microphone::settings());
    let before = log_capture::mine().len();

    tapped_key_log::begin();
    tap(&rm, &mic);
    tapped_key_log::forget();
    let tapped: Vec<String> = log_capture::mine().into_iter().skip(before).collect();
    assert!(tapped.is_empty(), "{tapped:#?}");

    tapped_key_log::begin();
    tap(&rm, &mic);
    tapped_key_log::write_out();
    let held: Vec<String> = log_capture::mine().into_iter().skip(before).collect();
    assert!(
        held.iter()
            .any(|line| line.contains("Microphone stream initialized")),
        "{held:#?}"
    );
    assert!(
        held.iter()
            .any(|line| line.contains("Recording requested for binding transcribe")),
        "{held:#?}"
    );
    assert!(
        held.iter().any(|line| line.contains("VAD at stop")),
        "{held:#?}"
    );
    assert!(
        held.iter()
            .all(|line| line.starts_with(tapped_key_log::HELD_MARK)),
        "{held:#?}"
    );
}

/// A tapped key's recording on `rm`: started, and dropped while `mic`
/// delivers, as a microphone does.
fn tap(rm: &AudioRecordingManager, mic: &FakeMic) {
    // With voice activity detection, which says at the stop what it
    // still held back ("VAD at stop"), whether a voice was heard.
    rm.try_start_recording("transcribe", VadPolicy::Offline, None)
        .expect("the recording starts");
    fake_microphone::play(mic, &fake_microphone::speech(4_800));
    let dropped = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !dropped.load(Ordering::Acquire) {
                mic.push(&[]);
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        rm.cancel_recording();
        dropped.store(true, Ordering::Release);
    });
}

/// DanyWhere: a microphone that couldn't start is the person's to look at
/// where the device or the system said no (busy, another platform error),
/// ours where our own recorder failed (a format it can't give, an error
/// that isn't the recorder's), which sorts its notice.
#[test]
fn a_start_that_failed_says_whether_the_device_or_our_recorder_failed() {
    for (fake, expected) in [
        (FakeError::DeviceBusy, NoticeOrigin::Microphone),
        (FakeError::Other, NoticeOrigin::Microphone),
        (FakeError::PermissionDenied, NoticeOrigin::Microphone),
    ] {
        let mic = fake_microphone::mic();
        mic.fail_next_open(fake);
        let rm = fake_microphone::manager(&mic, fake_microphone::settings());
        let error = rm
            .try_start_recording("transcribe", VadPolicy::Disabled, None)
            .err()
            .expect("the start fails");
        assert_eq!(recording_failure_origin(&error), expected, "{fake:?}");
    }
    let format = anyhow::Error::new(recorder_error()).context("Failed to start recorder");
    assert_eq!(recording_failure_origin(&format), NoticeOrigin::Recorder);
    assert_eq!(
        recording_failure_origin(&anyhow::anyhow!("Already recording")),
        NoticeOrigin::Recorder
    );
}

/// DanyWhere: a recording that broke off because handy-recorder failed
/// while it ran is the microphone's where the device went, ours where the
/// library's own processing failed or its sink stalled, as at a start
/// (`recording_failure_origin`); so the dictation's notice offers a report
/// only for ours.
#[test]
fn a_recording_broken_off_by_our_recorder_is_ours_by_the_microphone_theirs() {
    for kind in [
        ErrorKind::DeviceLost,
        ErrorKind::StreamInvalidated,
        ErrorKind::Stalled,
        ErrorKind::Backend,
        ErrorKind::DeviceUnavailable,
    ] {
        assert_eq!(
            fault_of_failure(kind),
            RecordingFault::MicrophoneLost,
            "{kind:?}"
        );
    }
    for kind in [
        ErrorKind::Processing,
        ErrorKind::SinkStalled,
        ErrorKind::StopFromSink,
        ErrorKind::UnsupportedFormat,
    ] {
        assert_eq!(
            fault_of_failure(kind),
            RecordingFault::RecorderFailed,
            "{kind:?}"
        );
    }
}
