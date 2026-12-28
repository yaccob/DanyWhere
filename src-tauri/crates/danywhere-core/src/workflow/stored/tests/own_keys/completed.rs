//! The same over workflows of an older file, completed as they are read and
//! as they are: a person's file is from before either way.

use super::*;
use crate::workflow::complete::{self, testing::switched_on, COMPLETE};

/// What the profile's own end and the defaults' do before the defaults' is
/// renamed onto its keys, after it and once that is undone: in the profile,
/// the defaults and a profile that follows them. A release without a step,
/// all that completing adds, is left out.
fn renamed_and_back(mut rig: Rig, name: &str) -> Vec<[Plays; 2]> {
    let plays = |rig: &Rig, id: &str| {
        rig.plays(id, [BEFORE, KEYS]).map(|plays| {
            plays.map(|way| {
                way.into_iter()
                    .filter(|(_, steps, _)| !steps.is_empty())
                    .collect::<Vec<_>>()
            })
        })
    };
    let everybody = [WORK, DEFAULT_PROFILE_ID, FOLLOWS];
    rig.restart();
    let own = plays(&rig, WORK);
    let mut all: Vec<[Plays; 2]> = everybody.map(|id| plays(&rig, id)).to_vec();
    let undo = rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
    rig.restart();
    for id in everybody {
        let marked = rig.runs(id).workflow.extra.contains_key(COMPLETE);
        assert_eq!(marked, complete::switched_on(), "{name}, {id}");
        all.push(plays(&rig, id));
    }
    assert_eq!(rig.on_keys(WORK, "end_keys", KEYS), [OWN], "{name}");
    assert_eq!(plays(&rig, WORK)[1], own[1], "{name}: the own end");
    rig.edit(DEFAULT_PROFILE_ID, &undo.unwrap()).unwrap();
    rig.restart();
    assert_eq!(plays(&rig, WORK), own, "{name}: undone");
    all.extend(everybody.map(|id| plays(&rig, id)));
    all
}

#[test]
fn an_own_end_stays_its_own_beside_a_renamed_one_whether_completed_or_not() {
    for platform in SYSTEMS {
        for (way, theirs, own) in WAYS {
            let name = format!("{platform:?}, {way}");
            // Laid down with the switch off, as the builds before did.
            let older = || apart(platform, "end_keys", theirs, own);
            let (rig, to_complete) = (older(), older());
            let as_it_is = renamed_and_back(rig, &name);
            switched_on(|| {
                let completed = renamed_and_back(to_complete, &name);
                assert_eq!(completed, as_it_is, "{name}");
            });
        }
    }
}
