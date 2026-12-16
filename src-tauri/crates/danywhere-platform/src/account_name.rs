//! DanyWhere: the full name of the computer's account, which the first
//! setup suggests in grey as a term for the word list
//! (`danywhere_core::first_terms`). It comes from the account alone:
//! macOS `NSFullUserName`, Windows `GetUserNameExW` with the display name,
//! Linux the passwd entry's GECOS field; never from contacts, mails,
//! documents, the clipboard, a selection or a browser. Nothing here logs
//! it, and a failure to read it is no suggestion.

/// Where the account's full name comes from.
pub trait AccountName {
    /// The account's full name as the system keeps it; `None` where there
    /// is none or it can't be read.
    fn full_name(&self) -> Option<String>;
}

/// The account DanyWhere runs as.
pub struct SystemAccount;

/// The name the setup suggests from `source`: by the core's rule
/// (`first_terms::account_suggestion`), `None` without one.
pub fn suggestion(source: &dyn AccountName) -> Option<String> {
    danywhere_core::first_terms::account_suggestion(&source.full_name()?)
}

/// How long the setup waits for the account's name: `GetUserNameExW`
/// asks a company's domain controller, `getpwuid_r` LDAP or SSSD, and a
/// network that doesn't answer would otherwise hold the read for minutes.
pub const READ_LIMIT: std::time::Duration = std::time::Duration::from_secs(2);

/// [`suggestion`] read on a thread of its own, `None` where `source`
/// hasn't answered within `limit`; the read goes on by itself and its
/// answer is dropped.
pub fn suggestion_within(
    source: std::sync::Arc<dyn AccountName + Send + Sync>,
    limit: std::time::Duration,
) -> Option<String> {
    let (answer, read) = std::sync::mpsc::channel();
    let started = std::thread::Builder::new()
        .name("account-name".to_string())
        .spawn(move || {
            let _ = answer.send(suggestion(source.as_ref()));
        });
    if started.is_err() {
        return None;
    }
    read.recv_timeout(limit).ok().flatten()
}

/// The full name in a GECOS field: its first comma-separated part (the
/// rest is room, phones and other), as `chfn` and `finger` read it.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn gecos_full_name(gecos: &str) -> Option<&str> {
    let name = gecos.split(',').next()?.trim();
    (!name.is_empty()).then_some(name)
}

#[cfg(target_os = "linux")]
impl AccountName for SystemAccount {
    fn full_name(&self) -> Option<String> {
        let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        let mut buffer = vec![0 as libc::c_char; 4096];
        // SAFETY: the buffer outlives the entry's pointers, which are read
        // before it is dropped; `found` is null unless the entry was
        // filled in.
        let status = unsafe {
            libc::getpwuid_r(
                libc::getuid(),
                &mut entry,
                buffer.as_mut_ptr(),
                buffer.len(),
                &mut found,
            )
        };
        if status != 0 || found.is_null() || entry.pw_gecos.is_null() {
            return None;
        }
        // SAFETY: a non-null pw_gecos points into `buffer`, ended by NUL.
        let gecos = unsafe { std::ffi::CStr::from_ptr(entry.pw_gecos) };
        gecos_full_name(&gecos.to_string_lossy()).map(str::to_string)
    }
}

#[cfg(target_os = "macos")]
impl AccountName for SystemAccount {
    fn full_name(&self) -> Option<String> {
        let name = objc2_foundation::NSFullUserName().to_string();
        let name = name.trim();
        (!name.is_empty()).then(|| name.to_string())
    }
}

#[cfg(windows)]
impl AccountName for SystemAccount {
    fn full_name(&self) -> Option<String> {
        use windows::core::PWSTR;
        use windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
        let mut size: u32 = 0;
        // The first call only says how long the name is; a local account
        // has none and fails both (ERROR_NONE_MAPPED).
        unsafe {
            let _ = GetUserNameExW(NameDisplay, None, &mut size);
        }
        if size == 0 {
            return None;
        }
        let mut buffer = vec![0u16; size as usize + 1];
        let mut length = buffer.len() as u32;
        // SAFETY: `length` is the buffer's room in characters.
        let read =
            unsafe { GetUserNameExW(NameDisplay, Some(PWSTR(buffer.as_mut_ptr())), &mut length) };
        if !read {
            return None;
        }
        let name = String::from_utf16_lossy(&buffer[..(length as usize).min(buffer.len())]);
        let name = name.trim_end_matches('\0').trim();
        (!name.is_empty()).then(|| name.to_string())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
impl AccountName for SystemAccount {
    fn full_name(&self) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Option<&'static str>);

    impl AccountName for Fake {
        fn full_name(&self) -> Option<String> {
            self.0.map(str::to_string)
        }
    }

    struct Slow(std::time::Duration);

    impl AccountName for Slow {
        fn full_name(&self) -> Option<String> {
            std::thread::sleep(self.0);
            Some("Sayuri Okonkwo".to_string())
        }
    }

    #[test]
    fn a_read_without_an_answer_in_time_suggests_nothing() {
        let started = std::time::Instant::now();
        let read = suggestion_within(
            std::sync::Arc::new(Slow(std::time::Duration::from_secs(3))),
            std::time::Duration::from_millis(200),
        );
        assert_eq!(read, None);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_read_in_time_suggests_the_name() {
        let read = suggestion_within(
            std::sync::Arc::new(Slow(std::time::Duration::from_millis(10))),
            std::time::Duration::from_secs(2),
        );
        assert_eq!(read, Some("Sayuri Okonkwo".to_string()));
        assert!(READ_LIMIT <= std::time::Duration::from_secs(3));
    }

    #[test]
    fn a_full_name_is_suggested() {
        assert_eq!(
            suggestion(&Fake(Some("Sayuri Okonkwo"))),
            Some("Sayuri Okonkwo".to_string())
        );
    }

    #[test]
    fn no_name_and_an_empty_one_suggest_nothing() {
        assert_eq!(suggestion(&Fake(None)), None);
        assert_eq!(suggestion(&Fake(Some(""))), None);
        assert_eq!(suggestion(&Fake(Some("  "))), None);
    }

    #[test]
    fn a_mail_address_or_a_single_letter_suggests_nothing() {
        // A Microsoft account's display name may be its address.
        assert_eq!(suggestion(&Fake(Some("sayuri@example.org"))), None);
        assert_eq!(suggestion(&Fake(Some("S"))), None);
    }

    #[test]
    fn the_gecos_fields_first_part_is_the_name() {
        assert_eq!(
            gecos_full_name("Sayuri Okonkwo,Room 4,555,556,other"),
            Some("Sayuri Okonkwo")
        );
        assert_eq!(gecos_full_name("Sayuri Okonkwo"), Some("Sayuri Okonkwo"));
        assert_eq!(gecos_full_name(",,,"), None);
        assert_eq!(gecos_full_name(""), None);
    }

    /// The system's own read: whatever it finds, it doesn't fail, and what
    /// it suggests holds to the rule.
    #[test]
    fn the_systems_account_is_read_without_failing() {
        if let Some(name) = suggestion(&SystemAccount) {
            assert!(!name.contains('@'));
            assert!(name.chars().filter(|c| c.is_alphabetic()).count() >= 2);
        }
    }
}
