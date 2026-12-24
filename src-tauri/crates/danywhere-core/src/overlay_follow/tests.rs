use super::*;
use crate::app_profiles::ProfileMode;

/// A look of `poll` that finds the window in front on `now`, the placement
/// noted in its answer.
fn look(follow: &OverlayFollow, poll: u64, now: Option<Screen>) -> Look {
    let by_window = true;
    look_by(follow, poll, now.map(|screen| Found { screen, by_window }))
}

/// A look of `poll` that finds no window in front, and the mouse pointer on
/// `screen`.
fn look_without_window(follow: &OverlayFollow, poll: u64, screen: Screen) -> Look {
    let by_window = false;
    look_by(follow, poll, Some(Found { screen, by_window }))
}

fn look_by(follow: &OverlayFollow, poll: u64, now: Option<Found>) -> Look {
    let mut placed = None;
    let look = follow.look(poll, now, |screen, state| {
        placed = Some((*screen, state.to_string()))
    });
    match &look {
        Look::Move { screen, state } => {
            assert_eq!(placed, Some((*screen, state.clone())), "placed as it moves")
        }
        _ => assert_eq!(placed, None, "placed only where it moves"),
    }
    look
}

const LEFT: Screen = Screen {
    x: 0,
    y: 0,
    width: 2880,
    height: 1800,
};
const RIGHT: Screen = Screen {
    x: 2880,
    y: 0,
    width: 1920,
    height: 1080,
};

fn named(name: &str) -> Option<OverlayProfile> {
    Some(OverlayProfile {
        name: name.to_string(),
        mode: ProfileMode::Auto,
    })
}

/// A follower whose overlay shows `state` on `screen`, and its poll.
fn showing(state: &str, screen: Screen) -> (OverlayFollow, u64) {
    let follow = OverlayFollow::default();
    let poll = follow
        .placed(state, Some(screen), true)
        .expect("a dictation's look begins a poll");
    (follow, poll)
}

#[test]
fn the_dictation_s_own_looks_follow_and_short_messages_stay() {
    for state in ["recording", "streaming", "transcribing", "processing"] {
        assert!(follows(state), "{state} follows");
    }
    for state in [
        "notice",
        "live_notice",
        "key_hint",
        "clipboard",
        "ready",
        "not_ready",
        "one_profile",
        "profile",
        "collected",
        "circle",
        "",
    ] {
        assert!(!follows(state), "{state} stays");
    }
}

#[test]
fn only_where_the_window_in_front_is_known() {
    assert!(runs_on(System::MacOs));
    assert!(runs_on(System::Windows));
    assert!(!runs_on(System::X11));
    assert!(!runs_on(System::Wayland));
}

#[test]
fn a_recording_begins_one_poll_and_the_states_after_it_keep_it() {
    let (follow, poll) = showing("recording", LEFT);
    assert!(follow.polling(poll));
    // Transcribing and post-processing are placed anew by their show and
    // keep the poll that runs.
    assert_eq!(follow.placed("transcribing", Some(LEFT), true), None);
    assert_eq!(follow.placed("processing", Some(LEFT), true), None);
    assert!(follow.polling(poll));
}

#[test]
fn it_stays_on_the_same_screen_and_moves_to_another() {
    let (follow, poll) = showing("recording", LEFT);
    assert_eq!(look(&follow, poll, Some(LEFT)), Look::Stay);
    assert_eq!(
        look(&follow, poll, Some(RIGHT)),
        Look::Move {
            screen: RIGHT,
            state: "recording".to_string()
        }
    );
    // Once there, it stays there.
    assert_eq!(look(&follow, poll, Some(RIGHT)), Look::Stay);
    assert_eq!(
        look(&follow, poll, Some(LEFT)),
        Look::Move {
            screen: LEFT,
            state: "recording".to_string()
        }
    );
}

#[test]
fn a_screen_whose_resolution_changed_is_another() {
    let (follow, poll) = showing("streaming", LEFT);
    let smaller = Screen {
        width: 1440,
        height: 900,
        ..LEFT
    };
    assert_eq!(
        look(&follow, poll, Some(smaller)),
        Look::Move {
            screen: smaller,
            state: "streaming".to_string()
        }
    );
}

