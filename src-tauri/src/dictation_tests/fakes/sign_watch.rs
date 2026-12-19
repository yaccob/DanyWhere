//! DanyWhere: the overlay's board of signs a test dictation's flow tells
//! (`danywhere_core::server_sign::told`).

use std::sync::{Arc, Mutex};

/// DanyWhere: the overlay's board of signs a dictation's flow tells
/// (`danywhere_core::server_sign::told`), asked on `board`, and the signs
/// told last at each request that carries the dictation's text to
/// somebody, by what it was for.
/// What runs once the transcript is in.
pub type AfterTranscript = Box<dyn FnOnce() + Send>;
/// The signs told last when a request went out, by what it was for.
pub type SignsAt = (&'static str, Option<danywhere_core::server_sign::Signs>);

#[derive(Clone)]
pub struct SignWatch {
    pub told: Arc<danywhere_core::server_sign::SignTold>,
    pub board: Arc<danywhere_core::server_sign::told::testing::SignBoard>,
    /// The dictation's recording session.
    pub session: u64,
    /// Runs once the transcript is in, right after the board heard so (the
    /// link breaks, say).
    pub after_transcript: Arc<Mutex<Option<AfterTranscript>>>,
    pub at_requests: Arc<Mutex<Vec<SignsAt>>>,
}

impl SignWatch {
    /// Notes the signs told last for a request `what`.
    pub fn request(&self, what: &'static str) {
        let last = self.board.signs().last().cloned();
        self.at_requests.lock().unwrap().push((what, last));
    }
}
