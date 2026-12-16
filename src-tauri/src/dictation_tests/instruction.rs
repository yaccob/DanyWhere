//! DanyWhere: the building blocks of a dictation with a spoken instruction
//! (`dictation_flow::instruction`) over the fakes of a whole dictation.
//! Moved here from `instruction`'s tests in step 1g of the backend rework,
//! unchanged but for their paths.

use std::sync::Arc;

use super::fakes::{Event, FakePorts, Gate, Script, SAMPLES};
use danywhere_core::dictation_flow::instruction::*;
use danywhere_core::dictation_flow::ports::{Recording, Transcribe};
use danywhere_core::language_decision::{LanguageDecision, LanguageSource};
use danywhere_core::settings::AppSettings;
use danywhere_core::transcription_result::Transcription;
use std::sync::{mpsc, Mutex};
use std::time::Duration;

const BINDING: &str = "transcribe";
const LONG: Duration = Duration::from_secs(5);

fn recording(len: usize) -> Recording {
    Recording {
        samples: vec![0.1; len],
        input_silent: false,
        speech: len > 0,
        timeline: Default::default(),
    }
}

fn detected(language: &str) -> Option<LanguageDecision> {
    Some(LanguageDecision {
        language: Some(language.to_string()),
        source: LanguageSource::Detected,
    })
}

/// A text section of a second, whose transcription waits for `gate`.
fn held(gate: &Gate) -> FakePorts {
    FakePorts::new(Script {
        split: Some(recording(SAMPLES)),
        hold_text_section: Some(gate.clone()),
        ..Default::default()
    })
}

/// An `on_ready` that reports on the returned channel.
fn reporting() -> (impl FnOnce() + Send + 'static, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    (
        move || {
            let _ = tx.send(());
        },
        rx,
    )
}

/// Cuts on a thread of its own: a cut that waited for the
/// transcription fails the test instead of hanging it.
fn split_in_time(ports: &FakePorts, on_ready: impl FnOnce() + Send + 'static) -> TextTranscription {
    let (tx, rx) = mpsc::channel();
    let ports = ports.clone();
    std::thread::spawn(move || {
        let _ = tx.send(split_dictation(
            &ports,
            BINDING,
            AppSettings::default(),
            on_ready,
        ));
    });
    rx.recv_timeout(LONG)
        .expect("the cut returns without waiting for the transcription")
        .expect("there was a recording to cut")
}

#[test]
fn the_text_section_is_transcribed_in_the_background_without_sound_or_overlay() {
    let gate = Gate::default();
    let ports = held(&gate);
    let (on_ready, ready) = reporting();
    let text = split_in_time(&ports, on_ready);

    assert!(
        ports.wait_for(&Event::TranscribeTextSection { samples: SAMPLES }, LONG),
        "the transcription started"
    );
    assert!(!text.is_ready(), "the transcription is held");
    assert!(ready.try_recv().is_err());

    gate.open();
    ready.recv_timeout(LONG).expect("its end is reported");
    assert!(text.is_ready());
    let done = danywhere_core::runtime::block_on(text.wait());
    assert_eq!(done.transcription.expect("a transcript").text, "hello");
    assert_eq!(done.recording, recording(SAMPLES));
    assert_eq!(
        ports.take_events(),
        [
            Event::SplitRecording,
            Event::TranscribeTextSection { samples: SAMPLES },
        ],
        "no stop sound, no tray, no overlay, the live stream left to the transcription"
    );
}

#[test]
fn nothing_to_cut_starts_no_transcription() {
    let ports = FakePorts::new(Script::default());
    let (on_ready, ready) = reporting();
    assert!(split_dictation(&ports, BINDING, AppSettings::default(), on_ready).is_none());
    assert_eq!(ports.take_events(), [Event::SplitRecording]);
    assert!(ready.recv_timeout(Duration::from_millis(200)).is_err());
}

#[test]
fn an_empty_text_section_ends_the_live_stream_and_is_ready_at_once() {
    let ports = FakePorts::new(Script {
        split: Some(recording(0)),
        ..Default::default()
    });
    let (on_ready, ready) = reporting();
    let text = split_dictation(&ports, BINDING, AppSettings::default(), on_ready).expect("a cut");
    assert!(text.is_ready());
    ready.recv_timeout(LONG).expect("its end is reported");
    let done = danywhere_core::runtime::block_on(text.wait());
    assert_eq!(done.transcription.expect("no error").text, "");
    assert_eq!(
        ports.take_events(),
        [Event::SplitRecording, Event::CancelStream]
    );
}

