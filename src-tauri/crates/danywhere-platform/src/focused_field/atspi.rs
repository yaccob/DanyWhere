//! AT-SPI on Linux, for [`super::look_of`]: a thread of its own follows the
//! focus events on the accessibility bus (which object took the focus last,
//! and that a window went inactive); [`AtSpiFocus::look`] has a second
//! thread ask that object, its window and the screen saver, each call with a
//! short time limit, and waits for its answer [`LOOK_WITHIN`] at most: a
//! look that takes longer is unknown, and its late answer counts for
//! nothing. A look that finds the focused object no longer focused or its
//! window no longer active says so as the focus events do
//! ([`AtSpiFocus::on_change`]), once. It runs on the app's guard thread,
//! never on a dictation's.
//!
//! Nothing here reads a text, a name or a key: only roles and states.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use danywhere_core::typed_keys::{FieldLook, FocusedField};
use log::{debug, info};
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Structure};
use zbus::MatchRule;

use super::atspi_ids::{self, has, is_window};
use super::{look_of, Facts, FocusFacts};

/// How long one question to the bus may take.
const ASK_WITHIN: Duration = Duration::from_millis(250);

/// How long one look may take in all (`typed_keys::LOOK_WITHIN`): past it
/// the field is unknown (an application that answers slowly, a deep tree),
/// and nothing new is held.
pub const LOOK_WITHIN: Duration = danywhere_core::typed_keys::LOOK_WITHIN;

/// How long the follower waits before it tries the bus again.
const AGAIN_AFTER: Duration = Duration::from_secs(5);

/// How far up the tree a window is looked for.
const MOST_PARENTS: usize = 64;

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";

/// Who hears that the focus may have changed.
type OnChange = Mutex<Option<Box<dyn Fn() + Send + Sync>>>;

/// What the follower learnt.
#[derive(Default)]
struct Followed {
    /// The accessibility bus, while the follower is connected to it.
    bus: Option<Connection>,
    /// The object that took the focus last: its application's name on the
    /// bus and its path.
    focus: Option<(String, OwnedObjectPath)>,
}

/// The focused field as AT-SPI tells it.
pub struct AtSpiFocus {
    followed: Arc<Mutex<Followed>>,
    on_change: Arc<OnChange>,
    /// The thread that asks, once started.
    looker: Mutex<Option<Looker>>,
}

/// The thread that asks the bus for a look, and whether a question to it
/// is still out (a look that ran past [`LOOK_WITHIN`]).
struct Looker {
    ask: Sender<()>,
    answers: Receiver<FieldLook>,
    out: bool,
}

/// What the looking thread keeps between looks.
struct Asker {
    followed: Arc<Mutex<Followed>>,
    on_change: Arc<OnChange>,
    /// The session bus for the screen saver's word, kept between looks and
    /// made again after a failure.
    session: Option<Connection>,
    /// Whether the last look found the focus gone from its object.
    gone: bool,
}

impl AtSpiFocus {
    /// Starts following the focus, on a thread of its own that runs as long
    /// as the app does.
    pub fn start() -> Arc<Self> {
        let focus = Arc::new(Self {
            followed: Arc::new(Mutex::new(Followed::default())),
            on_change: Arc::new(Mutex::new(None)),
            looker: Mutex::new(None),
        });
        let followed = Arc::clone(&focus.followed);
        let on_change = Arc::clone(&focus.on_change);
        let started = std::thread::Builder::new()
            .name("focused-field".into())
            .spawn(move || loop {
                match follow(&followed, &on_change) {
                    Ok(()) => {}
                    Err(e) => debug!("Focused field: AT-SPI isn't followed ({e})"),
                }
                lock(&followed).bus = None;
                std::thread::sleep(AGAIN_AFTER);
            });
        if let Err(e) = started {
            info!("Focused field: its follower didn't start ({e}); every field is unknown");
        }
        focus
    }

    /// Called whenever the focus may have changed, from the follower's
    /// thread.
    pub fn on_change(&self, call: Box<dyn Fn() + Send + Sync>) {
        *self
            .on_change
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(call);
    }

