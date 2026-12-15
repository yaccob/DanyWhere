//! Which of the Windows clipboard's formats a paste saves, and how, as
//! numbers only, so that the rules are tested on every system.
//!
//! Microsoft, "Clipboard Formats", section "Synthesized Clipboard Formats":
//! the system converts CF_TEXT, CF_OEMTEXT and CF_UNICODETEXT into each other,
//! CF_BITMAP, CF_DIB and CF_DIBV5 into each other (and CF_DIB or CF_DIBV5
//! into CF_PALETTE), CF_ENHMETAFILE and CF_METAFILEPICT into each other, and
//! "first enumerates the format that is on the clipboard, followed by the
//! formats to which it can be converted". Of each group the first format
//! enumerated is therefore the one a program put there; the others are made
//! from it and are not saved twice: put back, the system makes them again.
//!
//! Most formats are memory (`HGLOBAL`) and are saved as their bytes. A few
//! are handles that belong to the program or to GDI:
//! - a bitmap (CF_BITMAP, an `HBITMAP`) is saved as the DIB the system makes
//!   of it, CF_DIB, from which it makes the bitmap again;
//! - a metafile is saved as an enhanced metafile's bytes
//!   (`GetEnhMetaFileBits`) and put back as a new one
//!   (`SetEnhMetaFileBits`); the system makes CF_METAFILEPICT of it;
//! - left out, and named in the log: a palette (CF_PALETTE, a GDI object the
//!   system makes from a DIB), the owner's display formats (CF_OWNERDISPLAY
//!   and CF_DSP*, which only the owner's window can draw), private formats
//!   (CF_PRIVATEFIRST to CF_PRIVATELAST, whose handles mean something to
//!   their program only) and GDI objects (CF_GDIOBJFIRST to CF_GDIOBJLAST).

pub const CF_TEXT: u32 = 1;
pub const CF_BITMAP: u32 = 2;
pub const CF_METAFILEPICT: u32 = 3;
pub const CF_OEMTEXT: u32 = 7;
pub const CF_DIB: u32 = 8;
pub const CF_PALETTE: u32 = 9;
pub const CF_UNICODETEXT: u32 = 13;
pub const CF_ENHMETAFILE: u32 = 14;
pub const CF_HDROP: u32 = 15;
pub const CF_LOCALE: u32 = 16;
pub const CF_DIBV5: u32 = 17;
pub const CF_OWNERDISPLAY: u32 = 0x0080;
pub const CF_DSPTEXT: u32 = 0x0081;
pub const CF_DSPENHMETAFILE: u32 = 0x008E;
pub const CF_PRIVATEFIRST: u32 = 0x0200;
pub const CF_PRIVATELAST: u32 = 0x02FF;
pub const CF_GDIOBJFIRST: u32 = 0x0300;
pub const CF_GDIOBJLAST: u32 = 0x03FF;
/// Registered formats (`RegisterClipboardFormat`) have numbers from here on.
pub const FIRST_REGISTERED: u32 = 0xC000;

/// How a saved format's data is read and put back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Global memory: its bytes.
    Memory,
    /// An enhanced metafile: `GetEnhMetaFileBits`, `SetEnhMetaFileBits`.
    EnhMetafile,
}

/// Why a format isn't saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftOut {
    /// The system made it from the format named, which is saved.
    Made(u32),
    /// A palette, a GDI object the system makes from a DIB.
    Palette,
    /// Only the owner's window draws it.
    OwnerDisplay,
    /// A private format, whose handle means something to its program only.
    Private,
    /// A GDI object of its program.
    GdiObject,
    /// A bitmap or metafile without the memory format the system would
    /// make of it.
    NoMemoryForm,
}

/// What a read of the clipboard saves of its formats.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// The formats to save, in the order they were enumerated.
    pub saved: Vec<(u32, How)>,
    /// The formats left out, each with why.
    pub left_out: Vec<(u32, LeftOut)>,
}

