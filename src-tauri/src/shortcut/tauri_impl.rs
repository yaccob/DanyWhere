//! Tauri global-shortcut implementation
//!
//! This module provides shortcut functionality using Tauri's built-in
//! global-shortcut plugin.

use log::{debug, error, warn};
use std::time::Instant;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use danywhere_core::key_combo::accelerator::accelerator;
use danywhere_core::settings::{KeyboardImplementation, ShortcutBinding};
use danywhere_platform::hotkey_time::{time_of, HotkeyClock};

use super::backend::ShortcutBackend;
use super::handler::handle_shortcut_event;

/// DanyWhere: Tauri's global-shortcut plugin as a [`ShortcutBackend`]. It
/// registers through Carbon on macOS, which needs no Accessibility.
pub(crate) struct TauriBackend {
    app: AppHandle,
}

impl TauriBackend {
    pub(crate) fn new(app: &AppHandle) -> Self {
        Self { app: app.clone() }
    }
}

impl ShortcutBackend for TauriBackend {
    fn implementation(&self) -> KeyboardImplementation {
        KeyboardImplementation::Tauri
    }

    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        register_shortcut(&self.app, binding)
    }

    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        unregister_shortcut(&self.app, binding)
    }
}

/// Register a shortcut using Tauri's global-shortcut plugin
fn register_shortcut(app: &AppHandle, binding: &ShortcutBinding) -> Result<(), String> {
    // Validate for Tauri requirements
    if let Err(e) = danywhere_core::key_combo::rules::check_for_tauri(&binding.current_binding) {
        warn!(
            "register_tauri_shortcut validation error for binding '{}': {}",
            binding.current_binding, e
        );
        return Err(e);
    }

    // DanyWhere: a start or hold shortcut without Ctrl, Alt or ⌘/Win isn't
    // registered here: a system shortcut takes its key from typing for good
    // (`key_combo::registration`; Linux out of the box, macOS without
    // Accessibility, the Secure Input fallback).
    if let Some(refusal) = danywhere_core::key_combo::registration::key_registration(
        &binding.id,
        &binding.current_binding,
        danywhere_core::append_text::KeyPlatform::current(),
        KeyboardImplementation::Tauri,
    )
    .refusal()
    {
        debug!(
            "Not registering '{}' ({}) as a system shortcut: {refusal}",
            binding.id, binding.current_binding
        );
        return Err(refusal.to_string());
    }

    // Parse shortcut and return error if it fails
    let shortcut = match accelerator(&binding.current_binding).parse::<Shortcut>() {
        Ok(s) => s,
        Err(e) => {
            let error_msg = format!(
                "Failed to parse shortcut '{}': {}",
                binding.current_binding, e
            );
            error!("register_tauri_shortcut parse error: {}", error_msg);
            return Err(error_msg);
        }
    };

    // Prevent duplicate registrations that would silently shadow one another
    if app.global_shortcut().is_registered(shortcut) {
        let error_msg = format!("Shortcut '{}' is already in use", binding.current_binding);
        warn!("register_tauri_shortcut duplicate error: {}", error_msg);
        return Err(error_msg);
    }

    // Clone binding.id for use in the closure
    let binding_id_for_closure = binding.id.clone();

    app.global_shortcut()
        .on_shortcut(shortcut, move |app_handle, scut, event| {
            if scut == &shortcut {
                let shortcut_string = scut.into_string();
                let is_pressed = event.state == ShortcutState::Pressed;
                // Mirrors the handy-keys event log line; the distinct prefix
                // makes it possible to tell which backend fired a shortcut
                // (e.g. when diagnosing the Secure Input fallback)
                // DanyWhere: the key moved earlier than this is heard of when
                // the main thread was busy.
                let age = app_handle.try_state::<HotkeyClock>().and_then(|clock| clock.event_age());
                let at = time_of(Instant::now(), age);
                debug!(
                    "tauri global-shortcut event: binding={}, shortcut={}, state={:?}, heard of after {age:?}",
                    binding_id_for_closure, shortcut_string, event.state
                );
                handle_shortcut_event(
                    app_handle,
                    &binding_id_for_closure,
                    &shortcut_string,
                    is_pressed,
                    at,
                );
            }
        })
        .map_err(|e| {
            let error_msg = format!(
                "Couldn't register shortcut '{}': {}",
                binding.current_binding, e
            );
            error!("register_tauri_shortcut registration error: {}", error_msg);
            error_msg
        })?;

    Ok(())
}