    /// The looking thread, started at the first look.
    fn start_looker(&self) -> Option<Looker> {
        let (ask, asked) = mpsc::channel::<()>();
        let (answer, answers) = mpsc::channel();
        let mut asker = Asker {
            followed: Arc::clone(&self.followed),
            on_change: Arc::clone(&self.on_change),
            session: None,
            gone: false,
        };
        let started = std::thread::Builder::new()
            .name("focused-field-look".into())
            .spawn(move || {
                for () in asked {
                    if answer.send(asker.look()).is_err() {
                        break;
                    }
                }
            });
        match started {
            Ok(_) => Some(Looker {
                ask,
                answers,
                out: false,
            }),
            Err(e) => {
                info!(
                    "Focused field: its looking thread didn't start ({e}); every field is unknown"
                );
                None
            }
        }
    }
}

impl Asker {
    fn look(&mut self) -> FieldLook {
        let facts = self.facts();
        // The focus left its object without a focus event (a window that
        // came to the front of its own accord): as good as one.
        let gone = facts.focus.as_ref().is_some_and(|focus| {
            has(&focus.states, atspi_ids::STATE_DEFUNCT)
                || !has(&focus.states, atspi_ids::STATE_FOCUSED)
                || focus.window_active == Some(false)
        });
        if gone && !self.gone {
            tell(&self.on_change);
        }
        self.gone = gone;
        look_of(&facts)
    }

    fn facts(&mut self) -> Facts {
        let deadline = Instant::now() + LOOK_WITHIN;
        let (bus, focus) = {
            let followed = lock(&self.followed);
            (followed.bus.clone(), followed.focus.clone())
        };
        let focus = match (bus, focus) {
            (Some(bus), Some((app, path))) => focus_facts(&bus, &app, &path, deadline),
            _ => None,
        };
        let locked = self.screen_locked(deadline);
        if Instant::now() > deadline {
            debug!("Focused field: the look took longer than {LOOK_WITHIN:?}; unknown");
            return Facts::default();
        }
        Facts { locked, focus }
    }

    /// Whether a screen saver on the session bus says the screen is locked
    /// (GNOME's, then the freedesktop one KDE Plasma and others offer),
    /// over the session bus kept from the last look.
    fn screen_locked(&mut self, deadline: Instant) -> Option<bool> {
        if self.session.is_none() {
            self.session = zbus::blocking::connection::Builder::session()
                .ok()?
                .method_timeout(ASK_WITHIN)
                .build()
                .ok();
        }
        screen_locked_on(self.session.as_ref()?, deadline)
    }
}

impl FocusedField for AtSpiFocus {
    /// Asks the looking thread and waits [`LOOK_WITHIN`] at most. Where the
    /// question of a look before is still out, its answer, once it comes,
    /// is too old to count, and the look asks afresh in the time left.
    fn look(&self) -> FieldLook {
        let deadline = Instant::now() + LOOK_WITHIN;
        let mut kept = self.looker.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.is_none() {
            *kept = self.start_looker();
        }
        let Some(looker) = kept.as_mut() else {
            return FieldLook::Unknown;
        };
        let wait = |looker: &Looker| {
            looker
                .answers
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        };
        if looker.out {
            match wait(looker) {
                Ok(_) => looker.out = false,
                Err(mpsc::RecvTimeoutError::Timeout) => return FieldLook::Unknown,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    *kept = None;
                    return FieldLook::Unknown;
                }
            }
        }
        if looker.ask.send(()).is_err() {
            *kept = None;
            return FieldLook::Unknown;
        }
        looker.out = true;
        match wait(looker) {
            Ok(look) => {
                looker.out = false;
                look
            }
            Err(mpsc::RecvTimeoutError::Timeout) => FieldLook::Unknown,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                *kept = None;
                FieldLook::Unknown
            }
        }
    }
}

/// Tells whoever listens that the focus may have changed.
fn tell(on_change: &OnChange) {
    if let Some(call) = on_change
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
    {
        call();
    }
}

