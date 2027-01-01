//! Another application in front, right before a recording begins and while it is
//! spoken: who hears it then, and that all of it is heard at its end, with an
//! instruction or without.

use super::*;
use danywhere_core::dictation_flow::after_start_sound::StartSound;
use danywhere_core::dictation_flow::instruction::{transcribe_instruction, TextTranscription};
use danywhere_core::dictation_flow::ports::{Recording, Transcribe};
use danywhere_core::transcription_result::Transcription;

/// A dictation's runs, as the app's ports have them done
/// (`app_ports::dictation_flow::AppPorts`).
#[derive(Clone)]
struct Runs {
    manager: TranscriptionManager,
    session: u64,
}

impl Runs {
    fn loaded(&self, settings: &AppSettings, load_end_model: bool) -> &TranscriptionManager {
        if load_end_model {
            self.manager
                .load_wanted_model_after_current(&settings.selected_model, true);
        }
        &self.manager
    }
}

impl Transcribe for Runs {
    fn stop_recording(&self, _: &str) -> Option<Recording> {
        None
    }
    fn split_recording(&self, _: &str) -> Option<Recording> {
        None
    }
    fn cancel_stream(&self) {
        self.manager.cancel_stream();
    }
    fn may_end_here(&self) -> bool {
        self.manager.may_end_here()
    }
    fn transcribe(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Transcription> {
        let _runs = self.manager.runs_of_dictation(self.session);
        self.loaded(settings, load_end_model)
            .transcribe_recording(samples, settings)
    }
    fn transcribe_text_section(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
    ) -> anyhow::Result<Transcription> {
        let _runs = self.manager.runs_of_dictation(self.session);
        self.manager.transcribe_text_section(samples, settings)
    }
    fn transcribe_instruction(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Transcription> {
        let _runs = self.manager.runs_of_dictation(self.session);
        self.loaded(settings, load_end_model)
            .transcribe_batch(samples, settings)
    }
    fn release_model(&self) {}
}

fn spoken(samples: usize) -> Recording {
    Recording {
        samples: vec![0.25; samples],
        input_silent: false,
        speech: true,
        timeline: Default::default(),
    }
}

/// The samples of each recording the server was posted, in their order.
fn at_the_server(wire: &Wire) -> Vec<usize> {
    let seen = wire.stub.seen_at(AUDIO);
    let posted = seen.iter().filter(|request| request.method == "POST");
    posted
        .map(|request| (request.file().expect("a WAV").len() - 44) / 2)
        .collect()
}

/// What happens once [`RECORDED`] was spoken in the defaults; then as much is
/// spoken again.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Then {
    InFront(&'static str),
    Instruction,
}
use Then::{InFront, Instruction};

/// A dictation that goes on with `then` and ends by a press in the profile in
/// front: what the server had been posted once the instruction began, and what it
/// and this computer heard by the end.
fn heard(wire: &Wire, settings: &AppSettings, then: &[Then]) -> [Vec<usize>; 3] {
    wire.speak(settings);
    let runs = Runs {
        manager: wire.test.manager.clone(),
        session: wire.sessions.get(),
    };
    let (mut front, mut said, mut instruction) = (OTHER_APP, RECORDED, 0);
    let (mut text, mut at_the_cut) = (None, Vec::new());
    for one in then {
        match one {
            InFront(app) => {
                front = app;
                comes_to_the_front(wire, settings, front);
            }
            Instruction => {
                let key = (StartSound::NotPlayed, Instant::now());
                let cut =
                    TextTranscription::start(&runs, spoken(said), settings.clone(), key, || {});
                assert!(wait_until(|| cut.is_ready() || cut.waits()));
                at_the_cut = at_the_server(wire);
                text = Some(cut);
            }
        }
        speak(&runs.manager, RECORDED / FRAME);
        come_to_rest(wire);
        match text {
            None => said += RECORDED,
            Some(_) => instruction += RECORDED,
        }
    }

    let work = front == WORKS_APP;
    let layer = if work { WORK } else { DEFAULT_PROFILE_ID };
    let (snapshot, _) = dictated(settings, layer, By::Press, text.is_some());
    let ends_with = &snapshot.settings;
    // As the end has it done (`dictation_flow::with_instruction`).
    let whole = match text {
        Some(text) if !work && !text.waits() => {
            danywhere_core::runtime::block_on(text.wait()).transcription
        }
        _ => runs.transcribe(spoken(said).samples, ends_with, work),
    };
    let heard = [whole.expect("a text").text];
    let from = if work {
        RecordingRuns::TEXT
    } else {
        FROM_THE_STUB
    };
    assert_eq!(heard, [from], "the text is who heard it says");
    if instruction > 0 {
        let said = transcribe_instruction(&runs, spoken(instruction), ends_with, work);
        assert_eq!(said.transcription.expect("the instruction").text, from);
    }
    let here = wire.test.runs.runs().into_iter();
    let here = here.map(|(samples, _)| samples).collect();
    [at_the_cut, at_the_server(wire), here]
}

/// Begun where the server hears it, spoken on in a profile whose every end is on
/// this computer, there or back in the first one to its end. No words showed
/// meanwhile, but all of it is heard: once, by who the end says; and what was said
/// before an instruction goes to the server at the cut only where no end is here.
#[test]
fn all_of_a_recording_is_heard_once_where_its_end_says() {
    const ONE: usize = RECORDED;
    let settings = with_work(installed(Here::None), Here::Every);
    let (there, back) = (InFront(WORKS_APP), InFront(OTHER_APP));
    let rows: [(&[Then], [&[usize]; 3]); 5] = [
        (&[there, back], [&[], &[3 * ONE], &[]]),
        (&[there], [&[], &[], &[2 * ONE]]),
        (
            &[there, back, Instruction],
            [&[3 * ONE], &[3 * ONE, ONE], &[]],
        ),
        (&[there, Instruction], [&[], &[], &[2 * ONE, ONE]]),
        (&[there, Instruction, back], [&[], &[2 * ONE, 2 * ONE], &[]]),
    ];
    let mut wrong = Vec::new();
    for (then, right) in rows {
        let wire = Wire::open(&RecordingPreview::default(), &[]);
        let found = heard(&wire, &settings, then);
        println!("{then:?}: {found:?}");
        if found != right {
            wrong.push(format!("{then:?}: {found:?}, not {right:?}"));
        }
    }
    let no = wrong.len();
    assert!(wrong.is_empty(), "{no} of 5:\n{}", wrong.join("\n"));
}

/// Which profile was in front before a recording began says nothing of it: it
/// goes by the one it begins in, also where nobody was told of that one yet.
#[test]
fn a_recording_begins_as_its_profile_says_whichever_was_in_front_before() {
    let settings = with_work(installed(Here::None), Here::Every);
    let mut wrong = Vec::new();
    for (before, begins_in, hears) in [(WORKS_APP, OTHER_APP, true), (OTHER_APP, WORKS_APP, false)]
    {
        let wire = Wire::open(&RecordingPreview::default(), &[]);
        comes_to_the_front(&wire, &settings, before);
        wire.speak(&settings_now(&settings, Some(begins_in)));
        let (bytes, _) = come_to_rest(&wire);
        println!("{before}, then begun in {begins_in}: {bytes} bytes");
        if (bytes > 0) != hears {
            wrong.push(format!(
                "{before}, then begun in {begins_in}: {bytes} bytes"
            ));
        }
    }
    let no = wrong.len();
    assert!(wrong.is_empty(), "{no} of 2:\n{}", wrong.join("\n"));
}
