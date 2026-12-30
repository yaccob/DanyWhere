//! A change of what a box does is of that box alone, also where the lists have
//! several boxes for its end.

use super::*;
use crate::end_keys::EndChoice;
use crate::workflow::templates::Template;
use crate::workflow::Exit;

/// The settings with the workflow of `template` in the defaults.
fn with_template(template: Template) -> AppSettings {
    let mut settings = three_profiles();
    crate::workflow::stored::apply_template(
        &mut settings,
        DEFAULT_PROFILE_ID,
        template,
        platform(),
    )
    .expect("the template");
    settle(&mut settings, platform(), None);
    settings
}

/// Two boxes of one end, by the lists: a text typed after at one of them, and
/// that one has an end of its own, with the other as it was.
#[test]
fn one_of_two_boxes_of_an_end_gets_an_end_of_its_own() {
    let settings = with_template(Template::OneKeyTapPostProcesses);
    let (made, _) = what_runs(&settings, DEFAULT_PROFILE_ID);
    let ends = |made: &Made| -> Vec<Exit> {
        let exits = made.workflow.exits.iter();
        exits
            .filter(|exit| exit.on != On::Command)
            .filter(|exit| matches!(made.origins.get(&exit.id), Some(Origin::Ends(_))))
            .cloned()
            .collect()
    };
    for exit in ends(&made) {
        let mut next = settings.clone();
        let mut steps = exit.steps.clone();
        let mut text = Step::of(Action::TypeText);
        text.text = Some("!".to_string());
        steps.push(text);
        let id = exit.id.clone();
        let edit = Edit::SetStepsOfEnd { exit: id, steps };
        edit_layer(&mut next, DEFAULT_PROFILE_ID, &edit, platform()).unwrap();
        let (now, source) = what_runs(&next, DEFAULT_PROFILE_ID);
        assert_eq!(source, Source::Stored);
        let groups = crate::workflow::edit::of_end::end_groups(&now.workflow, &now);
        let mine = groups.get(&exit.id);
        assert!(mine.is_some());
        let alike = groups.values().filter(|group| Some(*group) == mine).count();
        assert_eq!(alike, 1, "{} is coupled with another", exit.id);
        // Read apart from the same end after a spoken instruction.
        let were = crate::workflow::edit::of_end::end_groups(&made.workflow, &made);
        let with_it = were.values().filter(|one| Some(*one) == were.get(&exit.id));
        let own = Origin::Ends(EndChoice::OfBox(exit.id.clone()));
        if with_it.count() > 1 {
            assert_eq!(now.origins.get(&exit.id), Some(&own));
        }
    }
}
