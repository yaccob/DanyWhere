//! DanyWhere: the collected pieces' part of the tray's menu, as
//! `danywhere_core::context_keys::tray` says it: a line for each
//! collection (text, then context) that opens the settings window, below it
//! each of its pieces with a submenu ("Look at It …", the move to the other
//! collection, "Move Up", "Remove"), the line for the pieces it leaves out,
//! what brings back the pieces removed a moment ago, and "Clear Text",
//! "Clear Context" and "Remove Last Piece".
//!
//! What a click does ([`clicked`]) runs on a thread of its own, since it
//! writes the collection's file and the tray is redrawn on the change it
//! tells: the main thread, which hands the menu's clicks over, never waits
//! for it.

use std::sync::Arc;

use danywhere_core::context_collection::{listing, ContextCollection, Role};
use danywhere_core::context_keys::tray::{TrayCount, TrayRole};
use danywhere_core::context_keys::ContextKey;
use danywhere_core::places::Place;
use danywhere_core::tray_i18n::TrayStrings;
use log::warn;
use tauri::menu::{IsMenuItem, MenuItem, Submenu};
use tauri::{AppHandle, Manager, Wry};

use crate::app_ports::AppSide;

/// The ids of the menu's items for the pieces.
const TEXT_LINE: &str = "collected_text";
const CONTEXT_LINE: &str = "collected_context";
const TEXT_MORE: &str = "collected_text_more";
const CONTEXT_MORE: &str = "collected_context_more";
const CLEAR_TEXT: &str = "clear_collected_text";
const CLEAR_CONTEXT: &str = "clear_collected_context";
const REMOVE_NEWEST: &str = "remove_newest_collected";
/// A piece's action: `<prefix><id>`.
const LOOK: &str = "piece_look:";
const MOVE: &str = "piece_move:";
const UP: &str = "piece_up:";
const REMOVE: &str = "piece_remove:";
/// What brings a removal back: `<prefix><its number>`.
const BRING_BACK: &str = "pieces_bring_back:";

/// One item of the part, as the menu takes it.
pub enum Item {
    Line(MenuItem<Wry>),
    Piece(Submenu<Wry>),
}

impl Item {
    pub fn as_item(&self) -> &dyn IsMenuItem<Wry> {
        match self {
            Self::Line(item) => item,
            Self::Piece(submenu) => submenu,
        }
    }
}

/// The part's items, in their order, for `count`.
pub fn items(
    app: &AppHandle,
    strings: &TrayStrings,
    count: &TrayCount,
) -> tauri::Result<Vec<Item>> {
    let mut items = Vec::new();
    for (role, shown) in [(Role::Text, &count.text), (Role::Context, &count.context)] {
        role_items(app, strings, role, shown, &mut items)?;
    }
    let line = |id: &str, label: &str, enabled: bool| {
        MenuItem::with_id(app, id, label, enabled, None::<&str>).map(Item::Line)
    };
    for undo in &count.undos {
        let id = format!("{BRING_BACK}{}", undo.removal);
        items.push(line(&id, &menu_text(&undo.label), true)?);
    }
    items.push(line(CLEAR_TEXT, &strings.clear_text, count.text.can_clear)?);
    items.push(line(
        CLEAR_CONTEXT,
        &strings.clear_context,
        count.context.can_clear,
    )?);
    items.push(line(
        REMOVE_NEWEST,
        &strings.remove_newest_piece,
        count.can_remove,
    )?);
    Ok(items)
}

fn role_items(
    app: &AppHandle,
    strings: &TrayStrings,
    role: Role,
    shown: &TrayRole,
    items: &mut Vec<Item>,
) -> tauri::Result<()> {
    let (line_id, more_id, to_other) = match role {
        Role::Text => (TEXT_LINE, TEXT_MORE, &strings.piece_to_context),
        Role::Context => (CONTEXT_LINE, CONTEXT_MORE, &strings.piece_to_text),
    };
    items.push(Item::Line(MenuItem::with_id(
        app,
        line_id,
        &shown.line,
        true,
        None::<&str>,
    )?));
    for piece in &shown.pieces {
        let label = format!("    {}", menu_text(&piece.label));
        let submenu = Submenu::with_id(app, format!("piece:{}", piece.id), &label, true)?;
        for (prefix, text, enabled) in [
            (LOOK, &strings.piece_look_at, true),
            (MOVE, to_other, true),
            (UP, &strings.piece_up, !piece.first),
            (REMOVE, &strings.piece_remove, true),
        ] {
            submenu.append(&MenuItem::with_id(
                app,
                format!("{prefix}{}", piece.id),
                text,
                enabled,
                None::<&str>,
            )?)?;
        }
        items.push(Item::Piece(submenu));
    }
    if let Some(more) = &shown.more {
        items.push(Item::Line(MenuItem::with_id(
            app,
            more_id,
            format!("    {more}"),
            true,
            None::<&str>,
        )?));
    }
    Ok(())
}

/// A piece's line as the menu shows it: an "&" marks the next letter as
/// the item's key on Windows and Linux, and muda takes a single one out on
/// macOS too (`strip_mnemonic`), so it is doubled on every system to stand
/// for itself.
pub(super) fn menu_text(label: &str) -> String {
    label.replace('&', "&&")
}

