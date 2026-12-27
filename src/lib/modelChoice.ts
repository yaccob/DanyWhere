/**
 * DanyWhere: where the speech model that is chosen runs (the user's 680 a):
 * the place belongs to the choice. A model of the catalog chosen for this
 * computer is stored as `this-computer/<the model's id>`; its plain id is
 * the choice of the server, with this computer as the way back, or one made
 * before the place was part of it. `danywhere_core::model_choice` holds the
 * same rule and says why; both sides' tests read
 * `src-tauri/crates/danywhere-core/src/model_choice_cases.json`.
 */
const HERE = "this-computer/";

/** Whether `choice` is a model chosen for this computer: its audio never
 * goes to a server. */
export const staysHere = (choice: string): boolean => choice.startsWith(HERE);

/** The model's own id, whichever place `choice` names. */
export const modelOf = (choice: string): string =>
  staysHere(choice) ? choice.slice(HERE.length) : choice;

/** The model `id` chosen for this computer. */
export const chosenHere = (id: string): string =>
  id === "" || staysHere(id) ? id : HERE + id;
