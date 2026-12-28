//! DanyWhere: where the speech model that is chosen runs. The place belongs
//! to the choice (the user's 680 a): a model that lies here and that the
//! server offers too stands twice in every list, and who takes the line of
//! this computer keeps their voice here, also once a server lets them in.
//!
//! The choice is one string, wherever the settings hold a chosen model
//! (`selected_model`, the note of the person's choices, a workflow's step):
//!
//! - **`this-computer/<id>`**: the catalog's model `<id>`, on this computer.
//!   No audio of a dictation with it goes to a server.
//! - **`<id>`** of the catalog: the server's line, with this computer as the
//!   way back; and every choice made before the place was part of it.
//! - **any other id**: a file of the person's own, which no server knows.
//!
//! One string and no field beside it, so that the place goes wherever the
//! model goes (a profile, its copy and its file, "Undo", the application in
//! front, a redo), and so that a place in the code that forgets about it
//! sends nothing: `catalog::catalog_id` knows no such id, and a server is
//! asked for a model by its catalog id only. What needs the model itself
//! asks [`model_of`]; `ModelManager` does so for every id it is asked for.
//!
//! The windows hold the same rule in `src/lib/modelChoice.ts`; both sides'
//! tests read `model_choice_cases.json`.

use crate::catalog::catalog_id;

/// What a choice for this computer begins with. A file's name holds no "/",
/// so no file of the person's own can be named like it, and no repository of
/// the catalog is.
const HERE: &str = "this-computer/";

/// Whether `choice` is a model of the catalog chosen for this computer.
pub fn stays_here(choice: &str) -> bool {
    choice.starts_with(HERE)
}

/// The model's own id, whichever place `choice` names.
pub fn model_of(choice: &str) -> &str {
    choice.strip_prefix(HERE).unwrap_or(choice)
}

/// `choice` as the log names it: the model, and that it is for this
/// computer.
pub fn for_log(choice: &str) -> String {
    match stays_here(choice) {
        true => format!("{} (for this computer)", model_of(choice)),
        false => choice.to_string(),
    }
}

/// The model `id` chosen for this computer: with the place where a server
/// could know the model, else as it is.
pub fn on_this_computer(id: &str) -> String {
    let id = model_of(id);
    match catalog_id(id) {
        Some(_) => format!("{HERE}{id}"),
        None => id.to_string(),
    }
}

/// Whether no server ever gets a dictation with `choice`: chosen for this
/// computer, or a file of the person's own. Not so where nothing is chosen.
pub fn only_here(choice: &str) -> bool {
    !choice.is_empty() && catalog_id(choice).is_none()
}

/// What is stored when the person takes `choice` from a list: the line of
/// this computer as it is, and a bare id as the server's where the server
/// `offers` the model now or its files aren't here; else it can only have
/// meant this computer, and a server that offers it later doesn't get it.
pub fn taken(choice: &str, offered: bool, files_here: bool) -> String {
    if stays_here(choice) || (files_here && !offered) {
        on_this_computer(choice)
    } else {
        choice.to_string()
    }
}

/// One line of a list of the speech models on this computer (the tray's
/// menu; the windows' lists in `src/lib/modelChoice.ts`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line<'a> {
    /// What is stored when the person takes it.
    pub choice: String,
    pub name: &'a str,
    /// Where it runs, for a model that stands in two lines.
    pub place: Option<Place>,
}

/// The two places a model may stand for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Server,
    Here,
}

/// The lines of the `models` here (id and shown name) while `chosen` is the
/// choice: two for a model the server `offers` too, else one. The line of a
/// model that stands once is `chosen` itself where it is that model, so that
/// taking it once more changes no place.
pub fn lines<'a>(
    models: &'a [(String, String)],
    offers: &dyn Fn(&str) -> bool,
    chosen: &str,
) -> Vec<Line<'a>> {
    let line = |choice: String, name: &'a String, place| Line {
        choice,
        name,
        place,
    };
    let of = |(id, name): &'a (String, String)| {
        if offers(id) {
            return vec![
                line(id.clone(), name, Some(Place::Server)),
                line(on_this_computer(id), name, Some(Place::Here)),
            ];
        }
        let choice = match model_of(chosen) == id {
            true => chosen.to_string(),
            false => on_this_computer(id),
        };
        vec![line(choice, name, None)]
    };
    models.iter().flat_map(of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ULTRA: &str = "handy-computer/parakeet-ultra-gguf/parakeet-ultra-Q8_0.gguf";

    #[test]
    fn both_sides_read_a_choice_alike() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("model_choice_cases.json")).unwrap();
        for case in table["cases"].as_array().unwrap() {
            let choice = case["choice"].as_str().unwrap();
            assert_eq!(stays_here(choice), case["stays_here"], "{choice}");
            assert_eq!(model_of(choice), case["model"], "{choice}");
        }
    }

    #[test]
    fn no_server_knows_a_choice_for_this_computer() {
        assert!(catalog_id(ULTRA).is_some());
        let here = on_this_computer(ULTRA);
        assert_eq!(model_of(&here), ULTRA);
        assert_eq!(catalog_id(&here), None);
        assert_eq!(on_this_computer(&here), here);
        assert!(only_here(&here) && only_here("a-file-of-mine"));
        assert!(!only_here(ULTRA) && !only_here(""));
    }

    #[test]
    fn a_file_of_the_persons_own_needs_no_place() {
        for id in ["a-file-of-mine", ""] {
            assert_eq!(on_this_computer(id), id);
            assert_eq!(taken(id, false, true), id);
        }
    }

    #[test]
    fn a_model_both_have_stands_in_two_lines_and_exactly_one_is_chosen() {
        let own = "a-file-of-mine".to_string();
        let models = [
            (ULTRA.to_string(), "Ultra".to_string()),
            (own.clone(), "Mine".to_string()),
        ];
        let here = on_this_computer(ULTRA);
        for chosen in [ULTRA, here.as_str(), own.as_str()] {
            let both = lines(&models, &|id| id == ULTRA, chosen);
            let choices: Vec<&str> = both.iter().map(|line| line.choice.as_str()).collect();
            assert_eq!(choices, [ULTRA, here.as_str(), own.as_str()]);
            let places: Vec<_> = both.iter().map(|line| line.place).collect();
            assert_eq!(places, [Some(Place::Server), Some(Place::Here), None]);
            assert_eq!(choices.iter().filter(|one| **one == chosen).count(), 1);
            // The server is away: one line, still the chosen one.
            let alone = lines(&models, &|_| false, chosen);
            assert_eq!(alone.len(), 2);
            assert_eq!(alone.iter().filter(|l| l.choice == chosen).count(), 1);
        }
    }

    #[test]
    fn a_bare_id_is_the_servers_only_where_it_can_be() {
        let here = on_this_computer(ULTRA);
        for (choice, offered, files, stored) in [
            (ULTRA, true, true, ULTRA),
            (ULTRA, true, false, ULTRA),
            (ULTRA, false, false, ULTRA),
            (ULTRA, false, true, &here),
            (&here, true, true, &here),
            (&here, false, false, &here),
        ] {
            assert_eq!(taken(choice, offered, files), stored, "{offered} {files}");
        }
    }
}
