//! X11: the clipboard selection read target by target, and DanyWhere as its
//! owner, serving what it puts there (ICCCM, sections 2.4 to 2.7); the
//! primary selection's text is read with the same link ([`primary`]).
//!
//! A read asks the owner for `TARGETS`, then for each target that is data
//! (`linux_targets::keep_target`) on a window of its own, and takes what a
//! large target sends in increments (INCR). Putting back makes a window that
//! owns the selection on a thread of its own and answers every request with
//! the saved data, as the same type and format, in increments where it is
//! larger than the X server takes in one request; the thread ends once
//! another program took the selection and every transfer it began is done.

use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask,
    PropMode, Property, SelectionNotifyEvent, SelectionRequestEvent, Timestamp, Window,
    WindowClass, SELECTION_NOTIFY_EVENT,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{CURRENT_TIME, NONE};

use super::super::bounded::{one_item, Budget};
use super::super::linux_targets::{keep_target, key_of, Offer};
use super::super::ClipboardSnapshot;
use super::{holding, holds, lost, new_offer};

pub(super) mod primary;

/// The window that owns the selection for DanyWhere's latest offer.
static OWNER_WINDOW: AtomicU32 = AtomicU32::new(0);

/// How long a put-back waits for its window to own the selection.
const OWNING_WAIT: Duration = Duration::from_secs(2);

/// The largest piece of an increment DanyWhere sends.
const PIECE: usize = 256 * 1024;

/// A connection with a window of its own and the atoms it needs.
struct Link {
    conn: RustConnection,
    window: Window,
    clipboard: Atom,
    /// The selection a read asks for: the clipboard, or PRIMARY
    /// ([`primary`]).
    selection: Atom,
    targets: Atom,
    timestamp: Atom,
    incr: Atom,
    /// The property on DanyWhere's window that an owner writes into.
    property: Atom,
}

fn failed(what: &str) -> impl Fn(&dyn std::fmt::Display) -> String + '_ {
    move |e| format!("{what}: {e}")
}

impl Link {
    fn open() -> Result<Self, String> {
        let (conn, screen) = RustConnection::connect(None)
            .map_err(|e| failed("Could not reach the X server")(&e))?;
        let root = conn
            .setup()
            .roots
            .get(screen)
            .ok_or("The X server has no such screen")?
            .root;
        let window = conn.generate_id().map_err(|e| failed("X11")(&e))?;
        conn.create_window(
            0,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )
        .map_err(|e| failed("X11")(&e))?;
        let mut link = Self {
            conn,
            window,
            clipboard: NONE,
            selection: NONE,
            targets: NONE,
            timestamp: NONE,
            incr: NONE,
            property: NONE,
        };
        link.clipboard = link.atom("CLIPBOARD")?;
        link.selection = link.clipboard;
        link.targets = link.atom("TARGETS")?;
        link.timestamp = link.atom("TIMESTAMP")?;
        link.incr = link.atom("INCR")?;
        link.property = link.atom("DANYWHERE_SELECTION")?;
        Ok(link)
    }

    fn atom(&self, name: &str) -> Result<Atom, String> {
        let reply = self
            .conn
            .intern_atom(false, name.as_bytes())
            .map_err(|e| failed("X11")(&e))?
            .reply()
            .map_err(|e| failed("X11")(&e))?;
        Ok(reply.atom)
    }

