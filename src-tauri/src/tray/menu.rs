//! DanyWhere: the tray's menu as the system gets it: the lines of
//! `danywhere_core::tray_menu`, each with its text and what it needs from
//! [`MenuInputs`], and the tooltip.

use super::place_line::place_label;
use super::{collected_menu, language_submenu, profile_submenu, update, version_label};
use super::{word_list_submenu, MenuInputs};
use danywhere_core::tray_i18n::{get_tray_translations, TrayStrings};
use danywhere_core::tray_menu::{self, Line};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::AppHandle;

/// Which of the menu's lines that come and go are there for `inputs`.
fn shown_lines(inputs: &MenuInputs, looking_locked: bool) -> tray_menu::Shown {
    tray_menu::Shown {
        busy: inputs.busy,
        update_news: inputs.update.is_some(),
        secure_input: inputs.secure_input,
        notice: inputs.notice.is_some(),
        circle: inputs.circle.is_some(),
        profiles: inputs.profiles.is_some(),
        language: inputs.language.is_some(),
        word_lists: inputs.word_lists.is_some(),
        place: inputs.place.is_some(),
        check_updates: !looking_locked,
    }
}

/// The Secure Input warning's text (macOS). Locales that haven't translated
/// the key yet get the English string rather than a blank menu item
/// (build.rs emits "" for missing keys).
fn secure_input_label(strings: &TrayStrings) -> String {
    if strings.secure_input_warning.is_empty() {
        get_tray_translations(Some("en".to_string())).secure_input_warning
    } else {
        strings.secure_input_warning.clone()
    }
}

/// Builds the tray menu and tooltip for the given inputs, line by line in
/// the core's order (`danywhere_core::tray_menu::lines`). Pure with respect
/// to app state: everything it depends on is in `inputs`, plus the
/// process-constant `DANYWHERE_DISABLE_UPDATER` env flag behind
/// `update_checks::looking_locked()`, which cannot change during a run.
///
/// No line names a key: a tray menu's keys act only while it is open, if at
/// all, so one beside "Settings…" would promise what it doesn't do.
pub(super) fn build_menu(
    app: &AppHandle,
    inputs: &MenuInputs,
) -> tauri::Result<(Menu<tauri::Wry>, String)> {
    let strings = get_tray_translations(Some(inputs.locale.clone()));
    let menu = Menu::new(app)?;
    let add = |id: &str, label: &str, enabled: bool| {
        menu.append(&MenuItem::with_id(app, id, label, enabled, None::<&str>)?)
    };
    let update_label = inputs
        .update
        .as_deref()
        .map(|version| update::line_label(&inputs.locale, version));

    let shown = shown_lines(inputs, crate::update_checks::looking_locked());
    for line in tray_menu::lines(shown) {
        match line {
            Line::UpdateNews => {
                if let Some(label) = &update_label {
                    add("update_news", label, true)?;
                }
            }
            Line::Version => add("version", &version_label(), false)?,
            Line::Separator => menu.append(&PredefinedMenuItem::separator(app)?)?,
            // Clicking opens the window, whose banner explains the situation.
            Line::SecureInputWarning => {
                add(
                    tray_menu::SECURE_INPUT_ID,
                    &secure_input_label(&strings),
                    true,
                )?;
            }
            // Clicking opens the window, where the footer has the details.
            Line::Notice => {
                if let Some(code) = inputs.notice {
                    add(tray_menu::NOTICE_ID, code.tray_title(&strings), true)?;
                }
            }
            // DanyWhere: the state the workflow is in
            // (`danywhere_core::circle_sign`), and the way back to rest.
            Line::Circle => {
                if let Some(circle) = &inputs.circle {
                    add("circle", &collected_menu::menu_text(&circle.line), false)?;
                }
            }
            Line::CircleToRest => {
                if let Some(circle) = &inputs.circle {
                    let label = &strings.circle_to_rest;
                    add(tray_menu::CIRCLE_TO_REST_ID, label, circle.can_leave)?;
                }
            }
            Line::OpenHistory => add(tray_menu::OPEN_HISTORY_ID, &strings.open_history, true)?,
            Line::Cancel => add("cancel", &strings.cancel, true)?,
            // DanyWhere: both collections with their pieces and the
            // removals (`collected_menu`).
            Line::CollectedPieces => {
                for item in collected_menu::items(app, &strings, &inputs.collected)? {
                    menu.append(item.as_item())?;
                }
            }
            Line::Profile => {
                if let Some(profiles) = &inputs.profiles {
                    menu.append(&profile_submenu(app, &strings, profiles)?)?;
                }
            }
            Line::Model => menu.append(&model_submenu(app, &strings, inputs)?)?,
            Line::Language => {
                if let Some(language) = &inputs.language {
                    let submenu = language_submenu(app, &strings, language, &inputs.locale)?;
                    menu.append(&submenu)?;
                }
            }
            Line::WordLists => {
                if let Some(word_lists) = &inputs.word_lists {
                    menu.append(&word_list_submenu(app, &strings, word_lists)?)?;
                }
            }
            // DanyWhere: right above "Unload Model", where the user asked
            // for it (sidecar qa 2026-12-08_1220).
            Line::Place => {
                if let Some(place) = &inputs.place {
                    let label = place_label(&inputs.locale, place, &inputs.text_to);
                    add(tray_menu::SERVER_ID, &label, true)?;
                }
            }
            Line::UnloadModel => add(
                "unload_model",
                &strings.unload_model,
                inputs.model_loaded && !inputs.models_locked,
            )?,
            Line::Editor => add(tray_menu::EDITOR_ID, &strings.menu_bar_editor, true)?,
            Line::Settings => add(tray_menu::SETTINGS_ID, &strings.settings, true)?,
            Line::Manual => add(tray_menu::MANUAL_ID, &strings.menu_bar_manual, true)?,
            // DanyWhere: looking by hand always works, also with the
            // setting `never` (A232).
            Line::CheckUpdates => add("check_updates", &strings.check_updates, true)?,
            Line::Quit => add(tray_menu::QUIT_ID, &strings.quit, true)?,
        }
    }

    let mut tooltip = version_label();
    if inputs.secure_input {
        tooltip = format!("{tooltip} — {}", secure_input_label(&strings));
    }
    if let Some(circle) = inputs.circle.as_ref().and_then(|c| c.tooltip.as_ref()) {
        tooltip = format!("{tooltip}\n{circle}");
    }
    if let Some(count) = &inputs.collected.tooltip {
        tooltip = format!("{tooltip}\n{count}");
    }
    if let Some(label) = &update_label {
        tooltip = format!("{tooltip}\n{label}");
    }

    Ok((menu, tooltip))
}

