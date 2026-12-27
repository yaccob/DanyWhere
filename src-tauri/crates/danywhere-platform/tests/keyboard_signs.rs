//! DanyWhere: what the keys say in macOS's own layouts, held to the table the
//! labels are tested on, and that a switch of the layout is heard of. A
//! program of its own without the test harness, since macOS reads its layouts
//! on the main thread only. The layouts are read as installed: none is chosen.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    macos::the_layouts_are_those_of_the_table();
    macos::the_layout_in_use_can_be_read();
    macos::a_switch_is_heard_of();
    println!("test keyboard_signs ... ok");
}

#[cfg(target_os = "macos")]
mod macos {
    use danywhere_platform::keyboard_signs::{follow, on_macos};
    use objc2_foundation::{NSDate, NSDistributedNotificationCenter, NSRunLoop, NSString};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    pub fn the_layouts_are_those_of_the_table() {
        let table: serde_json::Value = serde_json::from_str(include_str!(
            "../../danywhere-core/src/key_combo/key_labels_cases.json"
        ))
        .expect("the table");
        let mut checked = 0;
        for (name, layout) in table["layouts"].as_object().expect("its layouts") {
            let Some(name) = name.strip_suffix(" (Mac)") else {
                continue;
            };
            let read = on_macos::layout_named(&format!("com.apple.keylayout.{name}"))
                .unwrap_or_else(|| panic!("macOS has no layout {name}"));
            for (place, says) in layout["signs"].as_object().expect("its signs") {
                let sign = read.0[place.as_str()];
                let got: String = std::iter::once(sign.plain).chain(sign.shifted).collect();
                assert_eq!(got, says.as_str().expect("signs"), "{name}: {place}");
                checked += 1;
            }
        }
        assert_eq!(checked, 5 * 48);
        assert!(on_macos::layout_named("com.apple.keylayout.None").is_none());
    }

    pub fn the_layout_in_use_can_be_read() {
        let keyboard = on_macos::read().expect("the keyboard");
        assert!(keyboard.layouts[0].0.len() > 40);
    }

    /// macOS's own announcement, sent here in its place.
    pub fn a_switch_is_heard_of() {
        let heard = Arc::new(Mutex::new(0));
        let hears = heard.clone();
        follow(Arc::new(move |keyboard| {
            assert!(keyboard.is_some());
            *hears.lock().unwrap() += 1;
        }));
        assert_eq!(*heard.lock().unwrap(), 1, "the keyboard at the start");
        // SAFETY: the name of the notification alone.
        unsafe {
            NSDistributedNotificationCenter::defaultCenter().postNotificationName_object(
                &NSString::from_str("com.apple.Carbon.TISNotifySelectedKeyboardInputSourceChanged"),
                None,
            );
        }
        let until = Instant::now() + Duration::from_secs(10);
        while *heard.lock().unwrap() < 2 {
            assert!(Instant::now() < until, "no switch heard of in ten seconds");
            NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.1));
        }
    }
}
