//! DanyWhere: the choices the settings window sends as names, read into the
//! settings' values. An unknown name falls back to the factory value with a
//! warning, as the commands did before they moved into `commands/` (strand
//! W4c of the backend rework); a value the window shows by name is written
//! back with [`keyboard_implementation_name`].

use log::warn;

use crate::settings::{
    AutoSubmitKey, ClipboardHandling, KeyboardImplementation, OverlayPosition, OverlayStyle,
    PasteMethod, SoundTheme, Theme, TypingTool, LANGUAGE_DETECTION_WINDOW_SECS,
};

/// The sound theme named `name`; marimba for an unknown name.
pub fn sound_theme(name: &str) -> SoundTheme {
    match name {
        "marimba" => SoundTheme::Marimba,
        "pop" => SoundTheme::Pop,
        "custom" => SoundTheme::Custom,
        other => {
            warn!("Invalid sound theme '{}', defaulting to marimba", other);
            SoundTheme::Marimba
        }
    }
}

/// The appearance named `name`; the system's for an unknown name.
pub fn theme(name: &str) -> Theme {
    match name {
        "system" => Theme::System,
        "light" => Theme::Light,
        "dark" => Theme::Dark,
        other => {
            warn!("Invalid theme '{}', defaulting to system", other);
            Theme::System
        }
    }
}

/// The overlay position named `name`; the bottom for an unknown name and for
/// "none", which is retired (whether the overlay shows is `overlay_style`).
pub fn overlay_position(name: &str) -> OverlayPosition {
    match name {
        // "none" is retired (visibility is overlay_style now); fold legacy
        // callers onto Bottom rather than warn.
        "none" | "bottom" => OverlayPosition::Bottom,
        "top" => OverlayPosition::Top,
        other => {
            warn!("Invalid overlay position '{}', defaulting to bottom", other);
            OverlayPosition::Bottom
        }
    }
}

/// The overlay style named `name`; minimal for an unknown name.
pub fn overlay_style(name: &str) -> OverlayStyle {
    match name {
        "none" => OverlayStyle::None,
        "minimal" => OverlayStyle::Minimal,
        "live" => OverlayStyle::Live,
        other => {
            warn!("Invalid overlay style '{}', defaulting to minimal", other);
            OverlayStyle::Minimal
        }
    }
}

/// The paste method named `name`; ⌃V for an unknown name.
pub fn paste_method(name: &str) -> PasteMethod {
    match name {
        "ctrl_v" => PasteMethod::CtrlV,
        "direct" => PasteMethod::Direct,
        "none" => PasteMethod::None,
        "shift_insert" => PasteMethod::ShiftInsert,
        "ctrl_shift_v" => PasteMethod::CtrlShiftV,
        "external_script" => PasteMethod::ExternalScript,
        other => {
            warn!("Invalid paste method '{}', defaulting to ctrl_v", other);
            PasteMethod::CtrlV
        }
    }
}

/// The typing tool named `name`; automatic for an unknown name.
pub fn typing_tool(name: &str) -> TypingTool {
    match name {
        "auto" => TypingTool::Auto,
        "wtype" => TypingTool::Wtype,
        "kwtype" => TypingTool::Kwtype,
        "dotool" => TypingTool::Dotool,
        "ydotool" => TypingTool::Ydotool,
        "xdotool" => TypingTool::Xdotool,
        other => {
            warn!("Invalid typing tool '{}', defaulting to auto", other);
            TypingTool::Auto
        }
    }
}

/// The clipboard handling named `name`; leaving the clipboard alone for an
/// unknown name.
pub fn clipboard_handling(name: &str) -> ClipboardHandling {
    match name {
        "dont_modify" => ClipboardHandling::DontModify,
        "copy_to_clipboard" => ClipboardHandling::CopyToClipboard,
        other => {
            warn!(
                "Invalid clipboard handling '{}', defaulting to dont_modify",
                other
            );
            ClipboardHandling::DontModify
        }
    }
}

/// The key that submits after inserting, named `name`; Enter for an unknown
/// name.
pub fn auto_submit_key(name: &str) -> AutoSubmitKey {
    match name {
        "enter" => AutoSubmitKey::Enter,
        "ctrl_enter" => AutoSubmitKey::CtrlEnter,
        "cmd_enter" => AutoSubmitKey::CmdEnter,
        other => {
            warn!("Invalid auto submit key '{}', defaulting to enter", other);
            AutoSubmitKey::Enter
        }
    }
}

/// The keyboard implementation named `name`; Tauri's for an unknown name.
pub fn keyboard_implementation(name: &str) -> KeyboardImplementation {
    match name {
        "tauri" => KeyboardImplementation::Tauri,
        "handy_keys" => KeyboardImplementation::HandyKeys,
        "none" => KeyboardImplementation::None,
        other => {
            warn!(
                "Invalid keyboard implementation '{}', defaulting to tauri",
                other
            );
            KeyboardImplementation::Tauri
        }
    }
}

/// The name the settings window knows `implementation` by.
pub fn keyboard_implementation_name(implementation: KeyboardImplementation) -> &'static str {
    match implementation {
        KeyboardImplementation::Tauri => "tauri",
        KeyboardImplementation::HandyKeys => "handy_keys",
        KeyboardImplementation::None => "none",
    }
}

