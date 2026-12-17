//! The primary selection's reader against a scripted compositor: the types
//! and the text come over connections of their own, so another owner may
//! take the selection between them. Without a compositor, on any Linux.

use std::collections::VecDeque;

use wl_clipboard_rs::paste;

use super::{offered_by, primary_from, Kind, PrimarySource};
use crate::clipboard_snapshot::linux_targets::{KDE_PASSWORD_HINT, KDE_SECRET};
use crate::clipboard_snapshot::{Marked, PrimaryFound};
use danywhere_core::selection_request::primary::{Owner, PrimaryRead};

const TEXT: &str = "text/plain;charset=utf-8";

/// A compositor whose selection changes as the script says: each ask of
/// the types takes the next list, each ask of contents the next bytes.
struct Scripted {
    types: VecDeque<Vec<&'static str>>,
    contents: VecDeque<(Kind, &'static [u8])>,
    asked: Vec<Kind>,
}

impl Scripted {
    fn new(types: &[&[&'static str]], contents: &[(Kind, &'static [u8])]) -> Self {
        Self {
            types: types.iter().map(|list| list.to_vec()).collect(),
            contents: contents.iter().copied().collect(),
            asked: Vec::new(),
        }
    }
}

impl PrimarySource for Scripted {
    fn types(&mut self) -> Result<Vec<String>, paste::Error> {
        let list = self
            .types
            .pop_front()
            .expect("asked for the types once too often");
        Ok(list.into_iter().map(String::from).collect())
    }

    fn contents(&mut self, kind: Kind) -> Result<Option<Vec<u8>>, paste::Error> {
        self.asked.push(kind);
        let (scripted, bytes) = self.contents.pop_front().expect("asked once too often");
        assert_eq!(scripted, kind);
        Ok(Some(bytes.to_vec()))
    }
}

fn text(text: &str) -> PrimaryRead {
    PrimaryRead::Text {
        text: text.into(),
        owner: Owner::default(),
    }
}

fn secret() -> PrimaryFound {
    PrimaryFound {
        read: PrimaryRead::Secret,
        marked: true,
    }
}

#[test]
fn the_same_owner_before_and_after_gives_its_text() {
    for marked in [Marked::Refuse, Marked::Read] {
        let mut source = Scripted::new(&[&[TEXT], &[TEXT]], &[(Kind::Text, b"Notiz")]);
        assert_eq!(
            primary_from(&mut source, marked),
            PrimaryFound {
                read: text("Notiz"),
                marked: false
            }
        );
    }
}

// A password manager took the selection between the types and the text:
// what came may be its password, and nothing is taken.
#[test]
fn a_password_manager_that_took_it_while_it_was_read_gives_no_text() {
    for marked in [Marked::Refuse, Marked::Read] {
        let mut source = Scripted::new(
            &[&[TEXT], &[TEXT, KDE_PASSWORD_HINT]],
            &[(Kind::Text, b"hunter2")],
        );
        assert_eq!(primary_from(&mut source, marked), secret(), "{marked:?}");
    }
}

// Another owner without the mark took it in between: the text may be
// either's.
#[test]
fn another_owner_that_took_it_while_it_was_read_gives_no_answer() {
    for marked in [Marked::Refuse, Marked::Read] {
        let mut source = Scripted::new(&[&[TEXT], &["text/html", TEXT]], &[(Kind::Text, b"Notiz")]);
        assert_eq!(
            primary_from(&mut source, marked),
            PrimaryFound::unmarked(PrimaryRead::NoAnswer),
            "{marked:?}"
        );
    }
}

// A marked selection is read only for the paste's saving, and stays marked
// where its types are the same afterwards; a request never asks its text.
#[test]
fn a_marked_selection_is_read_only_to_be_put_back() {
    let mut source = Scripted::new(&[&[TEXT, KDE_PASSWORD_HINT]], &[(Kind::Hint, KDE_SECRET)]);
    assert_eq!(primary_from(&mut source, Marked::Refuse), secret());
    assert_eq!(source.asked, [Kind::Hint]);

    let mut source = Scripted::new(
        &[&[TEXT, KDE_PASSWORD_HINT], &[TEXT, KDE_PASSWORD_HINT]],
        &[(Kind::Hint, KDE_SECRET), (Kind::Text, b"hunter2")],
    );
    assert_eq!(
        primary_from(&mut source, Marked::Read),
        PrimaryFound {
            read: text("hunter2"),
            marked: true
        }
    );
}

#[test]
fn an_empty_selection_is_empty() {
    struct Empty;
    impl PrimarySource for Empty {
        fn types(&mut self) -> Result<Vec<String>, paste::Error> {
            Err(paste::Error::ClipboardEmpty)
        }
        fn contents(&mut self, _: Kind) -> Result<Option<Vec<u8>>, paste::Error> {
            panic!("nothing to read")
        }
    }
    assert_eq!(
        primary_from(&mut Empty, Marked::Refuse),
        PrimaryFound::unmarked(PrimaryRead::Empty)
    );
}

// Only the compositor's own answer through data-control says it offers
// the primary selection; a connection that fails or breaks off, a missing
// protocol or no seat says no, since only a yes takes a key away.
#[test]
fn only_an_answer_of_the_compositor_says_it_offers_the_primary_selection() {
    use std::io;
    let cases: Vec<(&str, Result<(), paste::Error>, bool)> = vec![
        ("types", Ok(()), true),
        ("empty", Err(paste::Error::ClipboardEmpty), true),
        ("no text type", Err(paste::Error::NoMimeType), true),
        (
            "no socket",
            Err(paste::Error::SocketOpenError(io::Error::other("gone"))),
            false,
        ),
        (
            "no data-control",
            Err(paste::Error::MissingProtocol {
                name: "zwlr_data_control_manager_v1",
                version: 2,
            }),
            false,
        ),
        (
            "no primary",
            Err(paste::Error::PrimarySelectionUnsupported),
            false,
        ),
        ("no seats", Err(paste::Error::NoSeats), false),
        ("seat not found", Err(paste::Error::SeatNotFound), false),
        (
            "no pipe",
            Err(paste::Error::PipeCreation(io::Error::other("full"))),
            false,
        ),
    ];
    for (case, asked, offered) in cases {
        assert_eq!(offered_by(asked), offered, "{case}");
    }
}
