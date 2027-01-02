//! DanyWhere: every recording begun in the profile A and every way it can end once the
//! profile B is in front, one table of both, with what comes of each written out. B has
//! every kind of shortcut, or lacks one: it is then that the recording may have no place in
//! B's workflow. Each row is played with B's workflow as the lists make it and changed by
//! the person, and with B's shortcuts on A's combinations and on others.
//!
//! What is played is what the person does: a key reaches DanyWhere only where it is
//! registered at that moment, as `profile_sync` says. Each shortcut appends a word of its
//! own to the text, so the text says which one's values the recording ended with.
//!
//! What holds in every row, whatever it says: the recording ends once at most, its text is
//! whole, a language model is asked once or not at all, and History has the text and what
//! was spoken as the instruction.

use super::*;
use danywhere_core::end_keys::{end_id_of, EndKey};
use danywhere_core::instruction_keys::instruction_id_of;
use danywhere_core::key_combo::registration::{key_registration, KeyRegistration};
use danywhere_core::key_sides::same_press;
use danywhere_core::start_keys::hold_id_of;
use danywhere_core::transcription_coordinator::TapThroughPhase;

const RETURN: &str = "return";
/// What is dictated, and what the language model makes of it.
const TEXT: &str = "hello";
const ANSWER: &str = "polished";
/// A start shortcut B has beside its own, which ends nothing.
const ENDS_NOTHING: &str = "ctrl+f3";

/// The shortcuts of the profile B. One without a start and without a hold shortcut is none:
/// the app refuses it (`start_keys::still_starts`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum B {
    /// A start, a hold and an end shortcut on its dictation key, an end shortcut on
    /// [`RETURN`] and an instruction shortcut, as A has them.
    All,
    /// The same, and its mode is "Never".
    Never,
    /// The same without the instruction shortcut.
    NoInstruction,
    /// Without the hold shortcut.
    OnlyStarts,
    /// Without the start shortcut and the end shortcut on the same key.
    OnlyHolds,
    /// Nothing but the hold shortcut.
    HoldAlone,
}

/// Where B's shortcuts lie.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Lies {
    /// On A's combinations, under ids of B's own.
    Here,
    /// On others, under the ids A's have.
    There,
    /// Once so and once so.
    Both,
}

/// The recording that runs in A when B comes to the front.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Begun {
    /// The dictation key was tapped.
    Tapped,
    /// The dictation key is down.
    Held,
    /// The dictation key was tapped, then the instruction shortcut.
    InstructionTapped,
    /// The dictation key was tapped, and the instruction shortcut is down.
    InstructionHeld,
    /// The dictation key is down, and the instruction shortcut was tapped.
    HeldThenInstruction,
    /// A only holds, its dictation key is down and its hold time hasn't passed: nothing
    /// shows yet.
    Secret,
    /// The dictation key was tapped while the dictation before was worked on, which is done
    /// only once B is in front: then it starts.
    WaitedTapped,
    /// The same, and the key is down.
    WaitedHeld,
}

/// What the person does with B in front. What is down of A's is let go of afterwards.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Does {
    /// B's dictation key tapped.
    Taps,
    /// B's dictation key held and let go of.
    Holds,
    Returns,
    /// B's instruction shortcut held and let go of.
    Instructs,
    /// "Insert" on the overlay, where it is offered.
    Inserts,
    /// The command from outside.
    Commands,
    /// Back to A, after a key of B that ends nothing was tapped or without, and there this.
    GoesBack(Pressed, InA),
    Cancels,
    /// Nothing but letting go of A's key, before its hold time passes.
    LetsGoAtOnce,
    /// The same after that.
    LetsGo,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Pressed {
    Nothing,
    AKeyOfB,
}

/// What the person does back in A, where none of its keys is down.
#[derive(Debug, Clone, Copy, PartialEq)]
enum InA {
    Taps,
    Returns,
    /// Its instruction shortcut tapped, which cuts nothing after an instruction, and then
    /// its dictation key.
    InstructsAndTaps,
}

/// With which shortcut's values the recording ended.
#[derive(Debug, Clone, Copy, PartialEq)]
enum By {
    /// B's end shortcut on its dictation key.
    Press,
    /// B's hold shortcut.
    LetGo,
    Return,
    Instruction,
    /// No shortcut's.
    Insert,
    /// The same of A.
    PressInA,
    LetGoInA,
    ReturnInA,
    InstructionInA,
}

/// What comes of it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum To {
    /// The language model is asked once, and its answer goes in.
    Asked(By),
    /// The text goes in as it was spoken, and no language model is asked.
    Spoken(By),
    RunsOn,
    /// The recording goes, and History has nothing of it.
    Dropped,
}

impl By {
    const ALL: [Self; 9] = [
        Self::Press,
        Self::LetGo,
        Self::Return,
        Self::Instruction,
        Self::Insert,
        Self::PressInA,
        Self::LetGoInA,
        Self::ReturnInA,
        Self::InstructionInA,
    ];

