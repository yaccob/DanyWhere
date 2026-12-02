//! DanyWhere: reads the local model's file into the page cache while the
//! Sharplight helper loads it (sidecar note
//! `qa/2026-12-01_0914_sharplight-einbinden.md`, "Befund 2 mit 0.5").
//!
//! Sharplight maps the GGUF and touches it page by page. Once macOS has
//! dropped the file from the page cache (minutes after the last start), that
//! reads it at 0.45 to 0.7 GiB/s on an M1 Pro, and the helper took 10 to
//! 14 s to answer; with the file in the cache it answers after 1.0 to 1.2 s.
//! Read in large pieces, the same disk gives 4.3 GiB/s: about 1.5 s for the
//! 6.5 GiB model. So whatever starts a helper that loads the model (the
//! server, a preparation) reads the file alongside, and stops reading once
//! the helper is ready or has failed. It costs no memory the load wouldn't
//! take anyway: the helper keeps the same pages.
//!
//! That was Sharplight 0.5 on a Mac. Since Sharplight #932 the helper reads
//! the file in large pieces there itself, so DanyWhere reads ahead only where
//! Sharplight doesn't ([`wanted_on`]).

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// How much one read takes in.
pub const CHUNK: usize = 8 << 20;

/// Whether DanyWhere reads the model ahead on the operating system `os`
/// (`std::env::consts::OS`). Not on a Mac: since Sharplight #932 the helper
/// reads the mapped file in pieces of 8 MiB itself (3.2 to 3.4 GB/s on the
/// M1 Pro after macOS had dropped it), and a start after a pause waits on
/// Metal's pipelines, not on the file; reading alongside shortened
/// Sharplight's read by 0.7 s but not the start (sidecar note
/// `qa/2026-12-02_1715_auftrag-sharplight-neuerungen-nutzen.md`). Elsewhere
/// Sharplight has no such read, so DanyWhere still does it.
pub fn wanted_on(os: &str) -> bool {
    os != "macos"
}

/// [`wanted_on`] this computer's operating system.
pub fn wanted_here() -> bool {
    wanted_on(std::env::consts::OS)
}

/// Reads a file into the page cache.
pub trait ReadAhead: Send + Sync {
    /// Reads `file` until its end or until `stop` is set.
    fn read_ahead(&self, file: &Path, stop: &AtomicBool);
}

/// Reads the file with [`read_through`] and logs how it went.
pub struct FileReadAhead;

impl ReadAhead for FileReadAhead {
    fn read_ahead(&self, file: &Path, stop: &AtomicBool) {
        let started = std::time::Instant::now();
        match read_through(file, stop) {
            Ok(bytes) => log::info!(
                "Read {} MiB of the local model ahead of its load in {:.1} s{}",
                bytes >> 20,
                started.elapsed().as_secs_f64(),
                if stop.load(Ordering::SeqCst) {
                    ", stopped once the helper was ready"
                } else {
                    ""
                }
            ),
            Err(error) => log::warn!("Could not read the local model ahead: {error}"),
        }
    }
}

/// Reads `file` from its start in pieces of [`CHUNK`] until its end or until
/// `stop` is set, and gives the bytes read.
pub fn read_through(file: &Path, stop: &AtomicBool) -> io::Result<u64> {
    let mut file = std::fs::File::open(file)?;
    let mut buffer = vec![0u8; CHUNK];
    let mut total = 0u64;
    while !stop.load(Ordering::SeqCst) {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => total += read as u64,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(total)
}

/// A read running beside a helper's load: dropping it stops the read.
pub struct Reading {
    stop: Arc<AtomicBool>,
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Starts reading `file` with `reader` on a thread of its own.
pub fn begin(reader: Arc<dyn ReadAhead>, file: PathBuf) -> Reading {
    let stop = Arc::new(AtomicBool::new(false));
    let reading = stop.clone();
    let spawned = std::thread::Builder::new()
        .name("local-model-read-ahead".to_string())
        .spawn(move || reader.read_ahead(&file, &reading));
    if let Err(error) = spawned {
        log::warn!("Could not start reading the local model ahead: {error}");
    }
    Reading { stop }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    /// Notes every file it is asked to read, then waits until it is told to
    /// stop (at most two seconds) and notes that it was.
    #[derive(Clone, Default)]
    pub(crate) struct FakeReadAhead {
        pub(crate) files: Arc<Mutex<Vec<PathBuf>>>,
        pub(crate) stopped: Arc<AtomicBool>,
    }

    impl ReadAhead for FakeReadAhead {
        fn read_ahead(&self, file: &Path, stop: &AtomicBool) {
            self.files.lock().unwrap().push(file.to_path_buf());
            let waited = Instant::now();
            while !stop.load(Ordering::SeqCst) && waited.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(5));
            }
            self.stopped
                .store(stop.load(Ordering::SeqCst), Ordering::SeqCst);
        }
    }

    impl FakeReadAhead {
        /// Waits until the read has stopped (at most two seconds).
        pub(crate) fn until_stopped(&self) -> bool {
            let waited = Instant::now();
            while !self.stopped.load(Ordering::SeqCst) && waited.elapsed() < Duration::from_secs(2)
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            self.stopped.load(Ordering::SeqCst)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::FakeReadAhead;
    use super::*;
    use std::io::Write;

    fn file_of(len: usize) -> tempfile::NamedTempFile {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let piece = vec![7u8; 1 << 20];
        let mut left = len;
        while left > 0 {
            let now = left.min(piece.len());
            file.write_all(&piece[..now]).unwrap();
            left -= now;
        }
        file.flush().unwrap();
        file
    }

    #[test]
    fn on_a_mac_sharplight_reads_the_model_ahead_itself() {
        assert!(!wanted_on("macos"));
    }

    #[test]
    fn elsewhere_danywhere_still_reads_the_model_ahead() {
        assert!(wanted_on("windows"));
        assert!(wanted_on("linux"));
    }

    #[test]
    fn the_whole_file_is_read() {
        let len = 2 * CHUNK + 12_345;
        let file = file_of(len);
        let read = read_through(file.path(), &AtomicBool::new(false)).unwrap();
        assert_eq!(read, len as u64);
    }

    #[test]
    fn a_stopped_read_reads_no_more() {
        let file = file_of(CHUNK + 1);
        let read = read_through(file.path(), &AtomicBool::new(true)).unwrap();
        assert_eq!(read, 0);
    }

    #[test]
    fn a_missing_file_is_an_error() {
        let stop = AtomicBool::new(false);
        assert!(read_through(Path::new("/no/such/model.gguf"), &stop).is_err());
    }

    #[test]
    fn the_read_runs_until_its_reading_is_dropped() {
        let reader = FakeReadAhead::default();
        let reading = begin(Arc::new(reader.clone()), PathBuf::from("/m/a.gguf"));
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(
            *reader.files.lock().unwrap(),
            vec![PathBuf::from("/m/a.gguf")]
        );
        assert!(!reader.stopped.load(Ordering::SeqCst), "still reading");
        drop(reading);
        assert!(
            reader.until_stopped(),
            "dropping the reading stops the read"
        );
    }
}