fn lock(followed: &Mutex<Followed>) -> std::sync::MutexGuard<'_, Followed> {
    followed.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the desktop's accessibility bus answers: without it no field
/// can be told.
pub fn readable() -> bool {
    a11y_bus().is_ok()
}

/// The accessibility bus, by the address the session bus gives.
fn a11y_bus() -> zbus::Result<Connection> {
    let session = zbus::blocking::connection::Builder::session()?
        .method_timeout(ASK_WITHIN)
        .build()?;
    let address: String = session
        .call_method(
            Some("org.a11y.Bus"),
            "/org/a11y/bus",
            Some("org.a11y.Bus"),
            "GetAddress",
            &(),
        )?
        .body()
        .deserialize()?;
    zbus::blocking::connection::Builder::address(address.as_str())?
        .method_timeout(ASK_WITHIN)
        .build()
}

/// Follows the focus events until the bus goes away.
fn follow(followed: &Mutex<Followed>, on_change: &OnChange) -> zbus::Result<()> {
    let bus = a11y_bus()?;
    for event in [
        "object:state-changed:focused",
        "window:activate",
        "window:deactivate",
    ] {
        register_event(&bus, event);
    }
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.a11y.atspi.Event.Object")?
        .member("StateChanged")?
        .build();
    let windows = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.a11y.atspi.Event.Window")?
        .build();
    let states = MessageIterator::for_match_rule(rule, &bus, Some(64))?;
    let window_events = MessageIterator::for_match_rule(windows, &bus, Some(64))?;
    lock(followed).bus = Some(bus.clone());
    info!("Focused field: following the focus through AT-SPI");

    let tell = || tell(on_change);
    std::thread::scope(|scope| {
        // Window events only say that the focus may have moved.
        scope.spawn(|| {
            for message in window_events {
                if message.is_err() {
                    break;
                }
                tell();
            }
        });
        for message in states {
            let Ok(message) = message else {
                break;
            };
            if let Some(focus) = focus_gained(&message) {
                lock(followed).focus = Some(focus);
                tell();
            }
        }
    });
    Err(zbus::Error::Failure(
        "the accessibility bus went away".into(),
    ))
}

/// The object a `StateChanged` event says took the focus, if it says so.
fn focus_gained(message: &zbus::Message) -> Option<(String, OwnedObjectPath)> {
    let body = message.body();
    let fields: Structure = body.deserialize().ok()?;
    let fields = fields.fields();
    let detail = fields.first().and_then(|v| <&str>::try_from(v).ok())?;
    let gained = fields.get(1).and_then(|v| i32::try_from(v).ok())? == 1;
    if detail != "focused" || !gained {
        return None;
    }
    let header = message.header();
    Some((header.sender()?.to_string(), header.path()?.clone().into()))
}

/// Asks the registry to have the applications send `event`; older and newer
/// registries take different arguments.
fn register_event(bus: &Connection, event: &str) {
    let registry = (
        Some("org.a11y.atspi.Registry"),
        "/org/a11y/atspi/registry",
        Some("org.a11y.atspi.Registry"),
        "RegisterEvent",
    );
    let newer = bus.call_method(
        registry.0,
        registry.1,
        registry.2,
        registry.3,
        &(event, Vec::<String>::new(), ""),
    );
    if newer.is_err() {
        let _ = bus.call_method(registry.0, registry.1, registry.2, registry.3, &(event,));
    }
}

/// The role and states of the focused object, and whether its window is
/// the active one; `None` where it doesn't answer.
fn focus_facts(
    bus: &Connection,
    app: &str,
    path: &OwnedObjectPath,
    deadline: Instant,
) -> Option<FocusFacts> {
    let role = role_of(bus, app, path)?;
    let states = states_of(bus, app, path)?;
    let mut window_active = None;
    let (mut app, mut at) = (app.to_string(), path.clone());
    for _ in 0..MOST_PARENTS {
        if Instant::now() > deadline {
            break;
        }
        let Some((parent_app, parent)) = parent_of(bus, &app, &at) else {
            break;
        };
        if parent.as_str() == "/org/a11y/atspi/null" {
            break;
        }
        (app, at) = (parent_app, parent);
        let Some(parent_role) = role_of(bus, &app, &at) else {
            break;
        };
        if is_window(parent_role) {
            window_active = states_of(bus, &app, &at).map(|s| has(&s, atspi_ids::STATE_ACTIVE));
            break;
        }
    }
    Some(FocusFacts {
        role,
        states,
        window_active,
    })
}