/// What to save of `formats`, as `EnumClipboardFormats` listed them.
pub fn plan(formats: &[u32]) -> Plan {
    let mut plan = Plan::default();
    // The format saved for each group of formats the system converts, once
    // its first member came.
    let mut text = None;
    let mut bitmap = None;
    let mut metafile = None;
    let has = |format| formats.contains(&format);
    for &format in formats {
        let left_out = match format {
            CF_TEXT | CF_OEMTEXT | CF_UNICODETEXT => match text {
                Some(saved) => Some(LeftOut::Made(saved)),
                None => {
                    text = Some(format);
                    plan.saved.push((format, How::Memory));
                    None
                }
            },
            CF_BITMAP | CF_DIB | CF_DIBV5 => match bitmap {
                Some(saved) if saved == format => None,
                Some(saved) => Some(LeftOut::Made(saved)),
                None => {
                    // A bitmap handle becomes the DIB the system makes of it.
                    let saved = if format == CF_BITMAP { CF_DIB } else { format };
                    if has(saved) {
                        bitmap = Some(saved);
                        plan.saved.push((saved, How::Memory));
                        (saved != format).then_some(LeftOut::Made(saved))
                    } else {
                        Some(LeftOut::NoMemoryForm)
                    }
                }
            },
            CF_METAFILEPICT | CF_ENHMETAFILE => match metafile {
                Some(saved) if saved == format => None,
                Some(saved) => Some(LeftOut::Made(saved)),
                None => {
                    if has(CF_ENHMETAFILE) {
                        metafile = Some(CF_ENHMETAFILE);
                        plan.saved.push((CF_ENHMETAFILE, How::EnhMetafile));
                        (format != CF_ENHMETAFILE).then_some(LeftOut::Made(CF_ENHMETAFILE))
                    } else {
                        Some(LeftOut::NoMemoryForm)
                    }
                }
            },
            CF_PALETTE => Some(LeftOut::Palette),
            CF_OWNERDISPLAY..=CF_DSPENHMETAFILE => Some(LeftOut::OwnerDisplay),
            CF_PRIVATEFIRST..=CF_PRIVATELAST => Some(LeftOut::Private),
            CF_GDIOBJFIRST..=CF_GDIOBJLAST => Some(LeftOut::GdiObject),
            _ => {
                plan.saved.push((format, How::Memory));
                None
            }
        };
        if let Some(why) = left_out {
            plan.left_out.push((format, why));
        }
    }
    plan
}

/// A format as the snapshot names it: a registered one by its name (its
/// number differs from session to session), any other by its number
/// (`#13`).
pub fn key_of(format: u32, registered_name: Option<&str>) -> String {
    match registered_name {
        Some(name) if format >= FIRST_REGISTERED && !name.is_empty() => name.to_string(),
        _ => format!("#{format}"),
    }
}

/// A snapshot's name of a format, back as what to put on the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key<'a> {
    Number(u32),
    Registered(&'a str),
}

