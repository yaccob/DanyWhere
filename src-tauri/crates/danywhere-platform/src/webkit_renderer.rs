//! Linux WebKitGTK renderer selection.
//!
//! WebKitGTK 2.54 composites only the damaged region of every frame. With the
//! accelerated compositor replaced by the plain shared-memory path
//! (`WEBKIT_DISABLE_DMABUF_RENDERER=1`, the long-standing workaround for GPU
//! crashes — tauri-apps/tauri#9394) each partial frame arrives in a freshly
//! allocated buffer, so every pixel outside the damage is transparent. For a
//! frameless card like Handy's recording overlay only the animated bits (dot,
//! waveform) survive, which reads as a half-transparent ghost overlay.
//!
//! Keeping the compositor and moving its swap chain to shared memory
//! (`WEBKIT_DMABUF_RENDERER_FORCE_SHM=1`) still bypasses DMA-BUF imports, but
//! paints full frames again. The switch exists since WebKitGTK 2.44; older
//! releases predate both it and the damage tracking, so they keep the previous
//! DMA-BUF-disabled workaround.
//!
//! Explicit user configuration always wins: setting either variable in the
//! environment (shell, desktop entry, Nix wrapper) skips this policy.
//!
//! DanyWhere: the variable it chose is named in [`CHOSEN_MARK`] beside it,
//! so a process it starts again (the restart into a package apt or dnf
//! replaced, which may bring another WebKitGTK) chooses anew rather than
//! take DanyWhere's own choice for the person's.

/// DanyWhere: names the variable the policy set, in the environment the
/// process's children inherit.
pub const CHOSEN_MARK: &str = "DANYWHERE_WEBKIT_RENDERER_CHOSEN";

const DISABLE: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
const FORCE_SHM: &str = "WEBKIT_DMABUF_RENDERER_FORCE_SHM";

/// What the policy does to the environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Variables an earlier DanyWhere set, taken away first.
    pub remove: Vec<&'static str>,
    /// The variable set to "1", named in [`CHOSEN_MARK`] too; `None` where
    /// the person set one.
    pub set: Option<&'static str>,
}

/// The policy for WebKitGTK `version` (major, minor) in an environment
/// that `var` reads.
pub fn plan(var: impl Fn(&str) -> Option<String>, version: (u32, u32)) -> Plan {
    let mut remove = Vec::new();
    let ours = var(CHOSEN_MARK);
    if let Some(ours) = ours.as_deref() {
        // Ours only where the mark names a variable that is still set to
        // what DanyWhere set: else the person changed it since.
        for name in [DISABLE, FORCE_SHM] {
            if ours == name && var(name).as_deref() == Some("1") {
                remove.push(name);
            }
        }
        remove.push(CHOSEN_MARK);
    }
    let set_by_person = [DISABLE, FORCE_SHM]
        .into_iter()
        .any(|name| !remove.contains(&name) && var(name).is_some());
    if set_by_person {
        return Plan { remove, set: None };
    }
    let set = if version >= (2, 54) {
        FORCE_SHM
    } else {
        DISABLE
    };
    Plan {
        remove,
        set: Some(set),
    }
}

/// Applies the WebKitGTK renderer policy for the running WebKit version.
///
/// Must run before GTK/WebKit is initialized. No-op outside Linux.
pub fn apply() {
    #[cfg(target_os = "linux")]
    apply_linux();
}

#[cfg(target_os = "linux")]
fn apply_linux() {
    // Preserve explicit overrides (#2166): users pick their value, and
    // packagers (e.g. the Nix wrapper) can pin the renderer themselves.
    // 2.54 repaints only damage, which loses transparent pixels on the
    // non-composited path, so the compositor stays on shared memory there;
    // before the damage tracking the non-composited path is the crash-safe
    // one, so the original workaround stays.
    let (major, minor, _micro) = webkit_version();
    let plan = plan(|name| std::env::var(name).ok(), (major, minor));
    for name in &plan.remove {
        std::env::remove_var(name);
    }
    if let Some(name) = plan.set {
        std::env::set_var(name, "1");
        std::env::set_var(CHOSEN_MARK, name);
        log::debug!("webkit renderer: {major}.{minor} -> {name}=1");
    }
}

/// Version of the WebKitGTK library linked into the process.
#[cfg(target_os = "linux")]
fn webkit_version() -> (u32, u32, u32) {
    // SAFETY: the accessors only read version constants compiled into the
    // WebKitGTK library that wry already links; they neither initialize GTK
    // nor touch any other state.
    unsafe {
        (
            webkit2gtk_sys::webkit_get_major_version(),
            webkit2gtk_sys::webkit_get_minor_version(),
            webkit2gtk_sys::webkit_get_micro_version(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn a_fresh_start_chooses_by_the_version() {
        assert_eq!(
            plan(env(&[]), (2, 54)),
            Plan {
                remove: vec![],
                set: Some(FORCE_SHM)
            }
        );
        assert_eq!(plan(env(&[]), (2, 52)).set, Some(DISABLE));
    }

    #[test]
    fn the_persons_own_choice_wins() {
        for name in [DISABLE, FORCE_SHM] {
            let plan = plan(env(&[(name, "1")]), (2, 54));
            assert_eq!(
                plan,
                Plan {
                    remove: vec![],
                    set: None
                },
                "{name}"
            );
        }
        let plan = plan(env(&[(DISABLE, "0")]), (2, 54));
        assert_eq!(plan.set, None);
    }

    /// The restart after apt brought WebKitGTK 2.54: the old process chose
    /// the non-composited path for 2.52, which 2.54 draws transparent.
    #[test]
    fn a_choice_inherited_from_danywhere_is_made_anew() {
        let inherited = env(&[(DISABLE, "1"), (CHOSEN_MARK, DISABLE)]);
        assert_eq!(
            plan(inherited, (2, 54)),
            Plan {
                remove: vec![DISABLE, CHOSEN_MARK],
                set: Some(FORCE_SHM)
            }
        );
        let same = env(&[(FORCE_SHM, "1"), (CHOSEN_MARK, FORCE_SHM)]);
        assert_eq!(plan(same, (2, 54)).set, Some(FORCE_SHM));
    }

    #[test]
    fn a_value_the_person_changed_after_danywhere_chose_stays() {
        let changed = env(&[(DISABLE, "0"), (CHOSEN_MARK, DISABLE)]);
        assert_eq!(
            plan(changed, (2, 54)),
            Plan {
                remove: vec![CHOSEN_MARK],
                set: None
            }
        );
        // The mark names one, the person set the other.
        let other = env(&[(DISABLE, "1"), (FORCE_SHM, "1"), (CHOSEN_MARK, DISABLE)]);
        assert_eq!(
            plan(other, (2, 54)),
            Plan {
                remove: vec![DISABLE, CHOSEN_MARK],
                set: None
            }
        );
    }
}
