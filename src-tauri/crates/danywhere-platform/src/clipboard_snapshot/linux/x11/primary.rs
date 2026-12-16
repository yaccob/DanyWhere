//! X11: the primary selection's text, read with the clipboard's link
//! (`UTF8_STRING`, else Latin-1 `STRING`, large ones in increments), and
//! its owner as far as the X server tells (`danywhere_core::selection_request::primary::Owner`).
//!
//! The owner is a window of the program that holds the selection, often a
//! hidden one of its own. Its process comes from the X-Resource extension
//! (`XResQueryClientIds`, the client's PID), else from the window's
//! `_NET_WM_PID`. The application is named where a window of that process
//! can be found: the window in front (`_NET_ACTIVE_WINDOW`), which also
//! gives the title (`_NET_WM_NAME`, else `WM_NAME`), then any top-level
//! window of the window manager's list (`_NET_CLIENT_LIST`), without a
//! title, since which of its windows it came from isn't known, then the
//! owner window's own `WM_CLASS`. Its class is the name, its instance the
//! identifier. Without a window manager, or for a program on another
//! machine, the selection has no application.
//!
//! The X server also knows when the owner took the selection (`TIMESTAMP`);
//! it isn't read, since it says nothing about whether the person still
//! sees the text highlighted.

use x11rb::connection::RequestConnection;
use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, Window};
use x11rb::NONE;

use danywhere_core::selection_request::primary::{Owner, PrimaryRead};

use super::super::super::bounded::Budget;
use super::{GiveUp, Link};

/// The primary selection within `budget`.
pub(in crate::clipboard_snapshot) fn read(budget: &mut Budget) -> PrimaryRead {
    let mut link = match Link::open() {
        Ok(link) => link,
        Err(e) => {
            log::info!("Can't read the primary selection: {e}");
            return PrimaryRead::NoDisplay;
        }
    };
    link.selection = AtomEnum::PRIMARY.into();
    let Ok(owner) = link.owner() else {
        return PrimaryRead::NoAnswer;
    };
    if owner == NONE {
        return PrimaryRead::Empty;
    }
    let Ok(utf8) = link.atom("UTF8_STRING") else {
        return PrimaryRead::NoAnswer;
    };
    let text = match link.convert(utf8, budget) {
        Ok(Some(received)) => match String::from_utf8(received.data) {
            Ok(text) => text,
            Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
        },
        Ok(None) => match link.convert(AtomEnum::STRING.into(), budget) {
            Ok(Some(received)) => received.data.iter().map(|&b| char::from(b)).collect(),
            Ok(None) => return PrimaryRead::Empty,
            Err(GiveUp) => return no_answer(),
        },
        Err(GiveUp) => return no_answer(),
    };
    if link.owner().ok() != Some(owner) {
        log::info!("The primary selection changed while it was read");
        return PrimaryRead::NoAnswer;
    }
    PrimaryRead::Text {
        text,
        owner: owner_of(&link, owner),
    }
}

fn no_answer() -> PrimaryRead {
    log::info!("The primary selection's owner didn't hand it over in time");
    PrimaryRead::NoAnswer
}

/// What the X server tells of the program whose `window` owns the
/// selection.
fn owner_of(link: &Link, window: Window) -> Owner {
    let pid = pid_of(link, window);
    if pid == Some(std::process::id()) {
        return Owner {
            own_process: true,
            ..Owner::default()
        };
    }
    let named = |of: Window, title: bool| {
        class_of(link, of).map(|(instance, class)| Owner {
            own_process: false,
            app_name: Some(class),
            app_id: Some(instance),
            window_title: if title { title_of(link, of) } else { None },
        })
    };
    if let Some(pid) = pid {
        if let Some(front) = active_window(link).filter(|&w| w != NONE) {
            if pid_of(link, front) == Some(pid) {
                if let Some(owner) = named(front, true) {
                    return owner;
                }
            }
        }
        for client in client_list(link) {
            if pid_of(link, client) == Some(pid) {
                if let Some(owner) = named(client, false) {
                    return owner;
                }
            }
        }
    }
    named(window, false).unwrap_or_default()
}

/// The process of the client that made `window`.
fn pid_of(link: &Link, window: Window) -> Option<u32> {
    let spec = ClientIdSpec {
        client: window,
        mask: ClientIdMask::LOCAL_CLIENT_PID,
    };
    let by_resource = link
        .conn
        .extension_information(x11rb::protocol::res::X11_EXTENSION_NAME)
        .ok()
        .flatten()
        .and_then(|_| link.conn.res_query_client_ids(&[spec]).ok())
        .and_then(|cookie| cookie.reply().ok())
        .and_then(|reply| {
            reply
                .ids
                .into_iter()
                .find(|id| id.spec.mask == ClientIdMask::LOCAL_CLIENT_PID)
                .and_then(|id| id.value.first().copied())
        });
    by_resource.or_else(|| {
        let atom = link.atom("_NET_WM_PID").ok()?;
        cardinals(link, window, atom, AtomEnum::CARDINAL.into())
            .first()
            .copied()
    })
}

/// The 32-bit values of `window`'s property `atom` of type `kind`.
fn cardinals(link: &Link, window: Window, atom: Atom, kind: Atom) -> Vec<u32> {
    link.conn
        .get_property(false, window, atom, kind, 0, 4096)
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .and_then(|reply| reply.value32().map(|values| values.collect()))
        .unwrap_or_default()
}

/// The root window of the link's screen.
fn root(link: &Link) -> Option<Window> {
    use x11rb::connection::Connection;
    link.conn.setup().roots.first().map(|screen| screen.root)
}

fn active_window(link: &Link) -> Option<Window> {
    let atom = link.atom("_NET_ACTIVE_WINDOW").ok()?;
    cardinals(link, root(link)?, atom, AtomEnum::WINDOW.into())
        .first()
        .copied()
}

fn client_list(link: &Link) -> Vec<Window> {
    let (Some(root), Ok(atom)) = (root(link), link.atom("_NET_CLIENT_LIST")) else {
        return Vec::new();
    };
    cardinals(link, root, atom, AtomEnum::WINDOW.into())
}

/// The bytes of `window`'s property `atom`, of any type.
fn bytes_of(link: &Link, window: Window, atom: Atom) -> Option<Vec<u8>> {
    let reply = link
        .conn
        .get_property(false, window, atom, AtomEnum::ANY, 0, 1024)
        .ok()?
        .reply()
        .ok()?;
    (reply.format == 8 && !reply.value.is_empty()).then_some(reply.value)
}

/// `window`'s `WM_CLASS`: its instance and its class, both not empty.
fn class_of(link: &Link, window: Window) -> Option<(String, String)> {
    let bytes = bytes_of(link, window, AtomEnum::WM_CLASS.into())?;
    let mut parts = bytes
        .split(|&b| b == 0)
        .map(|part| String::from_utf8_lossy(part).trim().to_string());
    let instance = parts.next().filter(|p| !p.is_empty())?;
    let class = parts.next().filter(|p| !p.is_empty())?;
    Some((instance, class))
}

/// `window`'s title: `_NET_WM_NAME`, else `WM_NAME`.
fn title_of(link: &Link, window: Window) -> Option<String> {
    let net = link
        .atom("_NET_WM_NAME")
        .ok()
        .and_then(|atom| bytes_of(link, window, atom))
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    net.or_else(|| {
        bytes_of(link, window, AtomEnum::WM_NAME.into())
            .map(|bytes| bytes.iter().map(|&b| char::from(b)).collect())
    })
    .filter(|title| !title.trim().is_empty())
}
