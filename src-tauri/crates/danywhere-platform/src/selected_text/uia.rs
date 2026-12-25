//! DanyWhere: the selection on request on Windows, through UI Automation:
//! the core's rule (`danywhere_core::selection_request::automation`) over
//! this port. Read-only: the focused element is asked for its text
//! pattern's selection (`TextPattern`, else `TextPattern2`), a simple edit
//! field for its value and its selected range (`EM_GETSEL`, a message that
//! changes nothing, with a time limit), its parents for their text
//! pattern; no focus moves, no key is pressed, nothing is copied. The
//! focused element counts where it belongs to the process of the window in
//! front or lies inside that window, as a web view's content (WebView2:
//! the new Teams and Outlook) and a UWP app's do, each in a process of its
//! own.
//!
//! Each request runs on a thread of its own in COM's multithreaded
//! apartment, which is kept for the process, and asks the one UI
//! Automation client the process makes ([`Client`]), with its connection
//! and call timeouts lowered ([`CONNECTION_TIMEOUT_MS`],
//! [`TRANSACTION_TIMEOUT_MS`]); a call that ran out of time is asked once
//! more, and the caller gives the request up after its limit (`within`). A browser or an Electron
//! application builds its tree once a UI Automation client asks: the rule
//! waits for it. A password field (`IsPassword`) is never read, and one
//! whose mark can't be read counts as one. A window of a program run as
//! administrator is out of reach (UIPI): it is named without being asked.
//! Nothing here logs a text or a window's title.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use danywhere_core::selection_request::automation::{
    self, AutomationPort, Clipboard, ClipboardOwner, FrontWindow, TextRead,
};
use danywhere_core::selection_request::clipboard_owner;
use danywhere_core::selection_request::patience::AskedApps;
use danywhere_core::selection_request::{NoSelection, SelectionAnswer};

use super::edit_range::{cut, is_edit_class, line_breaks_of};
use super::once_more::once_more_after_timeout;
use danywhere_core::typed_keys::{automation_says, FocusedRole};
use windows::core::{w, Interface, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, LPARAM, MAX_PATH, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoIncrementMTAUsage, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::DataExchange::GetClipboardOwner;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement,
    IUIAutomationTextPattern, IUIAutomationTextPattern2, IUIAutomationTreeWalker,
    IUIAutomationValuePattern, SupportedTextSelection_None, UIA_DocumentControlTypeId,
    UIA_EditControlTypeId, UIA_TextPattern2Id, UIA_TextPatternId, UIA_ValuePatternId,
    UIA_CONTROLTYPE_ID, UIA_E_TIMEOUT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetAncestor, GetClassNameW, GetForegroundWindow, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, SendMessageTimeoutW, GA_ROOT, SMTO_ABORTIFHUNG,
};

/// How long UI Automation waits for an application to take the connection.
const CONNECTION_TIMEOUT_MS: u32 = 1000;
/// How long UI Automation waits for one call into an application.
const TRANSACTION_TIMEOUT_MS: u32 = 1500;
/// How long an edit field gets to say its selected range.
const EDIT_LIMIT_MS: u32 = 200;
/// How many parents up a focused element's window is looked for.
const UP_TO_A_WINDOW: usize = 32;
/// `EM_GETSEL`: the selected range of an edit field, in UTF-16 units.
const EM_GETSEL: u32 = 0x00B0;

/// The selection of the window in front, by the core's rule;
/// `clipboard` says what is on the clipboard since the last piece.
pub(super) fn read(
    excluded: &[String],
    asked: &Mutex<AskedApps>,
    clipboard: &dyn Fn() -> Clipboard,
    waiting: &dyn Fn(),
) -> SelectionAnswer {
    let Some(port) = UiaPort::new(clipboard) else {
        return SelectionAnswer::None(NoSelection::NotGivenAway);
    };
    automation::answer(&port, excluded, asked, waiting)
}

/// COM on this thread, given back when it is dropped.
struct Com;