    /// The word its shortcut appends, and the profile the dictation ends in.
    fn says(self) -> (&'static str, &'static str) {
        match self {
            Self::Press => (" pressed", DEFAULT_PROFILE_ID),
            Self::LetGo => (" let go", DEFAULT_PROFILE_ID),
            Self::Return => (" returned", DEFAULT_PROFILE_ID),
            Self::Instruction => (" instructed", DEFAULT_PROFILE_ID),
            Self::Insert => ("", DEFAULT_PROFILE_ID),
            Self::PressInA => (" pressed in a", A),
            Self::LetGoInA => (" let go in a", A),
            Self::ReturnInA => (" returned in a", A),
            Self::InstructionInA => (" instructed in a", A),
        }
    }
}

/// The keys of a profile with every kind of shortcut. In B pressing its dictation key asks
/// a language model, letting go of it and [`RETURN`] don't; in A it is the other way round,
/// so an end that took A's word is seen.
fn every_key(
    values: &mut ProfileValues,
    [dictates, instructs]: [&str; 2],
    says: [By; 4],
    press_asks: bool,
) {
    let [press, let_go, on_return, instruction] = says.map(|by| by.says().0.to_string());
    values.start_keys.truncate(1);
    values.start_keys[0].shortcut = dictates.to_string();
    let only = |keys: &mut Vec<EndKey>, shortcut: &str, append: String| {
        keys.truncate(1);
        keys[0].shortcut = shortcut.to_string();
        keys[0].append_text = append;
    };
    only(&mut values.hold_keys, dictates, let_go);
    only(&mut values.end_keys, dictates, press);
    only(&mut values.instruction_keys, instructs, instruction);
    values.hold_keys[0].post_processes = !press_asks;
    values.end_keys[0].post_processes = press_asks;
    let mut returns = values.end_keys[0].clone();
    (returns.id, returns.shortcut) = (RETURN.to_string(), RETURN.to_string());
    (returns.append_text, returns.post_processes) = (on_return, !press_asks);
    values.end_keys.push(returns);
}

impl B {
    fn leaves_out(self, values: &mut ProfileValues) {
        let only_return = |keys: &mut Vec<EndKey>| keys.retain(|key| key.shortcut == RETURN);
        match self {
            Self::All => {}
            Self::Never => values.post_process_mode = PostProcessMode::Never,
            Self::NoInstruction => values.instruction_keys.clear(),
            Self::OnlyStarts => values.hold_keys.clear(),
            Self::OnlyHolds => {
                values.start_keys.clear();
                only_return(&mut values.end_keys);
            }
            Self::HoldAlone => {
                values.start_keys.clear();
                values.end_keys.clear();
                values.instruction_keys.clear();
            }
        }
    }
}

