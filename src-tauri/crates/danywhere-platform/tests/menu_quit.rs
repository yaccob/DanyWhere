//! DanyWhere: the app menu's Quit sent by `menu_quit` ends a real event loop
//! of tao, the one Tauri runs, also when it is sent from inside one of its
//! handlers, as a task of Tauri's `run_on_main_thread` is run. A program of
//! its own without the test harness, since the event loop needs the main
//! thread; a watchdog fails it where the loop doesn't end.
//!
//! Before: `[NSApp terminate:]` from inside the handler waited for ever on
//! tao's lock, which the handler held (the update try-out's `terminate`, seen
//! on 2026-12-18 with `sample`).
//!
//! And the manual's item of the menu bar goes from ⇧⌘/ to ⌘? (`app_menu`).

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    // tao's application first, as Tauri makes it: its class and delegate.
    let event_loop = tao::event_loop::EventLoopBuilder::<()>::with_user_event().build();
    macos::without_a_quit_item_nothing_is_sent();
    macos::the_help_item_goes_to_the_question_mark();
    macos::the_quit_from_inside_a_handler_ends_the_loop(event_loop);
}

#[cfg(target_os = "macos")]
mod macos {
    use std::io::Write as _;
    use std::time::Duration;

    use danywhere_platform::app_menu::help_on_question_mark;
    use danywhere_platform::menu_quit::{quit_as_the_menu_does, NoQuitItem};
    use objc2::rc::Retained;
    use objc2::{sel, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem};
    use objc2_foundation::{ns_string, NSString};
    use tao::event::{Event, StartCause};
    use tao::event_loop::{ControlFlow, EventLoop};

    /// Longer than any Quit takes without a lock in the way.
    const WATCHDOG: Duration = Duration::from_secs(30);

    fn main_thread() -> MainThreadMarker {
        MainThreadMarker::new().expect("runs on the main thread")
    }

    /// An app menu as Tauri's default one on macOS: the app's submenu, its
    /// Quit item on ⌘Q with the action `terminate:`.
    fn app_menu(mtm: MainThreadMarker, with_quit: bool) -> Retained<NSMenu> {
        let bar = NSMenu::new(mtm);
        let app_item = NSMenuItem::new(mtm);
        let submenu = NSMenu::new(mtm);
        let hide = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                ns_string!("Hide"),
                Some(sel!(hide:)),
                ns_string!("h"),
            )
        };
        submenu.addItem(&hide);
        if with_quit {
            let quit = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    ns_string!("Quit"),
                    Some(sel!(terminate:)),
                    ns_string!("q"),
                )
            };
            quit.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
            submenu.addItem(&quit);
        }
        app_item.setSubmenu(Some(&submenu));
        bar.addItem(&app_item);
        bar
    }

    pub fn without_a_quit_item_nothing_is_sent() {
        let mtm = main_thread();
        let app = NSApplication::sharedApplication(mtm);
        app.setMainMenu(Some(&app_menu(mtm, false)));
        assert_eq!(quit_as_the_menu_does(mtm), Err(NoQuitItem));
        app.setMainMenu(None);
        assert_eq!(quit_as_the_menu_does(mtm), Err(NoQuitItem));
        println!("test without_a_quit_item_nothing_is_sent ... ok");
    }

    pub fn the_help_item_goes_to_the_question_mark() {
        let mtm = main_thread();
        let app = NSApplication::sharedApplication(mtm);
        let bar = app_menu(mtm, true);
        app.setMainMenu(Some(&bar));
        assert!(!help_on_question_mark());

        let submenu = bar.itemArray().firstObject().unwrap().submenu().unwrap();
        // Another item on "/" stays where it is.
        for (title, modifiers) in [
            ("Slash", NSEventModifierFlags::Command),
            (
                "Manual",
                NSEventModifierFlags::Command | NSEventModifierFlags::Shift,
            ),
        ] {
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(title),
                    None,
                    ns_string!("/"),
                )
            };
            item.setKeyEquivalentModifierMask(modifiers);
            submenu.addItem(&item);
        }
        assert!(help_on_question_mark());
        let on = |title: &str| {
            let item = submenu
                .itemWithTitle(&NSString::from_str(title))
                .expect("the item is there");
            (
                item.keyEquivalent().to_string(),
                item.keyEquivalentModifierMask(),
            )
        };
        assert_eq!(
            on("Manual"),
            ("?".to_string(), NSEventModifierFlags::Command)
        );
        assert_eq!(
            on("Slash"),
            ("/".to_string(), NSEventModifierFlags::Command)
        );
        assert_eq!(on("Quit"), ("q".to_string(), NSEventModifierFlags::Command));
        app.setMainMenu(None);
        println!("test the_help_item_goes_to_the_question_mark ... ok");
    }

    pub fn the_quit_from_inside_a_handler_ends_the_loop(event_loop: EventLoop<()>) {
        let mtm = main_thread();
        NSApplication::sharedApplication(mtm).setMainMenu(Some(&app_menu(mtm, true)));
        let proxy = event_loop.create_proxy();
        std::thread::spawn(|| {
            std::thread::sleep(WATCHDOG);
            println!(
                "test the_quit_from_inside_a_handler_ends_the_loop ... FAILED: \
                 the event loop still runs {} s after the Quit",
                WATCHDOG.as_secs()
            );
            let _ = std::io::stdout().flush();
            // Not `exit`: its handlers may wait for the main thread's lock.
            unsafe { libc::_exit(1) };
        });
        let mut asked = false;
        event_loop.run(move |event, _, control_flow| {
            *control_flow = ControlFlow::Wait;
            match event {
                Event::NewEvents(StartCause::Init) => {
                    // As Tauri's `run_on_main_thread` from another thread.
                    proxy.send_event(()).expect("the loop runs");
                }
                Event::UserEvent(()) if !asked => {
                    asked = true;
                    quit_as_the_menu_does(main_thread()).expect("the menu has its Quit");
                }
                Event::LoopDestroyed => {
                    assert!(asked, "the loop ended before the Quit");
                    println!("test the_quit_from_inside_a_handler_ends_the_loop ... ok");
                    let _ = std::io::stdout().flush();
                }
                _ => {}
            }
        });
    }
}
