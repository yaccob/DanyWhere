use std::cell::RefCell;

use super::*;
use crate::settings::get_default_settings;

fn settings() -> AppSettings {
    let mut settings = get_default_settings();
    settings.live_preview_beside_model = true;
    settings.overlay_style = OverlayStyle::Live;
    settings.selected_language = "de-DE".to_string();
    settings
}

/// This computer transcribes, and only the model is missing.
const MISSING: Recording = Recording {
    model_streams: false,
    by_server: false,
    ready: Err(PreviewUnavailable::NoModel),
    downloading: false,
};

fn hint() -> Option<PreviewHint> {
    Some(PreviewHint {
        model: "Nemotron Streaming 3.5".to_string(),
    })
}

#[test]
fn a_recording_without_words_for_want_of_the_model_alone_is_told_so_by_name() {
    assert_eq!(preview_hint(&settings(), || MISSING), hint());
}

#[test]
fn no_other_reason_is_told() {
    let no_words = |ready| Recording { ready, ..MISSING };
    for (why, recording) in [
        (
            "shows itself",
            Recording {
                model_streams: true,
                ..MISSING
            },
        ),
        (
            "server",
            Recording {
                by_server: true,
                ..MISSING
            },
        ),
        (
            "downloading",
            Recording {
                downloading: true,
                ..MISSING
            },
        ),
        ("shows words", no_words(Ok(()))),
        (
            "computer",
            no_words(Err(PreviewUnavailable::NotThisComputer)),
        ),
        ("helper", no_words(Err(PreviewUnavailable::NoHelper))),
        ("prepared", no_words(Err(PreviewUnavailable::NotPrepared))),
        ("failing", no_words(Err(PreviewUnavailable::Failing))),
    ] {
        assert_eq!(preview_hint(&settings(), || recording), None, "{why}");
    }
    let mut slovenian = settings();
    slovenian.selected_language = "sl".to_string();
    assert_eq!(preview_hint(&slovenian, || MISSING), None);
}

#[test]
fn without_the_switch_or_the_live_overlay_nothing_is_even_asked() {
    let mut off = settings();
    off.live_preview_beside_model = false;
    assert_eq!(preview_hint(&off, || panic!("asked")), None);
    for style in [OverlayStyle::Minimal, OverlayStyle::None] {
        let mut other = settings();
        other.overlay_style = style;
        assert_eq!(preview_hint(&other, || panic!("asked")), None);
    }
}

#[test]
fn a_hint_is_taken_back_once_and_stays_away_until_the_next_recording() {
    let told = RefCell::new(Vec::new());
    let tell = |hint| told.borrow_mut().push(hint);
    let teller = HintTeller::default();
    let first = teller.begin(hint(), tell).expect("said, so looked at");
    assert!(teller.again(first, true, tell));
    assert_eq!(
        *told.borrow(),
        [hint()],
        "a look that finds it tells nothing"
    );
    // The model came: gone, and not back when it goes again.
    assert!(!teller.again(first, false, tell));
    assert!(!teller.again(first, true, tell));
    teller.end(tell);
    assert_eq!(*told.borrow(), [hint(), None]);
    // The next dictation without the model is told again.
    assert!(teller.begin(hint(), tell).is_some());
    assert_eq!(*told.borrow(), [hint(), None, hint()]);
}

#[test]
fn a_late_look_never_touches_the_next_recording_s_hint() {
    let told = RefCell::new(Vec::new());
    let tell = |hint| told.borrow_mut().push(hint);
    let teller = HintTeller::default();
    let cancelled = teller.begin(hint(), tell).unwrap();
    teller.end(tell);
    let next = teller.begin(hint(), tell).unwrap();
    assert!(!teller.again(cancelled, false, tell));
    assert!(teller.again(next, true, tell));
    // One without a hint takes a hint left over away.
    assert_eq!(teller.begin(None, tell), None);
    teller.end(tell);
    assert_eq!(*told.borrow(), [hint(), None, hint(), None]);
}
