//! Wayland with the data-control protocol (`ext-data-control-v1` or
//! `wlr-data-control-unstable-v1`, which wl-clipboard-rs speaks): every MIME
//! type of the clipboard read, and offered back from a thread of its own
//! until another program puts something on the clipboard.
//!
//! The protocol lets a program read and set the clipboard without a window
//! in front. KDE Plasma, Sway, Hyprland and the other wlroots compositors
//! have it; GNOME's Mutter doesn't, and there the paste keeps to text or an
//! image ([`super::Way::TextOrImage`]).
//!
//! wl-clipboard-rs offers the types of one offer from a map, so after a
//! put-back the clipboard holds the same types with the same bytes, but
//! lists them in an order of its own.

use std::io::Read;
use std::os::fd::AsRawFd;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use danywhere_core::selection_request::primary::{Owner, PrimaryRead};
use wl_clipboard_rs::{copy, paste};

use super::super::bounded::{one_item, Budget};
use super::super::linux_targets::{
    keep_target, marked_secret, Offer, KDE_PASSWORD_HINT, KDE_SECRET,
};
use super::super::ClipboardSnapshot;
use super::{holds, lost, new_offer, Marked, PrimaryFound};

/// How long a put-back waits for the compositor to show its offer.
const SHOWN_WAIT: Duration = Duration::from_secs(2);

/// Whether the compositor has the data-control protocol.
pub(super) fn data_control() -> bool {
    match types() {
        Ok(_) | Err(paste::Error::ClipboardEmpty) | Err(paste::Error::NoMimeType) => true,
        Err(e) => {
            log::info!("The Wayland compositor lets DanyWhere read only text and images ({e})");
            false
        }
    }
}

fn types() -> Result<Vec<String>, paste::Error> {
    paste::get_mime_types_ordered(paste::ClipboardType::Regular, paste::Seat::Unspecified)
}

/// Every MIME type of the clipboard within `budget`; an empty snapshot for
/// an empty clipboard, none past a limit or when the clipboard changed
/// during the read.
pub(super) fn capture(budget: &mut Budget) -> Option<ClipboardSnapshot> {
    let listed = match types() {
        Ok(listed) => listed,
        Err(paste::Error::ClipboardEmpty) | Err(paste::Error::NoSeats) => {
            return Some(ClipboardSnapshot::default())
        }
        Err(e) => {
            log::info!("Can't read the whole clipboard: {e}");
            return None;
        }
    };
    let mut wanted: Vec<&String> = Vec::new();
    for kind in &listed {
        if keep_target(kind) && !wanted.contains(&kind) {
            wanted.push(kind);
        }
    }
    let mut kept = Vec::new();
    for kind in &wanted {
        budget.left()?;
        let pipe = match paste::get_contents(
            paste::ClipboardType::Regular,
            paste::Seat::Unspecified,
            paste::MimeType::Specific(kind),
        ) {
            Ok((pipe, _)) => pipe,
            Err(e) => {
                log::info!("Could not read {kind} from the clipboard ({e})");
                continue;
            }
        };
        kept.push(((*kind).clone(), read_bounded(pipe, budget)?));
    }
    if types().ok()? != listed {
        log::info!("The clipboard changed while it was read");
        return None;
    }
    one_item(wanted.len(), kept)
}

/// The primary selection's text within `budget`, through the same
/// protocol: its version 2 or later of wlroots' data-control, or
/// `ext-data-control-v1`, carries the primary selection too. A compositor
/// without either, or without the primary selection, offers none a program
/// can read without a window in front of its own
/// ([`PrimaryRead::NotOffered`]). Wayland names no owner; see
/// [`primary_from`] for the order of the asks.
pub(in crate::clipboard_snapshot) fn primary(budget: &mut Budget, marked: Marked) -> PrimaryFound {
    primary_from(&mut Live { budget }, marked)
}

/// What the primary selection's reader asks the compositor, apart from it,
/// so that tests can play an owner that changes between two asks.
trait PrimarySource {
    /// The types the selection is offered as now.
    fn types(&mut self) -> Result<Vec<String>, paste::Error>;
    /// The selection as `kind`, whole; `Ok(None)` where its owner didn't
    /// hand it over within the read's budget.
    fn contents(&mut self, kind: Kind) -> Result<Option<Vec<u8>>, paste::Error>;
}

/// What [`PrimarySource::contents`] asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Its text.
    Text,
    /// The value of a password manager's mark.
    Hint,
}

/// The compositor's primary selection, read within `budget`.
struct Live<'a> {
    budget: &'a mut Budget,
}

