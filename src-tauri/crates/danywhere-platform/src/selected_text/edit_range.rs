//! DanyWhere: a simple edit field's selection as Windows gives it, without
//! the platform: its value cut to the range `EM_GETSEL` answered, and which
//! window classes are such fields (`uia`). No `cfg` here, so these tests
//! run on every system.

use danywhere_core::selection_request::automation::TextRead;

/// How a field's range counts a line break that its value holds as
/// "\r\n".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineBreaks {
    /// As the two units it is: Win32's edit field.
    AsTwo,
    /// As one: a rich edit field, which keeps a paragraph's end as one
    /// "\r" and gives its value with "\r\n".
    AsOne,
}

/// The line breaks of a window class's field (see [`is_edit_class`]).
pub fn line_breaks_of(class: &str) -> LineBreaks {
    if class.to_ascii_lowercase().starts_with("richedit") {
        LineBreaks::AsOne
    } else {
        LineBreaks::AsTwo
    }
}

/// `value` (UTF-16) cut to the range `EM_GETSEL` gave: its start in the
/// low word, its end in the high one, each counted as `breaks` says. A
/// value too long for a word isn't cut, since the range can't say where it
/// lies.
pub fn cut(value: &[u16], range: usize, breaks: LineBreaks) -> TextRead {
    if value.len() >= 0xFFFF {
        return TextRead::NoAnswer;
    }
    let start = in_value(value, range & 0xFFFF, breaks);
    let end = in_value(value, (range >> 16) & 0xFFFF, breaks);
    let (Some(start), Some(end)) = (start, end) else {
        return TextRead::NoAnswer;
    };
    match value.get(start.min(end)..end.max(start)) {
        Some([]) => TextRead::Empty,
        Some(part) => TextRead::Selected(String::from_utf16_lossy(part)),
        None => TextRead::NoAnswer,
    }
}

/// Where position `at` of the field lies in `value`; none past its end.
fn in_value(value: &[u16], at: usize, breaks: LineBreaks) -> Option<usize> {
    if breaks == LineBreaks::AsTwo {
        return (at <= value.len()).then_some(at);
    }
    // Each "\r\n" of the value is one position of the field.
    let mut index = 0;
    for _ in 0..at {
        let unit = *value.get(index)?;
        index += if unit == u16::from(b'\r') && value.get(index + 1) == Some(&u16::from(b'\n')) {
            2
        } else {
            1
        };
    }
    Some(index)
}

/// Whether a window class is an edit field's: Win32's, a rich edit's, or
/// Windows Forms' wrapped one.
pub fn is_edit_class(class: &str) -> bool {
    let class = class.to_ascii_lowercase();
    class == "edit" || class.starts_with("richedit") || class.starts_with("windowsforms10.edit")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn range(start: usize, end: usize) -> usize {
        start | (end << 16)
    }

    /// A range of Win32's edit field.
    fn two(start: usize, end: usize) -> (usize, LineBreaks) {
        (range(start, end), LineBreaks::AsTwo)
    }

    fn cut(value: &[u16], (range, breaks): (usize, LineBreaks)) -> TextRead {
        super::cut(value, range, breaks)
    }

    #[test]
    fn a_rich_edit_counts_a_line_break_as_one_and_its_value_has_two() {
        let value = wide("ab\r\ncd\r\nef");
        let rich = |start, end| (range(start, end), LineBreaks::AsOne);
        // In the field: a b \r c d \r e f.
        assert_eq!(cut(&value, rich(3, 5)), TextRead::Selected("cd".into()));
        assert_eq!(
            cut(&value, rich(1, 7)),
            TextRead::Selected("b\r\ncd\r\ne".into()),
            "two lines across"
        );
        assert_eq!(cut(&value, rich(6, 8)), TextRead::Selected("ef".into()));
        assert_eq!(cut(&value, rich(8, 9)), TextRead::NoAnswer, "past the end");
        // Win32's edit field counts both.
        assert_eq!(cut(&value, two(4, 6)), TextRead::Selected("cd".into()));
        // A lone "\n" or "\r" is one in both.
        let value = wide("ab\ncd");
        assert_eq!(cut(&value, rich(3, 5)), TextRead::Selected("cd".into()));
        assert_eq!(line_breaks_of("RICHEDIT50W"), LineBreaks::AsOne);
        assert_eq!(line_breaks_of("Edit"), LineBreaks::AsTwo);
    }

    #[test]
    fn the_value_is_cut_to_its_range_in_utf16_units() {
        let value = wide("Grüße 😀 und mehr");
        // "😀" is two units: positions 6 and 7.
        assert_eq!(cut(&value, two(6, 8)), TextRead::Selected("😀".into()));
        assert_eq!(cut(&value, two(0, 5)), TextRead::Selected("Grüße".into()));
        assert_eq!(
            cut(&value, two(8, 6)),
            TextRead::Selected("😀".into()),
            "backwards"
        );
    }

    #[test]
    fn a_caret_is_nothing_selected_and_a_range_past_the_value_no_answer() {
        let value = wide("abc");
        assert_eq!(cut(&value, two(2, 2)), TextRead::Empty);
        assert_eq!(cut(&value, two(1, 9)), TextRead::NoAnswer);
    }

    #[test]
    fn a_value_too_long_for_the_range_is_not_cut() {
        let value = vec![u16::from(b'a'); 0x1_0000];
        assert_eq!(cut(&value, two(0, 3)), TextRead::NoAnswer);
    }

    #[test]
    fn edit_classes() {
        for class in [
            "Edit",
            "RICHEDIT50W",
            "RichEdit20W",
            "WindowsForms10.EDIT.app.0.1",
        ] {
            assert!(is_edit_class(class), "{class}");
        }
        for class in ["Chrome_RenderWidgetHostHWND", "Scintilla", "ComboBox", ""] {
            assert!(!is_edit_class(class), "{class}");
        }
    }
}