#[test]
fn no_screen_told_leaves_it_where_it_is() {
    let (follow, poll) = showing("recording", LEFT);
    assert_eq!(look(&follow, poll, None), Look::Stay);
    assert_eq!(look(&follow, poll, Some(LEFT)), Look::Stay);
}

#[test]
fn a_move_is_placed_for_the_look_shown_now() {
    let (follow, poll) = showing("recording", LEFT);
    follow.placed("processing", Some(LEFT), true);
    assert_eq!(
        look(&follow, poll, Some(RIGHT)),
        Look::Move {
            screen: RIGHT,
            state: "processing".to_string()
        }
    );
}

#[test]
fn a_show_on_another_screen_is_where_the_overlay_is_now() {
    let (follow, poll) = showing("recording", LEFT);
    // The end's show placed it on the right screen itself: the poll
    // doesn't move it back nor again.
    follow.placed("transcribing", Some(RIGHT), true);
    assert_eq!(look(&follow, poll, Some(RIGHT)), Look::Stay);
}

#[test]
fn a_placement_beside_the_shows_is_where_the_overlay_is_now() {
    let (follow, poll) = showing("recording", LEFT);
    // Its place changed in the settings, or the room for a key lock's
    // lines, put it on the right screen, where the focus was for a moment;
    // it is back on the left one at the next look, and so is the overlay.
    follow.placed_again(Some(RIGHT));
    assert_eq!(
        look(&follow, poll, Some(LEFT)),
        Look::Move {
            screen: LEFT,
            state: "recording".to_string()
        }
    );
    // Without a screen it knows no better, and without a poll nothing
    // begins one.
    follow.placed_again(None);
    assert_eq!(look(&follow, poll, Some(LEFT)), Look::Stay);
    follow.stop();
    follow.placed_again(Some(RIGHT));
    assert_eq!(look(&follow, poll, Some(LEFT)), Look::Stop);
}

#[test]
fn a_notice_stops_the_poll_and_the_recording_given_back_follows_again() {
    let (follow, poll) = showing("recording", LEFT);
    assert_eq!(follow.placed("notice", Some(LEFT), true), None);
    assert!(!follow.polling(poll));
    assert_eq!(look(&follow, poll, Some(RIGHT)), Look::Stop);
    let again = follow
        .placed("recording", Some(LEFT), true)
        .expect("the recording given back follows");
    assert_ne!(again, poll);
    assert!(!follow.polling(poll));
    assert_eq!(
        look(&follow, again, Some(RIGHT)),
        Look::Move {
            screen: RIGHT,
            state: "recording".to_string()
        }
    );
}

#[test]
fn hiding_stops_the_poll() {
    let (follow, poll) = showing("transcribing", LEFT);
    follow.stop();
    assert!(!follow.polling(poll));
    assert_eq!(look(&follow, poll, Some(RIGHT)), Look::Stop);
}

#[test]
fn an_old_poll_never_places_after_a_newer_one_began() {
    let (follow, old) = showing("recording", LEFT);
    follow.stop();
    let new = follow.placed("recording", Some(LEFT), true).unwrap();
    assert_eq!(look(&follow, old, Some(RIGHT)), Look::Stop);
    assert!(follow.polling(new));
}

#[test]
fn where_it_doesn_t_follow_no_poll_begins() {
    let follow = OverlayFollow::default();
    assert_eq!(follow.placed("recording", Some(LEFT), false), None);
    assert!(!follow.polling(1));
}

/// The stored settings: choosing by application, a profile "Mail" for
/// Mail, and Notes for Notes.
fn stored() -> AppSettings {
    let mut settings = AppSettings {
        profile_auto_by_app: true,
        ..Default::default()
    };
    crate::profiles::ensure_profiles(&mut settings);
    for (id, name, app) in [("mail", "Mail", MAIL), ("notes", "Notes", NOTES)] {
        let mut profile = crate::profiles::profile_for_test(&settings, id, name, |_| {});
        profile.apps = vec![app.to_string()];
        settings.profiles.push(profile);
    }
    settings
}

