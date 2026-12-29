//! The commands from outside (`--toggle-transcription` and SIGUSR2,
//! `--toggle-post-process` and SIGUSR1) as the workflow of the profile
//! that applies now has them: the binding a recording the command starts
//! runs under, by the exit that starts it at rest, and how the command
//! ends a recording, by the exits that end one ([`Origin`]). Whether it
//! does anything says the circle the dictation is in when it comes, by the
//! coordinator's run (`transcription_coordinator::follow`): where that
//! circle has no exit for the command, nothing happens.
//!
//! A workflow with an error never runs ([`Kept::runs`]): then the lists
//! say it, as before there were workflows (`start_keys::remote_toggle`).

use super::checks::phases_of;
pub(crate) use super::checks::Phase;
use super::from_lists::{Made, Origin};
use super::kept::Kept;
use super::model::{Exit, On, Workflow, REST, TOGGLE, TOGGLE_POST_PROCESS};
use crate::end_keys::EndChoice;
use crate::profiles::ProfileValues;

/// A command from outside as the app hands it to the coordinator: its name
/// and what the workflow that applies says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// [`TOGGLE`] or [`TOGGLE_POST_PROCESS`].
    pub name: &'static str,
    /// What it starts a recording under; `None` where it starts none at rest.
    pub binding_id: Option<String>,
    /// How it ends a recording; `None` where it ends none in any circle.
    pub end: Option<EndChoice>,
}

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

/// Whether `exit` is one for the command `name`.
pub(crate) fn is_for(exit: &Exit, name: &str) -> bool {
    exit.on == On::Command && exit.keys.as_deref().map(str::trim) == Some(name)
}

/// What `made` says of the command `name`.
pub fn read(made: &Made, name: &'static str) -> Command {
    let commands = || {
        made.workflow
            .exits
            .iter()
            .filter(move |exit| is_for(exit, name))
            .filter_map(|exit| Some((exit, made.origins.get(&exit.id)?)))
    };
    let binding_id = commands().find_map(|(exit, origin)| match origin {
        Origin::Starts { binding_id } if exit.from == REST => Some(binding_id.clone()),
        _ => None,
    });
    let end = commands().find_map(|(exit, origin)| match origin {
        Origin::Ends(end) if exit.from != REST => Some(end.clone()),
        _ => None,
    });
    Command {
        name,
        binding_id,
        end,
    }
}

/// What the command `name` starts and ends with in `made`; `None` where
/// it starts nothing at rest or ends no recording.
pub fn toggle(made: &Made, name: &'static str) -> Option<Toggle> {
    let command = read(made, name);
    Some(Toggle {
        binding_id: command.binding_id?,
        end: command.end?,
    })
}

/// The command with `post_process` or without in `kept`, the workflow of
/// `values`, the profile that applies now: the workflow's, where it runs,
/// else the lists'.
pub fn command(kept: &Kept, values: &ProfileValues, post_process: bool) -> Command {
    let name = name_of(post_process);
    if kept.runs {
        return read(&kept.made, name);
    }
    let (binding_id, end) = crate::start_keys::remote_toggle(values, post_process).unzip();
    Command {
        name,
        binding_id,
        end,
    }
}

/// Whether the command `name` is drawn where a recording of `workflow` may
/// be that the run doesn't follow, by what is known of it: its phase, and
/// whether a key holds it (`held`), which its circle then waits for. A
/// workflow without such a circle says nothing against the command.
///
/// That is another question than whether a start's key is still down
/// ([`super::states::stays_down`]): where no box waits for its release, the key
/// is down and holds nothing (`held` is false), and the recording stays in that
/// circle once it is up. Left out for the key, that circle's command would end
/// nothing any more.
pub(crate) fn drawn_in(workflow: &Workflow, name: &str, phase: Phase, held: bool) -> bool {
    let waits = |circle: u32| {
        workflow
            .exits_from(circle)
            .any(|exit| matches!(exit.on, On::Release | On::Time))
    };
    let of_phase: Vec<u32> = phases_of(workflow)
        .into_iter()
        .filter(|(_, of)| *of == phase)
        .map(|(circle, _)| circle)
        .collect();
    let mut circles = of_phase.clone();
    circles.retain(|circle| waits(*circle) == held);
    if circles.is_empty() {
        circles = of_phase;
    }
    let drawn = |circle: &u32| workflow.exits_from(*circle).any(|exit| is_for(exit, name));
    circles.is_empty() || circles.iter().any(drawn)
}

/// What a toggle of DanyWhere's own (the button in a field that dictates
/// into it) starts and ends with in `kept`, the workflow of `values`, the
/// profile that applies now: the workflow's, where it runs and still has
/// the command's boxes, else the lists', since the button is no command
/// from outside. It ends what it started wherever the dictation is.
pub fn remote(kept: &Kept, values: &ProfileValues, post_process: bool) -> Option<Toggle> {
    let drawn = if kept.runs {
        toggle(&kept.made, name_of(post_process))
    } else {
        None
    };
    drawn.or_else(|| {
        crate::start_keys::remote_toggle(values, post_process)
            .map(|(binding_id, end)| Toggle { binding_id, end })
    })
}