fn role_of(bus: &Connection, app: &str, path: &OwnedObjectPath) -> Option<u32> {
    bus.call_method(Some(app), path.as_str(), Some(ACCESSIBLE), "GetRole", &())
        .ok()?
        .body()
        .deserialize()
        .ok()
}

fn states_of(bus: &Connection, app: &str, path: &OwnedObjectPath) -> Option<Vec<u32>> {
    bus.call_method(Some(app), path.as_str(), Some(ACCESSIBLE), "GetState", &())
        .ok()?
        .body()
        .deserialize()
        .ok()
}

fn parent_of(
    bus: &Connection,
    app: &str,
    path: &OwnedObjectPath,
) -> Option<(String, OwnedObjectPath)> {
    let value: OwnedValue = bus
        .call_method(
            Some(app),
            path.as_str(),
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(ACCESSIBLE, "Parent"),
        )
        .ok()?
        .body()
        .deserialize::<zbus::zvariant::Value>()
        .ok()?
        .try_to_owned()
        .ok()?;
    <(String, OwnedObjectPath)>::try_from(value).ok()
}

/// What the screen savers on `session` say, until `deadline`.
fn screen_locked_on(session: &Connection, deadline: Instant) -> Option<bool> {
    let mut said = None;
    for (name, path) in [
        ("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver"),
        (
            "org.freedesktop.ScreenSaver",
            "/org/freedesktop/ScreenSaver",
        ),
        ("org.freedesktop.ScreenSaver", "/ScreenSaver"),
    ] {
        if Instant::now() > deadline {
            break;
        }
        let active: Option<bool> = session
            .call_method(Some(name), path, Some(name), "GetActive", &())
            .ok()
            .and_then(|reply| reply.body().deserialize().ok());
        match active {
            Some(true) => return Some(true),
            Some(false) => said = Some(false),
            None => {}
        }
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
    use std::time::Instant;

    /// A private session bus and the stand-in desktop on it
    /// (`atspi_fake.py`).
    struct FakeDesktop {
        bus: Child,
        fake: Child,
        to: ChildStdin,
        from: BufReader<ChildStdout>,
    }

    impl FakeDesktop {
        fn start() -> Self {
            let mut bus = Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--print-address=1"])
                .stdout(Stdio::piped())
                .spawn()
                .expect("dbus-daemon");
            let mut address = String::new();
            BufReader::new(bus.stdout.take().unwrap())
                .read_line(&mut address)
                .unwrap();
            // Only this test reads the session bus: they run one at a time.
            std::env::set_var("DBUS_SESSION_BUS_ADDRESS", address.trim());
            let script = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/focused_field/atspi_fake.py"
            );
            let mut fake = Command::new("python3")
                .arg(script)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .expect("python3 with gi");
            let to = fake.stdin.take().unwrap();
            let mut from = BufReader::new(fake.stdout.take().unwrap());
            let mut line = String::new();
            from.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "ready");
            Self {
                bus,
                fake,
                to,
                from,
            }
        }

        fn say(&mut self, what: &str) {
            writeln!(self.to, "{what}").unwrap();
            let mut line = String::new();
            self.from.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "done");
        }
    }

    impl Drop for FakeDesktop {
        fn drop(&mut self) {
            let _ = self.fake.kill();
            let _ = self.bus.kill();
            let _ = self.fake.wait();
            let _ = self.bus.wait();
        }
    }

    fn becomes(focus: &AtSpiFocus, look: FieldLook) {
        let until = Instant::now() + Duration::from_secs(3);
        while focus.look() != look {
            assert!(Instant::now() < until, "never {look:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Found in review: a look ends within [`LOOK_WITHIN`] although each
    /// question may take [`ASK_WITHIN`] (here the window answers each in
    /// 200 ms, within its limit).
    #[test]
    #[ignore = "starts a private D-Bus and a stand-in desktop"]
    fn a_look_ends_within_its_limit() {
        let mut desktop = FakeDesktop::start();
        let focus = AtSpiFocus::start();
        let until = Instant::now() + Duration::from_secs(3);
        while lock(&focus.followed).bus.is_none() {
            assert!(Instant::now() < until, "never followed");
            std::thread::sleep(Duration::from_millis(20));
        }
        desktop.say("focus text");
        becomes(&focus, FieldLook::NotSecret);
        desktop.say("slow 200");
        for _ in 0..3 {
            let began = Instant::now();
            let _ = focus.look();
            let took = began.elapsed();
            assert!(
                took < LOOK_WITHIN + Duration::from_millis(50),
                "the look took {took:?}"
            );
        }
        desktop.say("slow 0");
        becomes(&focus, FieldLook::NotSecret);
    }

    /// A window that goes inactive without a focus event of its object is
    /// told as a change once, at the look that finds it.
    #[test]
    #[ignore = "starts a private D-Bus and a stand-in desktop"]
    fn a_focus_found_gone_is_told_once() {
        let mut desktop = FakeDesktop::start();
        let focus = AtSpiFocus::start();
        let until = Instant::now() + Duration::from_secs(3);
        while lock(&focus.followed).bus.is_none() {
            assert!(Instant::now() < until, "never followed");
            std::thread::sleep(Duration::from_millis(20));
        }
        desktop.say("focus text");
        becomes(&focus, FieldLook::NotSecret);
        let changes = Arc::new(Mutex::new(0usize));
        let counted = Arc::clone(&changes);
        focus.on_change(Box::new(move || *counted.lock().unwrap() += 1));
        desktop.say("quietly inactive");
        becomes(&focus, FieldLook::Unknown);
        let told = *changes.lock().unwrap();
        assert_eq!(told, 1, "told at the look that found it gone");
        let _ = focus.look();
        let _ = focus.look();
        assert_eq!(*changes.lock().unwrap(), told, "and only then");
    }

    /// Needs `dbus-daemon` and Python with PyGObject (`gi`):
    /// `cargo test -p danywhere-platform --lib focused_field::atspi -- --ignored --test-threads=1`,
    /// one test at a time, since each puts its own bus into the environment.
    #[test]
    #[ignore = "starts a private D-Bus and a stand-in desktop"]
    fn follows_a_fake_desktop() {
        let mut desktop = FakeDesktop::start();
        assert!(readable());
        let focus = AtSpiFocus::start();
        let changes = Arc::new(Mutex::new(0usize));
        let counted = Arc::clone(&changes);
        focus.on_change(Box::new(move || *counted.lock().unwrap() += 1));
        // Nothing took the focus yet.
        assert_eq!(focus.look(), FieldLook::Unknown);
        let until = Instant::now() + Duration::from_secs(3);
        while lock(&focus.followed).bus.is_none() {
            assert!(Instant::now() < until, "never followed");
            std::thread::sleep(Duration::from_millis(20));
        }

        desktop.say("focus text");
        becomes(&focus, FieldLook::NotSecret);
        desktop.say("focus password");
        becomes(&focus, FieldLook::Secret);
        desktop.say("focus text");
        becomes(&focus, FieldLook::NotSecret);
        desktop.say("inactive");
        becomes(&focus, FieldLook::Unknown);
        desktop.say("active");
        becomes(&focus, FieldLook::NotSecret);
        assert!(*changes.lock().unwrap() >= 5);

        // Each answer within its limit, the look as a whole too late: unknown.
        desktop.say("slow 150");
        assert_eq!(focus.look(), FieldLook::Unknown);
        desktop.say("slow 0");
        becomes(&focus, FieldLook::NotSecret);

        // The desktop goes away: the field is unknown at once.
        drop(desktop);
        becomes(&focus, FieldLook::Unknown);
    }
}
