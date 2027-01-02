//! The program is its keyboard library's watchman when the library starts it as one (`main.rs`). Without that the
//! library takes no keyboard on Linux, and nothing else says so: the app starts, and every shortcut's key also reaches
//! the application in front.
#![cfg(target_os = "linux")]

use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::process::{Command, Stdio};

/// Both ends of a link as the library makes it. A read of ours gives up after 20 s.
fn link() -> (OwnedFd, OwnedFd) {
    let mut fds = [0; 2];
    let kind = libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC;
    let limit = libc::timeval {
        tv_sec: 20,
        tv_usec: 0,
    };
    // SAFETY: the kernel writes two descriptors, which nobody else owns, and reads a `timeval` of the size given.
    unsafe {
        assert_eq!(
            libc::socketpair(libc::AF_UNIX, kind, 0, fds.as_mut_ptr()),
            0
        );
        let size = std::mem::size_of_val(&limit) as libc::socklen_t;
        let limit = (&raw const limit).cast();
        let set = libc::setsockopt(fds[0], libc::SOL_SOCKET, libc::SO_RCVTIMEO, limit, size);
        assert_eq!(set, 0);
        (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1]))
    }
}

/// `--version` only so that a program that isn't the watchman ends at once.
#[test]
fn started_as_the_watchman_the_program_is_nothing_else_and_ends_with_its_link() {
    let (ours, theirs) = link();
    let mut child = Command::new(env!("CARGO_BIN_EXE_danywhere"))
        .arg("--version")
        .env("HANDY_KEYS_WATCHMAN", "1")
        .stdin(Stdio::from(theirs))
        .stdout(Stdio::piped())
        .spawn()
        .expect("the program starts");

    let mut packet = [0u8; 16];
    // SAFETY: the buffer is as long as said.
    let got = unsafe {
        libc::recv(
            ours.as_raw_fd(),
            packet.as_mut_ptr().cast(),
            packet.len(),
            0,
        )
    };
    assert!(got > 0, "it never said that it is there");
    assert!(child.try_wait().expect("its state").is_none(), "it ended");

    drop(ours);
    assert!(child.wait().expect("its end").success());
    let mut said = String::new();
    child
        .stdout
        .take()
        .expect("its output")
        .read_to_string(&mut said)
        .expect("its output");
    assert_eq!(said, "", "the program itself ran");
}
