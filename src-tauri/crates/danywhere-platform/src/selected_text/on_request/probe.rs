//! DanyWhere: a probe of the application in front for a person at a Mac,
//! run by `scripts/selection-probe.sh`: which way of reading the selection
//! gave which answer after how many milliseconds, and when its tree came.
//! Never the text, nor a window's title: only lengths.
//!
//! It asks each way once in the order a request asks them
//! (`super::read_on_request`), and where an answer is missing or empty it
//! looks again every `patience::POLL` for as long as the request would wait
//! (`patience::TREE_WAIT`, `patience::EMPTY_AGAIN`), saying when it
//! changed. A Chromium browser's `AXEnhancedUserInterface` it switched on is
//! switched off before it returns.

use std::time::{Duration, Instant};

use danywhere_core::selection_request::patience;

use super::super::reader::{is_secure, SelectionPlatform, CHROMIUM_BROWSERS};

/// The probe's lines, each starting with the milliseconds since it began.
pub fn probe<P: SelectionPlatform>(platform: &P) -> Vec<String> {
    let started = Instant::now();
    let mut lines = Vec::new();
    let mut say = |line: String| {
        lines.push(format!("{:>6} ms  {line}", started.elapsed().as_millis()));
    };
    let Some(front) = platform.front_app() else {
        say("no application in front".into());
        return lines;
    };
    say(format!(
        "in front: {} (process {}), name of {} characters",
        front.id,
        front.pid,
        front.name.chars().count()
    ));
    say(format!("Secure Input: {}", platform.secure_input()));
    let mut element = platform.focused_element(front.pid);
    let mut enhanced = false;
    if element.is_some() {
        say("focused element: there at once".into());
    } else {
        enhanced = CHROMIUM_BROWSERS
            .iter()
            .any(|id| id.eq_ignore_ascii_case(&front.id));
        say(format!(
            "focused element: none; asking for the tree ({})",
            if enhanced {
                "AXManualAccessibility and AXEnhancedUserInterface"
            } else {
                "AXManualAccessibility"
            }
        ));
        platform.ask_for_tree(front.pid, enhanced);
        let mut waited = Duration::ZERO;
        while element.is_none() && waited < patience::TREE_WAIT {
            platform.pause(patience::POLL);
            waited += patience::POLL;
            element = platform.focused_element(front.pid);
        }
        say(match element {
            Some(_) => "focused element: came".into(),
            None => format!("focused element: none after {waited:?}"),
        });
    }
    if let Some(element) = &element {
        if is_secure(platform, element) {
            say("a password field has the focus: not read".into());
        } else {
            let mut waited = Duration::ZERO;
            let mut last = String::new();
            loop {
                let (now, any_text) = ways(platform, element);
                if now != last {
                    say(now.clone());
                    last = now;
                }
                if waited >= patience::EMPTY_AGAIN || any_text {
                    break;
                }
                platform.pause(patience::POLL);
                waited += patience::POLL;
            }
        }
    }
    if enhanced {
        platform.reset_enhanced(front.pid);
        say("AXEnhancedUserInterface switched back off".into());
    }
    lines
}

/// What each way answers now, as lengths, and whether one gave a text
/// that isn't white space only.
fn ways<P: SelectionPlatform>(platform: &P, element: &P::Element) -> (String, bool) {
    let any_text = std::cell::Cell::new(false);
    let length = |text: Option<String>| match text {
        Some(text) => {
            if !text.trim().is_empty() {
                any_text.set(true);
            }
            format!("text of {} characters", text.chars().count())
        }
        None => "no answer".into(),
    };
    let range = match platform.selected_range(element) {
        Some(range) => format!("length {}", range.length),
        None => "no answer".into(),
    };
    let mut web_area = "none".to_string();
    let mut current = platform.parent(element);
    for _ in 0..12 {
        let Some(candidate) = current else { break };
        if platform.role(&candidate).as_deref() == Some("AXWebArea") {
            web_area = length(platform.marker_text(&candidate));
            break;
        }
        current = platform.parent(&candidate);
    }
    let line = format!(
        "AXSelectedText: {}; text markers: {}; web area's markers: {}; AXSelectedTextRange: {}; role {:?}",
        length(platform.selected_text(element)),
        length(platform.marker_text(element)),
        web_area,
        range,
        platform.role(element).unwrap_or_default(),
    );
    (line, any_text.get())
}