const MAIL: &str = "com.apple.mail";
const NOTES: &str = "com.apple.Notes";

/// What the pill was told at each look of `poll` for session `session`,
/// the application in front being each of `fronts` in turn, with
/// `stored`.
fn told_at(
    follow: &OverlayFollow,
    poll: u64,
    session: u64,
    stored: &AppSettings,
    front: Option<&str>,
    held: Option<&EndChoice>,
) -> Option<Option<OverlayProfile>> {
    let mut told = None;
    follow.look_at_profile(
        poll,
        session,
        &ProfileAsk {
            stored,
            start: None,
            front,
            held: &|| held.cloned(),
        },
        |profile| told = Some(profile.clone()),
    );
    told
}

#[test]
fn the_pill_names_the_profile_the_dictation_would_end_with() {
    let (follow, poll) = showing("recording", LEFT);
    let stored = stored();
    // Begun in the defaults, which the pill doesn't name: nothing to tell
    // while it stays there.
    assert_eq!(told_at(&follow, poll, 1, &stored, None, None), None);
    assert_eq!(
        told_at(&follow, poll, 1, &stored, Some(MAIL), None),
        Some(named("Mail"))
    );
    // Named already.
    assert_eq!(told_at(&follow, poll, 1, &stored, Some(MAIL), None), None);
    assert_eq!(
        told_at(&follow, poll, 1, &stored, Some(NOTES), None),
        Some(named("Notes"))
    );
    assert_eq!(
        told_at(&follow, poll, 1, &stored, Some("com.apple.TextEdit"), None),
        Some(None)
    );
}

#[test]
fn the_padlock_switched_during_the_recording_counts_at_the_next_look() {
    let (follow, poll) = showing("recording", LEFT);
    let mut stored = stored();
    assert_eq!(
        told_at(&follow, poll, 1, &stored, Some(MAIL), None),
        Some(named("Mail"))
    );
    // The padlock: the dictation ends in the profile it began in, the
    // defaults, the application in front being the same.
    crate::app_profiles::toggle_auto(&mut stored);
    assert_eq!(
        told_at(&follow, poll, 1, &stored, Some(MAIL), None),
        Some(None)
    );
    // And open again.
    crate::app_profiles::toggle_auto(&mut stored);
    assert_eq!(
        told_at(&follow, poll, 1, &stored, Some(MAIL), None),
        Some(named("Mail"))
    );
}

#[test]
fn a_held_key_that_means_nothing_in_front_keeps_the_profile_it_began_in_on_the_pill() {
    // macOS's factory keys: ⌃Space holds. Mail holds on nothing and starts
    // on F5, so ⌃Space means nothing there; Notes has the factory's keys.
    let facts = crate::settings::SystemFacts {
        platform: Some(crate::append_text::KeyPlatform::Macos),
        ..crate::settings::SystemFacts::default()
    };
    let mut stored = crate::settings::get_default_settings_for(&facts);
    stored.profile_auto_by_app = true;
    crate::profiles::ensure_profiles(&mut stored);
    for (id, name, app) in [("mail", "Mail", MAIL), ("notes", "Notes", NOTES)] {
        let mut profile = crate::profiles::profile_for_test(&stored, id, name, |values| {
            if id == "mail" {
                values.hold_keys.clear();
                values.start_keys[0].shortcut = "f5".to_string();
            }
        });
        profile.apps = vec![app.to_string()];
        stored.profiles.push(profile);
    }
    let hold = crate::profiles::ProfileValues::from_settings(&stored)
        .hold_keys
        .iter()
        .find(|hold| crate::key_sides::identical_press(&hold.shortcut, "ctrl+space"))
        .map(|hold| EndChoice::Held(hold.id.clone()))
        .expect("a hold shortcut on ⌃Space");
    let (follow, poll) = showing("recording", LEFT);
    assert_eq!(
        told_at(&follow, poll, 1, &stored, Some(MAIL), Some(&hold)),
        None,
        "its release ends it in the defaults, which the pill names already"
    );
    assert_eq!(
        told_at(&follow, poll, 1, &stored, Some(NOTES), Some(&hold)),
        Some(named("Notes"))
    );
    // Locked, a press in Mail ends it there.
    assert_eq!(
        told_at(&follow, poll, 1, &stored, Some(MAIL), None),
        Some(named("Mail"))
    );
}