/// A key of B that ends no recording that runs on.
fn ends_nothing(b: B, dictates: &'static str) -> &'static str {
    match b {
        B::OnlyHolds | B::HoldAlone => dictates,
        _ => ENDS_NOTHING,
    }
}

/// The keys of B that lie `lies`: its dictation key and its instruction shortcut.
fn keys_of_b(lies: Lies) -> [&'static str; 2] {
    match lies {
        Lies::Here => KEYS_OF_A,
        _ => KEYS_OF_B,
    }
}

/// The profiles A and B, B as the defaults; A without a start shortcut where `a_only_holds`.
fn two_profiles(url: &str, b: B, lies: Lies, changed: bool, a_only_holds: bool) -> AppSettings {
    let mut settings = AppSettings {
        hold_threshold_ms: HOLD.as_millis() as u64,
        profile_auto_by_app: true,
        ..factory_keys(url, PostProcessMode::WithInstructionKey)
    };
    let factory = ProfileValues::from_settings(&settings);
    let mut of_b = factory.clone();
    let says = [By::Press, By::LetGo, By::Return, By::Instruction];
    every_key(&mut of_b, keys_of_b(lies), says, true);
    let mut another = of_b.start_keys[0].clone();
    (another.id, another.shortcut) = ("another".to_string(), ENDS_NOTHING.to_string());
    of_b.start_keys.push(another);
    b.leaves_out(&mut of_b);
    of_b.workflow = None;
    of_b.apply_to(&mut settings);
    let mut settings = as_held(settings);
    let mut a = danywhere_core::profiles::profile_for_test(&settings, A, "A", |values| {
        values.start_keys = factory.start_keys.clone();
        values.hold_keys = factory.hold_keys.clone();
        values.end_keys = factory.end_keys.clone();
        values.instruction_keys = factory.instruction_keys.clone();
        values.post_process_mode = PostProcessMode::WithInstructionKey;
        let says = [
            By::PressInA,
            By::LetGoInA,
            By::ReturnInA,
            By::InstructionInA,
        ];
        every_key(values, KEYS_OF_A, says, false);
        if a_only_holds {
            values.start_keys.clear();
            values.end_keys.retain(|key| key.shortcut == RETURN);
        }
        if lies == Lies::Here {
            let ends = values.hold_keys.iter_mut().chain(&mut values.end_keys);
            let ids = ends.chain(&mut values.instruction_keys);
            let ids = ids.map(|key| &mut key.id);
            for id in ids.chain(values.start_keys.iter_mut().map(|key| &mut key.id)) {
                id.push_str("_a");
            }
        }
    });
    a.apps = vec![A_APP.to_string()];
    settings.profiles.push(a);
    stored::settle(&mut settings, KeyPlatform::current(), None);
    if !changed {
        return settings;
    }
    let edits = changes(&settings, Drawn::HoldTime);
    edited(settings, DEFAULT_PROFILE_ID, Edit::Several { edits })
}

/// A key that is down: what it went to.
struct Down {
    keys: &'static str,
    /// The binding that heard it, with its combination; `None` where it isn't registered
    /// and so went to the application in front.
    heard: Option<(String, String)>,
    /// Whether the keyboard library holds the press back until its hold time passed, and
    /// whether that has.
    through: bool,
    held: bool,
}

/// The app with the person at its keys.
struct Desk {
    side: Arc<Side>,
    coordinator: TranscriptionCoordinator,
    ports: FakePorts,
    down: Vec<Down>,
    /// When a key went down last: the coordinator takes two presses within 30 ms for one.
    pressed_at: Option<Instant>,
}

impl Desk {
    /// The coordinator has carried out what it was sent.
    fn settles(&self) {
        std::thread::sleep(Duration::from_millis(25));
    }

    /// Waits until `done`, as long as a busy machine may take, and says whether it is.
    fn comes_to(&self, done: impl Fn(&Self) -> bool) -> bool {
        self.within(HOLD * 50, done)
    }

    fn within(&self, limit: Duration, done: impl Fn(&Self) -> bool) -> bool {
        let waited = Instant::now();
        while !done(self) && waited.elapsed() < limit {
            self.settles();
        }
        done(self)
    }

    fn records(&self) -> bool {
        self.coordinator.phase().records_shown()
    }

    /// It records, and the tap that began it counts as one: its key holds nothing more.
    fn runs_on(&self) -> bool {
        self.records() && !self.side.held.is_held()
    }

    fn hold_time_passes(&mut self) {
        std::thread::sleep(HOLD + HOLD / 2);
        for down in self.down.iter_mut().filter(|down| down.through) {
            down.held = true;
            if let Some((binding, keys)) = &down.heard {
                let (phase, now) = (TapThroughPhase::Held, Instant::now());
                self.coordinator.send_tap_through(binding, keys, phase, now);
            }
        }
        self.settles();
    }

    fn is_down(&self, keys: &str) -> bool {
        self.down.iter().any(|down| down.keys == keys)
    }

    /// Who hears a press of `keys` now, as `profile_sync::sync_now` registers them.
    fn heard_by(&self, keys: &str) -> Option<(String, String)> {
        let (now, _, layer) = self.side.keys();
        let recording = self.coordinator.phase().records_shown();
        let workflows = &self.side.workflows;
        let registered =
            crate::shortcut::profile_sync::desired_in(&now, &layer, recording, true, workflows);
        let mut registered = registered.into_values();
        let heard = registered.find(|one| same_press(&one.current_binding, keys))?;
        Some((heard.id, heard.current_binding))
    }

    fn edge(&self, (binding, keys): &(String, String), down: bool, now: Instant) {
        let coordinator = &self.coordinator;
        if let Some(id) = end_id_of(binding) {
            coordinator.send_end_key(id, keys, down, HOLD, now);
        } else if let Some(id) = instruction_id_of(binding) {
            coordinator.send_instruction_key(id, keys, down, HOLD, now);
        } else {
            coordinator.send_input(binding, keys, down, HOLD, now);
        }
    }

    fn press(&mut self, keys: &'static str) {
        if self.is_down(keys) {
            return;
        }
        let soon = Duration::from_millis(50);
        while self.pressed_at.is_some_and(|at| at.elapsed() < soon) {
            self.settles();
        }
        let heard = self.heard_by(keys);
        let library = self.side.settings.keyboard_implementation;
        let through = heard.as_ref().is_some_and(|(binding, keys)| {
            let how = key_registration(binding, keys, KeyPlatform::current(), library);
            hold_id_of(binding).is_some()
                && how == KeyRegistration::TapThrough
                && !self.coordinator.phase().records_shown()
        });
        // When it is said to go down, not when its way began: two presses closer together
        // than a hand's count as one.
        let now = Instant::now();
        self.pressed_at = Some(now);
        match &heard {
            Some((binding, keys)) if through => {
                let phase = TapThroughPhase::Pressed;
                self.coordinator.send_tap_through(binding, keys, phase, now);
            }
            Some(heard) => self.edge(heard, true, now),
            None => {}
        }
        self.down.push(Down {
            keys,
            heard,
            through,
            held: false,
        });
    }

    fn let_go(&mut self, keys: &str) {
        self.let_go_at(keys, Instant::now());
    }

    fn let_go_at(&mut self, keys: &str, now: Instant) {
        let Some(at) = self.down.iter().position(|down| down.keys == keys) else {
            return;
        };
        let down = self.down.remove(at);
        match &down.heard {
            Some((binding, keys)) if down.through => {
                let phase = match down.held {
                    true => TapThroughPhase::Released,
                    false => TapThroughPhase::Tapped,
                };
                self.coordinator.send_tap_through(binding, keys, phase, now);
            }
            Some(heard) => self.edge(heard, false, now),
            None => {}
        }
        self.settles();
    }

    fn tap(&mut self, keys: &'static str) {
        if !self.is_down(keys) {
            // The coordinator asks for the workflow at each edge: so it hears of both before
            // it goes on, and the key is down so briefly, however busy the machine is.
            let side = Arc::clone(&self.side);
            let asks = side.looks.lock().unwrap();
            self.press(keys);
            let pressed = self.pressed_at.unwrap_or_else(Instant::now);
            self.let_go_at(keys, Instant::now().min(pressed + HOLD / 10));
            drop(asks);
            self.settles();
        }
    }

    fn hold(&mut self, keys: &'static str) {
        if !self.is_down(keys) {
            self.press(keys);
            self.hold_time_passes();
            self.let_go(keys);
        }
    }

    /// As `profile_sync::tell_the_rules`.
    fn comes_to_front(&self, app: &'static str) {
        *self.side.front.lock().unwrap() = app;
        let (_, kept, _) = self.side.keys();
        if !self.side.workflows.standing().keys_are_of(&kept) {
            // Told twice, as a pass of the shortcuts may: as the coordinator looks for the
            // second time, it is done with the first.
            self.coordinator.workflow_changed();
            self.coordinator.workflow_changed();
            let looked = self.comes_to(|desk| {
                let (front, often) = *desk.side.looks.lock().unwrap();
                front == app && often > 1
            });
            assert!(looked, "the coordinator looks at what is in front");
        }
        // Where the recording stays in its own workflow, nothing tells of it.
        self.within(HOLD * 3, |desk| {
            desk.side.workflows.standing().keys_are_of(&kept)
        });
        self.settles();
    }

    fn begins(&mut self, begun: Begun) {
        let [dictates, instructs] = KEYS_OF_A;
        match begun {
            Begun::Secret => {
                self.press(dictates);
                self.settles();
                return;
            }
            Begun::WaitedTapped | Begun::WaitedHeld => {
                self.tap(dictates);
                assert!(self.comes_to(Self::runs_on), "the dictation before");
                self.tap(dictates);
                let limit = Duration::from_secs(10);
                self.ports.expect_finished(limit, "the dictation before");
                self.ports.take_events();
            }
            _ => {}
        }
        match begun {
            Begun::Held | Begun::HeldThenInstruction | Begun::WaitedHeld => {
                self.press(dictates);
                self.hold_time_passes();
            }
            _ => self.tap(dictates),
        }
        if !begun.waits() {
            let begins = match self.down.is_empty() {
                true => self.comes_to(Self::runs_on),
                false => self.comes_to(Self::records),
            };
            assert!(begins, "{begun:?}: it records");
        }
        match begun {
            Begun::InstructionTapped | Begun::HeldThenInstruction => self.tap(instructs),
            Begun::InstructionHeld => {
                self.press(instructs);
                self.hold_time_passes();
            }
            _ => {}
        }
        if begun.waits() {
            assert!(!self.records(), "{begun:?}: it waits");
        }
    }

    fn does(&mut self, does: Does, [dictates, instructs]: [&'static str; 2], idle: &'static str) {
        match does {
            Does::Taps => self.tap(dictates),
            Does::Holds => self.hold(dictates),
            Does::Returns => self.tap(RETURN),
            Does::Instructs => self.hold(instructs),
            Does::Inserts => {
                let offer = |desk: &Self| *desk.side.offered.lock().unwrap();
                self.within(HOLD * 3, |desk| offer(desk).is_some());
                let offered = offer(self);
                if let Some(turn) = offered {
                    self.coordinator.insert_recording(turn);
                }
            }
            // As `signal_handle::workflow_now`: of the profile in front, whatever is down.
            Does::Commands => {
                let settings = &self.side.settings;
                let now = settings_now(settings, Some(self.side.front()));
                let library = now.keyboard_implementation;
                let kept = (self.side.workflows).of(&now, KeyPlatform::current(), library);
                let values = ProfileValues::from_settings(&now);
                let toggle = danywhere_core::workflow::commands::command(&kept, &values, false);
                self.coordinator.send_command(toggle, "test");
            }
            Does::GoesBack(pressed, then) => {
                if pressed == Pressed::AKeyOfB {
                    self.tap(idle);
                }
                self.comes_to_front(A_APP);
                match then {
                    _ if !self.down.is_empty() => {}
                    InA::Taps => self.tap(KEYS_OF_A[0]),
                    InA::Returns => self.tap(RETURN),
                    InA::InstructsAndTaps => {
                        self.tap(KEYS_OF_A[1]);
                        self.tap(KEYS_OF_A[0]);
                    }
                }
            }
            Does::Cancels => self.coordinator.cancel(),
            Does::LetsGoAtOnce => self.let_go(KEYS_OF_A[0]),
            Does::LetsGo => {}
        }
        self.settles();
    }
}

impl Begun {
    fn waits(self) -> bool {
        matches!(self, Self::WaitedTapped | Self::WaitedHeld)
    }

    fn instructs(self) -> bool {
        matches!(
            self,
            Self::InstructionTapped | Self::InstructionHeld | Self::HeldThenInstruction
        )
    }
}

/// Everything that is seen of a dictation played so, and what that is, where it is one of
/// the things that can come of it.
fn played(row: (Begun, B, Lies, bool), does: Does, expected: To) -> Result<To, String> {
    let (begun, b, lies, changed) = row;
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let ports = FakePorts::new(script(tone(SAMPLES), tone(8_000), SAID));
    let side = Arc::new(Side {
        front: Mutex::new(A_APP),
        held: HeldKey::default(),
        workflows: KeptWorkflows::new(),
        current: CurrentDictation::default(),
        offered: Mutex::new(None),
        looks: Mutex::new(("", 0)),
        settings: two_profiles(&url, b, lies, changed, begun == Begun::Secret),
    });
    let mut desk = Desk {
        coordinator: TranscriptionCoordinator::with_runner(App {
            side: Arc::clone(&side),
            ports: ports.clone(),
            slot: slot(),
            ended: None,
            layer_now: None,
        }),
        side,
        ports: ports.clone(),
        down: Vec::new(),
        pressed_at: None,
    };
    desk.begins(begun);
    desk.comes_to_front(B_APP);
    if begun.waits() {
        desk.coordinator.notify_processing_finished();
        let shows = desk.comes_to(Desk::records);
        assert!(shows, "{row:?}: it records once the one before is done");
    }
    let before = usize::from(begun.waits());
    let entries = || ports.entries().len() - before;
    let of_b = keys_of_b(lies);
    desk.does(does, of_b, ends_nothing(b, of_b[0]));
    if !desk.down.is_empty() && !matches!(does, Does::Cancels) {
        if begun == Begun::Secret {
            desk.hold_time_passes();
        }
        for keys in KEYS_OF_A {
            desk.let_go(keys);
        }
    }
    let waited = Instant::now();
    let shows = || desk.coordinator.phase().records_shown();
    let patience = if expected == To::RunsOn {
        HOLD * 2
    } else {
        HOLD * 50
    };
    while shows() && waited.elapsed() < patience {
        desk.settles();
    }
    if shows() {
        return match entries() {
            0 => Ok(To::RunsOn),
            entries => Err(format!("runs on, and History has {entries} entries")),
        };
    }
    let limit = if expected == To::Dropped {
        HOLD
    } else {
        HOLD * 50
    };
    while entries() == 0 && waited.elapsed() < limit {
        desk.settles();
    }
    if entries() == 0 {
        return match requests.try_iter().count() {
            0 => Ok(To::Dropped),
            asked => Err(format!("dropped, and a language model asked {asked} times")),
        };
    }
    ports.expect_finished(Duration::from_secs(10), &format!("{row:?}, {does:?}"));
    desk.settles();
    let instructed = begun.instructs() || matches!(does, Does::GoesBack(_, InA::InstructsAndTaps));
    let asked: Vec<String> = requests.try_iter().map(|body| body.to_string()).collect();
    what_came(&ports, before, &asked, instructed)
}

/// What came of a dictation that ended, whose instruction was spoken in A where
/// `instructed`; it may have been spoken in B, whose shortcut then ends it. History had
/// `before` entries before it.
fn what_came(
    ports: &FakePorts,
    before: usize,
    asked: &[String],
    instructed: bool,
) -> Result<To, String> {
    let (mut put_in, mut profiles, mut told) = (Vec::new(), Vec::new(), Vec::new());
    for event in ports.take_events() {
        match event {
            Event::Paste {
                text, append_text, ..
            } => put_in.push(format!("{text}{append_text}")),
            Event::PutOnClipboard(text) => told.push(format!("copied {text:?}")),
            Event::PressKeys(keys) => told.push(format!("pressed {keys:?}")),
            Event::Remember { profile_id, .. } => profiles.push(profile_id),
            Event::Raise(notice) | Event::RaiseWithoutOverlay(notice) => {
                told.push(format!("told {:?}", notice.code));
            }
            _ => {}
        }
    }
    let entries = ports.entries();
    let in_history: Vec<(&str, Option<&str>)> = entries
        .iter()
        .skip(before)
        .map(|entry| {
            let instruction = entry.spoken_instruction.as_deref();
            (entry.transcription_text.as_str(), instruction)
        })
        .collect();
    let of = By::ALL.into_iter().find_map(|by| {
        let (append, profile) = by.says();
        let instructed = instructed || by == By::Instruction;
        let ends = |text: &str| put_in == [format!("{text}{append}")];
        let to = match asked {
            [] if ends(TEXT) => To::Spoken(by),
            [one] if ends(ANSWER) && one.contains(TEXT) && one.contains(SAID) == instructed => {
                To::Asked(by)
            }
            _ => return None,
        };
        let whole = in_history == [(TEXT, instructed.then_some(SAID))];
        (profiles == [profile] && whole && told.is_empty()).then_some(to)
    });
    of.ok_or_else(|| {
        let with = asked.iter().filter(|one| one.contains(SAID)).count();
        format!(
            "asked {} times, {with} with the instruction, put in {put_in:?}, in {profiles:?}, \
             {told:?}, History has {in_history:?}",
            asked.len()
        )
    })
}

/// What comes of each of `N` things done.
type Row<const N: usize> = (B, Lies, [To; N]);

/// Plays `rows` of a recording `begun` so, each with B's workflow of the lists and changed.
fn check<const N: usize>(begun: Begun, all: [Does; N], rows: &[Row<N>]) {
    let (platform, mut wrong, mut of) = (KeyPlatform::current(), Vec::new(), 0);
    // Linux registers no end and no instruction shortcut during a recording, and only macOS
    // hands a hold shortcut's short press on.
    let heard = |does: Does| match platform {
        KeyPlatform::Linux => matches!(
            does,
            Does::Taps
                | Does::Holds
                | Does::Commands
                | Does::GoesBack(_, InA::Taps)
                | Does::Cancels
                | Does::LetsGo
        ),
        _ => true,
    };
    let plays = match platform {
        KeyPlatform::Linux => !begun.instructs() && begun != Begun::Secret,
        KeyPlatform::Windows => begun != Begun::Secret,
        KeyPlatform::Macos => true,
    };
    if !plays {
        return;
    }
    for (b, lies, expected) in rows {
        let both = [Lies::Here, Lies::There];
        let places = both
            .into_iter()
            .filter(|one| *lies == Lies::Both || lies == one);
        for (place, changed) in places.flat_map(|one| [(one, false), (one, true)]) {
            for (does, to) in all.into_iter().zip(expected) {
                if !heard(does) {
                    continue;
                }
                of += 1;
                let to = *to;
                let found = played((begun, *b, place, changed), does, to);
                if found != Ok(to) {
                    let drawn = if changed { "changed" } else { "lists" };
                    wrong.push(format!(
                        "{begun:?}, B {b:?} {place:?} {drawn}, {does:?}: {found:?}, not {to:?}"
                    ));
                }
            }
        }
    }
    let wrong_ones = wrong.join("\n");
    assert!(
        wrong.is_empty(),
        "{} of {of} go otherwise:\n{wrong_ones}",
        wrong.len()
    );
}

const ALL: [Does; 8] = [
    Does::Taps,
    Does::Holds,
    Does::Returns,
    Does::Instructs,
    Does::Inserts,
    Does::Commands,
    BACK,
    Does::Cancels,
];

const BACK: Does = Does::GoesBack(Pressed::Nothing, InA::Taps);

use self::{By::*, Lies::*, To::*};

/// Nothing of A's is down, so B's keys are registered. Where B has no key that ends a
/// recording, "Insert" does. That a hold shortcut alone ends none that runs on is as it was
/// in 0.11.1.
#[rustfmt::skip]
const TAPPED: [Row<8>; 6] = [
    //                       tapped         held           Return          instruction         Insert          command        back in A         cancel
    (B::All, Both,           [Asked(Press),  Asked(Press),  Spoken(Return), Asked(Instruction), RunsOn,         Spoken(LetGo), Spoken(PressInA), Dropped]),
    (B::Never, Both,         [Spoken(Press), Spoken(Press), Spoken(Return), RunsOn,             RunsOn,         Spoken(LetGo), Spoken(PressInA), Dropped]),
    (B::NoInstruction, Both, [Asked(Press),  Asked(Press),  Spoken(Return), RunsOn,             RunsOn,         Spoken(LetGo), Spoken(PressInA), Dropped]),
    (B::OnlyStarts, Both,    [Asked(Press),  Asked(Press),  Spoken(Return), Asked(Instruction), RunsOn,         Asked(Press),  Spoken(PressInA), Dropped]),
    (B::OnlyHolds, Both,     [RunsOn,        RunsOn,        Spoken(Return), Asked(Instruction), RunsOn,         Spoken(LetGo), Spoken(PressInA), Dropped]),
    (B::HoldAlone, Both,     [RunsOn,        RunsOn,        RunsOn,         RunsOn,             Spoken(Insert), Spoken(LetGo), Spoken(PressInA), Dropped]),
];

#[test]
fn a_dictation_tapped_in_another_profile() {
    check(Begun::Tapped, ALL, &TAPPED);
}

/// A start that waited is B's own dictation, and so ends as one that ran already.
#[test]
fn a_dictation_that_waited_for_the_one_before_and_runs_on() {
    check(Begun::WaitedTapped, ALL, &TAPPED);
}

/// The same while A's dictation key is down, whose release ends it as where it ran already.
/// B's dictation key and its instruction shortcut are left out: whether they are to be heard
/// meanwhile is open.
#[rustfmt::skip]
#[test]
fn a_dictation_that_waited_for_the_one_before_with_its_key_down() {
    let all = [Does::Returns, Does::Inserts, Does::Commands, BACK, Does::Cancels];
    check(Begun::WaitedHeld, all, &[
        //                       Return          Insert         command        back in A        cancel
        (B::All, Both,           [Spoken(Return), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::Never, Both,         [Spoken(Return), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::NoInstruction, Both, [Spoken(Return), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::OnlyStarts, Both,    [Spoken(Return), Asked(Press),  Asked(Press),  Asked(LetGoInA), Dropped]),
        (B::OnlyHolds, Both,     [Spoken(Return), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::HoldAlone, Both,     [Spoken(LetGo),  Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
    ]);
}

/// Back in A the recording is A's again and ends there as if B had never been in front,
/// whatever B has and whether one of its keys was pressed meanwhile.
#[test]
fn a_recording_back_in_the_profile_it_began_in() {
    let all = [
        Does::GoesBack(Pressed::AKeyOfB, InA::Taps),
        Does::GoesBack(Pressed::Nothing, InA::Returns),
        Does::GoesBack(Pressed::AKeyOfB, InA::Returns),
        Does::GoesBack(Pressed::Nothing, InA::InstructsAndTaps),
        Does::GoesBack(Pressed::AKeyOfB, InA::InstructsAndTaps),
    ];
    let of_every = |to: [To; 5]| {
        [
            (B::All, Both, to),
            (B::Never, Both, to),
            (B::NoInstruction, Both, to),
            (B::OnlyStarts, Both, to),
            (B::OnlyHolds, Both, to),
            (B::HoldAlone, Both, to),
        ]
    };
    let (taps, returns) = (Asked(PressInA), Asked(ReturnInA));
    let text = [Spoken(PressInA), returns, returns, taps, taps];
    check(Begun::Tapped, all, &of_every(text));
    let instruction = [taps, returns, returns, taps, taps];
    check(Begun::InstructionTapped, all, &of_every(instruction));
}

/// B's keys apply at once. Else A's dictation key ends the recording as it goes up, as
/// B's hold shortcut does, else as its first start shortcut; no "Insert" is offered
/// until then, since letting go is the end.
#[rustfmt::skip]
#[test]
fn a_dictation_held_in_another_profile() {
    check(Begun::Held, ALL, &[
        //                        tapped         held           Return          instruction         Insert         command        back in A        cancel
        (B::All, Here, [Spoken(LetGo), Spoken(LetGo), Spoken(Return), Asked(Instruction), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::All, There, [Asked(Press), Asked(Press), Spoken(Return), Asked(Instruction), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::Never, Here, [Spoken(LetGo), Spoken(LetGo), Spoken(Return), Spoken(LetGo), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::Never, There, [Spoken(Press), Spoken(Press), Spoken(Return), Spoken(LetGo), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::NoInstruction, Here, [Spoken(LetGo), Spoken(LetGo), Spoken(Return), Spoken(LetGo), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::NoInstruction, There, [Asked(Press), Asked(Press), Spoken(Return), Spoken(LetGo), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::OnlyStarts, Here, [Asked(Press), Asked(Press), Spoken(Return), Asked(Instruction), Asked(Press), Asked(Press), Asked(LetGoInA), Dropped]),
        (B::OnlyStarts, There, [Asked(Press), Asked(Press), Spoken(Return), Asked(Instruction), Asked(Press), Asked(Press), Asked(LetGoInA), Dropped]),
        (B::OnlyHolds, Here, [Spoken(LetGo), Spoken(LetGo), Spoken(Return), Asked(Instruction), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::OnlyHolds, There, [Spoken(LetGo), Spoken(LetGo), Spoken(Return), Asked(Instruction), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::HoldAlone, Both, [Spoken(LetGo), Spoken(LetGo), Spoken(LetGo), Spoken(LetGo), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
    ]);
}

/// After an instruction every end asks a language model, unless B never does; "Insert" asks
/// none. Where B has no place for an instruction, its keys end the recording all the same.
#[rustfmt::skip]
#[test]
fn an_instruction_tapped_in_another_profile() {
    check(Begun::InstructionTapped, ALL, &[
        //                       tapped         held           Return          instruction Insert          command        back in A        cancel
        (B::All, Both,           [Asked(Press),  Asked(Press),  Asked(Return),  RunsOn,     RunsOn,         Asked(LetGo),  Asked(PressInA), Dropped]),
        (B::Never, Both,         [Spoken(Press), Spoken(Press), Spoken(Return), RunsOn,     RunsOn,         Spoken(LetGo), Asked(PressInA), Dropped]),
        (B::NoInstruction, Both, [Asked(Press),  Asked(Press),  Asked(Return),  RunsOn,     RunsOn,         Asked(LetGo),  Asked(PressInA), Dropped]),
        (B::OnlyStarts, Both,    [Asked(Press),  Asked(Press),  Asked(Return),  RunsOn,     RunsOn,         Asked(Press),  Asked(PressInA), Dropped]),
        (B::OnlyHolds, Both,     [RunsOn,        RunsOn,        Asked(Return),  RunsOn,     RunsOn,         Asked(LetGo),  Asked(PressInA), Dropped]),
        (B::HoldAlone, Both,     [RunsOn,        RunsOn,        RunsOn,         RunsOn,     Spoken(Insert), Asked(LetGo),  Asked(PressInA), Dropped]),
    ]);
}

/// B's keys apply at once. Else A's instruction shortcut ends the recording as it goes up,
/// as B's on the same combination, else as letting go of any key B doesn't have.
#[rustfmt::skip]
#[test]
fn an_instruction_held_in_another_profile() {
    check(Begun::InstructionHeld, ALL, &[
        //                        tapped              held                Return          instruction         Insert              command        back in A              cancel
        (B::All, Here, [Asked(Press), Asked(Press), Asked(Return), Asked(Instruction), Asked(Instruction), Asked(LetGo), Asked(InstructionInA), Dropped]),
        (B::All, There, [Asked(Press), Asked(Press), Asked(Return), Asked(LetGo), Asked(LetGo), Asked(LetGo), Asked(InstructionInA), Dropped]),
        (B::Never, Here, [Spoken(Press), Spoken(Press), Spoken(Return), Spoken(Instruction), Spoken(Instruction), Spoken(LetGo), Asked(InstructionInA), Dropped]),
        (B::Never, There, [Spoken(Press), Spoken(Press), Spoken(Return), Spoken(LetGo), Spoken(LetGo), Spoken(LetGo), Asked(InstructionInA), Dropped]),
        (B::NoInstruction, Here, [Asked(Press), Asked(Press), Asked(Return), Asked(LetGo), Asked(LetGo), Asked(LetGo), Asked(InstructionInA), Dropped]),
        (B::NoInstruction, There, [Asked(Press), Asked(Press), Asked(Return), Asked(LetGo), Asked(LetGo), Asked(LetGo), Asked(InstructionInA), Dropped]),
        (B::OnlyStarts, Here,     [Asked(Press),       Asked(Press),       Asked(Return),  Asked(Instruction), Asked(Instruction), Asked(Press),  Asked(InstructionInA), Dropped]),
        (B::OnlyStarts, There,    [Asked(Press),       Asked(Press),       Asked(Return),  Asked(Press),       Asked(Press),       Asked(Press),  Asked(InstructionInA), Dropped]),
        (B::OnlyHolds, Here,      [Asked(Instruction), Asked(Instruction), Asked(Return),  Asked(Instruction), Asked(Instruction), Asked(LetGo),  Asked(InstructionInA), Dropped]),
        (B::OnlyHolds, There,     [Asked(LetGo),       Asked(LetGo),       Asked(Return),  Asked(LetGo),       Asked(LetGo),       Asked(LetGo),  Asked(InstructionInA), Dropped]),
        (B::HoldAlone, Both, [Asked(LetGo), Asked(LetGo), Asked(LetGo), Asked(LetGo), Asked(LetGo), Asked(LetGo), Asked(InstructionInA), Dropped]),
    ]);
}

/// A's dictation key is down, and letting go of it ends where none of B's keys did.
#[rustfmt::skip]
#[test]
fn a_dictation_held_with_an_instruction_in_another_profile() {
    check(Begun::HeldThenInstruction, ALL, &[
        //                       tapped         held           Return          instruction    Insert         command        back in A        cancel
        (B::All, Here, [Asked(LetGo), Asked(LetGo), Asked(Return), Asked(LetGo), Asked(LetGo), Asked(LetGo), Asked(LetGoInA), Dropped]),
        (B::All, There, [Asked(Press), Asked(Press), Asked(Return), Asked(LetGo), Asked(LetGo), Asked(LetGo), Asked(LetGoInA), Dropped]),
        (B::Never, Here, [Spoken(LetGo), Spoken(LetGo), Spoken(Return), Spoken(LetGo), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::Never, There, [Spoken(Press), Spoken(Press), Spoken(Return), Spoken(LetGo), Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::NoInstruction, Here, [Asked(LetGo), Asked(LetGo), Asked(Return), Asked(LetGo), Asked(LetGo), Asked(LetGo), Asked(LetGoInA), Dropped]),
        (B::NoInstruction, There, [Asked(Press), Asked(Press), Asked(Return), Asked(LetGo), Asked(LetGo), Asked(LetGo), Asked(LetGoInA), Dropped]),
        (B::OnlyStarts, Both,    [Asked(Press),  Asked(Press),  Asked(Return),  Asked(Press),  Asked(Press),  Asked(Press),  Asked(LetGoInA), Dropped]),
        (B::OnlyHolds, Both,     [Asked(LetGo),  Asked(LetGo),  Asked(Return),  Asked(LetGo),  Asked(LetGo),  Asked(LetGo),  Asked(LetGoInA), Dropped]),
        (B::HoldAlone, Both,     [Asked(LetGo),  Asked(LetGo),  Asked(LetGo),  Asked(LetGo),  Asked(LetGo),  Asked(LetGo),  Asked(LetGoInA), Dropped]),
    ]);
}

/// A recording that doesn't show yet stays A's: let go of at once it is gone, as if no key
/// had been pressed; held past its hold time it shows, and letting go ends it in B.
#[rustfmt::skip]
#[test]
fn a_recording_that_does_not_show_yet_in_another_profile() {
    let all = [Does::LetsGoAtOnce, Does::LetsGo, Does::Commands, BACK, Does::Cancels];
    check(Begun::Secret, all, &[
        //                       at once  later          command        back in A        cancel
        (B::All, Both,           [Dropped, Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::Never, Both,         [Dropped, Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::NoInstruction, Both, [Dropped, Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::OnlyStarts, Both,    [Dropped, Asked(Press),  Asked(Press),  Asked(LetGoInA), Dropped]),
        (B::OnlyHolds, Both,     [Dropped, Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
        (B::HoldAlone, Both,     [Dropped, Spoken(LetGo), Spoken(LetGo), Asked(LetGoInA), Dropped]),
    ]);
}