impl Com {
    /// COM's multithreaded apartment on this thread, kept for the rest of
    /// the process besides, so that the client made in it ([`Client`])
    /// outlives every thread that asks it.
    fn start() -> Option<Self> {
        keep_mta();
        // SAFETY: initializes COM for the calling thread; balanced by Drop.
        let started = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if started.is_err() {
            log::warn!("Selection: COM could not be started: {started:?}");
            return None;
        }
        Some(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: balances the successful CoInitializeEx of `start`.
        unsafe { CoUninitialize() };
    }
}

/// Keeps COM's multithreaded apartment for the rest of the process, once.
fn keep_mta() {
    static KEPT: std::sync::Once = std::sync::Once::new();
    KEPT.call_once(|| {
        // SAFETY: a call without arguments; its cookie is never handed back,
        // so the apartment stays until the process ends.
        if let Err(error) = unsafe { CoIncrementMTAUsage() } {
            log::warn!("Selection: COM's apartment can't be kept: {error}");
        }
    });
}

/// UI Automation's client with its control view's walker: one for the
/// whole process, made at the first request that gets both and never let
/// go of. A client made and let go of on each request's thread, while
/// another thread made its own, failed now and then with `E_FAIL` from its
/// first call (the walker's creation, `ElementFromHandle`), so that a
/// selection wasn't read; the client and its walker are free-threaded, and
/// every thread that asks them is in the multithreaded apartment they were
/// made in, which [`keep_mta`] keeps.
struct Client {
    automation: IUIAutomation,
    walker: IUIAutomationTreeWalker,
}

// SAFETY: UI Automation's client objects are free-threaded; they are used
// only from threads in the multithreaded apartment they were made in.
unsafe impl Send for Client {}
// SAFETY: as for Send; their methods may be called from several threads.
unsafe impl Sync for Client {}

/// The process's client, once one was made with its walker.
static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

/// The process's client and its walker, made now where there is none yet;
/// a walker that couldn't be made is tried again at the next request.
fn shared_client() -> Option<(IUIAutomation, Result<IUIAutomationTreeWalker, HRESULT>)> {
    let mut kept = CLIENT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(client) = kept.as_ref() {
        return Some((client.automation.clone(), Ok(client.walker.clone())));
    }
    let (automation, walker) = new_client()?;
    if let Ok(walker) = &walker {
        *kept = Some(Client {
            automation: automation.clone(),
            walker: walker.clone(),
        });
    }
    Some((automation, walker))
}

/// A new client, with UI Automation's timeouts lowered, and its
/// walker or the code the walker's creation failed with.
fn new_client() -> Option<(IUIAutomation, Result<IUIAutomationTreeWalker, HRESULT>)> {
    // SAFETY: COM is initialized on this thread.
    let automation: IUIAutomation = unsafe {
        CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
            .or_else(|_| CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER))
    }
    .map_err(|error| log::warn!("Selection: UI Automation could not be started: {error}"))
    .ok()?;
    if let Ok(two) = automation.cast::<IUIAutomation2>() {
        // SAFETY: plain setters on a live object.
        unsafe {
            let _ = two.SetConnectionTimeout(CONNECTION_TIMEOUT_MS);
            let _ = two.SetTransactionTimeout(TRANSACTION_TIMEOUT_MS);
        }
    }
    // SAFETY: a getter on a live object.
    let walker = unsafe { automation.ControlViewWalker() }.map_err(|error| error.code());
    if let Err(code) = walker {
        log::warn!("Selection: UI Automation's walker could not be made: {code:?}");
    }
    Some((automation, walker))
}

/// UI Automation as the core's port. Its fields drop in order, COM last.
pub(super) struct UiaPort<'a> {
    automation: IUIAutomation,
    /// The control view's walker, or the code its creation failed with.
    walker: Result<IUIAutomationTreeWalker, HRESULT>,
    clipboard: &'a dyn Fn() -> Clipboard,
    /// The start of the port's clock.
    began: Instant,
    _com: Com,
}