    fn atom_names(&self, atoms: &[Atom]) -> Result<Vec<String>, String> {
        let cookies = atoms
            .iter()
            .map(|&atom| self.conn.get_atom_name(atom))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| failed("X11")(&e))?;
        cookies
            .into_iter()
            .map(|cookie| {
                cookie
                    .reply()
                    .map(|reply| String::from_utf8_lossy(&reply.name).into_owned())
                    .map_err(|e| failed("X11")(&e))
            })
            .collect()
    }

    fn owner(&self) -> Result<Window, String> {
        Ok(self
            .conn
            .get_selection_owner(self.selection)
            .map_err(|e| failed("X11")(&e))?
            .reply()
            .map_err(|e| failed("X11")(&e))?
            .owner)
    }

    /// The next event, waiting until `deadline` at most.
    fn event_until(&self, deadline: Instant) -> Option<Event> {
        loop {
            match self.conn.poll_for_event() {
                Ok(Some(event)) => return Some(event),
                Ok(None) => {}
                Err(_) => return None,
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            let mut fd = libc::pollfd {
                fd: self.conn.stream().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let ms = left.as_millis().clamp(1, i32::MAX as u128) as i32;
            // SAFETY: one pollfd that lives through the call.
            unsafe { libc::poll(&mut fd, 1, ms) };
        }
    }

    /// The time of the X server, from a change to DanyWhere's own window
    /// (ICCCM, section 2.1: owning a selection takes a real timestamp).
    fn server_time(&self) -> Result<Timestamp, String> {
        self.conn
            .change_property8(
                PropMode::APPEND,
                self.window,
                self.property,
                AtomEnum::STRING,
                &[],
            )
            .map_err(|e| failed("X11")(&e))?;
        self.conn.flush().map_err(|e| failed("X11")(&e))?;
        let deadline = Instant::now() + OWNING_WAIT;
        while let Some(event) = self.event_until(deadline) {
            if let Event::PropertyNotify(e) = event {
                if e.window == self.window {
                    return Ok(e.time);
                }
            }
        }
        Err("The X server sent no time".into())
    }
}

/// What a conversion brought: the data with its type and format.
struct Received {
    kind: Atom,
    format: u8,
    data: Vec<u8>,
}

/// Why a read stops as a whole.
struct GiveUp;

/// The words `get_property` may give for `bytes` at most, one more than
/// fits, so that more than that shows in `bytes_after`.
fn words_for(bytes: usize) -> u32 {
    u32::try_from(bytes / 4 + 1).unwrap_or(u32::MAX)
}

impl Link {
    /// Asks the owner for `target`: its data, or none when the owner
    /// refuses it.
    fn convert(&self, target: Atom, budget: &mut Budget) -> Result<Option<Received>, GiveUp> {
        let deadline = Instant::now() + budget.left().ok_or(GiveUp)?;
        self.conn
            .convert_selection(
                self.window,
                self.selection,
                target,
                self.property,
                CURRENT_TIME,
            )
            .map_err(|_| GiveUp)?;
        self.conn.flush().map_err(|_| GiveUp)?;
        let notify = loop {
            match self.event_until(deadline).ok_or(GiveUp)? {
                Event::SelectionNotify(n)
                    if n.requestor == self.window
                        && n.selection == self.selection
                        && n.target == target =>
                {
                    break n
                }
                _ => {}
            }
        };
        if notify.property == NONE {
            return Ok(None);
        }
        let reply = self
            .conn
            .get_property(
                true,
                self.window,
                self.property,
                AtomEnum::ANY,
                0,
                words_for(budget.bytes_left()),
            )
            .map_err(|_| GiveUp)?
            .reply()
            .map_err(|_| GiveUp)?;
        if reply.type_ == self.incr {
            return self.receive_increments(budget, deadline).map(Some);
        }
        if reply.bytes_after > 0 || !budget.take(reply.value.len()) {
            return Err(GiveUp);
        }
        Ok(Some(Received {
            kind: reply.type_,
            format: reply.format,
            data: reply.value,
        }))
    }

    /// The pieces of an INCR transfer, each taken by deleting the property
    /// (ICCCM, section 2.7.2), until the empty one.
    fn receive_increments(
        &self,
        budget: &mut Budget,
        deadline: Instant,
    ) -> Result<Received, GiveUp> {
        let mut received = Received {
            kind: NONE,
            format: 8,
            data: Vec::new(),
        };
        loop {
            match self.event_until(deadline).ok_or(GiveUp)? {
                Event::PropertyNotify(e)
                    if e.window == self.window
                        && e.atom == self.property
                        && e.state == Property::NEW_VALUE => {}
                _ => continue,
            }
            budget.left().ok_or(GiveUp)?;
            let reply = self
                .conn
                .get_property(
                    true,
                    self.window,
                    self.property,
                    AtomEnum::ANY,
                    0,
                    words_for(budget.bytes_left()),
                )
                .map_err(|_| GiveUp)?
                .reply()
                .map_err(|_| GiveUp)?;
            if reply.bytes_after > 0 || !budget.take(reply.value.len()) {
                return Err(GiveUp);
            }
            if reply.value.is_empty() {
                return Ok(received);
            }
            received.kind = reply.type_;
            received.format = reply.format;
            received.data.extend_from_slice(&reply.value);
        }
    }
}

/// Every target the selection's owner offers, within `budget`. An empty
/// snapshot when nobody owns the selection; none when a limit is passed,
/// the X server can't be reached, or another program took the selection
/// during the read.
pub(super) fn capture(budget: &mut Budget) -> Option<ClipboardSnapshot> {
    let link = Link::open()
        .map_err(|e| log::info!("Can't read the whole clipboard: {e}"))
        .ok()?;
    let owner = link.owner().ok()?;
    if owner == NONE {
        return Some(ClipboardSnapshot::default());
    }
    let listed = link.convert(link.targets, budget).ok()??;
    if listed.format != 32 {
        log::info!("The clipboard's owner lists its targets in no form DanyWhere reads");
        return None;
    }
    let atoms: Vec<Atom> = listed
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|word| u32::from_ne_bytes(*word))
        .collect();
    let names = link.atom_names(&atoms).ok()?;
    let mut wanted: Vec<(Atom, String)> = Vec::new();
    for (atom, name) in atoms.into_iter().zip(names) {
        if keep_target(&name) && !wanted.iter().any(|(a, _)| *a == atom) {
            wanted.push((atom, name));
        }
    }
    let mut kept = Vec::new();
    for (atom, name) in &wanted {
        match link.convert(*atom, budget) {
            Ok(Some(received)) => {
                let kind = link.atom_names(&[received.kind]).ok()?.pop()?;
                kept.push((key_of(name, &kind, received.format), received.data));
            }
            Ok(None) => log::info!("The clipboard's owner refused to send {name}"),
            Err(GiveUp) => return None,
        }
    }
    if link.owner().ok()? != owner {
        log::info!("The clipboard changed while it was read");
        return None;
    }
    one_item(wanted.len(), kept)
}

