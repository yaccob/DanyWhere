//! Windows: every format of the clipboard, read within the limits and put
//! back as it was, by the rules of [`super::windows_formats`].
//!
//! Reading a format that a program only promised (delayed rendering) makes
//! Windows ask that program for it (`WM_RENDERFORMAT`) while
//! `GetClipboardData` waits; the read runs on a thread of its own
//! ([`super::bounded::read_within`]), so a program that takes long holds up
//! that thread only. The clipboard stays open on that thread until the
//! program answered; the thread then reads no further format.
//!
//! The calls and the pages of Microsoft's documentation they follow:
//! - `OpenClipboard`, `CloseClipboard`, `EmptyClipboard`
//!   (learn.microsoft.com/windows/win32/api/winuser/nf-winuser-openclipboard,
//!   …-closeclipboard, …-emptyclipboard), through `clipboard_probe`'s `Open`
//! - `EnumClipboardFormats` (…/nf-winuser-enumclipboardformats): "in the
//!   order that they were placed on the clipboard", each followed by the
//!   formats the system makes of it
//! - `GetClipboardSequenceNumber` (…/nf-winuser-getclipboardsequencenumber)
//! - `GetClipboardFormatNameW`, `RegisterClipboardFormatW`
//!   (…/nf-winuser-getclipboardformatnamew, …-registerclipboardformatw)
//! - `GetClipboardData` (…/nf-winuser-getclipboarddata): the handle stays
//!   the clipboard's; the data is copied at once and never freed here
//! - `SetClipboardData` (…/nf-winuser-setclipboarddata): memory from
//!   `GlobalAlloc` with `GMEM_MOVEABLE`; the system owns it once the call
//!   succeeded
//! - `GetEnhMetaFileBits`, `SetEnhMetaFileBits`, `DeleteEnhMetaFile`
//!   (learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-getenhmetafilebits,
//!   …-setenhmetafilebits, …-deleteenhmetafile)
//! - "Clipboard Formats" (learn.microsoft.com/windows/win32/dataxchg/clipboard-formats):
//!   the synthesized formats, and the formats that keep a text out of the
//!   clipboard history and the cloud clipboard

use windows::core::PCWSTR;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Gdi::{
    DeleteEnhMetaFile, GetEnhMetaFileBits, SetEnhMetaFileBits, HENHMETAFILE,
};
use windows::Win32::System::DataExchange::{
    EnumClipboardFormats, GetClipboardData, GetClipboardFormatNameW, GetClipboardSequenceNumber,
    RegisterClipboardFormatW, SetClipboardData,
};

use super::bounded::{one_item, read_within, Budget};
use super::windows_formats::{format_of, key_of, plan, How, Key, CF_ENHMETAFILE, FIRST_REGISTERED};
use super::{ClipboardSnapshot, LIMITS};
use crate::clipboard_probe::win::Open;

/// Everything on the clipboard within [`LIMITS`]; none past a limit, when
/// the clipboard can't be opened, or when it changed during the read.
pub fn capture_general() -> Option<ClipboardSnapshot> {
    read_within(LIMITS, read_all)
}

fn read_all(budget: &mut Budget) -> Option<ClipboardSnapshot> {
    // SAFETY: a plain Win32 call without arguments.
    let before = unsafe { GetClipboardSequenceNumber() };
    let open = Open::new()
        .map_err(|e| log::info!("Can't read the whole clipboard: {e}"))
        .ok()?;
    let mut formats = Vec::new();
    let mut format = 0;
    loop {
        // SAFETY: the clipboard is open (`open`).
        format = unsafe { EnumClipboardFormats(format) };
        if format == 0 {
            break;
        }
        formats.push(format);
    }
    let plan = plan(&formats);
    for (format, why) in &plan.left_out {
        log::debug!("Clipboard format {} isn't saved: {why:?}", name_of(*format));
    }
    let mut kept = Vec::new();
    for (format, how) in &plan.saved {
        budget.left()?;
        let data = match how {
            How::Memory => open.data(*format),
            How::EnhMetafile => enhanced_metafile(),
        };
        let Some(data) = data else {
            log::info!("Could not read clipboard format {}", name_of(*format));
            continue;
        };
        if !budget.take(data.len()) {
            return None;
        }
        let name = (*format >= FIRST_REGISTERED).then(|| name_of(*format));
        kept.push((key_of(*format, name.as_deref()), data));
    }
    drop(open);
    // SAFETY: as above.
    if unsafe { GetClipboardSequenceNumber() } != before {
        log::info!("The clipboard changed while it was read");
        return None;
    }
    // Every format counts as offered, those left out too: a clipboard of
    // formats DanyWhere can't save isn't an empty one.
    one_item(formats.len(), kept)
}

