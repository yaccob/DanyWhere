//! What DanyWhere sets up without anybody asking, once a server in use
//! offers a model to post-process with, never changes a drawn workflow.

use super::*;
use crate::server_post_process_choice::apply;
use crate::server_protocol::{OfferedLlm, PostProcessOffer};
use crate::sharplight_server::ServerKind;

/// The link to a server opens, as at each start of the app: the settings as
/// `settings_store` leaves them.
fn link_opens(memory: &MemoryFile) -> Option<String> {
    let offer = PostProcessOffer {
        models: vec![OfferedLlm {
            id: "a-model".to_string(),
        }],
        ..PostProcessOffer::default()
    };
    let mut chosen = None;
    crate::settings::update(memory, |settings| {
        settings.server_kind = ServerKind::Sharplight;
        settings.server_enabled = true;
        settings.sharplight_address = "https://example.test/v1".to_string();
        chosen = apply(settings, Some(&offer))?;
        Ok(())
    })
    .unwrap();
    chosen
}

#[test]
fn a_server_s_model_chosen_unasked_leaves_every_drawn_workflow() {
    for mode in [Never, WithInstructionKey, Always] {
        for id in [D, FOLLOWS] {
            let memory = drawn(id, mode, mode != Never);
            let before: Vec<Value> = [D, FOLLOWS].iter().map(|id| stored(&memory, id)).collect();
            let ran = runs_drawn(&memory, id);
            let chosen = link_opens(&memory);
            assert_eq!(chosen.as_deref(), Some("a-model"), "setup: none is chosen");
            let now: Vec<Value> = [D, FOLLOWS].iter().map(|id| stored(&memory, id)).collect();
            let bare =
                |stored: &Value| crate::workflow::edit::bare(&Workflow::from_json(stored).unwrap());
            for (id, (was, is)) in [D, FOLLOWS].iter().zip(before.iter().zip(&now)) {
                let changed = !from_lists_of(was).unwrap().lossless;
                assert!(
                    !changed || bare(was) == bare(is),
                    "{mode:?}: {id} is another"
                );
            }
            let told = differs(&ran, &runs_drawn(&memory, id));
            assert!(told.changed.is_empty() && told.added.is_empty() && told.removed.is_empty());
        }
    }
}
