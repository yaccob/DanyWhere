//! Windows: windows whose typed keys go on past anything UI Automation can
//! see: a terminal, whose program (`sudo`, `ssh`, a password prompt of its
//! own) asks for a password with no field that says so, and a remote
//! desktop or a virtual machine, whose keys reach another computer's
//! fields. UI Automation calls the terminal's text a document that takes no
//! password, so without this list the gate would open there. macOS holds
//! in a terminal too, since the terminal itself switches Secure Input on
//! for a password prompt; Windows has no such switch, so there nothing is
//! held (`gate::field_in`). Kept apart from the Windows calls so that it is
//! tested on every system.

/// Whether the window in front, of the program `exe` (its file name) and
/// the window class `class`, hands its keys on beyond what a look can see.
pub fn keys_go_beyond(exe: &str, class: &str) -> bool {
    // By their program's file name, compared without case.
    const PROGRAMS: &[&str] = &[
        // Terminals.
        "conhost.exe",
        "openconsole.exe",
        "windowsterminal.exe",
        "putty.exe",
        "kitty.exe",
        "mintty.exe",
        "alacritty.exe",
        "wezterm-gui.exe",
        "mobaxterm.exe",
        "conemu.exe",
        "conemu64.exe",
        "cmder.exe",
        "tabby.exe",
        "hyper.exe",
        "securecrt.exe",
        // Remote desktops.
        "mstsc.exe",
        "msrdc.exe",
        "vncviewer.exe",
        "tvnviewer.exe",
        "anydesk.exe",
        "teamviewer.exe",
        "rustdesk.exe",
        "cdviewer.exe",
        "wfica32.exe",
        "parsecd.exe",
        // Virtual machines.
        "vmconnect.exe",
        "vmware.exe",
        "vmplayer.exe",
        "virtualboxvm.exe",
        "virtualbox.exe",
    ];
    // By the window's class, whatever process hosts it.
    const CLASSES: &[&str] = &[
        "ConsoleWindowClass",
        "CASCADIA_HOSTING_WINDOW_CLASS",
        "PuTTY",
        "mintty",
        "TscShellContainerClass",
        "VMUIFrame",
        "VMPlayerFrame",
    ];
    let exe = exe.to_ascii_lowercase();
    PROGRAMS.contains(&exe.as_str()) || exe.starts_with("qemu-system-") || CLASSES.contains(&class)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminals_remote_desktops_and_virtual_machines_are_beyond_a_look() {
        for (exe, class) in [
            // The classic console and Windows Terminal.
            ("conhost.exe", "ConsoleWindowClass"),
            ("WindowsTerminal.exe", "CASCADIA_HOSTING_WINDOW_CLASS"),
            ("OpenConsole.exe", "ConsoleWindowClass"),
            // Terminals of their own.
            ("putty.exe", "PuTTY"),
            ("KiTTY.exe", "KiTTY"),
            ("mintty.exe", "mintty"),
            ("alacritty.exe", "Window Class"),
            ("wezterm-gui.exe", "org.wezfurlong.wezterm"),
            ("MobaXterm.exe", "TMobaXtermForm"),
            // Remote desktops.
            ("mstsc.exe", "TscShellContainerClass"),
            ("msrdc.exe", "RAIL_WINDOW"),
            ("vncviewer.exe", "vwr::CDesktopWin"),
            ("AnyDesk.exe", "ad_win#2"),
            ("TeamViewer.exe", "TV_CClientWindowClass"),
            ("CDViewer.exe", "Transparent Windows Client"),
            ("wfica32.exe", "Transparent Windows Client"),
            // Virtual machines.
            ("vmconnect.exe", "WindowsForms10.Window.8.app.0.1"),
            ("vmware.exe", "VMUIFrame"),
            ("vmplayer.exe", "VMPlayerFrame"),
            ("VirtualBoxVM.exe", "Qt5QWindowIcon"),
            ("qemu-system-x86_64.exe", "SDL_app"),
        ] {
            assert!(keys_go_beyond(exe, class), "{exe} {class}");
        }
        // Case doesn't matter in a file name.
        assert!(keys_go_beyond("PUTTY.EXE", ""));
        // The console's class alone says it, whatever process hosts it.
        assert!(keys_go_beyond("", "ConsoleWindowClass"));
    }

    #[test]
    fn an_ordinary_application_is_looked_at() {
        for (exe, class) in [
            ("notepad.exe", "Notepad"),
            ("WINWORD.EXE", "OpusApp"),
            ("chrome.exe", "Chrome_WidgetWin_1"),
            ("Code.exe", "Chrome_WidgetWin_1"),
            ("explorer.exe", "CabinetWClass"),
            ("", ""),
            // A name that only contains a terminal's.
            ("puttygen.exe", "PuTTYgen"),
            ("termsrv.exe", "Static"),
        ] {
            assert!(!keys_go_beyond(exe, class), "{exe} {class}");
        }
    }
}