impl PrimarySource for Live<'_> {
    fn types(&mut self) -> Result<Vec<String>, paste::Error> {
        paste::get_mime_types_ordered(paste::ClipboardType::Primary, paste::Seat::Unspecified)
    }

    fn contents(&mut self, kind: Kind) -> Result<Option<Vec<u8>>, paste::Error> {
        let mime = match kind {
            Kind::Text => paste::MimeType::Text,
            Kind::Hint => paste::MimeType::Specific(KDE_PASSWORD_HINT),
        };
        let (pipe, _) = paste::get_contents(
            paste::ClipboardType::Primary,
            paste::Seat::Unspecified,
            mime,
        )?;
        Ok(read_bounded(pipe, self.budget))
    }
}

/// The primary selection as `source` has it. The offered types come first:
/// where they carry a password manager's mark and `marked` refuses it, the
/// text isn't read ([`PrimaryRead::Secret`]). The types and the text come
/// over connections of their own, so the types are asked once more after
/// the text: where another owner took the selection in between, the text
/// may be the new owner's. Then a list with the mark is
/// [`PrimaryRead::Secret`], with either `marked`, and any other change
/// [`PrimaryRead::NoAnswer`].
fn primary_from(source: &mut impl PrimarySource, marked: Marked) -> PrimaryFound {
    let unmarked = PrimaryFound::unmarked;
    let listed = match source.types() {
        Ok(listed) => listed,
        Err(e) => return unmarked(primary_failed(e)),
    };
    let is_secret = marked_secret(&listed, || source.contents(Kind::Hint).ok().flatten());
    let secret = || PrimaryFound {
        read: PrimaryRead::Secret,
        marked: true,
    };
    if is_secret && marked == Marked::Refuse {
        log::info!("The primary selection carries a password manager's mark; not read");
        return secret();
    }
    let found = |read| PrimaryFound {
        read,
        marked: is_secret,
    };
    let bytes = match source.contents(Kind::Text) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => {
            log::info!("The primary selection's owner didn't hand it over in time");
            return found(PrimaryRead::NoAnswer);
        }
        Err(e) => return found(primary_failed(e)),
    };
    match source.types() {
        Ok(after) if after == listed => {}
        Ok(after) if after.iter().any(|kind| kind == KDE_PASSWORD_HINT) => {
            log::info!("The primary selection changed to one with a password manager's mark while it was read");
            return secret();
        }
        _ => {
            log::info!("The primary selection changed while it was read");
            return found(PrimaryRead::NoAnswer);
        }
    }
    found(PrimaryRead::Text {
        text: String::from_utf8(bytes)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()),
        owner: Owner::default(),
    })
}

/// Whether the compositor offers the primary selection to a program
/// without a window in front of its own: its types can be asked, also where
/// it is empty ([`primary_failed`]'s rule, where anything but
/// [`PrimaryRead::NotOffered`] and [`PrimaryRead::NoDisplay`] means yes).
pub(super) fn primary_offered() -> bool {
    offered_by(
        paste::get_mime_types_ordered(paste::ClipboardType::Primary, paste::Seat::Unspecified)
            .map(|_| ()),
    )
}

/// Whether an ask of the primary selection's types says the compositor
/// offers it through data-control: only an answer of its own, types or
/// an empty selection, says yes. Anything else (no socket, a connection
/// that failed or broke off, no seat, a missing protocol) says no, since
/// a yes takes a combination away from "End Without Inserting" for good.
fn offered_by(asked: Result<(), paste::Error>) -> bool {
    match asked {
        Ok(()) | Err(paste::Error::ClipboardEmpty | paste::Error::NoMimeType) => true,
        Err(e) => {
            log::info!("The Wayland compositor doesn't say it offers the primary selection ({e})");
            false
        }
    }
}

/// What a failed ask of the primary selection means.
fn primary_failed(error: paste::Error) -> PrimaryRead {
    match error {
        paste::Error::ClipboardEmpty | paste::Error::NoMimeType | paste::Error::NoSeats => {
            PrimaryRead::Empty
        }
        e @ (paste::Error::MissingProtocol { .. } | paste::Error::PrimarySelectionUnsupported) => {
            log::info!("The Wayland compositor offers no primary selection to read ({e})");
            PrimaryRead::NotOffered
        }
        e @ (paste::Error::SocketOpenError(_) | paste::Error::WaylandConnection(_)) => {
            log::info!("Can't read the primary selection: {e}");
            PrimaryRead::NoDisplay
        }
        e => {
            log::info!("Can't read the primary selection: {e}");
            PrimaryRead::NoAnswer
        }
    }
}

