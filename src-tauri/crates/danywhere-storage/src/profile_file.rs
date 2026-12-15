//! Reading a profile's file to import: its text, which the core's
//! `danywhere_core::profile_transfer` works on, refused when it is too big
//! for one.

use danywhere_core::profile_transfer::{io_error, TransferError, TransferErrorCode};

/// Export files are small; anything bigger is not one.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// The text of the profile file at `path`, refused when it is too big for
/// one.
pub fn read_file(path: &str) -> Result<String, TransferError> {
    let size = std::fs::metadata(path).map_err(io_error)?.len();
    if size > MAX_FILE_BYTES {
        return Err(TransferError::with_detail(
            TransferErrorCode::Malformed,
            format!("{size} bytes is too big for a profile file"),
        ));
    }
    std::fs::read_to_string(path).map_err(io_error)
}

#[cfg(test)]
mod read_file_tests {
    use super::*;

    fn file_of(bytes: &[u8]) -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("Work.yaml");
        std::fs::write(&path, bytes).expect("the file");
        (dir, path.to_string_lossy().into_owned())
    }

    #[test]
    fn a_profile_file_is_read_as_its_text() {
        let (_dir, path) = file_of("name: Büro\n".as_bytes());
        assert_eq!(read_file(&path), Ok("name: Büro\n".to_string()));
    }

    #[test]
    fn a_file_of_one_mebibyte_is_read_and_one_byte_more_is_refused() {
        let (_dir, path) = file_of(&vec![b'x'; 1024 * 1024]);
        assert_eq!(read_file(&path).map(|text| text.len()), Ok(1024 * 1024));

        let (_dir, path) = file_of(&vec![b'x'; 1024 * 1024 + 1]);
        assert_eq!(
            read_file(&path),
            Err(TransferError {
                code: TransferErrorCode::Malformed,
                detail: Some("1048577 bytes is too big for a profile file".to_string()),
            })
        );
    }

    #[test]
    fn a_missing_file_is_an_io_error() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("gone.yaml");
        let error = read_file(&path.to_string_lossy()).expect_err("no file");
        assert_eq!(error.code, TransferErrorCode::Io);
        assert!(error.detail.is_some());
    }

    #[test]
    fn a_file_that_is_no_text_is_an_io_error() {
        let (_dir, path) = file_of(&[0xff, 0xfe, 0x00]);
        assert_eq!(
            read_file(&path).map_err(|e| e.code),
            Err(TransferErrorCode::Io)
        );
    }
}
