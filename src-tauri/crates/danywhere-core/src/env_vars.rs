//! DanyWhere: reading DanyWhere's environment variables, by their name and
//! by the name they had up to 0.6.2.

/// DanyWhere: its environment variables start with `DANYWHERE_`. Up to 0.6.2
/// they started with `HANDY_`, the names DanyWhere inherited from Handy. The
/// old name still counts when the new one isn't set, so launchers, desktop
/// entries and scripts written for an older DanyWhere keep working.
pub const ENV_PREFIX: &str = "DANYWHERE_";
/// The prefix up to 0.6.2 (see [`ENV_PREFIX`]).
const LEGACY_ENV_PREFIX: &str = "HANDY_";

/// The name DanyWhere's variable `name` (`DANYWHERE_…`) had up to 0.6.2;
/// `None` for a name without [`ENV_PREFIX`].
pub fn legacy_env_name(name: &str) -> Option<String> {
    name.strip_prefix(ENV_PREFIX)
        .map(|rest| format!("{LEGACY_ENV_PREFIX}{rest}"))
}

/// `name`'s value as `lookup` finds it, else the value of its old name.
fn env_var_os_with(
    name: &str,
    lookup: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<std::ffi::OsString> {
    lookup(name).or_else(|| legacy_env_name(name).and_then(|old| lookup(&old)))
}

/// The value of DanyWhere's variable `name` (`DANYWHERE_…`), or of its old
/// `HANDY_…` name when `name` isn't set. A set `name` wins even when empty.
pub fn env_var_os(name: &str) -> Option<std::ffi::OsString> {
    env_var_os_with(name, |n| std::env::var_os(n))
}

/// The name [`env_var_os`] reads `name`'s value from: the old one where only
/// that is set, else `name`.
pub fn name_set(name: &str) -> String {
    match legacy_env_name(name) {
        Some(old) if std::env::var_os(name).is_none() && std::env::var_os(&old).is_some() => old,
        _ => name.to_string(),
    }
}

/// [`env_var_os`] as a string; `None` too when the value isn't Unicode.
pub fn env_var(name: &str) -> Option<String> {
    env_var_os(name).and_then(|value| value.into_string().ok())
}

/// Whether the desktop speaks Wayland, which only Linux knows.
pub fn is_wayland() -> bool {
    std::env::var("WAYLAND_DISPLAY").is_ok()
        || std::env::var("XDG_SESSION_TYPE")
            .map(|v| v.to_lowercase() == "wayland")
            .unwrap_or(false)
}

/// Whether `value` is a truthy flag (e.g. "1", "true", "yes", "on").
/// "0", "false", "no", "off" and the empty string are falsy
/// (case-insensitive), and so is no value.
fn flag_value_enabled(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "" | "0" | "false" | "no" | "off"
        )
    })
}

/// Returns true when DanyWhere's variable `name` (`DANYWHERE_…`, or its old
/// `HANDY_…` name, see [`env_var_os`]) is set to a truthy value (e.g. "1",
/// "true", "yes", "on"). "0", "false", "no", "off" and empty string are
/// treated as falsy (case-insensitive). Returns false when it is not set.
pub fn env_flag_enabled(name: &str) -> bool {
    flag_value_enabled(env_var(name).as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_flag_enabled_true_for_truthy_values() {
        for value in ["1", "true", "TRUE", "yes", "on", " 1 "] {
            std::env::set_var("DANYWHERE_TEST_FLAG_TRUTHY", value);
            assert!(env_flag_enabled("DANYWHERE_TEST_FLAG_TRUTHY"), "{value:?}");
        }
        std::env::remove_var("DANYWHERE_TEST_FLAG_TRUTHY");
    }

    #[test]
    fn env_flag_enabled_false_for_falsy_or_unset() {
        assert!(!env_flag_enabled("DANYWHERE_TEST_FLAG_UNSET"));

        for value in ["0", "false", "FALSE", "no", "off", ""] {
            std::env::set_var("DANYWHERE_TEST_FLAG_FALSY", value);
            assert!(!env_flag_enabled("DANYWHERE_TEST_FLAG_FALSY"), "{value:?}");
        }
        std::env::remove_var("DANYWHERE_TEST_FLAG_FALSY");
    }

    // DanyWhere: `DANYWHERE_*`, with the old `HANDY_*` names as fallback.
    #[test]
    fn a_variables_old_name_is_its_handy_name() {
        assert_eq!(
            legacy_env_name("DANYWHERE_GDK_BACKEND").as_deref(),
            Some("HANDY_GDK_BACKEND")
        );
        assert_eq!(
            legacy_env_name("DANYWHERE_DISABLE_UPDATER").as_deref(),
            Some("HANDY_DISABLE_UPDATER")
        );
        // Names that aren't DanyWhere's have no old name.
        assert_eq!(legacy_env_name("GDK_BACKEND"), None);
        assert_eq!(legacy_env_name("HANDY_GDK_BACKEND"), None);
    }

    fn lookup_in<'a>(
        vars: &'a [(&'a str, &'a str)],
    ) -> impl Fn(&str) -> Option<std::ffi::OsString> + 'a {
        move |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| std::ffi::OsString::from(value))
        }
    }

    #[test]
    fn the_new_name_wins_over_the_old_one() {
        let vars = [
            ("DANYWHERE_GDK_BACKEND", "wayland"),
            ("HANDY_GDK_BACKEND", "broadway"),
        ];
        assert_eq!(
            env_var_os_with("DANYWHERE_GDK_BACKEND", lookup_in(&vars)),
            Some("wayland".into())
        );
    }

    #[test]
    fn the_old_name_counts_when_the_new_one_is_not_set() {
        let vars = [("HANDY_GDK_BACKEND", "broadway")];
        assert_eq!(
            env_var_os_with("DANYWHERE_GDK_BACKEND", lookup_in(&vars)),
            Some("broadway".into())
        );
    }

    #[test]
    fn a_new_name_set_to_nothing_still_wins() {
        let vars = [
            ("DANYWHERE_GDK_BACKEND", ""),
            ("HANDY_GDK_BACKEND", "broadway"),
        ];
        assert_eq!(
            env_var_os_with("DANYWHERE_GDK_BACKEND", lookup_in(&vars)),
            Some("".into())
        );
    }

    #[test]
    fn neither_name_set_is_none() {
        let vars = [("GDK_BACKEND", "broadway")];
        assert_eq!(
            env_var_os_with("DANYWHERE_GDK_BACKEND", lookup_in(&vars)),
            None
        );
    }

    #[test]
    fn a_flag_set_by_its_old_name_counts_and_the_new_name_overrides_it() {
        let new = "DANYWHERE_TEST_FLAG_LEGACY";
        let old = "HANDY_TEST_FLAG_LEGACY";
        std::env::remove_var(new);
        std::env::set_var(old, "1");
        assert!(env_flag_enabled(new));
        std::env::set_var(new, "0");
        assert!(!env_flag_enabled(new));
        std::env::remove_var(new);
        std::env::remove_var(old);
    }
}
