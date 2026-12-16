//! DanyWhere: which windows in front on Windows are part of its shell
//! rather than an application one works in, kept apart from the Windows
//! calls in `window_capture` so that it is tested on every system.

/// Whether the window in front, of the program `exe` and the window class
/// `class`, is a part of Windows' shell rather than an application one works
/// in: the taskbar, its hidden icons, the start menu, the task switcher, the
/// desktop. Opening one, or DanyWhere's own window over the taskbar, would
/// otherwise count as another application in front, and the line about a
/// dictation would jump to its profile; a folder's window of the Explorer
/// (`CabinetWClass`) is an application and counts. Kept apart from the
/// Windows calls so that it is tested on every system.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn windows_shell_part(exe: &str, class: &str) -> bool {
    // The shell's windows that are no application: by their class, and
    // only those of the Explorer's own process.
    const EXPLORER_CLASSES: &[&str] = &[
        // The taskbar, on the main screen and on any other.
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        // The hidden icons: Windows 10's and Windows 11's.
        "NotifyIconOverflowWindow",
        "TopLevelWindowForOverflowXamlIsland",
        // The task switcher (Alt+Tab, Task View): Windows 11's and 10's,
        // and the window it keeps in front while it switches.
        "XamlExplorerHostIslandWindow",
        "MultitaskingViewFrame",
        "ForegroundStaging",
        // The desktop.
        "Progman",
        "WorkerW",
    ];
    // The shell's programs of their own: the start menu, its search, the
    // notification and calendar flyouts.
    const SHELL_PROGRAMS: &[&str] = &[
        "startmenuexperiencehost.exe",
        "searchhost.exe",
        "searchapp.exe",
        "shellexperiencehost.exe",
    ];
    let exe = exe.to_ascii_lowercase();
    (exe == "explorer.exe" && EXPLORER_CLASSES.contains(&class))
        || SHELL_PROGRAMS.contains(&exe.as_str())
}

#[cfg(test)]
mod tests {
    use super::windows_shell_part;

    /// The shell's own windows don't count as an application in front; a
    /// folder's window of the Explorer and any other program do.
    #[test]
    fn windows_shell_windows_are_no_application_in_front() {
        let shell = [
            ("explorer.exe", "Shell_TrayWnd"),
            ("explorer.exe", "Shell_SecondaryTrayWnd"),
            ("EXPLORER.EXE", "Shell_TrayWnd"),
            ("explorer.exe", "NotifyIconOverflowWindow"),
            ("explorer.exe", "TopLevelWindowForOverflowXamlIsland"),
            ("explorer.exe", "XamlExplorerHostIslandWindow"),
            ("explorer.exe", "MultitaskingViewFrame"),
            ("explorer.exe", "ForegroundStaging"),
            ("explorer.exe", "Progman"),
            ("explorer.exe", "WorkerW"),
            ("StartMenuExperienceHost.exe", "Windows.UI.Core.CoreWindow"),
            ("SearchHost.exe", "Windows.UI.Core.CoreWindow"),
            ("ShellExperienceHost.exe", "Windows.UI.Core.CoreWindow"),
        ];
        let applications = [
            ("explorer.exe", "CabinetWClass"),
            ("explorer.exe", "#32770"),
            ("Notepad.exe", "Notepad"),
            ("chrome.exe", "Chrome_WidgetWin_1"),
            ("Teams.exe", "Shell_TrayWnd_lookalike"),
            ("myexplorer.exe", "Shell_TrayWnd"),
            ("WINWORD.EXE", "OpusApp"),
        ];
        let mut wrong = Vec::new();
        for (exe, class) in shell {
            if !windows_shell_part(exe, class) {
                wrong.push(format!("{exe} {class}: counted as an application"));
            }
        }
        for (exe, class) in applications {
            if windows_shell_part(exe, class) {
                wrong.push(format!("{exe} {class}: taken for the shell"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