/// What the menu item `id` asks for, if it is one of this part's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Click {
    /// Show the settings window at the page "Pieces"; with a piece's id,
    /// with that piece open.
    Show(Option<String>),
    /// A press of a shortcut of the pieces, as the shortcut does it.
    Key(ContextKey),
    /// Move the piece to the other collection's end.
    MoveToOther(String),
    MoveUp(String),
    Remove(String),
    /// Bring back what the removal of this number took.
    BringBack(u32),
}

/// The click on the menu item `id`, if it is one of this part's.
pub fn click_of(id: &str) -> Option<Click> {
    let piece = |prefix: &str| id.strip_prefix(prefix).map(str::to_string);
    match id {
        TEXT_LINE | CONTEXT_LINE | TEXT_MORE | CONTEXT_MORE => Some(Click::Show(None)),
        CLEAR_TEXT => Some(Click::Key(ContextKey::ClearText)),
        CLEAR_CONTEXT => Some(Click::Key(ContextKey::ClearContext)),
        REMOVE_NEWEST => Some(Click::Key(ContextKey::RemoveNewest)),
        _ => piece(LOOK)
            .map(|id| Click::Show(Some(id)))
            .or_else(|| piece(MOVE).map(Click::MoveToOther))
            .or_else(|| piece(UP).map(Click::MoveUp))
            .or_else(|| piece(REMOVE).map(Click::Remove))
            .or_else(|| {
                let number = id.strip_prefix(BRING_BACK)?.parse().ok()?;
                Some(Click::BringBack(number))
            }),
    }
}

/// Does what the menu item `id` asks for; whether it was one of this
/// part's.
pub fn clicked(app: &AppHandle, id: &str) -> bool {
    let Some(click) = click_of(id) else {
        return false;
    };
    match click {
        Click::Show(piece) => {
            crate::app_ports::windows::open_place(app, Place::Piece(piece.unwrap_or_default()));
        }
        Click::Key(key) => super::press_collected(app, key),
        Click::BringBack(removal) => crate::app_ports::context_keys::bring_back(app, removal),
        Click::MoveToOther(id) => change(app, move |collection, side| {
            let role = collection
                .pieces()
                .into_iter()
                .find(|piece| piece.id == id)
                .map(|piece| piece.role.other());
            match role {
                Some(role) => listing::move_to(collection, &id, role, side).map(|_| ()),
                None => Ok(()),
            }
        }),
        Click::MoveUp(id) => change(app, move |collection, side| {
            listing::move_up(collection, &id, side).map(|_| ())
        }),
        Click::Remove(id) => change(app, move |collection, side| {
            listing::remove_piece(collection, &id, side).map(|_| ())
        }),
    }
    true
}

/// Runs `work` on the collection on a thread of its own; a failure goes to
/// the log, without a text.
fn change(
    app: &AppHandle,
    work: impl FnOnce(
            &ContextCollection,
            &AppSide,
        ) -> Result<(), danywhere_core::context_collection::CollectionError>
        + Send
        + 'static,
) {
    let Some(collection) = app
        .try_state::<Arc<ContextCollection>>()
        .map(|state| state.inner().clone())
    else {
        warn!("Collected context: no pieces in this run; the menu's change not made");
        return;
    };
    let side = AppSide::of(app);
    let spawned = std::thread::Builder::new()
        .name("collected-context-menu".to_string())
        .spawn(move || {
            if let Err(error) = work(&collection, &side) {
                warn!("Collected context: the menu's change not made: {error}");
            }
        });
    if let Err(error) = spawned {
        warn!("Collected context: the menu's change not started: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_item_of_the_part_is_known_by_its_id() {
        assert_eq!(click_of(TEXT_LINE), Some(Click::Show(None)));
        assert_eq!(click_of(CONTEXT_MORE), Some(Click::Show(None)));
        assert_eq!(
            click_of("piece_look:c-17"),
            Some(Click::Show(Some("c-17".to_string())))
        );
        assert_eq!(
            click_of("piece_move:c-17"),
            Some(Click::MoveToOther("c-17".to_string()))
        );
        assert_eq!(
            click_of("piece_up:c-17"),
            Some(Click::MoveUp("c-17".to_string()))
        );
        assert_eq!(
            click_of("piece_remove:c-17"),
            Some(Click::Remove("c-17".to_string()))
        );
        assert_eq!(click_of("pieces_bring_back:3"), Some(Click::BringBack(3)));
        assert_eq!(click_of("pieces_bring_back:"), None);
        assert_eq!(
            click_of(CLEAR_TEXT),
            Some(Click::Key(ContextKey::ClearText))
        );
        assert_eq!(
            click_of(CLEAR_CONTEXT),
            Some(Click::Key(ContextKey::ClearContext))
        );
        assert_eq!(
            click_of(REMOVE_NEWEST),
            Some(Click::Key(ContextKey::RemoveNewest))
        );
        // A piece's submenu itself, and the menu's other items, are none.
        assert_eq!(click_of("piece:c-17"), None);
        assert_eq!(click_of("copy_last_transcript"), None);
        assert_eq!(click_of("remove_all_collected"), None);
    }

    #[test]
    fn an_ampersand_in_a_piece_stands_for_itself() {
        // On every system: muda reads "&&" as one "&", also on macOS.
        assert_eq!(menu_text("Mail · Tom & Jerry"), "Mail · Tom && Jerry");
    }
}
