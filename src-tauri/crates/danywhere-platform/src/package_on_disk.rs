//! DanyWhere: the package this program came from as it lies on disk now,
//! for the core's `updates::replaced` (the port `PackageOnDisk`): whether
//! Homebrew, apt or dnf put another version there while it runs, and
//! whether that one is whole.
//!
//! - An app bundle (macOS): the version its `Contents/Info.plist` names
//!   (`CFBundleShortVersionString`) where the program it names
//!   (`CFBundleExecutable`) is in `Contents/MacOS`. Tauri writes the plist
//!   as XML; one in the binary form can't be read here and counts as not
//!   whole, so nothing restarts.
//! - A program (the deb or rpm on Linux): what `<program> --version` says,
//!   asked again only where the file changed (another file in its place:
//!   dpkg and rpm rename the new one over the old), within
//!   [`VERSION_WITHIN`].
//!
//! Beside the version, the state of the package's files (`OnDisk::Whole`'s
//! `files`): each file's place, size, time and inode under the bundle, or
//! the program and the folders handed in (the helpers' on Linux), so a
//! package still being written (the Finder copying a bundle for minutes,
//! dpkg unpacking) reads as changing until it is done. No part is required
//! to be there: a version that leaves a helper out (as 0.10.0 left
//! transcribe.cpp out) is whole all the same.
//!
//! Nothing is written, and nothing but `--version` is started.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use danywhere_core::updates::replaced::{OnDisk, PackageOnDisk};
use danywhere_core::updates::version::Version;

/// How long `--version` may take before the package counts as not whole.
pub const VERSION_WITHIN: Duration = Duration::from_secs(5);

/// The largest Info.plist read; DanyWhere's has a few kilobytes.
const PLIST_AT_MOST: u64 = 1024 * 1024;

/// The most entries looked at for the state of the files; DanyWhere's
/// bundle has a few hundred. Past it the rest isn't looked at.
const FILES_AT_MOST: usize = 50_000;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    Bundle(PathBuf),
    Program(PathBuf),
}

/// What tells one file from another in the same place.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Identity {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    inode: u64,
}

fn identity(path: &Path) -> Option<Identity> {
    std::fs::metadata(path)
        .ok()
        .map(|metadata| identity_of(&metadata))
}

fn identity_of(metadata: &std::fs::Metadata) -> Identity {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt as _;
    Identity {
        len: metadata.len(),
        modified: metadata.modified().ok(),
        #[cfg(unix)]
        inode: metadata.ino(),
    }
}

/// The package on disk.
pub struct DiskPackage {
    place: Place,
    /// Where its files lie, beside the place itself: their state counts.
    folders: Vec<PathBuf>,
    version_within: Duration,
    /// The program's identity and the version its `--version` named.
    known: Mutex<Option<(Identity, String)>>,
}

impl DiskPackage {
    /// The app bundle `bundle` (`…/DanyWhere.app`), every file in it.
    pub fn bundle(bundle: PathBuf) -> Self {
        Self::new(Place::Bundle(bundle.clone()), vec![bundle])
    }

    /// The program `program` of a package (`/usr/bin/danywhere`), with the
    /// `folders` its other files lie in (`/usr/lib/DanyWhere/…`).
    pub fn program(program: PathBuf, folders: Vec<PathBuf>) -> Self {
        let mut all = vec![program.clone()];
        all.extend(folders);
        Self::new(Place::Program(program), all)
    }

    fn new(place: Place, folders: Vec<PathBuf>) -> Self {
        Self {
            place,
            folders,
            version_within: VERSION_WITHIN,
            known: Mutex::new(None),
        }
    }

    /// The same, with another limit for `--version` (tests).
    pub fn with_version_within(mut self, within: Duration) -> Self {
        self.version_within = within;
        self
    }

    fn version_now(&self) -> Option<String> {
        match &self.place {
            Place::Bundle(bundle) => version_of_bundle(bundle),
            Place::Program(program) => self.program_version(program),
        }
    }