#[test]
fn a_discarded_text_transcription_neither_waits_nor_reports() {
    let gate = Gate::default();
    let ports = held(&gate);
    let (on_ready, ready) = reporting();
    let text = split_in_time(&ports, on_ready);
    assert!(ports.wait_for(&Event::TranscribeTextSection { samples: SAMPLES }, LONG));

    let (tx, discarded) = mpsc::channel();
    std::thread::spawn(move || {
        text.discard();
        let _ = tx.send(());
    });
    discarded
        .recv_timeout(LONG)
        .expect("discarding doesn't wait for the transcription");

    // The transcription runs to its end; its result goes nowhere.
    gate.open();
    assert!(
        ready.recv_timeout(Duration::from_millis(300)).is_err(),
        "a discarded text is never reported ready"
    );
}

#[test]
fn the_instruction_is_transcribed_only_after_the_text() {
    let gate = Gate::default();
    let ports = held(&gate);
    let text = split_in_time(&ports, || {});
    let instruction = Event::TranscribeInstruction {
        samples: 8_000,
        load_end_model: true,
    };

    let finishing = {
        let ports = ports.clone();
        std::thread::spawn(move || {
            danywhere_core::runtime::block_on(finish_split(
                &ports,
                text,
                recording(8_000),
                &AppSettings::default(),
                true,
            ))
            .expect("not cancelled")
        })
    };
    assert!(
        !ports.wait_for(&instruction, Duration::from_millis(300)),
        "the model is busy with the text"
    );
    gate.open();
    let done = finishing.join().expect("finishing");

    assert_eq!(done.text.transcription.expect("the text").text, "hello");
    assert_eq!(
        done.instruction
            .transcription
            .expect("the instruction")
            .text,
        "translate it into Polish"
    );
    assert_eq!(done.instruction.recording, recording(8_000));
    assert_eq!(
        ports.take_events(),
        [
            Event::SplitRecording,
            Event::TranscribeTextSection { samples: SAMPLES },
            instruction,
        ]
    );
}

/// DanyWhere (review of 2026-11-26, finding 7): ✕ or Escape while the
/// end waits for the text: the instruction isn't transcribed any more.
#[test]
fn a_cancel_while_the_text_is_transcribed_transcribes_no_instruction() {
    let gate = Gate::default();
    let ports = held(&gate);
    let text = split_in_time(&ports, || {});
    assert!(ports.wait_for(&Event::TranscribeTextSection { samples: SAMPLES }, LONG));
    let finishing = {
        let ports = ports.clone();
        std::thread::spawn(move || {
            let _ = danywhere_core::runtime::block_on(finish_split(
                &ports,
                text,
                recording(8_000),
                &AppSettings::default(),
                false,
            ));
        })
    };
    ports.cancel();
    gate.open();
    finishing.join().expect("finishing");
    assert_eq!(
        ports.take_events(),
        [
            Event::SplitRecording,
            Event::TranscribeTextSection { samples: SAMPLES },
        ],
        "no instruction transcribed after the cancel"
    );
}

#[test]
fn the_instruction_keeps_the_language_it_was_heard_in() {
    // Language "automatic": a German text, an English instruction.
    let ports = FakePorts::new(Script {
        split: Some(recording(SAMPLES)),
        text_language: detected("de"),
        instruction_language: detected("en"),
        ..Default::default()
    });
    let text = split_dictation(&ports, BINDING, AppSettings::default(), || {}).expect("a cut");
    let done = danywhere_core::runtime::block_on(finish_split(
        &ports,
        text,
        recording(8_000),
        &AppSettings::default(),
        false,
    ))
    .expect("not cancelled");
    assert_eq!(
        done.text.transcription.expect("the text").language,
        detected("de")
    );
    assert_eq!(
        done.instruction
            .transcription
            .expect("the instruction")
            .language,
        detected("en"),
        "not the text's language"
    );
}