/// `secs` held within [`LANGUAGE_DETECTION_WINDOW_SECS`].
pub fn language_detection_window_secs(secs: u32) -> u32 {
    let (min, max) = LANGUAGE_DETECTION_WINDOW_SECS.into_inner();
    secs.clamp(min, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_sound_theme_and_falls_back_to_marimba() {
        assert_eq!(sound_theme("marimba"), SoundTheme::Marimba);
        assert_eq!(sound_theme("pop"), SoundTheme::Pop);
        assert_eq!(sound_theme("custom"), SoundTheme::Custom);
        assert_eq!(sound_theme("organ"), SoundTheme::Marimba);
    }

    #[test]
    fn reads_every_theme_and_falls_back_to_the_systems() {
        assert_eq!(theme("system"), Theme::System);
        assert_eq!(theme("light"), Theme::Light);
        assert_eq!(theme("dark"), Theme::Dark);
        assert_eq!(theme("sepia"), Theme::System);
    }

    #[test]
    fn reads_the_overlay_position_and_folds_the_retired_none_onto_the_bottom() {
        assert_eq!(overlay_position("top"), OverlayPosition::Top);
        assert_eq!(overlay_position("bottom"), OverlayPosition::Bottom);
        assert_eq!(overlay_position("none"), OverlayPosition::Bottom);
        assert_eq!(overlay_position("left"), OverlayPosition::Bottom);
    }

    #[test]
    fn reads_every_overlay_style_and_falls_back_to_minimal() {
        assert_eq!(overlay_style("none"), OverlayStyle::None);
        assert_eq!(overlay_style("minimal"), OverlayStyle::Minimal);
        assert_eq!(overlay_style("live"), OverlayStyle::Live);
        assert_eq!(overlay_style("huge"), OverlayStyle::Minimal);
    }

    #[test]
    fn reads_every_paste_method_and_falls_back_to_ctrl_v() {
        assert_eq!(paste_method("ctrl_v"), PasteMethod::CtrlV);
        assert_eq!(paste_method("direct"), PasteMethod::Direct);
        assert_eq!(paste_method("none"), PasteMethod::None);
        assert_eq!(paste_method("shift_insert"), PasteMethod::ShiftInsert);
        assert_eq!(paste_method("ctrl_shift_v"), PasteMethod::CtrlShiftV);
        assert_eq!(paste_method("external_script"), PasteMethod::ExternalScript);
        assert_eq!(paste_method("telepathy"), PasteMethod::CtrlV);
    }

    #[test]
    fn reads_every_typing_tool_and_falls_back_to_auto() {
        assert_eq!(typing_tool("auto"), TypingTool::Auto);
        assert_eq!(typing_tool("wtype"), TypingTool::Wtype);
        assert_eq!(typing_tool("kwtype"), TypingTool::Kwtype);
        assert_eq!(typing_tool("dotool"), TypingTool::Dotool);
        assert_eq!(typing_tool("ydotool"), TypingTool::Ydotool);
        assert_eq!(typing_tool("xdotool"), TypingTool::Xdotool);
        assert_eq!(typing_tool("quill"), TypingTool::Auto);
    }

    #[test]
    fn reads_the_clipboard_handling_and_falls_back_to_leaving_it_alone() {
        assert_eq!(
            clipboard_handling("dont_modify"),
            ClipboardHandling::DontModify
        );
        assert_eq!(
            clipboard_handling("copy_to_clipboard"),
            ClipboardHandling::CopyToClipboard
        );
        assert_eq!(clipboard_handling("shred"), ClipboardHandling::DontModify);
    }

    #[test]
    fn reads_every_auto_submit_key_and_falls_back_to_enter() {
        assert_eq!(auto_submit_key("enter"), AutoSubmitKey::Enter);
        assert_eq!(auto_submit_key("ctrl_enter"), AutoSubmitKey::CtrlEnter);
        assert_eq!(auto_submit_key("cmd_enter"), AutoSubmitKey::CmdEnter);
        assert_eq!(auto_submit_key("tab"), AutoSubmitKey::Enter);
    }

    #[test]
    fn reads_and_names_every_keyboard_implementation() {
        for implementation in [
            KeyboardImplementation::Tauri,
            KeyboardImplementation::HandyKeys,
            KeyboardImplementation::None,
        ] {
            let name = keyboard_implementation_name(implementation);
            assert_eq!(keyboard_implementation(name), implementation, "{name}");
        }
        assert_eq!(
            keyboard_implementation_name(KeyboardImplementation::HandyKeys),
            "handy_keys"
        );
        assert_eq!(
            keyboard_implementation_name(KeyboardImplementation::None),
            "none"
        );
        assert_eq!(
            keyboard_implementation("keyhook"),
            KeyboardImplementation::Tauri
        );
    }

    #[test]
    fn holds_the_language_detection_window_within_its_range() {
        let (min, max) = LANGUAGE_DETECTION_WINDOW_SECS.into_inner();
        assert_eq!(language_detection_window_secs(0), min);
        assert_eq!(language_detection_window_secs(min + 1), min + 1);
        assert_eq!(language_detection_window_secs(max + 100), max);
    }
}