/// The model submenu, labelled with the name of the model in use.
fn model_submenu(
    app: &AppHandle,
    strings: &TrayStrings,
    inputs: &MenuInputs,
) -> tauri::Result<Submenu<tauri::Wry>> {
    let label = inputs
        .downloaded_models
        .iter()
        .find(|(id, _)| *id == inputs.selected_model)
        .map(|(_, name)| name.clone())
        .unwrap_or_else(|| strings.model.clone());
    let submenu = Submenu::with_id(app, "model_submenu", &label, !inputs.models_locked)?;
    for (id, name) in &inputs.downloaded_models {
        submenu.append(&CheckMenuItem::with_id(
            app,
            format!("model_select:{id}"),
            name,
            true,
            *id == inputs.selected_model,
            None::<&str>,
        )?)?;
    }
    Ok(submenu)
}

#[cfg(test)]
mod tests {
    use super::super::tests::inputs;
    use super::super::{LanguageMenu, ProfileMenu, WordListMenu};
    use super::*;
    use danywhere_core::dictation_place::DictationPlace;
    use danywhere_core::tray_menu::lines;

    /// The lines `inputs` give, in the core's order.
    fn lines_of(inputs: &MenuInputs) -> Vec<Line> {
        lines(shown_lines(inputs, false))
    }

    fn circle() -> danywhere_core::circle_sign::TrayCircle {
        danywhere_core::circle_sign::TrayCircle {
            line: "State 2".to_string(),
            title: None,
            tooltip: None,
            can_leave: true,
        }
    }

    #[test]
    fn the_menu_begins_with_history_and_has_cancel_below_it_during_a_dictation() {
        assert_eq!(
            lines_of(&inputs(false))[..4],
            [
                Line::Version,
                Line::Separator,
                Line::OpenHistory,
                Line::Separator
            ]
        );
        assert_eq!(
            lines_of(&inputs(true))[..4],
            [
                Line::Version,
                Line::Separator,
                Line::OpenHistory,
                Line::Cancel
            ]
        );
    }

    /// Each line that comes and goes follows the input that carries its
    /// text, so none is asked for without it.
    #[test]
    fn each_line_that_comes_and_goes_follows_its_input() {
        type Change = fn(&mut MenuInputs);
        let cases: [(Line, Change); 9] = [
            (Line::UpdateNews, |i| i.update = Some("0.12.1".to_string())),
            (Line::SecureInputWarning, |i| i.secure_input = true),
            (Line::Notice, |i| {
                i.notice = Some(danywhere_core::notices::NoticeCode::PasteFailed)
            }),
            (Line::Circle, |i| i.circle = Some(circle())),
            (Line::CircleToRest, |i| i.circle = Some(circle())),
            (Line::Profile, |i| {
                i.profiles = Some(ProfileMenu {
                    active: "default".to_string(),
                    profiles: Vec::new(),
                    auto_by_app: None,
                })
            }),
            (Line::Language, |i| {
                i.language = Some(LanguageMenu {
                    active: "auto".to_string(),
                    auto_enabled: true,
                    main: Vec::new(),
                    others: Vec::new(),
                })
            }),
            (Line::WordLists, |i| {
                i.word_lists = Some(WordListMenu {
                    active: None,
                    lists: Vec::new(),
                })
            }),
            (Line::Place, |i| {
                i.place = Some(DictationPlace::DanywhereServer)
            }),
        ];
        for (line, change) in cases {
            let mut with = inputs(false);
            assert!(!lines_of(&with).contains(&line), "{line:?}");
            change(&mut with);
            assert!(lines_of(&with).contains(&line), "{line:?}");
        }
        assert!(lines_of(&inputs(false)).contains(&Line::CheckUpdates));
        assert!(!lines(shown_lines(&inputs(false), true)).contains(&Line::CheckUpdates));
    }

    /// A key beside a line of the tray's menu does nothing while the menu is
    /// closed, so no line names one.
    #[test]
    fn no_line_of_the_menu_names_a_key() {
        for source in [
            include_str!("../tray.rs"),
            include_str!("collected_menu.rs"),
            include_str!("menu.rs"),
        ] {
            let code = source.split("#[cfg(test)]").next().unwrap_or_default();
            assert!(code.contains("MenuItem::with_id("));
            for key in ["Cmd+", "Ctrl+", "CmdOrCtrl", "accelerator"] {
                assert!(!code.contains(key), "{key}");
            }
        }
    }
}
