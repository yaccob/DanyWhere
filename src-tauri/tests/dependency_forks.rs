//! Every package DanyWhere takes from a fork of its own comes from that fork
//! in `Cargo.lock`, at the commit the manifests pin.
//!
//! Cargo applies a `[patch]` only while the patched version still satisfies
//! what the dependents ask for. When an update makes them ask for a newer
//! version (say a Tauri release that wants a newer `tao`), Cargo locks the
//! registry's version instead, records the patch under `[[patch.unused]]`,
//! prints a warning and builds without the fork's fixes. These tests turn that
//! into a failure, and the same for a `git = …` dependency that moved.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use toml::{Table, Value};

/// Where DanyWhere's own forks live. A fork elsewhere could vanish with
/// another account's branch.
const OWN_FORKS: &str = "https://github.com/yaccob/";

/// The packages the manifests take from DanyWhere's forks today. Adding or
/// dropping a fork is a decision: change this list with it, and the list of
/// forks the release checklist looks at.
/// (tao and tao-macros left with Tauri 2.12, whose tao 0.37 carries both fixes
/// the fork had; tauri-nspanel comes from crates.io since its release 2.1.1;
/// handy-keys came with tap-through hold shortcuts, 2026-12-06.)
const EXPECTED_FORKS: [&str; 2] = ["handy-keys", "hf-hub"];

/// A package a manifest takes from a git repository.
#[derive(Debug, Clone, PartialEq, Eq)]
struct GitPin {
    /// The package's name (a renamed dependency's `package`).
    name: String,
    url: String,
    /// The `rev` the manifest gives, if any.
    rev: Option<String>,
    /// Which manifest and table it comes from, for the messages.
    origin: String,
}

const DEPENDENCY_TABLES: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

/// Every git dependency and git patch of one manifest: the dependency tables
/// at the top, per target and of the workspace, and every `[patch.<source>]`.
fn git_pins(manifest_name: &str, manifest: &Table) -> Vec<GitPin> {
    let mut candidates: Vec<(String, Option<&Value>)> = Vec::new();
    for kind in DEPENDENCY_TABLES {
        candidates.push((kind.to_string(), manifest.get(kind)));
    }
    if let Some(targets) = manifest.get("target").and_then(Value::as_table) {
        for (cfg, target) in targets {
            for kind in DEPENDENCY_TABLES {
                candidates.push((format!("target.'{cfg}'.{kind}"), target.get(kind)));
            }
        }
    }
    candidates.push((
        "workspace.dependencies".to_string(),
        manifest
            .get("workspace")
            .and_then(|w| w.get("dependencies")),
    ));
    if let Some(patches) = manifest.get("patch").and_then(Value::as_table) {
        for (source, patch) in patches {
            candidates.push((format!("patch.{source}"), Some(patch)));
        }
    }

    let mut pins = Vec::new();
    for (path, value) in candidates {
        let Some(table) = value.and_then(Value::as_table) else {
            continue;
        };
        for (key, spec) in table {
            let Some(spec) = spec.as_table() else {
                continue;
            };
            let Some(url) = spec.get("git").and_then(Value::as_str) else {
                continue;
            };
            let name = spec.get("package").and_then(Value::as_str).unwrap_or(key);
            pins.push(GitPin {
                name: name.to_string(),
                url: url.to_string(),
                rev: spec.get("rev").and_then(Value::as_str).map(str::to_string),
                origin: format!("{manifest_name} [{path}]"),
            });
        }
    }
    pins
}

fn is_full_commit(rev: &str) -> bool {
    rev.len() == 40
        && rev
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The `source` Cargo writes into the lockfile for a git dependency pinned by
/// `rev`.
fn locked_source(url: &str, rev: &str) -> String {
    format!("git+{url}?rev={rev}#{rev}")
}

/// One `[[package]]` (or `[[patch.unused]]`) entry: name, version, source.
type LockEntry<'a> = (&'a str, &'a str, Option<&'a str>);

