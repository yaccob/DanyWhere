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

/** What is stored for `model` on this computer: with its place where a
 * server could know the model, else its id alone (a file of the person's
 * own). */
export const forHere = (model: { id: string; is_custom?: boolean }): string =>
  model.is_custom ? model.id : chosenHere(model.id);

/** Whether no server ever gets a dictation with `choice` (`only_here`):
 * chosen for this computer, or a file of the person's own, which `models`
 * tell. Not so where nothing is chosen. */
export const onlyHere = (
  choice: string,
  models: readonly { id: string; is_custom?: boolean }[],
): boolean =>
  staysHere(choice) || !!models.find((m) => m.id === choice)?.is_custom;

/** One line of a list of the speech models on this computer
 * (`model_choice::lines` for the tray's menu): what is stored when it is
 * taken, its model, and its place where the model stands in two lines. */
export interface ChoiceLine<M> {
  choice: string;
  model: M;
  place: "server" | "here" | null;
}

/** The lines of `models`, all on this computer, while `chosen` is the
 * choice: two for a model the server offers too (`offered`), else one, which
 * is `chosen` itself where it is that model. */
export const choiceLines = <M extends { id: string; is_custom?: boolean }>(
  models: readonly M[],
  offered: readonly string[],
  chosen: string,
): ChoiceLine<M>[] =>
  models.flatMap((model): ChoiceLine<M>[] => {
    const here = forHere(model);
    if (offered.includes(model.id))
      return [
        { choice: model.id, model, place: "server" },
        { choice: here, model, place: "here" },
      ];
    return [
      {
        choice: modelOf(chosen) === model.id ? chosen : here,
        model,
        place: null,
      },
    ];
  });

/** `name` with the place it stands for, in brackets; alone without one. */
export const placedName = (
  t: (key: string, options: { model: string }) => string,
  name: string,
  place: ChoiceLine<unknown>["place"],
): string =>
  place === null
    ? name
    : t(place === "server" ? "tray.modelOnServer" : "tray.modelHere", {
        model: name,
      });
