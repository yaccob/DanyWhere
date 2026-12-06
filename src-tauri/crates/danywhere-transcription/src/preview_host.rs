//! DanyWhere: the live preview's helper process (a trial, 2026-12-06:
//! `danywhere_core::live_preview`). `danywhere-live-host` holds a streaming
//! speech model with Sharplight; this module speaks its protocol, which the
//! head of `src-live-host/Program.cs` describes:
//!
//! - to its standard input, binary frames: one byte tag, the payload's
//!   length as a little-endian `i32`, the payload. `B` begins a stream (the
//!   language as UTF-8), `A` carries audio (little-endian `f32` samples,
//!   16 kHz mono), `X` drops the stream;
//! - from its standard output, one JSON object per line: `ready`, `begun`,
//!   `update` (confirmed or tentative text of a stream), `end`,
//!   `cancelled`, `error`.

use danywhere_core::live_preview::PreviewUpdate;

/// Begins a stream; the payload is its language.
pub const TAG_BEGIN: u8 = b'B';
/// Audio of the running stream.
pub const TAG_AUDIO: u8 = b'A';
/// Drops the running stream without confirming the rest. A preview never
/// needs the rest: the inserted text is the dictation's model's.
pub const TAG_CANCEL: u8 = b'X';

/// One frame for the helper's standard input.
pub fn encode_frame(tag: u8, payload: &[u8]) -> Vec<u8> {
    let _ = (tag, payload);
    Vec::new()
}

/// `pcm` as an audio frame's payload.
pub fn audio_payload(pcm: &[f32]) -> Vec<u8> {
    let _ = pcm;
    Vec::new()
}

/// One line of the helper's standard output, as far as the app reads it.
#[derive(Debug, Clone, PartialEq)]
pub enum HostEvent {
    /// The model is loaded and warm.
    Ready {
        sharplight: String,
        load_ms: f64,
        prepare_ms: f64,
        footprint_mb: f64,
    },
    /// Text of the stream numbered `stream` (the helper counts its streams
    /// from 1).
    Update { stream: u64, update: PreviewUpdate },
    /// The helper or one of its streams failed.
    Error {
        stream: Option<u64>,
        message: String,
    },
    /// An event the app has no use for (`begun`, `end`, `cancelled`, or
    /// one a later helper adds).
    Other,
}

/// Reads one line of the helper's standard output; `None` for a line that
/// is no event (no JSON object with an `event`, or an update without its
/// values).
pub fn parse_event(line: &str) -> Option<HostEvent> {
    let _ = line;
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_its_tag_its_length_and_its_payload() {
        assert_eq!(
            encode_frame(TAG_BEGIN, b"de"),
            vec![b'B', 2, 0, 0, 0, b'd', b'e']
        );
        assert_eq!(encode_frame(TAG_CANCEL, &[]), vec![b'X', 0, 0, 0, 0]);
        // The length is little-endian: 0x0102 bytes.
        let frame = encode_frame(TAG_AUDIO, &[7; 258]);
        assert_eq!(frame[..5], [b'A', 2, 1, 0, 0]);
        assert_eq!(frame.len(), 5 + 258);
        assert!(frame[5..].iter().all(|byte| *byte == 7));
    }

    #[test]
    fn audio_goes_out_as_little_endian_floats() {
        assert_eq!(
            audio_payload(&[1.0, -0.5]),
            vec![0x00, 0x00, 0x80, 0x3f, 0x00, 0x00, 0x00, 0xbf]
        );
        assert_eq!(audio_payload(&[0.25; 512]).len(), 512 * 4);
        assert!(audio_payload(&[]).is_empty());
    }

    #[test]
    fn a_ready_line_tells_what_the_helper_loaded() {
        let line = r#"{"event":"ready","t_ms":1834.2,"sharplight":"0.6.0-local.g87dc95981+87dc9598","model":"/m/nemotron.gguf","device":"Apple M1 Pro","recognizer":"FrameSpeechRecognizer","load_ms":812.5,"prepare_ms":1021,"update_ms":320,"footprint_mb":1180.5}"#;
        // The numbers are whole or halves, which a float holds exactly.
        assert_eq!(
            parse_event(line),
            Some(HostEvent::Ready {
                sharplight: "0.6.0-local.g87dc95981+87dc9598".to_string(),
                load_ms: 812.5,
                prepare_ms: 1021.0,
                footprint_mb: 1180.5,
            })
        );
    }

    #[test]
    fn an_update_is_confirmed_or_tentative_text_of_its_stream() {
        let partial = r#"{"event":"update","t_ms":2504.1,"stream":3,"kind":"partial","text":" prüfen wir","end_s":1.92,"received_s":2.24}"#;
        assert_eq!(
            parse_event(partial),
            Some(HostEvent::Update {
                stream: 3,
                update: PreviewUpdate::Partial(" prüfen wir".to_string()),
            })
        );
        let confirmed = r#"{"event":"update","t_ms":2824.6,"stream":3,"kind":"final","text":"Heute","end_s":0.96,"received_s":2.56}"#;
        assert_eq!(
            parse_event(confirmed),
            Some(HostEvent::Update {
                stream: 3,
                update: PreviewUpdate::Final("Heute".to_string()),
            })
        );
    }

    #[test]
    fn an_error_names_its_stream_when_it_has_one() {
        assert_eq!(
            parse_event(r#"{"event":"error","t_ms":1.0,"stream":2,"message":"ArgumentException: no language"}"#),
            Some(HostEvent::Error {
                stream: Some(2),
                message: "ArgumentException: no language".to_string(),
            })
        );
        assert_eq!(
            parse_event(r#"{"event":"error","t_ms":1.0,"message":"provider metal is not available"}"#),
            Some(HostEvent::Error {
                stream: None,
                message: "provider metal is not available".to_string(),
            })
        );
    }

    #[test]
    fn other_events_are_read_and_passed_over() {
        for line in [
            r#"{"event":"begun","t_ms":1.0,"stream":1}"#,
            r#"{"event":"end","t_ms":9.0,"stream":1,"updates":12,"ms":8000.5,"footprint_mb":1200}"#,
            r#"{"event":"cancelled","t_ms":9.0,"stream":1,"updates":4,"ms":3000,"footprint_mb":1200}"#,
            r#"{"event":"something-new","t_ms":9.0}"#,
        ] {
            assert_eq!(parse_event(line), Some(HostEvent::Other), "{line}");
        }
    }

    #[test]
    fn a_line_that_is_no_event_is_not_read() {
        for line in [
            "",
            "Unhandled exception. System.InvalidOperationException",
            r#"{"event":"update","stream":1,"kind":"partial","te"#,
            r#"{"t_ms":1.0}"#,
            r#"["event","ready"]"#,
            // An update without its text, its stream or a known kind.
            r#"{"event":"update","stream":1,"kind":"partial"}"#,
            r#"{"event":"update","kind":"partial","text":"Heute"}"#,
            r#"{"event":"update","stream":1,"kind":"guess","text":"Heute"}"#,
        ] {
            assert_eq!(parse_event(line), None, "{line:?}");
        }
    }
}