/// The enhanced metafile on the clipboard as its bytes. Call with the
/// clipboard open.
fn enhanced_metafile() -> Option<Vec<u8>> {
    // SAFETY: the caller has the clipboard open; the handle stays the
    // clipboard's and is only read.
    unsafe {
        let handle = GetClipboardData(CF_ENHMETAFILE).ok()?;
        let metafile = HENHMETAFILE(handle.0);
        let size = GetEnhMetaFileBits(metafile, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        let written = GetEnhMetaFileBits(metafile, Some(&mut data));
        (written == size).then_some(data)
    }
}

/// A format's registered name, or its number.
fn name_of(format: u32) -> String {
    if format < FIRST_REGISTERED {
        return format!("#{format}");
    }
    let mut name = [0u16; 256];
    // SAFETY: the buffer outlives the call, which writes into it at most
    // its length.
    let len = unsafe { GetClipboardFormatNameW(format, &mut name) };
    match usize::try_from(len) {
        Ok(len) if len > 0 => String::from_utf16_lossy(&name[..len.min(name.len())]),
        _ => format!("#{format}"),
    }
}

/// The number of the format a snapshot names.
fn number_of(key: &str) -> Option<u32> {
    match format_of(key) {
        Key::Number(number) => Some(number),
        Key::Registered(name) => {
            let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: a NUL-terminated UTF-16 string that outlives the call.
            let number = unsafe { RegisterClipboardFormatW(PCWSTR(wide.as_ptr())) };
            (number != 0).then_some(number)
        }
    }
}

/// Puts `snapshot` back, replacing what the clipboard holds; an empty one
/// leaves it empty. Puts back every format it can and names the first it
/// couldn't.
pub fn write_back_general(snapshot: &ClipboardSnapshot) -> Result<(), String> {
    let open = Open::new()?;
    open.empty()?;
    let mut first_error = None;
    for (key, data) in snapshot.items.iter().flatten() {
        let put = match number_of(key) {
            Some(CF_ENHMETAFILE) => put_enhanced_metafile(data),
            Some(format) => open.put(format, data),
            None => Err(format!("no clipboard format named {key}")),
        };
        if let Err(e) = put {
            log::warn!("Could not put clipboard format {key} back ({e})");
            first_error.get_or_insert(e);
        }
    }
    first_error.map_or(Ok(()), Err)
}

/// Puts an enhanced metafile's bytes on the open clipboard as a new one.
fn put_enhanced_metafile(data: &[u8]) -> Result<(), String> {
    // SAFETY: the caller has the clipboard open; the new metafile is the
    // clipboard's once SetClipboardData succeeded, else it is deleted again.
    unsafe {
        let metafile = SetEnhMetaFileBits(data);
        if metafile.is_invalid() {
            return Err("SetEnhMetaFileBits failed".into());
        }
        if let Err(e) = SetClipboardData(CF_ENHMETAFILE, Some(HANDLE(metafile.0))) {
            let _ = DeleteEnhMetaFile(Some(metafile));
            return Err(format!("SetClipboardData failed: {e}"));
        }
    }
    Ok(())
}

/// Puts a dictation on the clipboard. A `transient` one carries the
/// formats that keep it out of clipboard monitors, the clipboard history
/// (Win+V) and the cloud clipboard; one meant to stay is plain text.
pub fn write_dictation_general(text: &str, transient: bool) -> Result<(), String> {
    if transient {
        return crate::clipboard_probe::write_marked_text(
            text,
            &crate::clipboard_probe::windows_marks(),
        );
    }
    let open = Open::new()?;
    open.empty()?;
    open.put_text(text)
}

// On the system clipboard, so on a CI runner only (`CI` set), never on
// someone's own Windows, and one at a time with `clipboard_probe`'s tests.
#[cfg(test)]
mod tests {
    use super::super::windows_formats::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
    use super::*;
    use crate::clipboard_probe::windows_tests::{on_a_ci_runner, ONE_AT_A_TIME};
    use windows::Win32::Graphics::Gdi::{CloseEnhMetaFile, CreateEnhMetaFileW, Rectangle, HDC};

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    fn registered(name: &str) -> u32 {
        number_of(name).unwrap()
    }

    /// Puts `formats` on the clipboard as another program would.
    fn copy(formats: &[(u32, Vec<u8>)]) {
        let open = Open::new().unwrap();
        open.empty().unwrap();
        for (format, data) in formats {
            open.put(*format, data).unwrap();
        }
    }

    /// What the clipboard shows: every format in order, the system's
    /// own included, and the data of those a paste saves.
    type Board = (Vec<u32>, Vec<(u32, Option<Vec<u8>>)>);

    fn board() -> Board {
        let open = Open::new().unwrap();
        let mut formats = Vec::new();
        let mut format = 0;
        loop {
            format = unsafe { EnumClipboardFormats(format) };
            if format == 0 {
                break;
            }
            formats.push(format);
        }
        let data = plan(&formats)
            .saved
            .iter()
            .map(|(format, how)| {
                let data = match how {
                    How::Memory => open.data(*format),
                    How::EnhMetafile => enhanced_metafile(),
                };
                (*format, data)
            })
            .collect();
        (formats, data)
    }

    /// Saves the clipboard, puts a dictation there, puts the save back,
    /// and compares the clipboard before and after.
    fn round_trip(label: &str) -> ClipboardSnapshot {
        let before = board();
        let snapshot = capture_general().unwrap_or_else(|| panic!("{label}: nothing saved"));
        write_dictation_general("Hallo Welt", true).unwrap();
        assert_eq!(
            crate::clipboard_probe::marks_readable(),
            Some(crate::clipboard_probe::windows_marks()),
            "{label}: the dictation is kept out of the history"
        );
        write_back_general(&snapshot).unwrap();
        assert_eq!(board(), before, "{label}");
        snapshot
    }

    #[test]
    fn plain_text_comes_back_saved_once() {
        if !on_a_ci_runner() {
            return;
        }
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        copy(&[(CF_UNICODETEXT, utf16("vorher äöü"))]);
        let snapshot = round_trip("plain text");
        let keys: Vec<&str> = snapshot.items[0].iter().map(|(k, _)| k.as_str()).collect();
        // CF_TEXT and CF_OEMTEXT are the system's, made again from it.
        assert_eq!(keys.first(), Some(&"#13"), "{keys:?}");
        assert!(!keys.contains(&"#1") && !keys.contains(&"#7"), "{keys:?}");
    }

    #[test]
    fn formatted_text_files_and_several_formats_come_back() {
        if !on_a_ci_runner() {
            return;
        }
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let html = registered("HTML Format");
        let rtf = registered("Rich Text Format");
        copy(&[
            (html, b"Version:0.9\r\nStartHTML:0\r\n<b>fett</b>".to_vec()),
            (rtf, b"{\\rtf1 \\b fett}".to_vec()),
            (CF_UNICODETEXT, utf16("fett")),
        ]);
        round_trip("formatted text");

        // DROPFILES (20 bytes, wide names) with one file, as Explorer puts it.
        let mut drop = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0];
        drop.extend(utf16("C:\\Temp\\a.txt"));
        drop.extend([0, 0]);
        copy(&[
            (registered("Shell IDList Array"), vec![1, 0, 0, 0, 9, 9]),
            (CF_HDROP, drop),
            (
                registered("Preferred DropEffect"),
                1u32.to_le_bytes().to_vec(),
            ),
        ]);
        round_trip("files");

        copy(&[
            (registered("DanyWhere Test Cells"), vec![0, 1, 2, 0, 255]),
            (html, b"<table></table>".to_vec()),
            (CF_UNICODETEXT, utf16("1")),
            (CF_DIB, dib()),
        ]);
        round_trip("several formats");
    }

    /// A DIB of 2 by 2 pixels, 32 bits each.
    fn dib() -> Vec<u8> {
        let mut dib = Vec::new();
        for value in [40u32, 2, 2] {
            dib.extend(value.to_le_bytes());
        }
        dib.extend(1u16.to_le_bytes());
        dib.extend(32u16.to_le_bytes());
        dib.extend([0u8; 24]);
        dib.extend([
            0x10u8, 0x20, 0x30, 0, 0x40, 0x50, 0x60, 0, 1, 2, 3, 0, 4, 5, 6, 0,
        ]);
        dib
    }

    #[test]
    fn an_image_comes_back_as_its_dib() {
        if !on_a_ci_runner() {
            return;
        }
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        copy(&[(CF_DIB, dib())]);
        let snapshot = round_trip("an image");
        assert_eq!(snapshot.items[0][0].0, "#8");
    }

    #[test]
    fn a_metafile_comes_back() {
        if !on_a_ci_runner() {
            return;
        }
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let dc: HDC = CreateEnhMetaFileW(None, PCWSTR::null(), None, PCWSTR::null());
            let _ = Rectangle(dc, 0, 0, 10, 10);
            let metafile = CloseEnhMetaFile(dc);
            let open = Open::new().unwrap();
            open.empty().unwrap();
            SetClipboardData(CF_ENHMETAFILE, Some(HANDLE(metafile.0))).unwrap();
        }
        let snapshot = round_trip("a metafile");
        assert_eq!(snapshot.items[0][0].0, "#14");
    }

    #[test]
    fn a_marked_password_stays_marked() {
        if !on_a_ci_runner() {
            return;
        }
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        crate::clipboard_probe::write_marked_text(
            "geheim",
            &crate::clipboard_probe::windows_marks(),
        )
        .unwrap();
        round_trip("a marked password");
        assert_eq!(
            crate::clipboard_probe::marks_readable(),
            Some(crate::clipboard_probe::windows_marks())
        );
    }

    #[test]
    fn an_empty_clipboard_is_empty_again() {
        if !on_a_ci_runner() {
            return;
        }
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        copy(&[]);
        let snapshot = round_trip("an empty clipboard");
        assert!(snapshot.is_empty());
        assert_eq!(crate::clipboard_probe::is_empty(), Ok(true));
    }

    // A private format's handle means something to its program only; a
    // clipboard holding nothing else keeps the dictation after the paste.
    #[test]
    fn a_clipboard_of_formats_left_out_isn_t_taken_for_empty() {
        if !on_a_ci_runner() {
            return;
        }
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        copy(&[(
            super::super::windows_formats::CF_PRIVATEFIRST,
            vec![1, 2, 3],
        )]);
        assert_eq!(capture_general(), None);
    }

    #[test]
    fn a_dictation_meant_to_stay_is_plain() {
        if !on_a_ci_runner() {
            return;
        }
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        write_dictation_general("bleibt", false).unwrap();
        assert_eq!(crate::clipboard_probe::marks_readable(), Some(Vec::new()));
        assert_eq!(Open::new().unwrap().text().as_deref(), Some("bleibt"));
    }

    #[test]
    fn a_clipboard_past_the_bytes_limit_isn_t_saved() {
        if !on_a_ci_runner() {
            return;
        }
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        copy(&[(registered("DanyWhere Test Blob"), vec![7; 5000])]);
        let small = super::super::Limits {
            time: LIMITS.time,
            bytes: 4000,
        };
        assert_eq!(read_within(small, read_all), None);
    }
}