/// Why an element has no parent for the rule: the parent lies in another
/// process (the desktop above an application's window), or UI Automation
/// failed with its code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ParentMiss {
    /// The walker couldn't be made.
    NoWalker(windows::core::HRESULT),
    /// `GetParentElement` failed.
    Asked(windows::core::HRESULT),
    /// The parent's process couldn't be read.
    Process(windows::core::HRESULT),
    OtherProcess,
}

/// An element and the process it belongs to; its parents are asked up to
/// the first one of another process.
#[derive(Clone)]
pub(super) struct Element {
    element: IUIAutomationElement,
    pid: i32,
}

impl<'a> UiaPort<'a> {
    pub(super) fn new(clipboard: &'a dyn Fn() -> Clipboard) -> Option<Self> {
        let com = Com::start()?;
        let (automation, walker) = shared_client()?;
        Some(Self {
            automation,
            walker,
            clipboard,
            began: Instant::now(),
            _com: com,
        })
    }

    /// Whether `element` lies in the top-level window `window`: the
    /// top-level window of the nearest window handle on its way up; none
    /// where that can't be told.
    pub(super) fn in_window(&self, element: &IUIAutomationElement, window: HWND) -> Option<bool> {
        let walker = self.walker.as_ref().ok()?;
        if window.is_invalid() {
            return Some(false);
        }
        // SAFETY: Win32 and UI Automation calls on live objects of this
        // thread.
        unsafe {
            let mut current = element.clone();
            for _ in 0..UP_TO_A_WINDOW {
                if let Ok(handle) = asked(|| current.CurrentNativeWindowHandle()) {
                    if !handle.is_invalid() {
                        return Some(GetAncestor(handle, GA_ROOT) == window);
                    }
                }
                current = asked(|| walker.GetParentElement(&current)).ok()?;
            }
            None
        }
    }

    /// The element's parent, up to its window, or why there is none.
    pub(super) fn parent_of(&self, element: &Element) -> Result<Element, ParentMiss> {
        let walker = self
            .walker
            .as_ref()
            .map_err(|code| ParentMiss::NoWalker(*code))?;
        // SAFETY: calls on live objects of this thread.
        let parent = asked(|| unsafe { walker.GetParentElement(&element.element) })
            .map_err(|error| ParentMiss::Asked(error.code()))?;
        let owner = asked(|| unsafe { parent.CurrentProcessId() })
            .map_err(|error| ParentMiss::Process(error.code()))?;
        // Above the application's window lies the desktop, another
        // process's.
        if owner != element.pid {
            return Err(ParentMiss::OtherProcess);
        }
        Ok(Element {
            element: parent,
            pid: element.pid,
        })
    }

    /// The element of the window `hwnd` (the tests' own window), or
    /// which call failed with which code after how long.
    #[cfg(test)]
    pub(super) fn element_of(&self, hwnd: HWND) -> Result<Element, String> {
        let began = Instant::now();
        let failed = |call: &str, error: windows::core::Error| {
            format!(
                "{call}: {:#010x} after {} ms",
                error.code().0,
                began.elapsed().as_millis()
            )
        };
        // SAFETY: a call on a live object with a window handle.
        let element = asked(|| unsafe { self.automation.ElementFromHandle(hwnd) })
            .map_err(|error| failed("ElementFromHandle", error))?;
        let pid = asked(|| unsafe { element.CurrentProcessId() })
            .map_err(|error| failed("CurrentProcessId", error))?;
        Ok(Element { element, pid })
    }
}