/// The entries of a lockfile's `package` or `patch.unused` array.
fn lock_entries(entries: Option<&Value>) -> Vec<LockEntry<'_>> {
    entries
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(Value::as_table)
                .map(|entry| {
                    let field = |key: &str| entry.get(key).and_then(Value::as_str);
                    (
                        field("name").unwrap_or("?"),
                        field("version").unwrap_or("?"),
                        field("source"),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What is wrong with how `lock` takes the pinned packages; empty when every
/// one comes from its fork at its pinned commit.
fn fork_problems(pins: &[GitPin], lock: &Table) -> Vec<String> {
    let mut problems = Vec::new();
    let packages = lock_entries(lock.get("package"));

    let mut by_name: BTreeMap<&str, Vec<&GitPin>> = BTreeMap::new();
    for pin in pins {
        by_name.entry(pin.name.as_str()).or_default().push(pin);
    }

    for (name, group) in &by_name {
        let pin = group[0];
        if group
            .iter()
            .any(|other| other.url != pin.url || other.rev != pin.rev)
        {
            let all: Vec<String> = group
                .iter()
                .map(|p| {
                    format!(
                        "{} at {} in {}",
                        p.url,
                        p.rev.as_deref().unwrap_or("no rev"),
                        p.origin
                    )
                })
                .collect();
            problems.push(format!("{name} is pinned differently: {}", all.join("; ")));
        }
        for pin in group {
            if !pin.url.starts_with(OWN_FORKS) {
                problems.push(format!(
                    "{name} comes from {} ({}), which is not one of DanyWhere's own forks under {OWN_FORKS}",
                    pin.url, pin.origin
                ));
            }
            if !pin.rev.as_deref().is_some_and(is_full_commit) {
                problems.push(format!(
                    "{name} ({}) is not pinned to a full commit with `rev = \"<40 hex digits>\"`",
                    pin.origin
                ));
            }
        }

        let expected = pin.rev.as_deref().map(|rev| locked_source(&pin.url, rev));
        let locked: Vec<_> = packages.iter().filter(|(n, _, _)| n == name).collect();
        if locked.is_empty() {
            problems.push(format!(
                "Cargo.lock has no package {name}, although {} takes it from {}",
                pin.origin, pin.url
            ));
        }
        for (_, version, source) in locked {
            if source.map(str::to_string) != expected {
                problems.push(format!(
                    "Cargo.lock takes {name} {version} from {}, not from {} at {}",
                    source.unwrap_or("a path"),
                    pin.url,
                    pin.rev.as_deref().unwrap_or("a full commit")
                ));
            }
        }
    }

    for (name, version, source) in &packages {
        if by_name.contains_key(name) {
            continue;
        }
        if let Some(source) = source.filter(|s| s.starts_with("git+")) {
            problems.push(format!(
                "Cargo.lock takes {name} {version} from {source}, a git repository no manifest pins"
            ));
        }
    }

    let unused = lock.get("patch").and_then(|patch| patch.get("unused"));
    for (name, version, source) in lock_entries(unused) {
        problems.push(format!(
            "Cargo has not applied the patch for {name} {version} ({}): what depends on {name} asks for a version the fork does not have",
            source.unwrap_or("a path")
        ));
    }

    problems
}

// ---------------------------------------------------------------------------
// The workspace's real files.

fn workspace_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read_toml(path: &Path) -> Table {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    text.parse::<Table>()
        .unwrap_or_else(|e| panic!("cannot parse {}: {e}", path.display()))
}

/// The root manifest and every member's, named relative to `src-tauri`.
fn workspace_manifests() -> Vec<(String, Table)> {
    let root_path = workspace_dir().join("Cargo.toml");
    let root = read_toml(&root_path);
    let mut manifests = vec![("Cargo.toml".to_string(), root.clone())];
    let members = root
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for member in members {
        let member = member.as_str().expect("workspace member is a string");
        let dirs: Vec<String> = match member.strip_suffix("/*") {
            Some(parent) => {
                let mut found: Vec<String> = std::fs::read_dir(workspace_dir().join(parent))
                    .unwrap_or_else(|e| panic!("cannot list {parent}: {e}"))
                    .map(|entry| entry.expect("directory entry").path())
                    .filter(|path| path.join("Cargo.toml").is_file())
                    .map(|path| format!("{parent}/{}", path.file_name().unwrap().to_string_lossy()))
                    .collect();
                found.sort();
                found
            }
            None => vec![member.to_string()],
        };
        for dir in dirs {
            let name = format!("{dir}/Cargo.toml");
            manifests.push((name.clone(), read_toml(&workspace_dir().join(&name))));
        }
    }
    manifests
}

fn workspace_pins() -> Vec<GitPin> {
    workspace_manifests()
        .iter()
        .flat_map(|(name, manifest)| git_pins(name, manifest))
        .collect()
}

#[test]
fn cargo_lock_takes_every_fork_from_its_pinned_commit() {
    let lock = read_toml(&workspace_dir().join("Cargo.lock"));
    let problems = fork_problems(&workspace_pins(), &lock);
    assert!(
        problems.is_empty(),
        "Cargo.lock does not take DanyWhere's forks as the manifests pin them:\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_manifests_take_exactly_the_expected_forks() {
    let names: BTreeSet<String> = workspace_pins().into_iter().map(|pin| pin.name).collect();
    let expected: BTreeSet<String> = EXPECTED_FORKS.iter().map(|s| s.to_string()).collect();
    assert_eq!(
        names, expected,
        "the set of forks changed: update EXPECTED_FORKS and the release checklist's list of forks"
    );
}

#[test]
fn the_workspace_has_members_and_reads_them_all() {
    let names: Vec<String> = workspace_manifests().into_iter().map(|(n, _)| n).collect();
    assert!(
        names.contains(&"crates/danywhere-transcription/Cargo.toml".to_string()),
        "the member manifests were not read: {names:?}"
    );
}

// ---------------------------------------------------------------------------
// Made-up manifests and lockfiles.

const TAO_URL: &str = "https://github.com/yaccob/tao";
const TAO_REV: &str = "c3bee28c1d446d95f08c95c3b6f8d4bde052b876";
const NSPANEL_URL: &str = "https://github.com/yaccob/tauri-nspanel";
const NSPANEL_REV: &str = "da9c9a8d4eb7f0524a2508988df1a7d9585b4904";

fn parse(text: &str) -> Table {
    text.parse::<Table>().expect("test TOML parses")
}

fn manifest() -> Table {
    parse(&format!(
        r#"
[package]
name = "app"
version = "0.1.0"

[dependencies]
serde = "1"

[target.'cfg(target_os = "macos")'.dependencies]
nspanel = {{ package = "tauri-nspanel", git = "{NSPANEL_URL}", rev = "{NSPANEL_REV}" }}

[patch.crates-io]
tao = {{ git = "{TAO_URL}", rev = "{TAO_REV}" }}
"#
    ))
}

fn git_source(url: &str, rev: &str) -> String {
    format!("git+{url}?rev={rev}#{rev}")
}

/// A lockfile that takes both forks from their pins.
fn good_lock() -> String {
    format!(
        r#"
version = 4

[[package]]
name = "serde"
version = "1.0.228"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "tao"
version = "0.35.3"
source = "{tao}"

[[package]]
name = "tauri-nspanel"
version = "2.1.0"
source = "{nspanel}"
"#,
        tao = git_source(TAO_URL, TAO_REV),
        nspanel = git_source(NSPANEL_URL, NSPANEL_REV),
    )
}

fn problems_for(manifest: &Table, lock: &str) -> Vec<String> {
    fork_problems(&git_pins("Cargo.toml", manifest), &parse(lock))
}

fn assert_reported(problems: &[String], needle: &str) {
    assert!(
        problems.iter().any(|p| p.contains(needle)),
        "expected a problem mentioning {needle:?}, got {problems:?}"
    );
}

#[test]
fn the_pins_of_a_manifest_are_read_from_every_table() {
    let pins = git_pins("Cargo.toml", &manifest());
    let found: BTreeMap<String, (String, Option<String>)> = pins
        .into_iter()
        .map(|pin| (pin.name, (pin.url, pin.rev)))
        .collect();
    assert_eq!(
        found,
        BTreeMap::from([
            (
                "tao".to_string(),
                (TAO_URL.to_string(), Some(TAO_REV.to_string()))
            ),
            (
                "tauri-nspanel".to_string(),
                (NSPANEL_URL.to_string(), Some(NSPANEL_REV.to_string()))
            ),
        ])
    );
}

#[test]
fn a_lockfile_that_takes_every_fork_from_its_pin_passes() {
    assert_eq!(
        problems_for(&manifest(), &good_lock()),
        Vec::<String>::new()
    );
}

/// What Cargo writes when a Tauri update asks for a tao the fork no longer
/// satisfies: tao from crates.io, the patch listed as unused.
#[test]
fn a_patch_cargo_left_unused_is_reported() {
    let lock = good_lock().replace(
        &format!(
            "name = \"tao\"\nversion = \"0.35.3\"\nsource = \"{}\"",
            git_source(TAO_URL, TAO_REV)
        ),
        "name = \"tao\"\nversion = \"0.36.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"",
    ) + &format!(
        "\n[[patch.unused]]\nname = \"tao\"\nversion = \"0.35.3\"\nsource = \"{}\"\n",
        git_source(TAO_URL, TAO_REV)
    );
    let problems = problems_for(&manifest(), &lock);
    assert_reported(&problems, "not applied");
    assert_reported(&problems, "tao 0.36.0");
}

#[test]
fn a_fork_package_locked_from_the_registry_beside_the_fork_is_reported() {
    let lock = good_lock()
        + "\n[[package]]\nname = \"tao\"\nversion = \"0.36.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n";
    let problems = problems_for(&manifest(), &lock);
    assert_reported(&problems, "tao 0.36.0");
}

#[test]
fn a_fork_locked_at_another_commit_is_reported() {
    let other = "0000000000000000000000000000000000000000";
    let lock = good_lock().replace(&git_source(TAO_URL, TAO_REV), &git_source(TAO_URL, other));
    assert_reported(&problems_for(&manifest(), &lock), "tao 0.35.3");
}

#[test]
fn a_fork_missing_from_the_lockfile_is_reported() {
    let lock = good_lock().replace("name = \"tauri-nspanel\"", "name = \"something-else\"");
    assert_reported(&problems_for(&manifest(), &lock), "tauri-nspanel");
}

#[test]
fn a_git_source_no_manifest_pins_is_reported() {
    let lock = good_lock()
        + "\n[[package]]\nname = \"stranger\"\nversion = \"0.1.0\"\nsource = \"git+https://github.com/someone/stranger?branch=main#1111111111111111111111111111111111111111\"\n";
    assert_reported(&problems_for(&manifest(), &lock), "stranger");
}

#[test]
fn a_fork_outside_the_own_account_is_reported() {
    let manifest = parse(
        r#"
[dependencies]
hf-hub = { git = "https://github.com/someone/hf-hub", rev = "fc273554a88ce5f5372c84386a9adf535ba71a1c" }
"#,
    );
    let lock = r#"
[[package]]
name = "hf-hub"
version = "0.4.3"
source = "git+https://github.com/someone/hf-hub?rev=fc273554a88ce5f5372c84386a9adf535ba71a1c#fc273554a88ce5f5372c84386a9adf535ba71a1c"
"#;
    assert_reported(
        &problems_for(&manifest, lock),
        "not one of DanyWhere's own forks",
    );
}

#[test]
fn a_fork_without_a_full_commit_is_reported() {
    let manifest = parse(&format!(
        r#"
[patch.crates-io]
tao = {{ git = "{TAO_URL}", branch = "handy" }}
"#
    ));
    let lock = format!(
        "[[package]]\nname = \"tao\"\nversion = \"0.35.3\"\nsource = \"git+{TAO_URL}?branch=handy#{TAO_REV}\"\n"
    );
    assert_reported(&problems_for(&manifest, &lock), "full commit");
}

#[test]
fn two_manifests_pinning_one_fork_differently_are_reported() {
    let app = manifest();
    let member = parse(&format!(
        r#"
[dependencies]
tauri-nspanel = {{ git = "{NSPANEL_URL}", rev = "0000000000000000000000000000000000000000" }}
"#
    ));
    let mut pins = git_pins("Cargo.toml", &app);
    pins.extend(git_pins("crates/member/Cargo.toml", &member));
    assert_reported(
        &fork_problems(&pins, &parse(&good_lock())),
        "pinned differently",
    );
}