#[test]
fn an_instruction_without_audio_is_not_transcribed() {
    let ports = FakePorts::new(Script {
        split: Some(recording(SAMPLES)),
        ..Default::default()
    });
    let text = split_dictation(&ports, BINDING, AppSettings::default(), || {}).expect("a cut");
    let done = danywhere_core::runtime::block_on(finish_split(
        &ports,
        text,
        recording(0),
        &AppSettings::default(),
        false,
    ))
    .expect("not cancelled");
    assert_eq!(done.text.transcription.expect("the text").text, "hello");
    assert_eq!(done.instruction.transcription.expect("no error").text, "");
    assert_eq!(
        ports.take_events(),
        [
            Event::SplitRecording,
            Event::TranscribeTextSection { samples: SAMPLES },
        ]
    );
}

/// DanyWhere (strand Z1): only the hangover of the text, or a cough:
/// Whisper would make a sentence up from it, and the model follow it.
#[test]
fn an_instruction_in_which_no_speech_was_heard_is_not_transcribed() {
    let ports = FakePorts::new(Script::default());
    let quiet = Recording {
        speech: false,
        ..recording(8_000)
    };
    let done = transcribe_instruction(&ports, quiet.clone(), &AppSettings::default(), false);
    assert_eq!(done.transcription.expect("no error").text, "");
    assert_eq!(done.recording, quiet, "its audio stays with it");
    assert_eq!(ports.take_events(), []);
}

#[test]
fn the_instruction_never_comes_from_the_live_decode() {
    let ports = FakePorts::new(Script::default());
    let done = transcribe_instruction(&ports, recording(8_000), &AppSettings::default(), false);
    assert_eq!(
        done.transcription.expect("the instruction").text,
        "translate it into Polish"
    );
    assert_eq!(
        ports.take_events(),
        [Event::TranscribeInstruction {
            samples: 8_000,
            load_end_model: false,
        }]
    );
}

#[test]
fn a_failed_instruction_transcription_is_reported_with_its_audio() {
    let ports = FakePorts::new(Script {
        instruction: Err("the model failed".to_string()),
        ..Default::default()
    });
    let done = transcribe_instruction(&ports, recording(8_000), &AppSettings::default(), false);
    let error = done.transcription.err().expect("an error");
    assert!(error.to_string().contains("the model failed"));
    assert_eq!(done.recording, recording(8_000));
}

/// Writes down the dictation's values its text section was
/// transcribed with: the language of its settings.
#[derive(Clone, Default)]
struct ValuesSeen(Arc<Mutex<Vec<String>>>);

impl Transcribe for ValuesSeen {
    fn stop_recording(&self, _binding_id: &str) -> Option<Recording> {
        None
    }
    fn cancel_stream(&self) {}
    fn transcribe(
        &self,
        _samples: Vec<f32>,
        _settings: &AppSettings,
        _load: bool,
    ) -> anyhow::Result<Transcription> {
        anyhow::bail!("not here")
    }
    fn split_recording(&self, _binding_id: &str) -> Option<Recording> {
        Some(recording(SAMPLES))
    }
    fn transcribe_text_section(
        &self,
        _samples: Vec<f32>,
        settings: &AppSettings,
    ) -> anyhow::Result<Transcription> {
        self.0
            .lock()
            .unwrap()
            .push(settings.selected_language.clone());
        anyhow::bail!("values written down")
    }
    fn transcribe_instruction(
        &self,
        _samples: Vec<f32>,
        _settings: &AppSettings,
        _load: bool,
    ) -> anyhow::Result<Transcription> {
        anyhow::bail!("not here")
    }
    fn release_model(&self) {}
}

#[test]
fn the_text_is_transcribed_with_the_settings_that_applied_at_the_cut() {
    let mut settings = danywhere_core::settings::get_default_settings();
    settings.selected_language = "pl".to_string();
    let ports = ValuesSeen::default();
    let text = split_dictation(&ports, BINDING, settings, || {}).expect("a cut");
    let _ = danywhere_core::runtime::block_on(text.wait());
    assert_eq!(*ports.0.lock().unwrap(), ["pl"]);
}

// ---- A pause before the instruction is no dictation ----------------------

/// 32 ms of audio at 16 kHz: one frame of the voice activity detector.
const FRAME: usize = 512;