impl AutomationPort for UiaPort<'_> {
    type Element = Element;

    fn front(&self) -> Option<FrontWindow> {
        // SAFETY: Win32 calls on the foreground window's handle.
        let window = unsafe { GetForegroundWindow() };
        if window.is_invalid() {
            return None;
        }
        let pid = process_of(window)?;
        let mut app_id = exe_of(pid).unwrap_or_default();
        // A UWP app's frame belongs to ApplicationFrameHost.exe; the app
        // inside it is the one changed, and either name excludes it.
        let mut frame = None;
        let pid = match app_id
            .eq_ignore_ascii_case(FRAME_HOST)
            .then(|| app_in_frame(window, pid))
        {
            Some(Some(app)) => {
                frame = Some(std::mem::replace(
                    &mut app_id,
                    exe_of(app).unwrap_or_default(),
                ));
                app
            }
            _ => pid,
        };
        let own = pid == std::process::id();
        let app_name = std::path::Path::new(&app_id)
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_else(|| app_id.clone());
        Some(FrontWindow {
            pid: i32::try_from(pid).unwrap_or(i32::MAX),
            window: window.0 as usize as u64,
            app_id,
            app_name,
            frame,
            window_title: title_of(window),
            own,
            out_of_reach: !own && crate::utils::foreground_window_takes_keys(),
        })
    }

    fn focused(&self, front: &FrontWindow) -> Option<Element> {
        // SAFETY: calls on live objects of this thread.
        let element = asked(|| unsafe { self.automation.GetFocusedElement() }).ok()?;
        let owner = asked(|| unsafe { element.CurrentProcessId() }).ok()?;
        // The focus counts inside the window checked only, never in another
        // one that came to the front meanwhile; a web view's or a UWP app's
        // content runs in a process of its own inside it (WebView2,
        // ApplicationFrameHost). Where the window can't be told, the
        // application's own process counts.
        let inside = match self.in_window(&element, window_of(front)) {
            Some(inside) => inside,
            None => owner == front.pid,
        };
        inside.then_some(Element {
            element,
            pid: owner,
        })
    }

    fn parent(&self, element: &Element) -> Option<Element> {
        match self.parent_of(element) {
            Ok(parent) => Some(parent),
            Err(ParentMiss::OtherProcess) => None,
            Err(miss) => {
                log::debug!("Selection: no parent: {miss:?}");
                None
            }
        }
    }

    fn is_password(&self, element: &Element) -> bool {
        // SAFETY: a getter on a live object.
        match asked(|| unsafe { element.element.CurrentIsPassword() }) {
            Ok(password) => password.as_bool(),
            // A mark that can't be read: as if it were one.
            Err(_) => true,
        }
    }

    fn text_selection(&self, element: &Element) -> TextRead {
        text_selection(&element.element)
    }

    fn edit_selection(&self, element: &Element) -> TextRead {
        edit_selection(&element.element)
    }

    fn class_name(&self, element: &Element) -> Option<String> {
        // SAFETY: a getter on a live object.
        let class = asked(|| unsafe { element.element.CurrentClassName() }).ok()?;
        Some(class.to_string())
    }

    fn name(&self, element: &Element) -> Option<String> {
        // SAFETY: a getter on a live object.
        let name = asked(|| unsafe { element.element.CurrentName() }).ok()?;
        Some(name.to_string())
    }

    fn own_text(&self, element: &Element, most: usize) -> Option<String> {
        let pattern = text_pattern(&element.element)?;
        let most = i32::try_from(most).unwrap_or(i32::MAX);
        // SAFETY: calls on live objects of this thread.
        let whole = asked(|| unsafe { pattern.DocumentRange() }).ok()?;
        let text = asked(|| unsafe { whole.GetText(most) }).ok()?;
        Some(String::from_utf16_lossy(&text))
    }

    fn clipboard_since_last_piece(&self) -> Clipboard {
        (self.clipboard)()
    }

    fn pause(&self, duration: Duration) {
        std::thread::sleep(duration);
    }

    fn now(&self) -> Duration {
        self.began.elapsed()
    }
}