/// Unregister a shortcut from Tauri's global-shortcut plugin
fn unregister_shortcut(app: &AppHandle, binding: &ShortcutBinding) -> Result<(), String> {
    let shortcut = match accelerator(&binding.current_binding).parse::<Shortcut>() {
        Ok(s) => s,
        Err(e) => {
            let error_msg = format!(
                "Failed to parse shortcut '{}' for unregistration: {}",
                binding.current_binding, e
            );
            error!("unregister_tauri_shortcut parse error: {}", error_msg);
            return Err(error_msg);
        }
    };

    app.global_shortcut().unregister(shortcut).map_err(|e| {
        let error_msg = format!(
            "Failed to unregister shortcut '{}': {}",
            binding.current_binding, e
        );
        error!("unregister_tauri_shortcut error: {}", error_msg);
        error_msg
    })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use danywhere_core::key_combo::accelerator::{accelerator, KEY_NAMES, MODIFIER_NAMES};
    use danywhere_core::key_combo::rules::check_for_tauri as validate_shortcut;
    use tauri_plugin_global_shortcut::Shortcut;

    /// What the plugin's own parser says, with its error text.
    fn plugin(raw: &str) -> Result<(), String> {
        raw.parse::<Shortcut>()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// The core's copy of the accelerator syntax (`key_combo::accelerator`)
    /// takes and refuses what the plugin does, with the same texts: every
    /// key name alone, after a modifier, before one, in lower case and
    /// twice; every modifier name with a key and alone; and handy-keys'
    /// names, which the recorder writes.
    #[test]
    fn the_core_copy_parses_as_the_plugin_does() {
        assert!(
            KEY_NAMES.len() > 150,
            "too few key names: {}",
            KEY_NAMES.len()
        );
        let mut corpus: Vec<String> = Vec::new();
        for name in KEY_NAMES {
            let lower = name.to_lowercase();
            corpus.push(name.to_string());
            corpus.push(format!("ctrl+{lower}"));
            corpus.push(format!("{lower}+ctrl"));
            corpus.push(format!("shift + {lower}"));
            corpus.push(format!("{lower}+{lower}"));
            corpus.push(format!(" {lower}"));
        }
        for name in MODIFIER_NAMES {
            corpus.push(name.to_string());
            corpus.push(format!("{name}+k"));
            corpus.push(format!("{}+shift", name.to_lowercase()));
        }
        for name in [
            "return",
            "option_left",
            "ctrl_right",
            "fn",
            "meta",
            "win",
            "",
            "+",
            "ctrl++k",
        ] {
            corpus.push(name.to_string());
            corpus.push(format!("ctrl+{name}"));
        }
        for raw in &corpus {
            assert_eq!(
                danywhere_core::key_combo::accelerator::parse(raw),
                plugin(raw),
                "{raw:?}"
            );
        }
    }

    #[test]
    fn rejects_side_specific_modifiers_the_parser_cannot_register() {
        for raw in ["option_left+space", "ctrl_right+space"] {
            assert!(validate_shortcut(raw).is_err(), "{raw} should be rejected");
        }
    }

    #[test]
    fn accepts_the_default_shortcuts() {
        for raw in [
            "option+space",
            "option+shift+space",
            "ctrl+space",
            "ctrl+shift+space",
            "ctrl+alt+space",
            "ctrl+alt+shift+space",
            "alt+space",
            "escape",
            // DanyWhere's macOS defaults since 2026-11-13.
            "ctrl+shift+command+space",
            "ctrl+shift+v",
            "ctrl+shift+l",
        ] {
            assert_eq!(validate_shortcut(raw), Ok(()), "{raw} should be accepted");
        }
    }

    /// handy-keys' recorder writes Return as `return`, which the
    /// accelerator parser doesn't know; the factory end shortcuts on macOS
    /// have it (2026-11-24) and must register without Accessibility too.
    #[test]
    fn takes_return_as_the_recorder_writes_it() {
        for raw in [
            "return",
            "shift+return",
            "option+return",
            "option+shift+return",
        ] {
            assert_eq!(validate_shortcut(raw), Ok(()), "{raw} should be accepted");
        }
        assert_eq!(
            accelerator("ctrl+option+shift+return")
                .parse::<Shortcut>()
                .ok(),
            "ctrl+option+shift+enter".parse::<Shortcut>().ok()
        );
        assert_eq!(accelerator("ctrl+space"), "ctrl+space");
    }
}
