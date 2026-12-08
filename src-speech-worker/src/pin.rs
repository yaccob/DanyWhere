//! The Sharplight commit the worker is pinned to, as `sharplight.lock` names
//! it, and the check that `Cargo.toml` names the same one for the bindings.
//! Used by `build.rs` (which includes this file) and by the crate's tests.

/// The value of the line `<key> <value>` in a lock file's text; comment
/// lines and other keys are passed over.
pub fn lock_field<'a>(lock: &'a str, key: &str) -> Option<&'a str> {
    lock.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .find_map(|line| {
            let (name, value) = line.split_once(char::is_whitespace)?;
            (name == key).then(|| value.trim())
        })
        .filter(|value| !value.is_empty())
}

/// The commit `Cargo.toml` names for the dependency `sharplight`: the `rev`
/// of its line.
pub fn bindings_rev(cargo_toml: &str) -> Option<&str> {
    let line = cargo_toml
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("sharplight =") || line.starts_with("sharplight="))?;
    let after = line.split_once("rev")?.1.trim_start().strip_prefix('=')?;
    let quoted = after.trim_start().strip_prefix('"')?;
    Some(quoted.split_once('"')?.0)
}

/// What the lock file pins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    pub commit: String,
    pub abi: u32,
}

/// The pin of `lock`, checked against `cargo_toml`: `Err` says what is
/// missing or that the two name different commits.
pub fn check(lock: &str, cargo_toml: &str) -> Result<Pin, String> {
    let commit = lock_field(lock, "commit").ok_or("sharplight.lock names no commit")?;
    if commit.len() != 40 || !commit.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!(
            "sharplight.lock names the commit {commit}, which is no full commit id"
        ));
    }
    let abi = lock_field(lock, "abi")
        .and_then(|abi| abi.parse::<u32>().ok())
        .ok_or("sharplight.lock names no abi")?;
    let rev =
        bindings_rev(cargo_toml).ok_or("Cargo.toml names no rev for the dependency sharplight")?;
    if rev != commit {
        return Err(format!(
            "the bindings and the library must come from one commit: Cargo.toml names {rev} \
             for the dependency sharplight, sharplight.lock names {commit}"
        ));
    }
    Ok(Pin {
        commit: commit.to_string(),
        abi,
    })
}

/// The commit a library names in its version: after the `+` of
/// `0.6.0-alpha.1301+5e7ffe7e89`, whole or shortened to seven characters or
/// more. `None` when it names none, as a library built without Sharplight's
/// git history does.
pub fn version_commit(version: &str) -> Option<&str> {
    let named = version.split_once('+')?.1.trim();
    (named.len() >= 7 && named.chars().all(|c| c.is_ascii_hexdigit())).then_some(named)
}