/// A UI Automation call into an application, asked once more where it ran
/// out of time (`UIA_E_TIMEOUT`): on a busy computer the first call into
/// an application, or one while its thread is held up, ends so now and
/// then, and the same call asked again answers.
fn asked<T>(call: impl FnMut() -> windows::core::Result<T>) -> windows::core::Result<T> {
    once_more_after_timeout(
        |error: &windows::core::Error| {
            let timed_out = error.code() == HRESULT(UIA_E_TIMEOUT as i32);
            if timed_out {
                before_asking_again();
            }
            timed_out
        },
        call,
    )
}

/// Right before a call that ran out of time is asked once more: nothing
/// in the app; a test lets go of the window it held up then
/// (`tests::before_asking_again`).
#[cfg(not(test))]
fn before_asking_again() {}

#[cfg(test)]
use tests::before_asking_again;

/// The element's text pattern, the first or the second version.
fn text_pattern(element: &IUIAutomationElement) -> Option<IUIAutomationTextPattern> {
    // SAFETY: getters on a live object.
    unsafe {
        asked(|| element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId))
            .ok()
            .or_else(|| {
                asked(|| {
                    element.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
                })
                .ok()
                .and_then(|two| two.cast::<IUIAutomationTextPattern>().ok())
            })
    }
}

/// The selection of the element's text pattern: every selected range,
/// one after the other.
fn text_selection(element: &IUIAutomationElement) -> TextRead {
    let Some(pattern) = text_pattern(element) else {
        return TextRead::NoAnswer;
    };
    // SAFETY: calls on live objects of this thread.
    unsafe {
        if asked(|| pattern.SupportedTextSelection())
            .is_ok_and(|kind| kind == SupportedTextSelection_None)
        {
            return TextRead::NoAnswer;
        }
        let Ok(ranges) = asked(|| pattern.GetSelection()) else {
            return TextRead::NoAnswer;
        };
        let Ok(count) = asked(|| ranges.Length()) else {
            return TextRead::NoAnswer;
        };
        let mut parts = Vec::new();
        for at in 0..count {
            let Ok(range) = asked(|| ranges.GetElement(at)) else {
                return TextRead::NoAnswer;
            };
            let Ok(text) = asked(|| range.GetText(-1)) else {
                return TextRead::NoAnswer;
            };
            if !text.is_empty() {
                parts.push(String::from_utf16_lossy(&text));
            }
        }
        if parts.is_empty() {
            TextRead::Empty
        } else {
            TextRead::Selected(parts.join("\n"))
        }
    }
}

/// A simple edit field's value cut to its selected range: a window of an
/// edit class with a value pattern, asked with `EM_GETSEL`.
fn edit_selection(element: &IUIAutomationElement) -> TextRead {
    // SAFETY: calls on live objects of this thread and a message that
    // reads two numbers, with a time limit.
    unsafe {
        let Ok(window) = asked(|| element.CurrentNativeWindowHandle()) else {
            return TextRead::NoAnswer;
        };
        let class = class_of(window);
        if window.is_invalid() || !is_edit_class(&class) {
            return TextRead::NoAnswer;
        }
        let Ok(value) =
            asked(|| element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId))
        else {
            return TextRead::NoAnswer;
        };
        let Ok(value) = asked(|| value.CurrentValue()) else {
            return TextRead::NoAnswer;
        };
        let mut range = 0usize;
        let answered = SendMessageTimeoutW(
            window,
            EM_GETSEL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            EDIT_LIMIT_MS,
            Some(&mut range),
        );
        if answered.0 == 0 {
            return TextRead::NoAnswer;
        }
        cut(&value, range, line_breaks_of(&class))
    }
}

/// The program of a UWP app's frame window.
const FRAME_HOST: &str = "ApplicationFrameHost.exe";

/// The window `front` names.
fn window_of(front: &FrontWindow) -> HWND {
    HWND(front.window as usize as *mut core::ffi::c_void)
}

