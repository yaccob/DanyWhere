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
//! And every key of the menu bar's own items outlasts the opening of their
//! menu, which ⌘?, the key macOS has for its Help menu, doesn't; and what a
//! press of ⌘ and the keys that type "+", "=", "−" and "0" chooses there.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    // tao's application first, as Tauri makes it: its class and delegate.
    let event_loop = tao::event_loop::EventLoopBuilder::<()>::with_user_event().build();
    macos::without_a_quit_item_nothing_is_sent();
    macos::the_menu_bar_s_keys_outlast_an_opened_menu();
    macos::a_press_finds_the_entry_of_the_size_by_what_it_types();
    macos::the_quit_from_inside_a_handler_ends_the_loop(event_loop);
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::Cell;
    use std::io::Write as _;
    use std::time::Duration;

    use danywhere_core::menu_bar::Own;
    use danywhere_platform::menu_quit::{quit_as_the_menu_does, NoQuitItem};
    use objc2::rc::Retained;
    use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSMenu, NSMenuItem,
    };
    use objc2_foundation::{ns_string, NSObject, NSPoint, NSString};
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

    /// An item on `key`, as `Own::key` writes one, as muda makes it of that.
    fn item_of(mtm: MainThreadMarker, key: &str) -> Retained<NSMenuItem> {
        let (modifiers, character) = key.rsplit_once('+').expect("a key with ⌘");
        let mut mask = NSEventModifierFlags::empty();
        for modifier in modifiers.split('+') {
            mask |= match modifier {
                "Cmd" => NSEventModifierFlags::Command,
                "Shift" => NSEventModifierFlags::Shift,
                other => panic!("{other} in {key}"),
            };
        }
        let character = if character == "NumpadAdd" {
            mask |= NSEventModifierFlags::NumericPad;
            "+"
        } else {
            character
        };
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                ns_string!("Item"),
                None,
                &NSString::from_str(&character.to_lowercase()),
            )
        };
        item.setKeyEquivalentModifierMask(mask);
        item
    }

    /// What `item_of(key)` has left of its key once AppKit did to its menu
    /// what it does right after `menuWillOpen:`: it takes the key of "Show
    /// Help menu" (symbolic hot key 98, ⇧⌘/) from each item there. A menu
    /// can't be opened without a screen.
    fn key_after_opening(mtm: MainThreadMarker, key: &str) -> String {
        let menu = NSMenu::new(mtm);
        let item = item_of(mtm, key);
        menu.addItem(&item);
        let _: () = unsafe { msg_send![&*menu, suppressMenuCommandKeys: false] };
        item.keyEquivalent().to_string()
    }

    pub fn the_menu_bar_s_keys_outlast_an_opened_menu() {
        let mtm = main_thread();
        let known: bool = unsafe {
            msg_send![&*NSMenu::new(mtm), respondsToSelector: sel!(suppressMenuCommandKeys:)]
        };
        if !known {
            println!(
                "test the_menu_bar_s_keys_outlast_an_opened_menu ... not here: another AppKit"
            );
            return;
        }
        // The key macOS takes, unless the person gave "Show Help menu"
        // another one.
        println!(
            "⌘? after its menu was open: {:?}",
            key_after_opening(mtm, "Cmd+?")
        );
        for own in Own::ALL {
            if let Some(key) = own.key() {
                assert!(!key_after_opening(mtm, key).is_empty(), "{own:?}: {key}");
            }
        }
        println!("test the_menu_bar_s_keys_outlast_an_opened_menu ... ok");
    }

    /// The menu bar's own entry that a press of ⌘ and `code` chooses, whose
    /// key types `typed`; `plain`: what it types without ⌘.
    fn chosen(
        mtm: MainThreadMarker,
        flags: NSEventModifierFlags,
        typed: &str,
        plain: &str,
        code: u16,
    ) -> Option<Own> {
        let bar = NSMenu::new(mtm);
        let view = NSMenuItem::new(mtm);
        let menu = NSMenu::new(mtm);
        let target = Chosen::new(mtm);
        for (index, own) in Own::ALL.into_iter().enumerate() {
            let Some(key) = own.key() else { continue };
            let item = item_of(mtm, key);
            item.setTag(index as isize);
            unsafe {
                item.setTarget(Some(&target));
                item.setAction(Some(sel!(choose:)));
            }
            menu.addItem(&item);
        }
        view.setSubmenu(Some(&menu));
        bar.addItem(&view);
        danywhere_platform::app_menu::settle_in(&bar);
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown,
            NSPoint::new(0.0, 0.0),
            flags | NSEventModifierFlags::Command,
            0.0,
            0,
            None,
            &NSString::from_str(typed),
            &NSString::from_str(plain),
            false,
            code,
        )
        .expect("a key's event");
        bar.performKeyEquivalent(&event);
        target.ivars().get().map(|tag| Own::ALL[tag as usize])
    }

    define_class!(
        // SAFETY: NSObject has no subclassing requirements.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = Cell<Option<isize>>]
        struct Chosen;

        impl Chosen {
            #[unsafe(method(choose:))]
            fn choose(&self, item: &NSMenuItem) {
                self.ivars().set(Some(item.tag()));
            }
        }
    );

    impl Chosen {
        fn new(mtm: MainThreadMarker) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(Cell::new(None));
            unsafe { msg_send![super(this), init] }
        }
    }

    /// ⌘0 and ⌘=, which is Shift+0 on a German keyboard, never take each
    /// other's place. What the keys type is as macOS's keyboards say it
    /// (`UCKeyTranslate`); the last two rows hold on every keyboard, the
    /// others where AppKit goes by the event alone.
    pub fn a_press_finds_the_entry_of_the_size_by_what_it_types() {
        let mtm = main_thread();
        let none = NSEventModifierFlags::empty();
        let shift = NSEventModifierFlags::Shift;
        let pad = NSEventModifierFlags::NumericPad;
        for (what, flags, typed, plain, code, entry) in [
            ("US ⌘=", none, "=", "=", 24, Own::LargerOnEquals),
            ("US ⇧⌘=", shift, "=", "+", 24, Own::Larger),
            ("US ⌘-", none, "-", "-", 27, Own::Smaller),
            ("US and German ⌘0", none, "0", "0", 29, Own::ActualSize),
            ("German ⌘+", none, "+", "+", 30, Own::Larger),
            ("German ⇧⌘0", shift, "0", "=", 29, Own::LargerOnEquals),
            ("German ⌘-", none, "-", "-", 44, Own::Smaller),
            ("French ⇧⌘à", shift, "0", "0", 29, Own::ActualSize),
            ("French ⌘=", none, "=", "=", 44, Own::LargerOnEquals),
            ("French ⇧⌘=", shift, "=", "+", 44, Own::Larger),
            ("French ⌘-", none, "-", "-", 24, Own::Smaller),
            ("Swiss ⇧⌘1", shift, "1", "+", 18, Own::Larger),
            ("Swiss ⌘1", none, "1", "1", 18, Own::ViewHistory),
            ("Hungarian ⇧⌘3", shift, "3", "+", 20, Own::Larger),
            ("Swedish ⌘+", none, "+", "+", 27, Own::Larger),
            ("the number pad's +", pad, "+", "+", 69, Own::Larger),
            ("the number pad's -", pad, "-", "-", 78, Own::Smaller),
            ("the number pad's 0", pad, "0", "0", 82, Own::ActualSize),
        ] {
            assert_eq!(
                chosen(mtm, flags, typed, plain, code),
                Some(entry),
                "{what}"
            );
        }
        println!("test a_press_finds_the_entry_of_the_size_by_what_it_types ... ok");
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