#[test]
fn no_profile_is_named_after_the_recording_ended_or_the_poll() {
    let (follow, poll) = showing("recording", LEFT);
    let stored = stored();
    assert_eq!(
        told_at(&follow, poll, 1, &stored, Some(NOTES), None),
        Some(named("Notes"))
    );
    assert_eq!(follow.recording_ended(1), Some(named("Notes")));
    assert_eq!(told_at(&follow, poll, 1, &stored, Some(MAIL), None), None);
    // Nor by a poll that is over.
    follow.stop();
    assert_eq!(told_at(&follow, poll, 2, &stored, Some(MAIL), None), None);
}

#[test]
fn a_recording_the_poll_named_nothing_for_leaves_the_end_alone() {
    let (follow, poll) = showing("recording", LEFT);
    assert_eq!(
        told_at(&follow, poll, 1, &stored(), Some(NOTES), None),
        Some(named("Notes"))
    );
    // Another session's end knows nothing of what this one named.
    assert_eq!(follow.recording_ended(2), None);
    // Nor does one the poll named nothing for.
    let quiet = OverlayFollow::default();
    assert_eq!(quiet.recording_ended(1), None);
}

#[test]
fn one_look_at_a_time() {
    let (follow, poll) = showing("recording", LEFT);
    assert!(follow.begin_look(poll));
    // The last look isn't back yet: no other is sent.
    assert!(!follow.begin_look(poll));
    assert_eq!(look(&follow, poll, Some(LEFT)), Look::Stay);
    assert!(follow.begin_look(poll));
    // A look that finds the poll over ends it all the same.
    follow.stop();
    assert_eq!(look(&follow, poll, Some(RIGHT)), Look::Stop);
    assert!(!follow.begin_look(poll));
    // A new poll begins without a look out.
    let again = follow.placed("recording", Some(LEFT), true).unwrap();
    assert!(follow.begin_look(again));
}

#[test]
fn a_hide_that_comes_while_the_overlay_moves_waits_for_the_move() {
    let (follow, poll) = showing("recording", LEFT);
    let follow = std::sync::Arc::new(follow);
    let stopped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut hide = None;
    let on = |screen| {
        let by_window = true;
        Some(Found { screen, by_window })
    };
    let moved = follow.look(poll, on(RIGHT), |_, _| {
        let (hider, hidden) = (follow.clone(), stopped.clone());
        hide = Some(std::thread::spawn(move || {
            hider.stop();
            hidden.store(true, std::sync::atomic::Ordering::SeqCst);
        }));
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(
            !stopped.load(std::sync::atomic::Ordering::SeqCst),
            "the hide came between the look and the placement"
        );
    });
    assert!(matches!(moved, Look::Move { .. }));
    hide.expect("the overlay moved").join().unwrap();
    assert!(stopped.load(std::sync::atomic::Ordering::SeqCst));
    // Hidden: the next look places nothing.
    let mut placed = false;
    assert_eq!(
        follow.look(poll, on(LEFT), |_, _| placed = true),
        Look::Stop
    );
    assert!(!placed);
}

#[test]
fn after_the_end_the_settled_profile_is_named_where_the_poll_left_another() {
    // The poll named nothing: the end's own telling stands.
    assert_eq!(profile_after_end(None, named("Mail")), None);
    // It named what the end settled on.
    assert_eq!(profile_after_end(Some(named("Mail")), named("Mail")), None);
    assert_eq!(profile_after_end(Some(None), None), None);
    // It named another: the end's is named again.
    assert_eq!(
        profile_after_end(Some(named("Notes")), named("Mail")),
        Some(named("Mail"))
    );
    assert_eq!(profile_after_end(Some(named("Notes")), None), Some(None));
}