/// The process of `window`; none where it can't be told.
fn process_of(window: HWND) -> Option<u32> {
    let mut pid = 0u32;
    // SAFETY: a Win32 call that writes `pid`.
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

/// The process of the UWP app inside the frame `frame` of
/// ApplicationFrameHost's process `host`: its core window's.
fn app_in_frame(frame: HWND, host: u32) -> Option<u32> {
    let mut after: Option<HWND> = None;
    for _ in 0..UP_TO_A_WINDOW {
        // SAFETY: looks up child windows of a live window by class.
        let child = unsafe {
            FindWindowExW(
                Some(frame),
                after,
                w!("Windows.UI.Core.CoreWindow"),
                PCWSTR::null(),
            )
        }
        .ok()?;
        if child.is_invalid() {
            return None;
        }
        match process_of(child) {
            Some(pid) if pid != host => return Some(pid),
            _ => after = Some(child),
        }
    }
    None
}

/// The program that put what the clipboard holds there: the process of
/// the clipboard's owner window, by the core's rule (a web view's copy is
/// its application's, the only case that asks the other processes), with
/// the frame a UWP app's windows sit in, which excluded applications may
/// name too.
pub(crate) fn clipboard_owner() -> ClipboardOwner {
    // SAFETY: reads the clipboard's owner window.
    let Ok(window) = (unsafe { GetClipboardOwner() }) else {
        return ClipboardOwner::Unknown;
    };
    if window.is_invalid() {
        return ClipboardOwner::Unknown;
    }
    let Some(pid) = process_of(window) else {
        return ClipboardOwner::Unknown;
    };
    let exe = exe_of(pid);
    // A web view's copy is its application's, found by its parents.
    let framed = exe
        .as_deref()
        .is_some_and(|exe| !exe.eq_ignore_ascii_case(clipboard_owner::WEB_VIEW));
    match clipboard_owner::owner_of(pid, std::process::id(), exe, &SystemProcesses::default()) {
        ClipboardOwner::Program {
            app_id,
            app_name,
            own: false,
            frame: None,
        } if framed => ClipboardOwner::Program {
            frame: frame_of(pid),
            app_id,
            app_name,
            own: false,
        },
        owner => owner,
    }
}

/// The program of the frame the UWP app of process `pid` shows in
/// (ApplicationFrameHost's), where one of its frames holds that app.
fn frame_of(pid: u32) -> Option<String> {
    let mut after: Option<HWND> = None;
    for _ in 0..UP_TO_A_WINDOW {
        // SAFETY: looks up top-level windows by class.
        let frame =
            unsafe { FindWindowExW(None, after, w!("ApplicationFrameWindow"), PCWSTR::null()) }
                .ok()?;
        if frame.is_invalid() {
            return None;
        }
        if let Some(host) = process_of(frame) {
            if host != pid && app_in_frame(frame, host) == Some(pid) {
                return exe_of(host);
            }
        }
        after = Some(frame);
    }
    None
}

/// The computer's processes, as one snapshot of their programs and
/// parents taken when first asked, with their starts read when asked.
#[derive(Default)]
struct SystemProcesses {
    /// Each process's program and parent.
    table: std::cell::OnceCell<std::collections::HashMap<u32, (String, u32)>>,
}

impl SystemProcesses {
    fn table(&self) -> &std::collections::HashMap<u32, (String, u32)> {
        self.table.get_or_init(snapshot)
    }
}

/// Every process's program and parent, now.
fn snapshot() -> std::collections::HashMap<u32, (String, u32)> {
    let mut table = std::collections::HashMap::new();
    // SAFETY: a snapshot handle opened and closed here; the entry is
    // sized as the API asks.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return table;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let length = entry
                .szExeFile
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(entry.szExeFile.len());
            let exe = String::from_utf16_lossy(&entry.szExeFile[..length]);
            table.insert(entry.th32ProcessID, (exe, entry.th32ParentProcessID));
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    table
}

impl clipboard_owner::Processes for SystemProcesses {
    fn facts(&self, pid: u32) -> Option<clipboard_owner::ProcessFacts> {
        let (exe, parent) = self.table().get(&pid)?;
        Some(clipboard_owner::ProcessFacts {
            exe: exe.clone(),
            parent: (*parent != 0).then_some(*parent),
            started: started_of(pid),
        })
    }
}

/// When process `pid` started, in 100 ns since 1601; none where it can't
/// be read.
fn started_of(pid: u32) -> Option<u64> {
    // SAFETY: a process handle opened and closed here; four times written.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut created, mut ended, mut kernel, mut user) = Default::default();
        let read = GetProcessTimes(process, &mut created, &mut ended, &mut kernel, &mut user);
        let _ = CloseHandle(process);
        read.ok()?;
        let created: FILETIME = created;
        Some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
    }
}

