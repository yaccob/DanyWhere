//! The commands from outside (`--toggle-transcription` and SIGUSR2,
//! `--toggle-post-process` and SIGUSR1) as the workflow of the profile
//! that applies now has them: the binding a recording the command starts
//! runs under, by the exit that starts it at rest, and how the command
//! ends a recording, by the exits that end one ([`Origin`]). The
//! coordinator still decides by its own state whether the command starts
//! or ends; what it starts and ends with comes from here.
//!
//! A workflow with an error never runs ([`Kept::runs`]): then the lists
//! say it, as before there were workflows (`start_keys::remote_toggle`).

use super::from_lists::{Made, Origin};
use super::kept::Kept;
use super::model::{On, REST, TOGGLE, TOGGLE_POST_PROCESS};
use crate::end_keys::EndChoice;
use crate::profiles::ProfileValues;

/// What a command starts a recording under and how it ends one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toggle {
    pub binding_id: String,
    pub end: EndChoice,
}

/// The command's name in a workflow: [`TOGGLE_POST_PROCESS`] with
/// `post_process`, else [`TOGGLE`].
pub fn name_of(post_process: bool) -> &'static str {
    if post_process {
        TOGGLE_POST_PROCESS
    } else {
        TOGGLE
    }
}

/// What the command `name` starts and ends with in `made`; `None` where
/// it starts nothing at rest or ends no recording.
pub fn toggle(made: &Made, name: &str) -> Option<Toggle> {
    let commands = || {
        made.workflow
            .exits
            .iter()
            .filter(move |exit| {
                exit.on == On::Command && exit.keys.as_deref().map(str::trim) == Some(name)
            })
            .filter_map(|exit| Some((exit, made.origins.get(&exit.id)?)))
    };
    let binding_id = commands().find_map(|(exit, origin)| match origin {
        Origin::Starts { binding_id } if exit.from == REST => Some(binding_id.clone()),
        _ => None,
    })?;
    let end = commands().find_map(|(exit, origin)| match origin {
        Origin::Ends(end) if exit.from != REST => Some(end.clone()),
        _ => None,
    })?;
    Some(Toggle { binding_id, end })
}

/// What remote control toggles with in `kept`, the workflow of `values`,
/// the profile that applies now: the workflow's, where it runs, else the
/// lists'.
pub fn remote(kept: &Kept, values: &ProfileValues, post_process: bool) -> Option<Toggle> {
    if kept.runs {
        return toggle(&kept.made, name_of(post_process));
    }
    crate::start_keys::remote_toggle(values, post_process)
        .map(|(binding_id, end)| Toggle { binding_id, end })
}
