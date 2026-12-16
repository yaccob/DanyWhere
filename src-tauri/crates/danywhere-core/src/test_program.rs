//! DanyWhere: for tests that write a program, such as a shell script that
//! stands in for a helper, and start it right after. In one place for the
//! tests of every crate (`test-support`), so none of it reaches the app.

use std::path::Path;
use std::process::Command;

/// Writes `text` to the new file `path` through a process of its own and
/// makes it executable.
///
/// Written by the test's own process, the file is open for writing in it for
/// a moment. A process that another test starts in that moment inherits the
/// open file and keeps it until it has become its own program, and as long
/// as anyone has a file open for writing, Linux starts it as no program
/// ("Text file busy", `ETXTBSY`). Tests run side by side, so a script
/// written with `std::fs::write` and started at once failed to start now and
/// then. A file this process never had open for writing can't be inherited
/// that way.
pub fn write(path: &Path, text: &str) {
    let written = Command::new("/bin/sh")
        .args(["-c", r#"printf '%s' "$1" > "$0" && chmod 755 "$0""#])
        .arg(path)
        .arg(text)
        .status()
        .expect("a shell writes the file");
    assert!(written.success(), "{} is written", path.display());
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn the_file_holds_the_text_as_it_is_and_runs() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("program");
        let text = "#!/bin/sh\necho '{\"event\":\"hello\"}' \"$1\" %s \\n `date`\n";
        super::write(&path, text);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }
}
