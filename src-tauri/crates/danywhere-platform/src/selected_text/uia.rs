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
//! apartment, with UI Automation's connection and call timeouts lowered
//! ([`CONNECTION_TIMEOUT_MS`], [`TRANSACTION_TIMEOUT_MS`]), and the caller
//! gives it up after its limit (`within`). A browser or an Electron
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
use windows::core::{w, Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, LPARAM, MAX_PATH, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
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
    IUIAutomationValuePattern, SupportedTextSelection_None, UIA_TextPattern2Id, UIA_TextPatternId,
    UIA_ValuePatternId,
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
    fn start() -> Option<Self> {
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

/// UI Automation as the core's port. Its fields drop in order, COM last.
pub(super) struct UiaPort<'a> {
    automation: IUIAutomation,
    walker: Option<IUIAutomationTreeWalker>,
    clipboard: &'a dyn Fn() -> Clipboard,
    /// The start of the port's clock.
    began: Instant,
    _com: Com,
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
        // SAFETY: COM is initialized on this thread; the objects are used
        // on it only.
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
        let walker = unsafe { automation.ControlViewWalker() }.ok();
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
        let walker = self.walker.as_ref()?;
        if window.is_invalid() {
            return Some(false);
        }
        // SAFETY: Win32 and UI Automation calls on live objects of this
        // thread.
        unsafe {
            let mut current = element.clone();
            for _ in 0..UP_TO_A_WINDOW {
                if let Ok(handle) = current.CurrentNativeWindowHandle() {
                    if !handle.is_invalid() {
                        return Some(GetAncestor(handle, GA_ROOT) == window);
                    }
                }
                current = walker.GetParentElement(&current).ok()?;
            }
            None
        }
    }

    /// The element of the window `hwnd` (the tests' own window).
    #[cfg(test)]
    pub(super) fn element_of(&self, hwnd: HWND) -> Option<Element> {
        // SAFETY: a call on a live object with a window handle.
        let element = unsafe { self.automation.ElementFromHandle(hwnd) }.ok()?;
        let pid = unsafe { element.CurrentProcessId() }.ok()?;
        Some(Element { element, pid })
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
        let element = unsafe { self.automation.GetFocusedElement() }.ok()?;
        let owner = unsafe { element.CurrentProcessId() }.ok()?;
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
        let walker = self.walker.as_ref()?;
        // SAFETY: calls on live objects of this thread.
        let parent = unsafe { walker.GetParentElement(&element.element) }.ok()?;
        let owner = unsafe { parent.CurrentProcessId() }.ok()?;
        // Above the application's window lies the desktop, another
        // process's.
        (owner == element.pid).then_some(Element {
            element: parent,
            pid: element.pid,
        })
    }

    fn is_password(&self, element: &Element) -> bool {
        // SAFETY: a getter on a live object.
        match unsafe { element.element.CurrentIsPassword() } {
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

/// The element's text pattern, the first or the second version.
fn text_pattern(element: &IUIAutomationElement) -> Option<IUIAutomationTextPattern> {
    // SAFETY: getters on a live object.
    unsafe {
        element
            .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            .ok()
            .or_else(|| {
                element
                    .GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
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
        if pattern
            .SupportedTextSelection()
            .is_ok_and(|kind| kind == SupportedTextSelection_None)
        {
            return TextRead::NoAnswer;
        }
        let Ok(ranges) = pattern.GetSelection() else {
            return TextRead::NoAnswer;
        };
        let Ok(count) = ranges.Length() else {
            return TextRead::NoAnswer;
        };
        let mut parts = Vec::new();
        for at in 0..count {
            let Ok(range) = ranges.GetElement(at) else {
                return TextRead::NoAnswer;
            };
            let Ok(text) = range.GetText(-1) else {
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
        let Ok(window) = element.CurrentNativeWindowHandle() else {
            return TextRead::NoAnswer;
        };
        let class = class_of(window);
        if window.is_invalid() || !is_edit_class(&class) {
            return TextRead::NoAnswer;
        }
        let Ok(value) =
            element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
        else {
            return TextRead::NoAnswer;
        };
        let Ok(value) = value.CurrentValue() else {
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
fn exe_of(pid: u32) -> Option<String> {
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
