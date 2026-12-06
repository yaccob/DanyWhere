//! DanyWhere: the hosts the system's proxy settings exempt from the proxy.
//!
//! reqwest takes the proxy's host and port from macOS's settings, but not
//! the list "Bypass proxy settings for these hosts and domains"; the app
//! reads it here and sends those hosts past the proxy itself
//! (`http_route`, `danywhere_core::proxy_bypass::ProxyExceptions`).
//! Windows' list (`ProxyOverride`) reqwest reads on its own, and on Linux it
//! takes no system setting at all, only the environment with its
//! `NO_PROXY`.

/// The entries of macOS's list of hosts and domains that bypass the proxy,
/// as the system stores them; empty when there is none or it can't be read.
#[cfg(target_os = "macos")]
pub fn proxy_exceptions() -> Vec<String> {
    use system_configuration::core_foundation::array::CFArray;
    use system_configuration::core_foundation::base::{CFType, TCFType};
    use system_configuration::core_foundation::string::CFString;
    use system_configuration::dynamic_store::SCDynamicStoreBuilder;
    use system_configuration::sys::schema_definitions::kSCPropNetProxiesExceptionsList;

    let Some(store) = SCDynamicStoreBuilder::new("DanyWhere").build() else {
        return Vec::new();
    };
    let Some(proxies) = store.get_proxies() else {
        return Vec::new();
    };
    // SAFETY: a constant of the SystemConfiguration framework, a valid
    // CFString for the life of the process.
    let key = unsafe { kSCPropNetProxiesExceptionsList };
    let Some(list) = proxies
        .find(key)
        .and_then(|value| value.downcast::<CFArray>())
    else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|item| {
            // SAFETY: every element of a CFArray is a CF object; the array
            // keeps it alive while it is wrapped (get rule: retained here).
            unsafe { CFType::wrap_under_get_rule(*item) }.downcast::<CFString>()
        })
        .map(|entry| entry.to_string())
        .collect()
}

/// The entries of the system's list of hosts that bypass the proxy: none
/// here, reqwest reads what there is itself.
#[cfg(not(target_os = "macos"))]
pub fn proxy_exceptions() -> Vec<String> {
    Vec::new()
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// The list as `scutil --proxy` prints it:
    ///
    /// ```text
    ///   ExceptionsList : <array> {
    ///     0 : *.local
    ///     1 : 169.254/16
    ///   }
    /// ```
    fn exceptions_from_scutil(output: &str) -> Vec<String> {
        let mut entries = Vec::new();
        let mut inside = false;
        for line in output.lines() {
            let line = line.trim();
            if !inside {
                inside = line.starts_with("ExceptionsList : <array> {");
                continue;
            }
            if line == "}" {
                break;
            }
            if let Some((_, entry)) = line.split_once(" : ") {
                entries.push(entry.to_string());
            }
        }
        entries
    }

    #[test]
    fn scutil_s_output_is_read_as_a_list() {
        let output = "<dictionary> {\n  ExceptionsList : <array> {\n    0 : *.local\n    1 : 169.254/16\n  }\n  FTPPassive : 1\n}\n";
        assert_eq!(exceptions_from_scutil(output), ["*.local", "169.254/16"]);
        assert!(exceptions_from_scutil("<dictionary> {\n  FTPPassive : 1\n}\n").is_empty());
    }

    /// What this Mac's settings say, read once through the system's
    /// configuration and once through `scutil`, its command line tool.
    #[test]
    fn the_list_is_the_one_the_system_shows() {
        let output = std::process::Command::new("/usr/sbin/scutil")
            .arg("--proxy")
            .output()
            .expect("scutil runs");
        let shown = exceptions_from_scutil(&String::from_utf8_lossy(&output.stdout));
        assert_eq!(proxy_exceptions(), shown);
    }
}
