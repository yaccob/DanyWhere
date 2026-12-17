//! DanyWhere: which program a copy on the clipboard came from, from the
//! process of the clipboard's owner window (Windows: `GetClipboardOwner`),
//! over a port that tests replace ([`Processes`]).
//!
//! A web view's process is no program of the person's: Microsoft Edge
//! WebView2 ([`WEB_VIEW`]) runs the new Outlook's and Teams's windows, and
//! DanyWhere's own, in processes of its own under the application that
//! started it. A copy made there counts as that application's, found by
//! the web view's parents, each of which has to have started before its
//! child (Windows gives a number of a process that ended to a new one, so
//! a parent that started later is another process); where that can't be
//! told, the program is unknown ([`ClipboardOwner::Unknown`]). Every
//! other program is told by its own name, without a look at the
//! computer's other processes.

use super::automation::ClipboardOwner;

/// The program of a WebView2 process, which runs a web view for the
/// application that started it.
pub const WEB_VIEW: &str = "msedgewebview2.exe";

/// How many parents up a web view's application is looked for: a
/// renderer's parent is the web view's browser process, whose parent is
/// the application.
pub const UP_TO: usize = 8;

/// What the system says of one process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessFacts {
    /// Its program's file name.
    pub exe: String,
    /// The process that started it, where known.
    pub parent: Option<u32>,
    /// When it started, in any unit that grows with time; none where it
    /// can't be read.
    pub started: Option<u64>,
}

/// The processes of the computer.
pub trait Processes {
    /// What is known of process `pid`; none where it ended or can't be
    /// read.
    fn facts(&self, pid: u32) -> Option<ProcessFacts>;
}

/// The program of process `pid`, which holds the clipboard; `own`:
/// DanyWhere's process; `exe`: its program as read on its own, where it
/// was, so the processes are asked only for a web view's parents.
pub fn owner_of(
    pid: u32,
    own: u32,
    exe: Option<String>,
    processes: &dyn Processes,
) -> ClipboardOwner {
    if pid == own {
        return danywhere();
    }
    if let Some(exe) = exe.filter(|exe| !exe.eq_ignore_ascii_case(WEB_VIEW)) {
        return program(&exe);
    }
    let Some(mut facts) = processes.facts(pid) else {
        return ClipboardOwner::Unknown;
    };
    for _ in 0..UP_TO {
        if !facts.exe.eq_ignore_ascii_case(WEB_VIEW) {
            return program(&facts.exe);
        }
        let Some(parent) = facts.parent else {
            return ClipboardOwner::Unknown;
        };
        let Some(above) = processes.facts(parent) else {
            return ClipboardOwner::Unknown;
        };
        // A parent that started after its child is another process that
        // got the number of one that ended.
        let older = matches!((above.started, facts.started), (Some(a), Some(c)) if a <= c);
        if !older {
            return ClipboardOwner::Unknown;
        }
        if parent == own {
            return danywhere();
        }
        facts = above;
    }
    ClipboardOwner::Unknown
}

fn danywhere() -> ClipboardOwner {
    ClipboardOwner::Program {
        app_id: String::new(),
        app_name: String::new(),
        own: true,
        frame: None,
    }
}

/// The program `exe`, named as excluded applications name it.
fn program(exe: &str) -> ClipboardOwner {
    let app_name = std::path::Path::new(exe)
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| exe.to_string());
    ClipboardOwner::Program {
        app_id: exe.to_string(),
        app_name,
        own: false,
        frame: None,
    }
}

#[cfg(test)]
mod tests;
