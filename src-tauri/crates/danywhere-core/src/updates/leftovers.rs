//! DanyWhere: what an update installed on Windows leaves in the system's
//! temporary folder, and which of it the new version removes.
//!
//! tauri-plugin-updater writes the downloaded installer into a folder of its
//! own in the temporary folder (`make_temp_dir`: `<app>-<version>-updater-`
//! and six random letters or digits, kept with `keep()`), the NSIS setup as
//! `<app>-<version>-installer.exe` and the MSI as
//! `<app>-<version>-installer.msi`, or, from a zip, the file the zip held
//! (`<app>_<version>_…-setup.exe`, `<app>_<version>_….msi`). It starts the
//! installer and ends the process at once (`std::process::exit`), so nobody
//! removes the folder: every update leaves one, some 20 MB each. On macOS
//! and Linux its temporary folders go when the install returns, so nothing
//! matches there.
//!
//! The rule (`removable`): a folder goes only where its name is exactly
//! such a folder's, of a version no newer than the one running (that
//! update is done; a newer one's installer may still be at work or failed,
//! and its folder stays), and it holds nothing but such installer files,
//! no folder and no link. Nothing else in the temporary folder is touched,
//! and the folder's files are removed by name, then the empty folder.
//! An installer that still runs when the new version starts holds its file
//! open on Windows, so the app tries again after the pauses `AGAIN_AFTER`.

use std::time::Duration;

/// One thing inside a folder of the updater's: its name, and whether it is
/// a plain file (not a folder and not a link).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderEntry {
    pub name: String,
    pub is_file: bool,
}

impl FolderEntry {
    pub fn file(name: &str) -> Self {
        Self {
            name: name.to_string(),
            is_file: true,
        }
    }

    pub fn other(name: &str) -> Self {
        Self {
            name: name.to_string(),
            is_file: false,
        }
    }
}

/// The system's temporary folder as the rule sees it.
pub trait TempFolder {
    /// The names of the folders directly inside it (no links).
    fn folders(&self) -> Vec<String>;
    /// What `folder` holds, or `None` where it can't be read.
    fn entries(&self, folder: &str) -> Option<Vec<FolderEntry>>;
    /// Removes the files `files` inside `folder`, then the folder, which
    /// must be empty by then.
    fn remove(&self, folder: &str, files: &[String]) -> Result<(), String>;
}

/// The pauses before each further try of what couldn't be removed: short
/// at first, since the installer ends within moments of starting the new
/// version, then longer for one that takes its time; some four minutes in
/// all, after which the next start tries again.
pub const AGAIN_AFTER: [Duration; 8] = [
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(180),
];

/// What one round did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Tidied {
    /// The folders removed.
    pub removed: Vec<String>,
    /// The folders to remove that couldn't be, each with why.
    pub failed: Vec<(String, String)>,
}

/// How many random letters or digits follow the updater's folder name
/// (tempfile's default).
const RANDOM_CHARS: usize = 6;

/// The version an updater's folder of `app` names, where `name` is one.
pub fn folder_version<'a>(name: &'a str, app: &str) -> Option<&'a str> {
    let rest = name.strip_prefix(app)?.strip_prefix('-')?;
    let (version, random) = rest.rsplit_once("-updater-")?;
    let random_ok =
        random.len() == RANDOM_CHARS && random.chars().all(|c| c.is_ascii_alphanumeric());
    // As the app's version is written: a digit first, then digits, letters,
    // dots and hyphens; no `v`, space or build metadata.
    let written = version.starts_with(|c: char| c.is_ascii_digit())
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
    (random_ok && written && super::version::Version::parse(version).is_some()).then_some(version)
}

/// Whether `file` is an installer the updater writes for `app` at
/// `version`: its own name for the NSIS setup or the MSI, or what a zip
/// of either held.
fn is_installer(file: &str, app: &str, version: &str) -> bool {
    let own = format!("{app}-{version}-installer");
    let zipped = format!("{app}_{version}_");
    file == format!("{own}.exe")
        || file == format!("{own}.msi")
        || (file.starts_with(&zipped) && (file.ends_with("-setup.exe") || file.ends_with(".msi")))
}

/// Whether the folder `name`, holding `entries`, is what an update of
/// `app` to a version no newer than `running` left, and only that.
pub fn removable(name: &str, entries: &[FolderEntry], app: &str, running: &str) -> bool {
    let Some(version) = folder_version(name, app) else {
        return false;
    };
    let done = matches!(
        super::version::compare(version, running),
        Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)
    );
    done && entries
        .iter()
        .all(|entry| entry.is_file && is_installer(&entry.name, app, version))
}

/// One round: removes every folder of the temporary folder `removable`
/// names.
pub fn tidy(temp: &impl TempFolder, app: &str, running: &str) -> Tidied {
    let mut tidied = Tidied::default();
    for folder in temp.folders() {
        if folder_version(&folder, app).is_none() {
            continue;
        }
        let Some(entries) = temp.entries(&folder) else {
            continue;
        };
        if !removable(&folder, &entries, app, running) {
            continue;
        }
        let files: Vec<String> = entries.into_iter().map(|entry| entry.name).collect();
        match temp.remove(&folder, &files) {
            Ok(()) => tidied.removed.push(folder),
            Err(why) => tidied.failed.push((folder, why)),
        }
    }
    tidied
}

#[cfg(test)]
mod tests;
