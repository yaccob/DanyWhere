//! The collected context's keys as work a restart waits for.

use super::*;

/// A restart into a package replaced on disk (`updates::replaced`) waits
/// while a press of the collected context's keys is queued or runs, and a
/// press once starts are held for it (or for an update's restart or Quit)
/// isn't queued to go down with the process: the caller tells the person.
#[test]
fn a_press_queued_or_running_is_work_and_none_is_queued_while_starts_are_held() {
    let host = Arc::new({
        let mut host = FakeHost::new().answering(vec![selected("Langsam", None)]);
        host.read_time = Duration::from_millis(300);
        host
    });
    let keys = ContextKeys::start(host.clone());
    assert!(!keys.at_work());
    assert!(keys.press_unless_held(ContextKey::Add, || false));
    assert!(keys.at_work(), "queued or reading");
    assert!(keys.flush(Duration::from_secs(10)));
    assert!(!keys.at_work(), "done");
    assert_eq!(host.texts(), ["Langsam"]);
    assert!(
        !keys.press_unless_held(ContextKey::Add, || true),
        "starts held: not queued"
    );
    assert!(!keys.at_work());
    assert!(keys.flush(Duration::from_secs(10)));
    assert_eq!(host.texts(), ["Langsam"], "nothing more was read");
}
