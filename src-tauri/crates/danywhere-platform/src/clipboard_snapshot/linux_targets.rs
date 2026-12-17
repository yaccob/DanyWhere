//! What a paste on Linux saves of the clipboard and offers back, without a
//! display, so that the rules are tested on every system.
//!
//! X11 calls what the clipboard's owner offers targets (atoms such as
//! `UTF8_STRING`, `text/html`, `image/png`), Wayland MIME types; both come
//! back as the snapshot's types. A few X11 targets aren't data but questions
//! about the selection ([`keep_target`]). On X11 each target's data also has
//! a type and a format (8, 16 or 32 bits); where those aren't the target and
//! 8, the snapshot's name of it carries them ([`key_of`]).

use super::{ClipboardSnapshot, TypedData};

/// KDE's mark on what clipboard managers are to skip: Klipper leaves an
/// entry whose `x-kde-passwordManagerHint` is `secret` out of its history.
/// KeePassXC puts it on a copied password; DanyWhere on a dictation that is
/// only on the clipboard to be inserted.
pub const KDE_PASSWORD_HINT: &str = "x-kde-passwordManagerHint";
/// The value of [`KDE_PASSWORD_HINT`] that keeps an entry out.
pub const KDE_SECRET: &[u8] = b"secret";

/// Whether a selection or clipboard offered as the types `listed` carries a
/// password manager's mark: [`KDE_PASSWORD_HINT`] among them with the value
/// [`KDE_SECRET`] (white space and NUL bytes around it aside), as Klipper
/// reads it, or with a value that couldn't be read. `value` reads the
/// mark's value and is called only where the mark's type is listed, so a
/// request for "Add to Text" reads no text that carries it.
pub fn marked_secret<S: AsRef<str>>(listed: &[S], value: impl FnOnce() -> Option<Vec<u8>>) -> bool {
    if !listed.iter().any(|kind| kind.as_ref() == KDE_PASSWORD_HINT) {
        return false;
    }
    match value() {
        None => true,
        Some(value) => {
            let around = |b: &u8| b.is_ascii_whitespace() || *b == 0;
            let start = value.iter().position(|b| !around(b)).unwrap_or(value.len());
            let end = value
                .iter()
                .rposition(|b| !around(b))
                .map_or(start, |i| i + 1);
            value[start..end] == *KDE_SECRET
        }
    }
}

/// Whether a target is data to save, rather than a question to the owner
/// about the selection (ICCCM, section 2.6.2: `TARGETS`, `MULTIPLE`,
/// `TIMESTAMP`, `DELETE`, `INSERT_SELECTION`, `INSERT_PROPERTY`, and the
/// clipboard manager's `SAVE_TARGETS`).
pub fn keep_target(target: &str) -> bool {
    !matches!(
        target,
        "TARGETS"
            | "MULTIPLE"
            | "TIMESTAMP"
            | "SAVE_TARGETS"
            | "DELETE"
            | "INSERT_SELECTION"
            | "INSERT_PROPERTY"
    )
}

/// Parts a key apart ([`key_of`]); no atom name a program uses holds it.
const SEPARATOR: char = '\u{1f}';

/// One target as an owner offers it: its data with the type and format it
/// is sent as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub target: String,
    pub kind: String,
    pub format: u8,
    pub data: Vec<u8>,
}

/// The snapshot's name of a target whose data came as `kind` in `format`:
/// the target alone where those are the target and 8 bits, as almost every
/// target's are; else the three, apart by a unit separator.
pub fn key_of(target: &str, kind: &str, format: u8) -> String {
    if kind == target && format == 8 {
        target.to_string()
    } else {
        format!("{target}{SEPARATOR}{kind}{SEPARATOR}{format}")
    }
}

/// A snapshot's type back as an offer.
pub fn offer_of((key, data): &TypedData) -> Offer {
    let mut parts = key.split(SEPARATOR);
    let target = parts.next().unwrap_or_default();
    let (kind, format) = match (parts.next(), parts.next().map(str::parse::<u8>)) {
        (Some(kind), Some(Ok(format))) if matches!(format, 8 | 16 | 32) => (kind, format),
        _ => (target, 8),
    };
    Offer {
        target: target.to_string(),
        kind: kind.to_string(),
        format,
        data: data.clone(),
    }
}