#[test]
fn the_end_takes_the_pill_from_the_poll_and_names_what_it_settled_on() {
    let (follow, poll) = showing("recording", LEFT);
    let stored = stored();
    assert_eq!(
        told_at(&follow, poll, 1, &stored, Some(NOTES), None),
        Some(named("Notes"))
    );
    let mut told = Vec::new();
    let settled = follow.at_the_end(
        1,
        || {
            // A look while the end settles names nothing.
            assert_eq!(told_at(&follow, poll, 1, &stored, Some(MAIL), None), None);
            ("the end", named("Mail"))
        },
        |profile| told.push(profile),
    );
    assert_eq!(settled, "the end");
    assert_eq!(told, vec![named("Mail")], "the end's profile, once");
    // Nor after it.
    assert_eq!(told_at(&follow, poll, 1, &stored, Some(NOTES), None), None);
}

#[test]
fn the_end_that_settles_on_what_the_poll_named_tells_nothing() {
    let (follow, poll) = showing("recording", LEFT);
    let stored = stored();
    assert_eq!(
        told_at(&follow, poll, 1, &stored, Some(NOTES), None),
        Some(named("Notes"))
    );
    let mut told = Vec::new();
    follow.at_the_end(1, || ((), named("Notes")), |profile| told.push(profile));
    assert_eq!(told, Vec::<Option<OverlayProfile>>::new());
    // A recording the poll named nothing for: the end's own telling stands.
    let (quiet, _) = showing("recording", LEFT);
    quiet.at_the_end(1, || ((), named("Mail")), |profile| told.push(profile));
    assert_eq!(told, Vec::<Option<OverlayProfile>>::new());
}

/// A screen left of the main one and higher, so its position is negative.
const FAR_LEFT: Screen = Screen {
    x: -2560,
    y: -200,
    width: 2560,
    height: 1440,
};

#[test]
fn a_moment_without_a_window_in_front_moves_nothing() {
    // While the application in front changes the system may name no window
    // for a moment, and the mouse pointer rests on the other screen: the
    // overlay doesn't go there and back.
    let (follow, poll) = showing("recording", LEFT);
    for _ in 0..3 {
        assert_eq!(look(&follow, poll, Some(LEFT)), Look::Stay);
        for _ in 1..LOOKS_WITHOUT_WINDOW {
            assert_eq!(look_without_window(&follow, poll, RIGHT), Look::Stay);
        }
    }
    // The window that comes to the front has the overlay at once.
    assert!(matches!(
        look(&follow, poll, Some(RIGHT)),
        Look::Move { screen: RIGHT, .. }
    ));
}

#[test]
fn where_no_window_is_in_front_the_overlay_goes_to_the_pointer_s_screen() {
    let (follow, poll) = showing("recording", LEFT);
    for _ in 1..LOOKS_WITHOUT_WINDOW {
        assert_eq!(look_without_window(&follow, poll, RIGHT), Look::Stay);
    }
    // Another screen, and the same again: each counts from its first look.
    for _ in 1..LOOKS_WITHOUT_WINDOW {
        assert_eq!(look_without_window(&follow, poll, FAR_LEFT), Look::Stay);
    }
    // No screen told, or a show, begins the count again too.
    assert_eq!(look(&follow, poll, None), Look::Stay);
    for _ in 1..LOOKS_WITHOUT_WINDOW {
        assert_eq!(look_without_window(&follow, poll, FAR_LEFT), Look::Stay);
    }
    assert_eq!(follow.placed("transcribing", Some(LEFT), true), None);
    for _ in 1..LOOKS_WITHOUT_WINDOW {
        assert_eq!(look_without_window(&follow, poll, FAR_LEFT), Look::Stay);
    }
    assert_eq!(
        look_without_window(&follow, poll, FAR_LEFT),
        Look::Move {
            screen: FAR_LEFT,
            state: "transcribing".to_string()
        }
    );
    assert_eq!(look_without_window(&follow, poll, FAR_LEFT), Look::Stay);
}