fn class_of(window: HWND) -> String {
    let mut class = [0u16; 256];
    // SAFETY: writes at most the buffer's length.
    let length = unsafe { GetClassNameW(window, &mut class) };
    String::from_utf16_lossy(&class[..length.max(0) as usize])
}

fn title_of(window: HWND) -> Option<String> {
    // SAFETY: reads the title into a buffer of its length.
    unsafe {
        let length = GetWindowTextLengthW(window);
        if length <= 0 {
            return None;
        }
        let mut buffer = vec![0u16; length as usize + 1];
        let copied = GetWindowTextW(window, &mut buffer);
        Some(String::from_utf16_lossy(&buffer[..copied.max(0) as usize]))
    }
}

/// The file name of the program of process `pid`.
pub(crate) fn exe_of(pid: u32) -> Option<String> {
    // SAFETY: a process handle opened and closed here, a buffer of its size.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = vec![0u16; MAX_PATH as usize * 4];
        let mut size = buffer.len() as u32;
        let named = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(process);
        named.ok()?;
        let path = String::from_utf16_lossy(&buffer[..size as usize]);
        Some(
            std::path::Path::new(&path)
                .file_name()?
                .to_string_lossy()
                .to_string(),
        )
    }
}

#[cfg(test)]
mod tests;

/// DanyWhere: UI Automation's `IsPassword` of the element with the keyboard
/// focus, for "Forward typed keys"' gate (`crate::focused_field`). Only an
/// element of the process of `front`, the window in front, counts; an
/// element of another process (a UWP app inside ApplicationFrameHost, a web
/// view), an element that doesn't answer and a client that can't be made
/// say nothing (`None`), and the gate stays shut. That a field takes no
/// password is believed only of an edit field or a document outside
/// Chromium (`automation_says`).
pub(crate) fn focused_is_password(front: HWND) -> Option<bool> {
    let _com = Com::start()?;
    let (automation, _) = shared_client()?;
    // SAFETY: calls on live objects of this thread's apartment.
    let element = asked(|| unsafe { automation.GetFocusedElement() }).ok()?;
    let owner = asked(|| unsafe { element.CurrentProcessId() }).ok()?;
    if u32::try_from(owner).ok() != process_of(front) {
        return None;
    }
    let password = asked(|| unsafe { element.CurrentIsPassword() })
        .ok()?
        .as_bool();
    let role = role_of(asked(|| unsafe { element.CurrentControlType() }).ok());
    // A framework that couldn't be read is none: doubt (`automation_says`).
    let framework = asked(|| unsafe { element.CurrentFrameworkId() })
        .map(|id| id.to_string())
        .unwrap_or_default();
    automation_says(password, role, &framework)
}

/// The kind of element UI Automation named as the one with the focus, for
/// `automation_says`; one that couldn't be read is `Other`.
fn role_of(kind: Option<UIA_CONTROLTYPE_ID>) -> FocusedRole {
    match kind {
        Some(kind) if kind == UIA_EditControlTypeId => FocusedRole::Edit,
        Some(kind) if kind == UIA_DocumentControlTypeId => FocusedRole::Document,
        _ => FocusedRole::Other,
    }
}