/// What a snapshot offers back, in its order.
pub fn offers_of(snapshot: &ClipboardSnapshot) -> Vec<Offer> {
    snapshot.items.iter().flatten().map(offer_of).collect()
}

/// What a dictation offers: its text as UTF-8 under the names programs ask
/// for, as Latin-1 `STRING` where it can be written so, and, where it is only
/// there to be inserted, KDE's mark that keeps it out of Klipper's history.
pub fn dictation_offers(text: &str, transient: bool) -> Vec<Offer> {
    let utf8 = |target: &str, kind: &str| Offer {
        target: target.into(),
        kind: kind.into(),
        format: 8,
        data: text.as_bytes().to_vec(),
    };
    let mut offers = vec![
        utf8("UTF8_STRING", "UTF8_STRING"),
        utf8("text/plain;charset=utf-8", "text/plain;charset=utf-8"),
        utf8("TEXT", "UTF8_STRING"),
    ];
    let latin1: Option<Vec<u8>> = text.chars().map(|c| u8::try_from(c).ok()).collect();
    if let Some(data) = latin1 {
        offers.push(Offer {
            target: "STRING".into(),
            kind: "STRING".into(),
            format: 8,
            data,
        });
    }
    if transient {
        offers.push(Offer {
            target: KDE_PASSWORD_HINT.into(),
            kind: KDE_PASSWORD_HINT.into(),
            format: 8,
            data: KDE_SECRET.to_vec(),
        });
    }
    offers
}

/// The way a paste reaches the clipboard on Linux.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// X11: DanyWhere owns the selection itself and serves every target.
    X11,
    /// Wayland with the data-control protocol (KDE, wlroots compositors):
    /// DanyWhere offers every MIME type itself.
    WaylandDataControl,
    /// Neither (GNOME on Wayland has no data-control protocol): text or an
    /// image through wl-copy or the clipboard plugin, as before.
    TextOrImage,
}

