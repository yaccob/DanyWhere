//! What a dictation's task holds while it runs and lets go of when dropped,
//! however it ends: the session's end of the pipeline, its paste thread and
//! its run on the overlay's board of signs.

use super::ports::{Report, Session};

/// Tells the session the pipeline is done when the dictation's task ends,
/// however it ends.
pub(super) struct Finished<'a, P: Session>(pub(super) &'a P);
impl<P: Session> Drop for Finished<'_, P> {
    fn drop(&mut self) {
        self.0.finished();
    }
}

/// DanyWhere: holds the run of the dictation of a recording session on the
/// overlay's board of signs while the flow or its paste thread works on it,
/// and lets go when dropped, however it ends (`SignTold::hold`).
pub(super) struct SignHeld<P: Report>(P, u64);
impl<P: Report> SignHeld<P> {
    pub(super) fn new(ports: P, session: u64) -> Self {
        ports.sign_held(session);
        Self(ports, session)
    }
}
impl<P: Report> Drop for SignHeld<P> {
    fn drop(&mut self) {
        self.0.sign_let_go(self.1);
    }
}

/// DanyWhere: tells the session a paste thread puts the dictation's text
/// in, and that it ended when dropped, however it ends; meanwhile the
/// dictation's signs stay (`SignHeld`).
pub(super) struct Inserting<P: Session + Report>(P, SignHeld<P>);
impl<P: Session + Report + Clone> Inserting<P> {
    pub(super) fn begin(ports: P, session: u64) -> Self {
        ports.inserting();
        let held = SignHeld::new(ports.clone(), session);
        Self(ports, held)
    }
}
impl<P: Session + Report> Drop for Inserting<P> {
    fn drop(&mut self) {
        self.0.inserted();
    }
}