/// A text section of `len` samples, padded as a short one is, in which the
/// detector heard a voice in `voiced` frames at its middle (the frames that
/// set it off and those after them), and in none of the others: the
/// prefill and the hangover around them.
fn section_with_voice(len: usize, voiced: usize) -> Recording {
    let mut timeline = danywhere_core::piece_cuts::Timeline::default();
    let voice_from = len / 2;
    let mut at = 0;
    while at < len {
        let end = (at + FRAME).min(len);
        let voiced_here = at >= voice_from && at < voice_from + voiced * FRAME;
        timeline.note(1_000 + (at / 16) as i64, at);
        timeline.note_kept(at..end, voiced_here);
        at = end;
    }
    Recording {
        samples: vec![0.01; len],
        input_silent: false,
        speech: voiced > 0,
        timeline,
    }
}

/// A fake model that makes a word up from whatever it is given, as
/// Whisper does from a pause: "hello" ([`Script`]'s transcription).
fn inventing(text: Recording) -> FakePorts {
    FakePorts::new(Script {
        split: Some(text),
        ..Default::default()
    })
}

/// The text section of `text`, cut and waited for.
fn text_heard(ports: &FakePorts) -> TranscribedSection {
    let text = split_dictation(ports, BINDING, AppSettings::default(), || {}).expect("a cut");
    danywhere_core::runtime::block_on(text.wait())
}

/// The user's second try (2026-12-16): 1.3 s between the start and the
/// instruction's key in which he said nothing; the detector heard no voice
/// in it, only what it keeps around a noise. Today the model got it and
/// made a word up, which the instruction then worked on.
#[test]
fn a_pause_before_the_instruction_in_which_no_voice_was_heard_is_not_transcribed() {
    let ports = inventing(section_with_voice(20_800, 0));
    let done = text_heard(&ports);
    assert_eq!(done.transcription.expect("no error").text, "");
    assert!(
        done.recording.samples.is_empty(),
        "no audio kept: \"Transcribe Again\" would make the word up again"
    );
    assert_eq!(
        ports.take_events(),
        [Event::SplitRecording, Event::CancelStream],
        "the model never hears it, nor does a server or the live decode"
    );
}

/// A key's click or a breath sets the detector off for a frame or two:
/// that is no word either.
#[test]
fn a_noise_of_a_frame_or_two_before_the_instruction_is_not_transcribed() {
    for voiced in [1, 2, 3, 4] {
        let ports = inventing(section_with_voice(20_800, voiced));
        let done = text_heard(&ports);
        assert_eq!(
            done.transcription.expect("no error").text,
            "",
            "{voiced} voiced frames"
        );
        assert_eq!(
            ports.take_events(),
            [Event::SplitRecording, Event::CancelStream],
            "{voiced} voiced frames"
        );
    }
}

/// "Ja." or "Danke." before the instruction is a dictation, however short.
#[test]
fn a_short_word_before_the_instruction_is_transcribed() {
    // "Ja." of 200 ms, "Danke." of 450 ms.
    for voiced in [7, 14] {
        let section = section_with_voice(20_800, voiced);
        let ports = inventing(section.clone());
        let done = text_heard(&ports);
        assert_eq!(
            done.transcription.expect("a transcript").text,
            "hello",
            "{voiced} voiced frames"
        );
        assert_eq!(done.recording, section, "its audio stays with it");
        assert_eq!(
            ports.take_events(),
            [
                Event::SplitRecording,
                Event::TranscribeTextSection { samples: 20_800 },
            ],
            "{voiced} voiced frames"
        );
    }
}

/// A section from elsewhere, without the detector's frames noted, goes by
/// whether the detector heard a voice at all, as before.
#[test]
fn a_section_without_noted_frames_goes_by_the_detector_alone() {
    let ports = inventing(recording(SAMPLES));
    assert_eq!(
        text_heard(&ports).transcription.expect("a transcript").text,
        "hello"
    );
    let ports = inventing(Recording {
        speech: false,
        ..recording(SAMPLES)
    });
    assert_eq!(text_heard(&ports).transcription.expect("no error").text, "");
}

/// The same rule for the instruction: a click of its key is no instruction.
#[test]
fn a_noise_of_a_frame_or_two_is_no_instruction() {
    let ports = FakePorts::new(Script::default());
    let click = section_with_voice(20_800, 2);
    let done = transcribe_instruction(&ports, click, &AppSettings::default(), false);
    assert_eq!(done.transcription.expect("no error").text, "");
    assert_eq!(ports.take_events(), []);
    let said = section_with_voice(20_800, 14);
    let done = transcribe_instruction(&ports, said, &AppSettings::default(), false);
    assert_eq!(
        done.transcription.expect("the instruction").text,
        "translate it into Polish"
    );
}