#[test]
fn an_overlay_on_no_known_screen_goes_to_the_first_one_told() {
    let follow = OverlayFollow::default();
    let poll = follow.placed("recording", None, true).expect("a poll");
    assert!(matches!(
        look_without_window(&follow, poll, RIGHT),
        Look::Move { screen: RIGHT, .. }
    ));
}

#[test]
fn whatever_happens_the_overlay_is_where_it_belongs_and_one_poll_runs_at_most() {
    // Random sequences of what the app tells the follower: shows of every
    // look, hides, the window in front on another screen or none told, the
    // pointer elsewhere, screens unplugged and plugged in again, a main
    // thread that carries a look out late. The overlay as it is placed:
    // on the screen of the window in front after each look that finds one,
    // never placed while it is hidden or shows a short message, never
    // placed where it already is; and no thread of a poll goes on beside
    // another, or after the overlay hid.
    let mut seed = 0x0f01_10e5_u64;
    let mut below = move |n: usize| {
        seed ^= seed >> 12;
        seed ^= seed << 25;
        seed ^= seed >> 27;
        (seed.wrapping_mul(0x2545_f491_4f6c_dd1d) % n as u64) as usize
    };
    const SHOWS: [&str; 7] = [
        "recording",
        "streaming",
        "transcribing",
        "processing",
        "notice",
        "clipboard",
        "ready",
    ];
    let every = [LEFT, RIGHT, FAR_LEFT];
    let follow = OverlayFollow::default();
    let mut plugged = every.to_vec();
    let (mut window, mut pointer) = (Some(LEFT), LEFT);
    let mut shows: Option<(&str, Screen)> = None;
    let (mut threads, mut sent): (Vec<u64>, Option<u64>) = (Vec::new(), None);
    let (mut moves, mut looks, mut late) = (0, 0, 0);
    for _ in 0..60_000 {
        match below(14) {
            0 | 1 => {
                let (state, screen) = (SHOWS[below(SHOWS.len())], window.unwrap_or(pointer));
                shows = Some((state, screen));
                threads.extend(follow.placed(state, Some(screen), true));
            }
            2 => {
                follow.stop();
                shows = None;
            }
            3 => window = Some(plugged[below(plugged.len())]),
            4 => window = None,
            5 => pointer = plugged[below(plugged.len())],
            6 if plugged.len() > 1 => {
                let gone = plugged.remove(below(plugged.len()));
                // The system puts what was there on a screen that is left.
                window = window.map(|on| if on == gone { plugged[0] } else { on });
                pointer = if pointer == gone { plugged[0] } else { pointer };
            }
            7 => plugged = every.to_vec(),
            // The poll's threads wake.
            _ => {
                threads.retain(|poll| follow.polling(*poll));
                assert!(threads.len() <= 1, "{threads:?} run");
                let following = shows.is_some_and(|(state, _)| follows(state));
                assert_eq!(!threads.is_empty(), following, "{shows:?}");
                if let Some(poll) = threads.first() {
                    if follow.begin_look(*poll) {
                        sent = Some(*poll);
                    }
                }
            }
        }
        // The main thread carries the look out, now or later.
        let Some(poll) = sent else { continue };
        if below(4) == 0 {
            late += 1;
            continue;
        }
        sent = None;
        looks += 1;
        let before = shows;
        let found = Found {
            screen: window.unwrap_or(pointer),
            by_window: window.is_some(),
        };
        let look = follow.look(poll, Some(found), |screen, state| {
            let (shown, on) = shows.expect("placed while hidden");
            assert!(follows(shown), "{shown} doesn't follow");
            assert_eq!(state, shown);
            assert_ne!(*screen, on, "placed where it is");
            shows = Some((shown, *screen));
        });
        assert_eq!(matches!(look, Look::Move { .. }), shows != before);
        moves += usize::from(shows != before);
        if let (true, Some((_, on)), Some(window)) = (look != Look::Stop, shows, window) {
            assert_eq!(on, window, "the window in front has the overlay");
        }
    }
    println!("{looks} looks, {late} times late, {moves} moves");
    assert!(moves > 300 && looks > 5000 && late > 1000);
}