    fn program_version(&self, program: &Path) -> Option<String> {
        let identity = identity(program)?;
        if let Some((known, version)) = &*self.known.lock().unwrap_or_else(PoisonError::into_inner)
        {
            if *known == identity {
                return Some(version.clone());
            }
        }
        let version = version_of_program(program, self.version_within)?;
        // Kept only where the file didn't change while it answered.
        if self::identity(program).as_ref() == Some(&identity) {
            *self.known.lock().unwrap_or_else(PoisonError::into_inner) =
                Some((identity, version.clone()));
        }
        Some(version)
    }
}

impl PackageOnDisk for DiskPackage {
    fn look(&self) -> OnDisk {
        match self.version_now() {
            Some(version) => OnDisk::Whole {
                version,
                files: files_state(&self.folders),
            },
            None => OnDisk::NotWhole,
        }
    }

    fn version(&self) -> Option<String> {
        self.version_now()
    }
}

/// What tells one state of the files under `roots` from another: each
/// entry's place, kind, size, time and inode, links not followed. A root
/// that is missing counts as such.
fn files_state(roots: &[PathBuf]) -> u64 {
    let mut hasher = DefaultHasher::new();
    let mut left = FILES_AT_MOST;
    for root in roots {
        root.hash(&mut hasher);
        let mut stack = vec![root.clone()];
        while let Some(path) = stack.pop() {
            if left == 0 {
                break;
            }
            left -= 1;
            path.hash(&mut hasher);
            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                "missing".hash(&mut hasher);
                continue;
            };
            identity_of(&metadata).hash(&mut hasher);
            metadata.is_dir().hash(&mut hasher);
            if metadata.is_dir() {
                let Ok(entries) = std::fs::read_dir(&path) else {
                    "unreadable".hash(&mut hasher);
                    continue;
                };
                let mut children: Vec<PathBuf> = entries
                    .filter_map(|entry| entry.ok().map(|e| e.path()))
                    .collect();
                // The order of a folder's entries isn't the file system's
                // promise; their names are.
                children.sort();
                children.reverse();
                stack.extend(children);
            }
        }
    }
    hasher.finish()
}

/// A file with something in it, or a folder.
fn there(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_dir() || metadata.len() > 0)
}

/// The version of the bundle `bundle`, where its Info.plist names one and
/// the program it names is there.
fn version_of_bundle(bundle: &Path) -> Option<String> {
    let contents = bundle.join("Contents");
    let plist = contents.join("Info.plist");
    if std::fs::metadata(&plist).ok()?.len() > PLIST_AT_MOST {
        return None;
    }
    let text = std::fs::read_to_string(&plist).ok()?;
    let version = plist_string(&text, "CFBundleShortVersionString")?;
    Version::parse(&version)?;
    let program = plist_string(&text, "CFBundleExecutable")?;
    if program.is_empty() || program.contains('/') {
        return None;
    }
    there(&contents.join("MacOS").join(program)).then_some(version)
}

/// The `<string>` right after `<key>key</key>` in an XML property list.
fn plist_string(text: &str, key: &str) -> Option<String> {
    let after_key = text.split_once(&format!("<key>{key}</key>"))?.1;
    let rest = after_key.trim_start();
    let value = rest.strip_prefix("<string>")?;
    let (value, _) = value.split_once("</string>")?;
    Some(
        value
            .trim()
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    )
}

/// The version `<program> --version` names (`danywhere 0.11.0 (commit …)`),
/// within `within`; a program that hangs is ended.
fn version_of_program(program: &Path, within: Duration) -> Option<String> {
    let mut child = Command::new(program)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < within => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                log::warn!(
                    "Package: {} --version gave no answer within {} s",
                    program.display(),
                    within.as_secs_f32()
                );
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }
    let mut said = String::new();
    child
        .stdout
        .take()?
        .take(4096)
        .read_to_string(&mut said)
        .ok()?;
    version_in(&said)
}

/// The first word of `said` that is a version.
fn version_in(said: &str) -> Option<String> {
    said.split_whitespace()
        .find(|word| Version::parse(word).is_some())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests;
