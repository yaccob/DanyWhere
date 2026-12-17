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
//! Before the text, the owner is asked for its targets: one that lists
//! KDE's password mark (`x-kde-passwordManagerHint`, `secret`), as
//! KeePassXC does for a copied password, isn't asked for its text where
//! the read refuses it ([`Marked::Refuse`]). An owner whose process is
//! known is DanyWhere's or another program's (`OwnerProcess`); one whose
//! process isn't is unknown, even where its window names an application.
//!
//! The X server also knows when the owner took the selection (`TIMESTAMP`);
//! it isn't read, since it says nothing about whether the person still
//! sees the text highlighted.

use x11rb::connection::RequestConnection;
use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, Window};
use x11rb::NONE;

use danywhere_core::selection_request::primary::{Owner, OwnerProcess, PrimaryRead};

use super::super::super::bounded::Budget;
use super::super::super::linux_targets::{marked_secret, KDE_PASSWORD_HINT};
use super::super::{Marked, PrimaryFound};
use super::{GiveUp, Link};

/// The primary selection within `budget`: first the targets its owner
/// offers, and where they carry a password manager's mark and `marked`
/// refuses it, nothing more.
pub(in crate::clipboard_snapshot) fn read(budget: &mut Budget, marked: Marked) -> PrimaryFound {
    let unmarked = PrimaryFound::unmarked;
    let mut link = match Link::open() {
        Ok(link) => link,
        Err(e) => {
            log::info!("Can't read the primary selection: {e}");
            return unmarked(PrimaryRead::NoDisplay);
        }
    };
    link.selection = AtomEnum::PRIMARY.into();
    let Ok(owner) = link.owner() else {
        return unmarked(PrimaryRead::NoAnswer);
    };
    if owner == NONE {
        return unmarked(PrimaryRead::Empty);
    }
    let is_secret = match secret_mark(&link, budget) {
        Ok(is_secret) => is_secret,
        Err(GiveUp) => return unmarked(no_answer()),
    };
    if is_secret && marked == Marked::Refuse {
        log::info!("The primary selection carries a password manager's mark; not read");
        return PrimaryFound {
            read: PrimaryRead::Secret,
            marked: true,
        };
    }
    let found = |read| PrimaryFound {
        read,
        marked: is_secret,
    };
    let Ok(utf8) = link.atom("UTF8_STRING") else {
        return found(PrimaryRead::NoAnswer);
    };
    let text = match link.convert(utf8, budget) {
        Ok(Some(received)) => match String::from_utf8(received.data) {
            Ok(text) => text,
            Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
        },
        Ok(None) => match link.convert(AtomEnum::STRING.into(), budget) {
            Ok(Some(received)) => received.data.iter().map(|&b| char::from(b)).collect(),
            Ok(None) => return found(PrimaryRead::Empty),
            Err(GiveUp) => return found(no_answer()),
        },
        Err(GiveUp) => return found(no_answer()),
    };
    if link.owner().ok() != Some(owner) {
        log::info!("The primary selection changed while it was read");
        return found(PrimaryRead::NoAnswer);
    }
    found(PrimaryRead::Text {
        text,
        owner: owner_of(&link, owner),
    })
}

/// Whether the selection's owner lists a password manager's mark among its
/// targets with the value `secret` (or one it doesn't send); an owner that
/// lists no targets carries none.
fn secret_mark(link: &Link, budget: &mut Budget) -> Result<bool, GiveUp> {
    let Some(listed) = link.convert(link.targets, budget)? else {
        return Ok(false);
    };
    if listed.format != 32 {
        return Ok(false);
    }
    let hint = link.atom(KDE_PASSWORD_HINT).map_err(|_| GiveUp)?;
    let carries = listed
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .any(|word| u32::from_ne_bytes(*word) == hint);
    let listed: &[&str] = if carries { &[KDE_PASSWORD_HINT] } else { &[] };
    Ok(marked_secret(listed, || {
        link.convert(hint, budget).ok().flatten().map(|r| r.data)
    }))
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
            process: OwnerProcess::DanyWhere,
            ..Owner::default()
        };
    }
    let named = |of: Window, title: bool| {
        class_of(link, of).map(|(instance, class)| Owner {
            process: OwnerProcess::Other,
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
    let process = if pid.is_some() {
        OwnerProcess::Other
    } else {
        OwnerProcess::Unknown
    };
    named(window, false)
        .map(|owner| Owner { process, ..owner })
        .unwrap_or(Owner {
            process,
            ..Owner::default()
        })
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