/// All of a pipe's data, within `budget`.
fn read_bounded(mut pipe: impl Read + AsRawFd, budget: &mut Budget) -> Option<Vec<u8>> {
    let fd = pipe.as_raw_fd();
    let mut data = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let left = budget.left()?;
        let mut poll = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = left.as_millis().clamp(1, i32::MAX as u128) as i32;
        // SAFETY: one pollfd that lives through the call.
        if unsafe { libc::poll(&mut poll, 1, ms) } <= 0 {
            continue;
        }
        match pipe.read(&mut chunk) {
            Ok(0) => return Some(data),
            Ok(n) => {
                if !budget.take(n) {
                    return None;
                }
                data.extend_from_slice(&chunk[..n]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

/// Offers `offers` on the clipboard from a thread of its own until another
/// program puts something there. Returns once the compositor shows them.
pub(super) fn serve(offers: Vec<Offer>) -> Result<(), String> {
    let kinds: Vec<String> = offers.iter().map(|o| o.target.clone()).collect();
    let sources = offers
        .into_iter()
        .map(|o| copy::MimeSource {
            source: copy::Source::Bytes(o.data.into_boxed_slice()),
            mime_type: copy::MimeType::Specific(o.target),
        })
        .collect::<Vec<_>>();
    let offer = new_offer();
    let (ready, prepared) = mpsc::channel();
    std::thread::Builder::new()
        .name("clipboard-offer".into())
        .spawn(move || {
            let mut options = copy::Options::new();
            options
                .foreground(true)
                .omit_additional_text_mime_types(true);
            match options.prepare_copy_multi(sources) {
                Ok(copy) => {
                    holds(offer);
                    let _ = ready.send(Ok(()));
                    if let Err(e) = copy.serve() {
                        log::info!("Stopped offering the clipboard ({e})");
                    }
                }
                Err(e) => {
                    let _ = ready.send(Err(format!("Could not offer the clipboard: {e}")));
                }
            }
            lost(offer);
        })
        .map_err(|e| format!("Could not start the clipboard's offer: {e}"))?;
    prepared
        .recv_timeout(SHOWN_WAIT)
        .map_err(|_| "The clipboard's offer didn't start in time".to_string())??;
    // The offer reaches the compositor once its thread dispatches; the
    // paste keys must not come before.
    let deadline = Instant::now() + SHOWN_WAIT;
    loop {
        if let Ok(listed) = types() {
            if kinds.iter().all(|kind| listed.contains(kind)) {
                return Ok(());
            }
        }
        if Instant::now() >= deadline {
            return Err("The compositor didn't show DanyWhere's offer in time".into());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Puts `text` on the primary selection with a password manager's mark
/// beside it ([`KDE_PASSWORD_HINT`]: [`KDE_SECRET`]), offered from a
/// thread of its own until another program takes the selection: a
/// password the person had selected, put back after a dictation, so that
/// it stays a password for whoever reads it. `wl-copy` offers one type
/// only. Returns once the compositor shows it.
pub(in crate::clipboard_snapshot) fn serve_marked_primary(text: &str) -> Result<(), String> {
    let sources = vec![
        copy::MimeSource {
            source: copy::Source::Bytes(text.as_bytes().into()),
            mime_type: copy::MimeType::Text,
        },
        copy::MimeSource {
            source: copy::Source::Bytes(KDE_SECRET.into()),
            mime_type: copy::MimeType::Specific(KDE_PASSWORD_HINT.to_string()),
        },
    ];
    let (ready, prepared) = mpsc::channel();
    std::thread::Builder::new()
        .name("primary-offer".into())
        .spawn(move || {
            let mut options = copy::Options::new();
            options
                .clipboard(copy::ClipboardType::Primary)
                .foreground(true);
            match options.prepare_copy_multi(sources) {
                Ok(copy) => {
                    let _ = ready.send(Ok(()));
                    if let Err(e) = copy.serve() {
                        log::info!("Stopped offering the primary selection ({e})");
                    }
                }
                Err(e) => {
                    let _ = ready.send(Err(format!("Could not offer the primary selection: {e}")));
                }
            }
        })
        .map_err(|e| format!("Could not start the primary selection's offer: {e}"))?;
    prepared
        .recv_timeout(SHOWN_WAIT)
        .map_err(|_| "The primary selection's offer didn't start in time".to_string())??;
    let deadline = Instant::now() + SHOWN_WAIT;
    loop {
        let listed =
            paste::get_mime_types_ordered(paste::ClipboardType::Primary, paste::Seat::Unspecified);
        if listed.is_ok_and(|listed| listed.iter().any(|kind| kind == KDE_PASSWORD_HINT)) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("The compositor didn't show the primary selection's offer in time".into());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Empties the clipboard.
pub(super) fn clear() -> Result<(), String> {
    copy::clear(copy::ClipboardType::Regular, copy::Seat::All)
        .map_err(|e| format!("Could not empty the clipboard: {e}"))
}

/// Whether the clipboard holds nothing.
pub(super) fn is_empty() -> Result<bool, String> {
    match types() {
        Ok(listed) => Ok(listed.is_empty()),
        Err(paste::Error::ClipboardEmpty) | Err(paste::Error::NoSeats) => Ok(true),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests;
