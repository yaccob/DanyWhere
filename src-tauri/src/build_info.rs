//! Which commit a binary was built from.
//!
//! Every package names its commit in `danywhere --version` and in the log's
//! first line, so a bug report or a downloaded package can be matched to the
//! code that made it, and a release whose platforms come from different
//! commits shows (review finding 17).
//!
//! The build script (`build.rs`, `embed_build_commit`) sets
//! `DANYWHERE_BUILD_COMMIT`: the checkout's `git rev-parse HEAD`, or the value
//! of that variable when the build is given one (a build without `.git`, such
//! as Nix's), else `unknown`.

/// The commit this binary was built from: 40 hex digits, or `unknown`.
pub const COMMIT: &str = match option_env!("DANYWHERE_BUILD_COMMIT") {
    Some(commit) => commit,
    None => "unknown",
};

/// The version as `--version` and the log show it, e.g.
/// `0.9.2 (commit 4ad9ecab2…)`.
pub static VERSION_WITH_COMMIT: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| format!("{} (commit {COMMIT})", env!("CARGO_PKG_VERSION")));

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// The commit of the checkout these tests are built from, if git can say.
    fn checkout_commit() -> Option<String> {
        let output = Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        Some(String::from_utf8(output.stdout).ok()?.trim().to_string())
    }

    #[test]
    fn the_binary_names_the_commit_it_was_built_from() {
        let Some(expected) = checkout_commit() else {
            eprintln!("no git checkout here; the commit can't be compared");
            return;
        };
        assert_eq!(COMMIT, expected);
    }

    #[test]
    fn the_commit_is_a_full_hash_or_unknown() {
        assert!(
            COMMIT == "unknown"
                || (COMMIT.len() == 40 && COMMIT.chars().all(|c| c.is_ascii_hexdigit())),
            "not a commit: {COMMIT:?}"
        );
    }

    #[test]
    fn the_version_line_carries_version_and_commit() {
        assert_eq!(
            *VERSION_WITH_COMMIT,
            format!("{} (commit {COMMIT})", env!("CARGO_PKG_VERSION"))
        );
    }
}
