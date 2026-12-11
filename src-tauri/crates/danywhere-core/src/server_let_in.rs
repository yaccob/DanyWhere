//! DanyWhere: when a Sharplight server lets a signed-in person in after it
//! didn't, the system tells them so (user, 2026-12-11, 231 b): a tester who
//! finished the onboarding while waiting for us to let them in learns that
//! they can dictate now, without opening the app to look.
//!
//! The sign-in asks the server for a token for every request
//! (`server_signin::session` in the app); [`LetInWatch`] follows what each
//! ask found, and says once when a person refused before gets a token. The
//! app shows the system's notification only while its window isn't in front
//! ([`told_by_system`]): in front, the onboarding and the page Server show
//! it themselves.
//!
//! Nothing is kept across starts: a person let in while the app wasn't
//! running finds it working at the next start, and the server's first
//! refusal after a start begins the wait again.

/// What an ask for a server token found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenAsked {
    /// The server gave a token: the person is let in.
    Got,
    /// The server doesn't let the signed-in person in (yet).
    NotLetIn,
    /// The sign-in ended (its time ran out, the provider refused it): the
    /// person signs in again.
    SignInGone,
    /// No answer that says anything about the person: the server or the
    /// provider unreachable or busy, a sign-in the server can't take.
    Failed,
}

/// Whether a signed-in person waits to be let in.
#[derive(Debug, Default)]
pub struct LetInWatch {
    waiting: bool,
}

impl LetInWatch {
    /// Takes what an ask for a token found; `true` once, when a person the
    /// server refused before gets a token now and is to be told.
    pub fn saw(&mut self, asked: TokenAsked) -> bool {
        match asked {
            TokenAsked::Got => std::mem::take(&mut self.waiting),
            TokenAsked::NotLetIn => {
                self.waiting = true;
                false
            }
            TokenAsked::SignInGone => {
                self.waiting = false;
                false
            }
            TokenAsked::Failed => false,
        }
    }

    /// The person signed out: nothing to tell any more.
    pub fn signed_out(&mut self) {
        self.waiting = false;
    }
}

/// Whether the system's notification is shown, by whether the app's window
/// is in front: there the person sees it in the window.
pub fn told_by_system(window_in_front: bool) -> bool {
    !window_in_front
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenAsked::*;

    fn told(asks: &[TokenAsked]) -> Vec<bool> {
        let mut watch = LetInWatch::default();
        asks.iter().map(|asked| watch.saw(*asked)).collect()
    }

    #[test]
    fn a_person_refused_and_then_let_in_is_told_once() {
        assert_eq!(
            told(&[NotLetIn, NotLetIn, Got, Got]),
            [false, false, true, false]
        );
    }

    #[test]
    fn a_person_let_in_at_once_is_not_told() {
        assert_eq!(told(&[Got, Got]), [false, false]);
    }

    #[test]
    fn a_failure_in_between_keeps_the_wait() {
        assert_eq!(told(&[NotLetIn, Failed, Got]), [false, false, true]);
    }

    #[test]
    fn a_sign_in_that_ends_ends_the_wait() {
        assert_eq!(told(&[NotLetIn, SignInGone, Got]), [false, false, false]);
    }

    #[test]
    fn signing_out_ends_the_wait() {
        let mut watch = LetInWatch::default();
        assert!(!watch.saw(NotLetIn));
        watch.signed_out();
        assert!(!watch.saw(Got));
    }

    #[test]
    fn a_person_refused_again_later_is_told_again_when_let_in() {
        assert_eq!(
            told(&[NotLetIn, Got, NotLetIn, Got]),
            [false, true, false, true]
        );
    }

    #[test]
    fn the_system_tells_only_while_the_window_is_not_in_front() {
        assert!(told_by_system(false));
        assert!(!told_by_system(true));
    }
}
