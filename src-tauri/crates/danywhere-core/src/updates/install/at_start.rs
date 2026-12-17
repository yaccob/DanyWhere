//! DanyWhere: "at the next start" outlives a shutdown and a crash. The
//! loaded version and the wish to install it are kept on disk beside its
//! package ([`QuitWish`], [`UpdatePackage::remember`]); a Quit that
//! installs it lets them go. What the next start does with what it finds
//! is [`at_start`]: where installing asks for no password it installs first
//! and starts again, before a window opens or a key is registered, once per
//! version; where it asks for one (deb, rpm), or where it failed before, the
//! version waits as loaded and the window says so, with why it failed.

use serde::{Deserialize, Serialize};

use super::{InstallFailure, UpdatePackage};
use crate::updates::version;

/// What is kept on disk while a loaded version waits for the Quit.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct QuitWish {
    /// The version whose package waits.
    pub version: String,
    /// Why installing it failed last, at a Quit or at a start.
    #[serde(default)]
    pub failed: Option<InstallFailure>,
    /// A start began to install it already: never once more by itself, so
    /// a failure that ends the process can't come round again.
    #[serde(default)]
    pub tried_at_start: bool,
}

impl QuitWish {
    pub fn new(version: impl Into<String>) -> Self {
        Self {
            version: version.into(),
            failed: None,
            tried_at_start: false,
        }
    }
}

/// What a start does with the wish it found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AtStart {
    /// Nothing waits.
    Nothing,
    /// What waits isn't newer than the running version (it was installed,
    /// or something newer came another way): the package and the wish go.
    Forget,
    /// Install it now, then start again ([`install_at_start`]).
    InstallNow(QuitWish),
    /// It waits as loaded for the Quit or a click; `failed` says why the
    /// last try didn't install it.
    WaitAsLoaded(QuitWish),
}

/// What a start does with `wish`, running version `running`; `asks_password`:
/// installing asks the system for the password (deb, rpm).
pub fn at_start(wish: Option<QuitWish>, running: &str, asks_password: bool) -> AtStart {
    let Some(wish) = wish else {
        return AtStart::Nothing;
    };
    if !version::newer(&wish.version, running) {
        return AtStart::Forget;
    }
    if wish.tried_at_start {
        // The try at a start ended without a word: the process ended in
        // the middle of it, or the new version never came up.
        let failed = wish.failed.or(Some(InstallFailure::Other));
        return AtStart::WaitAsLoaded(QuitWish { failed, ..wish });
    }
    if wish.failed.is_some() || asks_password {
        return AtStart::WaitAsLoaded(wish);
    }
    AtStart::InstallNow(wish)
}

/// Installs the version `wish` names at a start, its package loaded and
/// checked again by the caller; the wish is noted as tried first. `Ok`:
/// installed, the caller starts again (where installing ends the process,
/// it never comes back). `Err`: the wish as it waits now, with why.
pub fn install_at_start(package: &dyn UpdatePackage, wish: QuitWish) -> Result<(), QuitWish> {
    let tried = QuitWish {
        tried_at_start: true,
        ..wish
    };
    package.remember(Some(&tried));
    log::info!(
        "Updates: installing {} at the start, as the person chose",
        tried.version
    );
    match package.install(true) {
        Ok(()) => {
            package.remember(None);
            Ok(())
        }
        Err(failure) => {
            log::warn!(
                "Updates: {} didn't install at the start ({:?}): {}",
                tried.version,
                failure.reason,
                failure.detail
            );
            let waits = QuitWish {
                failed: Some(failure.reason),
                ..tried
            };
            package.remember(Some(&waits));
            Err(waits)
        }
    }
}
