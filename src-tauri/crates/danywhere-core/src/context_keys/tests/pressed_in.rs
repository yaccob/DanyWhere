//! The window of DanyWhere's own a press was made in, however long the press
//! waits for the read before it.

use super::*;

/// The person presses "Add to Context" in a slow application, then "Add to
/// Text" in the settings, and is in the main window when that one's read
/// begins: it hears of the settings.
#[test]
fn a_press_that_waits_for_the_read_before_it_keeps_the_window_it_was_made_in() {
    let window = |label: &str| Some(label.to_string());
    let (host, read_began, release) = held_host(vec![selected("Seite", Some("Chrome"))]);
    let keys = ContextKeys::start(host.clone());
    keys.press(ContextKey::Add);
    read_began
        .recv_timeout(Duration::from_secs(10))
        .expect("the read began");
    *host.own_window.lock().unwrap() = window("settings");
    keys.press(ContextKey::AddToText);
    *host.own_window.lock().unwrap() = window("main");
    release.send(()).unwrap();
    assert!(keys.flush(Duration::from_secs(10)));
    assert_eq!(
        *host.pressed_in.lock().unwrap(),
        vec![None, window("settings")]
    );
}

/// The same key pressed again during a read is that read again only where it
/// was pressed: pressed in DanyWhere's own window it is another text's.
#[test]
fn the_same_key_pressed_in_another_window_during_a_read_is_a_request_of_its_own() {
    let (host, read_began, release) = held_host(vec![
        selected("Seite", Some("Chrome")),
        selected("Feld", Some("DanyWhere")),
    ]);
    let keys = ContextKeys::start(host.clone());
    keys.press(ContextKey::Add);
    read_began
        .recv_timeout(Duration::from_secs(10))
        .expect("the read began");
    *host.own_window.lock().unwrap() = Some("settings".to_string());
    keys.press(ContextKey::Add);
    release.send(()).unwrap();
    assert!(keys.flush(Duration::from_secs(10)));
    assert_eq!(host.texts(), ["Seite", "Feld"]);
}
