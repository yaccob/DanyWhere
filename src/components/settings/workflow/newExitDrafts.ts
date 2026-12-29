/**
 * DanyWhere: the exits begun on the page "Workflow" and not added
 * (`useScopedDraft`), one per form of a circle's field. What is begun belongs
 * to the field it was begun in, by the field's opening and never by its
 * circle's number, which the program gives to the next new circle once this
 * one is deleted. It stays until it is added or cancelled: whatever draws the
 * picture anew leaves it, and a field that closes or opens at another part
 * leaves it at its own, whose opening it has again (`useBegunFields.ts`).
 * It ends with that part, with the workflow and with the page (`endDrafts`),
 * which each say so. A form in which something is chosen counts as text typed
 * and not saved (`hasBegun`), so a restart by itself waits for it and one
 * asked for says that it goes.
 */
import { createContext, useContext } from "react";
import type { WorkflowEditing } from "@/bindings";
import { useScopedDraft } from "@/hooks/useScopedDraft";
import type { DrawnCircle } from "@/lib/workflowDiagram/draw";
import {
  changeDrafts,
  draftsOf,
  keepDraft,
  useScopedDrafts,
} from "@/stores/scopedDraftStore";
import { phaseOfCircle } from "./circleFacts";
import type { Renumbered } from "./followPicture";

/** What all their names begin with. */
export const NEW_EXIT_DRAFTS = "workflow/add/";

/** Which opening of the field the forms stand in. */
export const FieldOpening = createContext(0);

/** The form for a key out of a circle without a recording, the one out of
 * any other, the one for a command from outside, and those for where a box
 * leads that gets another action, or loses one, for a tap one of each half,
 * or that is to lead to a new state. */
type Form =
  | "state"
  | "key"
  | "command"
  | "leads"
  | `${"action" | "away"}${"" | "-press" | "-release"}`;

const draftsOfOpening = (opening: number) => `${NEW_EXIT_DRAFTS}${opening}/`;

/** The name of what is begun in `form` of the field around. */
export const useNewExitName = (form: Form): string =>
  `${draftsOfOpening(useContext(FieldOpening))}${form}`;

/** As `useScopedDraft`, for what is begun in `form`; a part that went with a
 * circle or an exit of the workflow (`renumberDrafts`) is as in `fresh`. */
export const useNewExitDraft = <T extends object>(
  form: Form,
  fresh: T,
  unsaved: (form: T) => boolean,
): [T, (next: T | ((now: T) => T)) => void] => {
  const [kept, setKept] = useScopedDraft<T>(useNewExitName(form), fresh, {
    unsaved: (value) => unsaved({ ...fresh, ...value }),
  });
  return [
    { ...fresh, ...kept },
    (next) =>
      setKept(
        typeof next === "function" ? (now) => next({ ...fresh, ...now }) : next,
      ),
  ];
};

/** Whether a form of the field opened as `opening` at `place` waits for its
 * "Add": something is chosen in it, or it is the one for a command, which
 * proposes all of it and is there only once it was asked for (`true`). */
export const useFormWaits = (place: string, opening: number): boolean =>
  useScopedDrafts(({ drafts }) =>
    Object.entries(drafts[place] ?? {}).some(
      ([name, { value, unsaved }]) =>
        name.startsWith(draftsOfOpening(opening)) &&
        (unsaved || value === true),
    ),
  );

/** Whether anything at `place` is begun and not added, in any form. */
export const isAnyBegun = (place: string): boolean =>
  Object.entries(draftsOf(place)).some(
    ([name, { unsaved }]) => name.startsWith(NEW_EXIT_DRAFTS) && unsaved,
  );

/** Whether anything is chosen and not added in a form of the field opened as
 * `opening` at `place`; of all its forms, or of those in `forms`. */
export const holdsBegun = (
  place: string,
  opening: number,
  forms: readonly (Form | "")[] = [""],
): boolean =>
  Object.entries(draftsOf(place)).some(
    ([name, { unsaved }]) =>
      unsaved &&
      forms.some((form) => name.startsWith(draftsOfOpening(opening) + form)),
  );

/** Keeps what the form for a new key out of a circle proposed by itself, once
 * something in it was chosen before, elsewhere: it is a draft as any other. */
export const keepProposed = (
  place: string,
  opening: number,
  form: "state" | "key",
  value: object,
): void => {
  const name = draftsOfOpening(opening) + form;
  if (!draftsOf(place)[name]) keepDraft(place, name, { value, unsaved: true });
};

/** What was begun in the field opened as `opening` at `place` is over. */
export const endDrafts = (place: string, opening: number): void =>
  changeDrafts(place, draftsOfOpening(opening), () => null);

/** The parts of a form that name a circle, and those that name an exit. */
const CIRCLES = ["from", "to", "backTo"];
const EXITS = ["does", "like", "backLike"];

/** The picture was drawn anew, and the program may have numbered the circles
 * and exits otherwise: what is chosen at `place` still names the same ones,
 * and one that is gone is no longer chosen. */
export const renumberDrafts = (
  place: string,
  { circles, exits }: Renumbered,
): void =>
  changeDrafts(place, NEW_EXIT_DRAFTS, (value) => {
    if (typeof value !== "object" || value === null) return value;
    const parts = Object.entries(value).flatMap(([part, was]) => {
      const is = CIRCLES.includes(part)
        ? circles.get(was)
        : EXITS.includes(part)
          ? exits.get(was)
          : undefined;
      // What the workflow before didn't have is no number: a new circle, a
      // step that starts a recording.
      if (is === undefined) return [[part, was]];
      return is === null ? [] : [[part, is]];
    });
    const next: Record<string, unknown> = Object.fromEntries(parts);
    const same = Object.entries(value).every(([part, was]) =>
      Object.is(next[part], was),
    );
    return same ? value : next;
  });

/** Whether no recording runs in `circle`: its field has the form "state". */
export const isIdle = (
  editing: WorkflowEditing,
  { circles }: Pick<DrawnCircle, "circles">,
): boolean => circles.every((one) => phaseOfCircle(editing, one) === "idle");

/** Whether anything in `form` is chosen otherwise than in `fresh`, as it
 * opens. */
export const hasBegun = <T extends object>(form: T, fresh: T): boolean =>
  (Object.keys(fresh) as (keyof T)[]).some((key) => form[key] !== fresh[key]);
