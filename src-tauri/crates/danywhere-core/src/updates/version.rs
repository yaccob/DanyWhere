//! DanyWhere: a release's version number, as `tauri.conf.json`, `latest.json`
//! and the release notes write it: `major.minor.patch`, a `v` before it and
//! a pre-release after a `-` allowed, build metadata after a `+` ignored.
//! Numbers compare as numbers, so 0.9.10 comes after 0.9.9, and a
//! pre-release comes before its release, as semantic versioning orders them.

use std::cmp::Ordering;

/// One part of a pre-release (`beta.2` is `beta` and `2`).
#[derive(Debug, Clone, PartialEq, Eq)]
enum PreId {
    Number(u64),
    Text(String),
}

impl Ord for PreId {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.cmp(b),
            (Self::Number(_), Self::Text(_)) => Ordering::Less,
            (Self::Text(_), Self::Number(_)) => Ordering::Greater,
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A version number that could be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    parts: [u64; 3],
    pre: Vec<PreId>,
}

impl Version {
    /// The version `text` names, or `None` where it names none.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text
            .strip_prefix('v')
            .or_else(|| text.strip_prefix('V'))
            .unwrap_or(text);
        let text = text.split('+').next().unwrap_or("");
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (text, None),
        };
        let mut numbers = core.split('.');
        let mut parts = [0u64; 3];
        for part in &mut parts {
            *part = number(numbers.next()?)?;
        }
        if numbers.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Vec::new(),
            Some(pre) => pre
                .split('.')
                .map(|id| {
                    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                        None
                    } else if id.chars().all(|c| c.is_ascii_digit()) {
                        id.parse().ok().map(PreId::Number)
                    } else {
                        Some(PreId::Text(id.to_string()))
                    }
                })
                .collect::<Option<Vec<_>>>()?,
        };
        Some(Self { parts, pre })
    }
}

/// A part of the version's core: digits only.
fn number(text: &str) -> Option<u64> {
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.parts.cmp(&other.parts).then_with(|| {
            match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                // A release comes after its pre-releases.
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Whether `a` names a version after the one `b` names; never where either
/// names none.
pub fn newer(a: &str, b: &str) -> bool {
    matches!((Version::parse(a), Version::parse(b)), (Some(a), Some(b)) if a > b)
}

/// How two version numbers compare; `None` where either names no version.
pub fn compare(a: &str, b: &str) -> Option<Ordering> {
    Some(Version::parse(a)?.cmp(&Version::parse(b)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_compare_as_numbers() {
        assert!(newer("0.9.10", "0.9.9"));
        assert!(!newer("0.9.9", "0.9.10"));
        assert!(newer("0.10.0", "0.9.99"));
        assert!(newer("1.0.0", "0.99.99"));
        assert!(newer("0.10.1", "0.10.0"));
    }

    #[test]
    fn the_same_version_is_not_newer() {
        assert!(!newer("0.10.1", "0.10.1"));
        assert!(!newer("v0.10.1", "0.10.1"));
        assert_eq!(compare("v0.10.1", " 0.10.1 "), Some(Ordering::Equal));
    }

    #[test]
    fn a_pre_release_comes_before_its_release() {
        assert!(newer("0.11.0", "0.11.0-beta.2"));
        assert!(newer("0.11.0-beta.10", "0.11.0-beta.9"));
        assert!(newer("0.11.0-beta", "0.11.0-alpha.3"));
        assert!(newer("0.11.0-beta.1", "0.10.9"));
        assert!(newer("0.11.0-rc.1", "0.11.0-2"));
    }

    #[test]
    fn build_metadata_counts_for_nothing() {
        assert_eq!(compare("0.11.0+abc", "0.11.0"), Some(Ordering::Equal));
    }

    #[test]
    fn what_names_no_version_is_never_newer() {
        for text in [
            "",
            "0.10",
            "0.10.1.2",
            "x.1.0",
            "0.1.-1",
            "0.10.1-",
            "0.10.1-a..b",
            "latest",
        ] {
            assert_eq!(Version::parse(text), None, "{text:?}");
            assert!(!newer(text, "0.0.1"), "{text:?}");
            assert!(!newer("9.9.9", text), "{text:?}");
        }
    }
}
