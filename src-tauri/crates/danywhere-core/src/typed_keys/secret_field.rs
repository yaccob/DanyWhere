//! Whether the focused field takes a secret (a password): "Forward typed keys" never holds keys typed into one, and holds only where it is sure it isn't one.
/// What the system says of the field that has the keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldLook {
    Secret,
    NotSecret,
    Unknown,
}
/// The system's side: asked when holding would begin and while it holds.
pub trait FocusedField: Send + Sync {
    fn look(&self) -> FieldLook;
}
/// Only a field known not to take a secret is held for; in doubt nothing is held.
pub fn may_hold(look: FieldLook) -> bool {
    look == FieldLook::NotSecret
}