/// The format a snapshot's name stands for ([`key_of`]).
pub fn format_of(key: &str) -> Key<'_> {
    match key.strip_prefix('#').map(str::parse::<u32>) {
        Some(Ok(number)) => Key::Number(number),
        _ => Key::Registered(key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HTML: u32 = 0xC0A1;
    const RTF: u32 = 0xC0A2;
    const EXCLUDE: u32 = 0xC0B1;
    const HISTORY: u32 = 0xC0B2;
    const CLOUD: u32 = 0xC0B3;
    const SHELL_IDLIST: u32 = 0xC0C1;
    const PREFERRED_DROP_EFFECT: u32 = 0xC0C2;

    fn memory(formats: &[u32]) -> Vec<(u32, How)> {
        formats.iter().map(|&f| (f, How::Memory)).collect()
    }

    #[test]
    fn plain_text_is_saved_once_with_its_locale() {
        // Notepad: CF_UNICODETEXT; the system adds CF_LOCALE, CF_TEXT and
        // CF_OEMTEXT.
        let plan = plan(&[CF_UNICODETEXT, CF_LOCALE, CF_TEXT, CF_OEMTEXT]);
        assert_eq!(plan.saved, memory(&[CF_UNICODETEXT, CF_LOCALE]));
        assert_eq!(
            plan.left_out,
            vec![
                (CF_TEXT, LeftOut::Made(CF_UNICODETEXT)),
                (CF_OEMTEXT, LeftOut::Made(CF_UNICODETEXT)),
            ]
        );
    }

    #[test]
    fn a_program_s_ansi_text_is_the_one_saved() {
        let plan = plan(&[CF_TEXT, CF_LOCALE, CF_UNICODETEXT, CF_OEMTEXT]);
        assert_eq!(plan.saved, memory(&[CF_TEXT, CF_LOCALE]));
        assert_eq!(plan.left_out.len(), 2);
    }

    #[test]
    fn formatted_text_keeps_every_format_of_its_own_in_order() {
        // Word: HTML Format, Rich Text Format, then text.
        let plan = plan(&[HTML, RTF, CF_UNICODETEXT, CF_TEXT, CF_LOCALE, CF_OEMTEXT]);
        assert_eq!(
            plan.saved,
            memory(&[HTML, RTF, CF_UNICODETEXT, CF_LOCALE])
        );
    }

    #[test]
    fn a_bitmap_is_saved_as_the_dib_the_system_makes_of_it() {
        // A screenshot: CF_BITMAP; the system adds CF_DIB, CF_DIBV5 and
        // a palette.
        let plan = plan(&[CF_BITMAP, CF_DIB, CF_DIBV5, CF_PALETTE]);
        assert_eq!(plan.saved, memory(&[CF_DIB]));
        assert_eq!(
            plan.left_out,
            vec![
                (CF_BITMAP, LeftOut::Made(CF_DIB)),
                (CF_DIBV5, LeftOut::Made(CF_DIB)),
                (CF_PALETTE, LeftOut::Palette),
            ]
        );
    }

    #[test]
    fn a_dibv5_put_there_is_saved_itself() {
        let plan = plan(&[CF_DIBV5, CF_BITMAP, CF_DIB]);
        assert_eq!(plan.saved, memory(&[CF_DIBV5]));
        assert_eq!(
            plan.left_out,
            vec![
                (CF_BITMAP, LeftOut::Made(CF_DIBV5)),
                (CF_DIB, LeftOut::Made(CF_DIBV5)),
            ]
        );
    }

    #[test]
    fn a_bitmap_without_a_dib_is_left_out() {
        let plan = plan(&[CF_BITMAP]);
        assert_eq!(plan.saved, Vec::new());
        assert_eq!(plan.left_out, vec![(CF_BITMAP, LeftOut::NoMemoryForm)]);
    }

    #[test]
    fn a_metafile_is_saved_as_an_enhanced_one_once() {
        for formats in [
            [CF_ENHMETAFILE, CF_METAFILEPICT],
            [CF_METAFILEPICT, CF_ENHMETAFILE],
        ] {
            let plan = plan(&formats);
            assert_eq!(
                plan.saved,
                vec![(CF_ENHMETAFILE, How::EnhMetafile)],
                "{formats:?}"
            );
            assert_eq!(plan.left_out.len(), 1, "{formats:?}");
        }
    }

    #[test]
    fn files_keep_every_format_explorer_puts_there() {
        let formats = [SHELL_IDLIST, CF_HDROP, PREFERRED_DROP_EFFECT];
        assert_eq!(plan(&formats).saved, memory(&formats));
        assert_eq!(plan(&formats).left_out, Vec::new());
    }

    // A password manager's formats keep the password out of Win+V and the
    // cloud clipboard; put back with it, they keep it out again.
    #[test]
    fn a_password_s_marks_are_saved_with_it() {
        let formats = [CF_UNICODETEXT, EXCLUDE, HISTORY, CLOUD, CF_LOCALE, CF_TEXT];
        assert_eq!(
            plan(&formats).saved,
            memory(&[CF_UNICODETEXT, EXCLUDE, HISTORY, CLOUD, CF_LOCALE])
        );
    }

    #[test]
    fn an_empty_clipboard_saves_nothing() {
        assert_eq!(plan(&[]), Plan::default());
    }

    #[test]
    fn handles_of_another_program_are_left_out_and_named() {
        let plan = plan(&[
            CF_OWNERDISPLAY,
            CF_DSPTEXT,
            CF_DSPENHMETAFILE,
            CF_PRIVATEFIRST,
            CF_PRIVATELAST,
            CF_GDIOBJFIRST,
            CF_GDIOBJLAST,
            CF_PALETTE,
            CF_UNICODETEXT,
        ]);
        assert_eq!(plan.saved, memory(&[CF_UNICODETEXT]));
        assert_eq!(
            plan.left_out,
            vec![
                (CF_OWNERDISPLAY, LeftOut::OwnerDisplay),
                (CF_DSPTEXT, LeftOut::OwnerDisplay),
                (CF_DSPENHMETAFILE, LeftOut::OwnerDisplay),
                (CF_PRIVATEFIRST, LeftOut::Private),
                (CF_PRIVATELAST, LeftOut::Private),
                (CF_GDIOBJFIRST, LeftOut::GdiObject),
                (CF_GDIOBJLAST, LeftOut::GdiObject),
                (CF_PALETTE, LeftOut::Palette),
            ]
        );
    }

    #[test]
    fn several_formats_at_once_keep_their_order() {
        // Excel: its own formats, HTML, RTF, text and a metafile and bitmap.
        let biff = 0xC0D1;
        let plan = plan(&[
            biff,
            HTML,
            RTF,
            CF_UNICODETEXT,
            CF_ENHMETAFILE,
            CF_METAFILEPICT,
            CF_DIB,
            CF_BITMAP,
            CF_TEXT,
            CF_LOCALE,
        ]);
        assert_eq!(
            plan.saved,
            vec![
                (biff, How::Memory),
                (HTML, How::Memory),
                (RTF, How::Memory),
                (CF_UNICODETEXT, How::Memory),
                (CF_ENHMETAFILE, How::EnhMetafile),
                (CF_DIB, How::Memory),
                (CF_LOCALE, How::Memory),
            ]
        );
    }

    #[test]
    fn a_format_is_named_by_its_name_or_number_and_back() {
        assert_eq!(key_of(CF_UNICODETEXT, None), "#13");
        assert_eq!(key_of(HTML, Some("HTML Format")), "HTML Format");
        // A registered number without a name stays a number.
        assert_eq!(key_of(HTML, None), format!("#{HTML}"));
        assert_eq!(format_of("#13"), Key::Number(13));
        assert_eq!(format_of("HTML Format"), Key::Registered("HTML Format"));
        // A registered name that starts with # but isn't a number.
        assert_eq!(format_of("#nope"), Key::Registered("#nope"));
    }
}