/// Whether the library is the one the worker was built for: `version` is
/// what the library calls itself, `source` the text of the file `SOURCE`
/// that `scripts/ci/sharplight-native.sh` writes beside it (when there is
/// one), `commit` the worker's pin. `Err` says what doesn't fit.
pub fn pair(version: &str, source: Option<&str>, commit: &str) -> Result<(), String> {
    let named = version_commit(version);
    let noted = source.and_then(|source| lock_field(source, "commit"));
    if named.is_none() && noted.is_none() {
        return Err(format!(
            "the Sharplight library ({version}) names no commit, and no file SOURCE beside it \
             names one: this worker is built for Sharplight's commit {commit} and takes no other"
        ));
    }
    for (found, place) in [(named, "its version"), (noted, "the file SOURCE beside it")] {
        if let Some(found) = found {
            if found.len() < 7 || !commit.starts_with(found) {
                return Err(format!(
                    "the Sharplight library ({version}) is of the commit {found} by {place}, and \
                     this worker is built for Sharplight's commit {commit}: the two must be a pair"
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMIT: &str = "5e7ffe7e893a267d43a4b453835f209f56ee5393";
    const OTHER: &str = "93f066cb206659a18c69594f981b3742461ae27b";

    fn lock(commit: &str) -> String {
        format!(
            "# Where the library comes from.\n# commit 0000 (a comment)\nrepository infernitytech/sharplight\n\
             commit {commit}\nabi 2\nlibrary build\nversion 0.6.0-danywhere\n"
        )
    }

    fn cargo(rev: &str) -> String {
        format!(
            "[dependencies]\nserde_json = \"1\"\n\
             sharplight = {{ git = \"https://github.com/infernitytech/sharplight\", rev = \"{rev}\" }}\n"
        )
    }

    #[test]
    fn a_lock_file_is_read_by_its_keys_and_its_comments_are_passed_over() {
        let lock = lock(COMMIT);
        assert_eq!(lock_field(&lock, "commit"), Some(COMMIT));
        assert_eq!(lock_field(&lock, "library"), Some("build"));
        assert_eq!(
            lock_field(&lock, "repository"),
            Some("infernitytech/sharplight")
        );
        assert_eq!(lock_field(&lock, "archive"), None);
        assert_eq!(lock_field("commit\n", "commit"), None);
    }

    #[test]
    fn the_bindings_commit_is_the_rev_of_the_dependency() {
        assert_eq!(bindings_rev(&cargo(COMMIT)), Some(COMMIT));
        assert_eq!(bindings_rev("[dependencies]\nserde_json = \"1\"\n"), None);
        assert_eq!(
            bindings_rev("sharplight = { git = \"https://example.org/x\" }\n"),
            None
        );
    }

    #[test]
    fn one_commit_for_the_bindings_and_the_library_is_the_pin() {
        assert_eq!(
            check(&lock(COMMIT), &cargo(COMMIT)),
            Ok(Pin {
                commit: COMMIT.to_string(),
                abi: 2
            })
        );
    }

    #[test]
    fn two_commits_are_refused_and_both_are_named() {
        let refused = check(&lock(COMMIT), &cargo(OTHER)).expect_err("two commits");
        assert!(refused.contains(COMMIT), "{refused}");
        assert!(refused.contains(OTHER), "{refused}");
    }

    #[test]
    fn a_lock_file_without_a_whole_commit_or_without_an_abi_is_refused() {
        assert!(check(&lock("5e7ffe7e"), &cargo("5e7ffe7e")).is_err());
        assert!(check("abi 2\n", &cargo(COMMIT)).is_err());
        assert!(check(&format!("commit {COMMIT}\n"), &cargo(COMMIT)).is_err());
        assert!(check(&lock(COMMIT), "[dependencies]\n").is_err());
    }

    fn source(commit: &str) -> String {
        format!(
            "repository infernitytech/sharplight\ncommit {commit}\nlibrary build\n\
             version 0.6.0-danywhere\nruntime osx-arm64\n"
        )
    }

    #[test]
    fn a_library_names_its_commit_after_the_plus_of_its_version_or_names_none() {
        assert_eq!(
            version_commit(&format!("0.6.0-alpha.1301+{COMMIT}")),
            Some(COMMIT)
        );
        assert_eq!(
            version_commit("0.6.0-alpha.1301+5e7ffe7e89"),
            Some("5e7ffe7e89")
        );
        assert_eq!(version_commit("0.6.0-alpha"), None);
        // Too short to tell one commit from another, and no commit at all.
        assert_eq!(version_commit("0.6.0+5e7"), None);
        assert_eq!(version_commit("0.6.0+danywhere"), None);
    }

    #[test]
    fn a_library_whose_version_names_the_pinned_commit_is_the_pair() {
        assert_eq!(pair("0.6.0-alpha.1301+5e7ffe7e89", None, COMMIT), Ok(()));
        assert_eq!(
            pair(
                &format!("0.6.0-alpha+{COMMIT}"),
                Some(&source(COMMIT)),
                COMMIT
            ),
            Ok(())
        );
    }

    #[test]
    fn a_library_built_without_its_commit_is_the_pair_by_the_file_beside_it() {
        assert_eq!(pair("0.6.0-alpha", Some(&source(COMMIT)), COMMIT), Ok(()));
    }

    #[test]
    fn a_library_of_another_commit_is_refused_and_both_commits_are_named() {
        let by_version = pair("0.6.0-alpha.1283+93f066cb20", None, COMMIT).expect_err("another");
        assert!(by_version.contains("93f066cb20"), "{by_version}");
        assert!(by_version.contains(COMMIT), "{by_version}");

        let by_file = pair("0.6.0-alpha", Some(&source(OTHER)), COMMIT).expect_err("another");
        assert!(by_file.contains(OTHER), "{by_file}");
        assert!(by_file.contains(COMMIT), "{by_file}");

        // The file beside it is wrong although the version fits: the
        // folder is not what the script made.
        assert!(pair(
            &format!("0.6.0-alpha+{COMMIT}"),
            Some(&source(OTHER)),
            COMMIT
        )
        .is_err());
    }

    #[test]
    fn a_library_that_names_no_commit_anywhere_is_refused() {
        let refused = pair("0.6.0-alpha", None, COMMIT).expect_err("no commit");
        assert!(refused.contains("0.6.0-alpha"), "{refused}");
        assert!(refused.contains("SOURCE"), "{refused}");
        assert!(pair("0.6.0-alpha", Some("library build\n"), COMMIT).is_err());
    }

    #[test]
    fn this_crates_own_files_name_one_commit() {
        let pin = check(
            include_str!("../sharplight.lock"),
            include_str!("../Cargo.toml"),
        )
        .expect("sharplight.lock and Cargo.toml agree");
        assert_eq!(pin.commit, env!("SHARPLIGHT_COMMIT"));
        assert_eq!(pin.abi.to_string(), env!("SHARPLIGHT_ABI"));
    }
}
