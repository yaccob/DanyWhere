//! What the app remembers of a model file the helper refused: a damaged
//! file, or one laid out for another program. The note lies beside the
//! markers of the files the helper is prepared for and holds as long as
//! they do ([`Prepared`]): for this file, this helper and this system. While
//! it holds, nothing asks the helper for the file again, and the
//! transcription worker runs it
//! (`danywhere_core::recognition::Unavailable::FileRefused`).

use super::{marker_path, Prepared};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

/// The note of one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    /// What was refused, by which helper, on which system.
    pub of: Prepared,
    /// What the helper said.
    pub reason: String,
}

/// The note's file beside the marker of `key` in the helper's Sharplight
/// folder `home`.
pub fn refusal_path(home: &Path, key: &str) -> PathBuf {
    marker_path(home, key).with_extension("refused.json")
}

/// The note in `path`, while it is about `current`.
pub fn noted_refusal(path: &Path, current: &Prepared) -> Option<Refusal> {
    let text = std::fs::read_to_string(path).ok()?;
    let noted: Refusal = serde_json::from_str(&text).ok()?;
    (noted.of == *current).then_some(noted)
}

/// Notes `refusal` in `path`, replacing the note there as a whole.
pub fn write_refusal(path: &Path, refusal: &Refusal) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, serde_json::to_vec_pretty(refusal)?)?;
    std::fs::rename(&temp, path)
}

/// Whether the helper's error `message` says that no compute device loads
/// the model's file: it tries the GPU, then the CPU, and names each one's
/// problem (`LoadAsync` in `src-live-host/Program.cs`). Any other error is
/// the helper's own.
pub fn is_refusal(message: &str) -> bool {
    message.contains("no provider loads the model")
}

/// What a refusal says when it is the computer's state and not the file's:
/// too little memory now, a file another program holds. The same file may
/// load an hour later, so nothing is noted of it.
const PASSING: [&str; 6] = [
    "memory",
    "ioexception",
    "unauthorizedaccess",
    "filenotfound",
    "device lost",
    "devicelost",
];

/// Whether the refusal for `reason` is the file's and so worth a note.
pub fn lasts(reason: &str) -> bool {
    let reason = reason.to_lowercase();
    !PASSING.iter().any(|passing| reason.contains(passing))
}

#[cfg(test)]
mod tests {
    use super::super::FileStamp;
    use super::*;

    const REFUSED: &str = "System.InvalidOperationException: no provider loads the model (metal: \
         InvalidDataException: tensor 'a' has the unknown type 77; cpu: InvalidDataException: \
         tensor 'a' has the unknown type 77)";

    fn of(model_len: u64) -> Prepared {
        let stamp = |len| FileStamp {
            len,
            modified_ms: 1_796_600_000_000,
        };
        Prepared {
            helper: stamp(24_758_704),
            model: stamp(model_len),
            system: "26A123".to_string(),
        }
    }

    #[test]
    fn a_note_holds_for_this_file_this_helper_and_this_system() {
        let folder = tempfile::tempdir().unwrap();
        let path = refusal_path(folder.path(), "recognition-file-mine");
        assert_eq!(noted_refusal(&path, &of(1)), None);
        let refusal = Refusal {
            of: of(1),
            reason: REFUSED.to_string(),
        };
        write_refusal(&path, &refusal).unwrap();
        assert_eq!(noted_refusal(&path, &of(1)), Some(refusal));

        assert_eq!(noted_refusal(&path, &of(2)), None, "another file");
        let mut newer = of(1);
        newer.helper.len += 1;
        assert_eq!(noted_refusal(&path, &newer), None, "another helper");
        let mut system = of(1);
        system.system = "26B45".to_string();
        assert_eq!(noted_refusal(&path, &system), None, "another system");
    }

    #[test]
    fn the_note_lies_beside_the_marker_whatever_the_models_name() {
        let home = Path::new("/home");
        for key in ["recognition-nemotron-3.5-asr-streaming-0.6b", "mine"] {
            let (marker, note) = (marker_path(home, key), refusal_path(home, key));
            assert_eq!(marker.parent(), note.parent());
            assert_eq!(
                note.file_name().unwrap().to_str().unwrap(),
                format!("{key}.refused.json")
            );
            assert_ne!(marker, note);
        }
    }

    #[test]
    fn only_the_word_that_no_device_loads_the_file_is_a_refusal() {
        assert!(is_refusal(REFUSED));
        assert!(!is_refusal("no device"));
        assert!(!is_refusal(
            "System.DllNotFoundException: Unable to load a library"
        ));
    }

    #[test]
    fn what_passes_is_not_held_against_the_file() {
        // What the helper said of files that can't work (measured on
        // macrental-m6): one cut off, one with a damaged header, one with a
        // tensor type nobody knows, one whose numbers give nothing sensible,
        // and one laid out for another program.
        for lasting in [
            REFUSED,
            "InvalidDataException: Tensor 'a' extends beyond the end of the file (offset 1, size 2, file 3).",
            "InvalidDataException: String too long.",
            "UnsupportedWeightFormatException: Unsupported ggml tensor type id 77.",
            "InvalidLogitsException: The model returned logits without a finite selectable value",
            "NotSupportedException: The Canary prompt format '' is not supported",
        ] {
            assert!(lasts(lasting), "{lasting}");
        }
        for passing in [
            "no provider loads the model (metal: OutOfMemoryException: …; cpu: …)",
            "no provider loads the model (vulkan: DeviceException: not enough device memory; cpu: …)",
            "no provider loads the model (cpu: IOException: The process cannot access the file)",
        ] {
            assert!(!lasts(passing), "{passing}");
        }
    }
}