/// Makes DanyWhere the selection's owner with `offers`, on a thread of its
/// own that serves them until another program owns the selection. Returns
/// once it owns it.
pub(super) fn serve(offers: Vec<Offer>) -> Result<(), String> {
    let (ready, owned) = mpsc::channel();
    std::thread::Builder::new()
        .name("clipboard-owner".into())
        .spawn(move || own(offers, ready))
        .map_err(|e| failed("Could not start the clipboard's owner")(&e))?;
    owned
        .recv_timeout(OWNING_WAIT + Duration::from_millis(500))
        .map_err(|_| "The clipboard's owner didn't start in time".to_string())?
}

/// An offer with its atoms.
struct Served {
    target: Atom,
    kind: Atom,
    format: u8,
    data: Vec<u8>,
}

/// A transfer in increments under way: what is still to go to whom.
struct Transfer {
    requestor: Window,
    property: Atom,
    offer: usize,
    sent: usize,
    done: bool,
}

fn own(offers: Vec<Offer>, ready: mpsc::Sender<Result<(), String>>) {
    let link = match Link::open() {
        Ok(link) => link,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let served: Result<Vec<Served>, String> = offers
        .into_iter()
        .map(|offer| {
            Ok(Served {
                target: link.atom(&offer.target)?,
                kind: link.atom(&offer.kind)?,
                format: offer.format,
                data: offer.data,
            })
        })
        .collect();
    let (served, time) = match served.and_then(|s| Ok((s, link.server_time()?))) {
        Ok(found) => found,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let offer = new_offer();
    let owning = link
        .conn
        .set_selection_owner(link.window, link.clipboard, time)
        .map_err(|e| failed("X11")(&e))
        .and_then(|_| link.owner());
    if owning != Ok(link.window) {
        let _ = ready.send(Err("Could not own the clipboard".into()));
        return;
    }
    OWNER_WINDOW.store(link.window, Ordering::SeqCst);
    holds(offer);
    let _ = ready.send(Ok(()));

    let piece = PIECE
        .min(link.conn.maximum_request_bytes().saturating_sub(64))
        .max(4)
        / 4
        * 4;
    let mut owned = true;
    let mut transfers: Vec<Transfer> = Vec::new();
    while owned || !transfers.is_empty() {
        let Ok(event) = link.conn.wait_for_event() else {
            break;
        };
        match event {
            Event::SelectionRequest(req) if owned => {
                answer(&link, &served, time, piece, &req, &mut transfers);
            }
            Event::SelectionClear(e) if e.selection == link.clipboard => {
                owned = false;
                lost(offer);
            }
            Event::PropertyNotify(e) if e.state == Property::DELETE => {
                if let Some(at) = transfers
                    .iter()
                    .position(|t| t.requestor == e.window && t.property == e.atom)
                {
                    send_piece(&link, &served, piece, &mut transfers[at]);
                    if transfers[at].done {
                        let t = transfers.remove(at);
                        let _ = link.conn.change_window_attributes(
                            t.requestor,
                            &ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
                        );
                    }
                }
            }
            _ => {}
        }
        let _ = link.conn.flush();
    }
    lost(offer);
}

/// Answers a request for the selection (ICCCM, section 2.2).
fn answer(
    link: &Link,
    served: &[Served],
    time: Timestamp,
    piece: usize,
    req: &SelectionRequestEvent,
    transfers: &mut Vec<Transfer>,
) {
    // A requestor of before ICCCM names no property: use the target.
    let property = if req.property == NONE {
        req.target
    } else {
        req.property
    };
    let given = if req.target == link.targets {
        let mut atoms = vec![link.targets, link.timestamp];
        atoms.extend(served.iter().map(|s| s.target));
        link.conn
            .change_property32(
                PropMode::REPLACE,
                req.requestor,
                property,
                AtomEnum::ATOM,
                &atoms,
            )
            .is_ok()
    } else if req.target == link.timestamp {
        link.conn
            .change_property32(
                PropMode::REPLACE,
                req.requestor,
                property,
                AtomEnum::INTEGER,
                &[time],
            )
            .is_ok()
    } else if let Some(at) = served.iter().position(|s| s.target == req.target) {
        let offer = &served[at];
        if offer.data.len() <= piece {
            put(link, req.requestor, property, offer, &offer.data)
        } else {
            // ICCCM, section 2.7.2: INCR with a lower bound of the size,
            // then a piece each time the requestor deletes the property.
            let started = link
                .conn
                .change_window_attributes(
                    req.requestor,
                    &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
                )
                .is_ok()
                && link
                    .conn
                    .change_property32(
                        PropMode::REPLACE,
                        req.requestor,
                        property,
                        link.incr,
                        &[u32::try_from(offer.data.len()).unwrap_or(u32::MAX)],
                    )
                    .is_ok();
            if started {
                transfers.retain(|t| !(t.requestor == req.requestor && t.property == property));
                transfers.push(Transfer {
                    requestor: req.requestor,
                    property,
                    offer: at,
                    sent: 0,
                    done: false,
                });
            }
            started
        }
    } else {
        false
    };
    let notify = SelectionNotifyEvent {
        response_type: SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: req.time,
        requestor: req.requestor,
        selection: req.selection,
        target: req.target,
        property: if given { property } else { NONE },
    };
    let _ = link
        .conn
        .send_event(false, req.requestor, EventMask::NO_EVENT, notify);
}

/// Writes `data` of `offer` into the requestor's property.
fn put(link: &Link, requestor: Window, property: Atom, offer: &Served, data: &[u8]) -> bool {
    let unit = usize::from(offer.format / 8).max(1);
    let Ok(units) = u32::try_from(data.len() / unit) else {
        return false;
    };
    link.conn
        .change_property(
            PropMode::REPLACE,
            requestor,
            property,
            offer.kind,
            offer.format,
            units,
            data,
        )
        .is_ok()
}

/// The next piece of a transfer in increments, or its empty end.
fn send_piece(link: &Link, served: &[Served], piece: usize, transfer: &mut Transfer) {
    let offer = &served[transfer.offer];
    let end = (transfer.sent + piece).min(offer.data.len());
    let data = &offer.data[transfer.sent..end];
    put(link, transfer.requestor, transfer.property, offer, data);
    transfer.done = data.is_empty();
    transfer.sent = end;
}

/// Empties the clipboard: nobody owns the selection afterwards.
pub(super) fn clear() -> Result<(), String> {
    let link = Link::open()?;
    link.conn
        .set_selection_owner(NONE, link.clipboard, CURRENT_TIME)
        .map_err(|e| failed("X11")(&e))?;
    // The owner's reply makes sure the X server did it.
    if link.owner()? != NONE {
        return Err("Another program owns the clipboard".into());
    }
    Ok(())
}

/// Whether nobody owns the selection.
pub(super) fn is_empty() -> Result<bool, String> {
    Ok(Link::open()?.owner()? == NONE)
}

/// The number of DanyWhere's offer while its window owns the selection,
/// else 0. Asks the X server, so that a program that took the selection a
/// moment ago counts before its message reached DanyWhere's owner.
pub(super) fn holding_offer() -> u64 {
    let offer = holding();
    if offer == 0 {
        return 0;
    }
    let ours = OWNER_WINDOW.load(Ordering::SeqCst);
    match Link::open().and_then(|link| link.owner()) {
        Ok(owner) if owner == ours => offer,
        _ => 0,
    }
}
