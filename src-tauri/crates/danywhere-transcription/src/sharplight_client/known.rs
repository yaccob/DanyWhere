//! What a Sharplight server offered last, kept for the target it came from:
//! its listed models with their kinds and the map of speech models as its
//! file read. With it the link is connected at once, at the app's start
//! too, and asks the server only when there is a reason.
//!
//! The offer lives in memory and in a small file in the app's data
//! directory. The file names its target by a hash
//! ([`SharplightTarget::fingerprint`](super::SharplightTarget)) of the
//! server's address and the key or the sign-in's identity, never by the key,
//! a token, an address of a person or a name. A file that is missing,
//! damaged or of another version counts as nothing known; an offer of
//! another target is never used, and setting another target removes it.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use danywhere_core::sharplight_server::ListedModel;
use log::{info, warn};
use serde::{Deserialize, Serialize};

/// The file's format; another one counts as nothing known.
const VERSION: u32 = 1;

/// What a server offered for one target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct KnownOffer {
    /// Whose offer it is: the target's fingerprint.
    pub target: String,
    /// The models its list named, with their kinds.
    pub listed: Vec<ListedModel>,
    /// Its map of speech models as its file read, if it was read.
    pub map: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct OnDisk {
    version: u32,
    target: String,
    models: Vec<ModelOnDisk>,
    #[serde(default)]
    map: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct ModelOnDisk {
    name: String,
    #[serde(default)]
    kind: Option<String>,
}

/// The offer the link knows, and the file it is kept in.
pub(super) struct KnownOffers {
    file: Option<PathBuf>,
    known: Mutex<Option<KnownOffer>>,
}

impl KnownOffers {
    /// What `file` holds (`None`: kept in memory only).
    pub fn open(file: Option<PathBuf>) -> Self {
        let known = file.as_deref().and_then(read);
        Self {
            file,
            known: Mutex::new(known),
        }
    }

    fn known(&self) -> std::sync::MutexGuard<'_, Option<KnownOffer>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The offer known for the target with `fingerprint`.
    pub fn of(&self, fingerprint: &str) -> Option<KnownOffer> {
        self.known()
            .as_ref()
            .filter(|known| known.target == fingerprint)
            .cloned()
    }

    /// Keeps `offer`, in place of anything known before; the file is
    /// written only when it changed.
    pub fn keep(&self, offer: KnownOffer) {
        let mut known = self.known();
        if known.as_ref() == Some(&offer) {
            return;
        }
        if let Some(file) = &self.file {
            if let Err(error) = write(file, &offer) {
                warn!("The Sharplight server's offer isn't kept for the next start: {error}");
            }
        }
        *known = Some(offer);
    }

    /// Forgets what is known, unless it is the offer of the target with
    /// `fingerprint` (`None`: no target).
    pub fn forget_unless(&self, fingerprint: Option<&str>) {
        let mut known = self.known();
        let Some(offer) = known.as_ref() else {
            return;
        };
        if Some(offer.target.as_str()) == fingerprint {
            return;
        }
        *known = None;
        drop(known);
        self.remove_file();
    }

    /// Forgets what is known for the target with `fingerprint`.
    pub fn forget(&self, fingerprint: &str) {
        let mut known = self.known();
        if known
            .as_ref()
            .is_some_and(|offer| offer.target == fingerprint)
        {
            *known = None;
            drop(known);
            self.remove_file();
        }
    }

    fn remove_file(&self) {
        if let Some(file) = &self.file {
            match std::fs::remove_file(file) {
                Ok(()) => info!("The Sharplight server's kept offer is forgotten"),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => warn!("Cannot remove the Sharplight server's kept offer: {error}"),
            }
        }
    }
}

/// What `file` holds; `None` for a file that is missing, damaged or of
/// another version.
fn read(file: &Path) -> Option<KnownOffer> {
    let bytes = std::fs::read(file).ok()?;
    let read: OnDisk = match serde_json::from_slice(&bytes) {
        Ok(read) => read,
        Err(error) => {
            warn!("The Sharplight server's kept offer can't be read ({error}); nothing is known");
            return None;
        }
    };
    if read.version != VERSION || read.target.is_empty() {
        info!(
            "The Sharplight server's kept offer has format {}; nothing is known",
            read.version
        );
        return None;
    }
    Some(KnownOffer {
        target: read.target,
        listed: read
            .models
            .into_iter()
            .map(|model| ListedModel {
                name: model.name,
                kind: model.kind,
            })
            .collect(),
        map: read.map,
    })
}

/// Writes `offer` to `file` whole: into a file beside it first, which then
/// takes its place.
fn write(file: &Path, offer: &KnownOffer) -> Result<(), String> {
    let on_disk = OnDisk {
        version: VERSION,
        target: offer.target.clone(),
        models: offer
            .listed
            .iter()
            .map(|model| ModelOnDisk {
                name: model.name.clone(),
                kind: model.kind.clone(),
            })
            .collect(),
        map: offer.map.clone(),
    };
    let bytes = serde_json::to_vec_pretty(&on_disk).map_err(|error| error.to_string())?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    }
    let beside = file.with_extension("json.new");
    std::fs::write(&beside, bytes).map_err(|error| error.to_string())?;
    std::fs::rename(&beside, file).map_err(|error| error.to_string())
}
