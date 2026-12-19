//! DanyWhere: updates that announce themselves and show first what is new.
//! The rules as values and pure functions, without Tauri, the network or a
//! clock of their own: whoever asks hands the time in (milliseconds since
//! the Unix epoch, as the wall clock says them). The window, the tray and
//! the installing ask these rules; nothing here shows or fetches anything.
//!
//! - [`version`]: a version number and which of two is newer (0.9.10 after
//!   0.9.9);
//! - [`checks`]: the setting `update_checks` (`daily`, `start`, `never`) and
//!   when a look for an update is due;
//! - [`way`]: what a copy may do once it found one (`UpdateWay`): install
//!   itself (from Homebrew's cask too, naming its command), download the
//!   installer (portable on Windows), or leave it to a package manager;
//!   looking is the setting's on every way, unless a packager switched it
//!   off (`SwitchedOff::Everything`), installing the way's;
//! - [`notice`]: when a found version is announced by itself, and how the
//!   person puts it off (`UpdateNotice`, kept in the settings);
//! - [`notes`]: which versions' notes are shown, and in which language;
//! - [`announce`]: who announces a version found, when (never during a
//!   dictation, after a minute of rest) and with what (the system's
//!   notification, the window's bar);
//! - [`after_update`]: the news once after an update, for whoever didn't
//!   read them before it: every version since the old one, from the notes
//!   inside the program;
//! - [`install`]: loading an update while the person dictates on, and
//!   installing it only after a dictation, or when DanyWhere quits;
//! - [`replaced`]: the package replaced on disk while DanyWhere runs
//!   (Homebrew, apt, dnf): DanyWhere starts again as the version there once
//!   nothing runs;
//! - [`leftovers`]: which of what an update left in the system's temporary
//!   folder (the updater's installer on Windows) the new version removes.

pub mod after_update;
pub mod announce;
pub mod checks;
pub mod install;
pub mod leftovers;
pub mod notes;
pub mod notice;
pub mod replaced;
pub mod shown;
pub mod version;
pub mod way;

pub use checks::UpdateChecks;
pub use notice::UpdateNotice;
pub use way::UpdateWay;