/// The way for a session: Wayland when it is one, by the compositor's
/// protocols; X11 where a display is set and no Wayland session.
pub fn way(wayland: bool, data_control: impl FnOnce() -> bool, x11_display: bool) -> Way {
    if wayland {
        if data_control() {
            Way::WaylandDataControl
        } else {
            Way::TextOrImage
        }
    } else if x11_display {
        Way::X11
    } else {
        Way::TextOrImage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Point 1 of the password's mark: only a listed mark is read, and its
    // value "secret", or a value that can't be read, marks the selection.
    #[test]
    fn a_password_managers_mark_is_found_by_its_type_and_value() {
        let asked = std::cell::Cell::new(0);
        let value = |v: Option<&[u8]>| {
            asked.set(asked.get() + 1);
            v.map(<[u8]>::to_vec)
        };
        let marked = ["TARGETS", "UTF8_STRING", KDE_PASSWORD_HINT];
        let plain = ["TARGETS", "UTF8_STRING", "text/plain"];
        assert!(marked_secret(&marked, || value(Some(b"secret"))));
        assert!(marked_secret(&marked, || value(Some(b"secret\n"))));
        assert!(marked_secret(&marked, || value(Some(b"secret\0"))));
        assert!(marked_secret(&marked, || value(None)));
        assert!(!marked_secret(&marked, || value(Some(b"public"))));
        assert!(!marked_secret(&marked, || value(Some(b""))));
        assert_eq!(asked.get(), 6);
        assert!(!marked_secret(&plain, || value(Some(b"secret"))));
        assert!(!marked_secret::<&str>(&[], || value(Some(b"secret"))));
        assert_eq!(
            asked.get(),
            6,
            "the value is read only where the mark is listed"
        );
    }

    fn offer(target: &str, kind: &str, format: u8, data: &[u8]) -> Offer {
        Offer {
            target: target.into(),
            kind: kind.into(),
            format,
            data: data.to_vec(),
        }
    }

    #[test]
    fn questions_to_the_owner_are_no_data() {
        for target in [
            "TARGETS",
            "MULTIPLE",
            "TIMESTAMP",
            "SAVE_TARGETS",
            "DELETE",
            "INSERT_SELECTION",
            "INSERT_PROPERTY",
        ] {
            assert!(!keep_target(target), "{target}");
        }
        for target in [
            "UTF8_STRING",
            "STRING",
            "TEXT",
            "text/plain;charset=utf-8",
            "text/html",
            "image/png",
            "text/uri-list",
            "x-special/gnome-copied-files",
            KDE_PASSWORD_HINT,
            "application/x-qt-image",
        ] {
            assert!(keep_target(target), "{target}");
        }
    }

    #[test]
    fn a_target_s_type_and_format_go_with_it_where_they_differ() {
        assert_eq!(key_of("image/png", "image/png", 8), "image/png");
        let text = key_of("TEXT", "UTF8_STRING", 8);
        assert_ne!(text, "TEXT");
        let atoms = key_of("x-app/atoms", "ATOM", 32);
        for (key, expected) in [
            (
                "image/png".to_string(),
                offer("image/png", "image/png", 8, b"png"),
            ),
            (text, offer("TEXT", "UTF8_STRING", 8, b"png")),
            (atoms, offer("x-app/atoms", "ATOM", 32, b"png")),
        ] {
            assert_eq!(
                offer_of(&(key.clone(), b"png".to_vec())),
                expected,
                "{key:?}"
            );
        }
    }

    #[test]
    fn a_snapshot_offers_its_types_back_in_order() {
        let snapshot = ClipboardSnapshot {
            items: vec![vec![
                ("text/html".into(), b"<b>fett</b>".to_vec()),
                (key_of("TEXT", "UTF8_STRING", 8), b"fett".to_vec()),
                (KDE_PASSWORD_HINT.into(), KDE_SECRET.to_vec()),
            ]],
        };
        assert_eq!(
            offers_of(&snapshot),
            vec![
                offer("text/html", "text/html", 8, b"<b>fett</b>"),
                offer("TEXT", "UTF8_STRING", 8, b"fett"),
                offer(KDE_PASSWORD_HINT, KDE_PASSWORD_HINT, 8, KDE_SECRET),
            ]
        );
    }

    #[test]
    fn a_dictation_for_inserting_carries_kde_s_mark_and_one_to_stay_does_not() {
        let marked = dictation_offers("Grüße", true);
        let plain = dictation_offers("Grüße", false);
        let hint = offer(KDE_PASSWORD_HINT, KDE_PASSWORD_HINT, 8, KDE_SECRET);
        assert!(marked.contains(&hint));
        assert!(!plain.contains(&hint));
        for offers in [&marked, &plain] {
            for target in ["UTF8_STRING", "text/plain;charset=utf-8"] {
                let found = offers.iter().find(|o| o.target == target).unwrap();
                assert_eq!(found.data, "Grüße".as_bytes(), "{target}");
            }
            let text = offers.iter().find(|o| o.target == "TEXT").unwrap();
            assert_eq!(
                (text.kind.as_str(), text.data.as_slice()),
                ("UTF8_STRING", "Grüße".as_bytes())
            );
            // Latin-1, as ICCCM defines STRING.
            let string = offers.iter().find(|o| o.target == "STRING").unwrap();
            assert_eq!(string.data, b"Gr\xfc\xdfe");
        }
    }

    #[test]
    fn a_dictation_latin_1_can_t_write_is_offered_as_utf_8_only() {
        let offers = dictation_offers("привет", false);
        assert!(offers.iter().all(|o| o.target != "STRING"));
        assert!(offers.iter().any(|o| o.target == "UTF8_STRING"));
    }

    #[test]
    fn the_way_follows_the_session() {
        assert_eq!(way(false, || unreachable!(), true), Way::X11);
        assert_eq!(way(true, || true, true), Way::WaylandDataControl);
        assert_eq!(way(true, || true, false), Way::WaylandDataControl);
        // GNOME: no data-control; XWayland's DISPLAY isn't the way either.
        assert_eq!(way(true, || false, true), Way::TextOrImage);
        assert_eq!(way(false, || unreachable!(), false), Way::TextOrImage);
    }
}
