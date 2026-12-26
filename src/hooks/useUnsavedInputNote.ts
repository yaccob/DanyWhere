// DanyWhere: tells the backend whether this window holds text the person
// typed and nothing saved yet (`note_unsaved_input`), so that a restart
// into a package Homebrew, apt or dnf replaced never takes it: the window
// keeps it while it is shown, closed to the tray or minimized, and only a
// restart would lose it (`updates::replaced::WindowUse`).
//
// No field has to say it holds a draft: a text field typed in counts as
// one until it is gone from the page (its editor closed, saved or
// cancelled), holds again what it held when it was entered, or was emptied
// by the page rather than by a key (an "Add" that saved the word and
// cleared its field; looked at as the page changes and every
// `LOOK_EVERY_MS` while anything is typed). A field that
// saves as it is left or at every change says so with `data-saves-on-blur`
// and counts only while it is being typed in; one whose text is nothing to
// keep (a search box) says so with `data-not-a-draft`, on itself or on an
// element around it. A field that saves by a button and keeps its text
// afterwards (renaming a word list) names what is stored with
// `data-saved-text`: it holds a draft exactly while its text, white space
// at its ends aside, differs from that. A field nobody marked holds the restart up longer than it would
// have to, never shorter. Text a page keeps for a field that isn't there
// now (a profile's, while another profile shows; an entry's in History,
// while another entry shows) counts too, and so does what is begun by a
// choice, without a text (a new exit of the workflow: `lib/heldDrafts.ts`).
//
// The restart, once it took the window off the screen, asks it
// (`UnsavedInputAsked`), and the window answers with what it holds now
// (`answer_unsaved_input`): the answer comes after anything told before,
// however slow the way to the app.
//
// Beside it stands whether a restart the person asks for would lose any of
// it, which its button names: not the text of a field that saves as it is
// left, since that restart has the field left first (`leave_field`), as a
// Quit does (`lib/fieldSaves.ts`).
import { useEffect } from "react";
import { commands, events } from "@/bindings";
import { fieldSaved } from "@/lib/fieldSaves";
import { anyDraftHeld, onDraftsChange } from "@/lib/heldDrafts";

/** The input types somebody types text into. */
const TEXT_TYPES = new Set([
  "",
  "text",
  "search",
  "url",
  "email",
  "number",
  "password",
  "tel",
]);

type Field = HTMLInputElement | HTMLTextAreaElement | HTMLElement;

/** How often typed fields are looked at while any is typed: a page that
 * empties a field after it saved it sends no event of its own. */
const LOOK_EVERY_MS = 500;

function isTextField(target: EventTarget | null): target is Field {
  if (!(target instanceof HTMLElement)) return false;
  if (target instanceof HTMLTextAreaElement) return true;
  if (target instanceof HTMLInputElement)
    return TEXT_TYPES.has((target.getAttribute("type") ?? "").toLowerCase());
  return target.isContentEditable;
}

function textOf(field: Field): string {
  if (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement)
    return field.value;
  return field.textContent ?? "";
}

function marked(field: Field, mark: string): boolean {
  return field.closest(`[${mark}]`) !== null;
}

export function useUnsavedInputNote(): void {
  useEffect(() => {
    // What each field held when it was entered, and the fields typed in.
    const entered = new WeakMap<Field, string>();
    // What each typed field held after its last key.
    const lastTyped = new WeakMap<Field, string>();
    const typed = new Set<Field>();
    let looking: ReturnType<typeof setInterval> | undefined;
    // A window loaded anew holds nothing typed: what the backend heard
    // from the page before (a reload) goes.
    let told = false;
    let toldLost = false;
    void commands.noteUnsavedInput(false, false);

    // Whether a typed field still holds what was typed: not once it is off
    // the page, holds what it held when it was entered, or the page
    // emptied it (no key did: what it holds isn't what the last key left).
    const holdsTyped = (field: Field) => {
      if (!field.isConnected) return false;
      const text = textOf(field);
      const saved = field.getAttribute("data-saved-text");
      if (saved !== null) return text.trim() !== saved.trim();
      if (text === entered.get(field)) return false;
      return !(text === "" && text !== lastTyped.get(field));
    };

    const tell = () => {
      for (const field of typed) {
        if (!holdsTyped(field)) typed.delete(field);
      }
      const inFields = typed.size > 0;
      const held = anyDraftHeld();
      const unsaved = inFields || held;
      const lost =
        held ||
        [...typed].some((field) => !marked(field, "data-saves-on-blur"));
      if (inFields && looking === undefined) {
        looking = setInterval(tell, LOOK_EVERY_MS);
      } else if (!inFields && looking !== undefined) {
        clearInterval(looking);
        looking = undefined;
      }
      if (unsaved === told && lost === toldLost) return;
      told = unsaved;
      toldLost = lost;
      void commands.noteUnsavedInput(unsaved, lost);
    };

    const focusIn = (event: Event) => {
      const field = event.target;
      if (isTextField(field) && !typed.has(field))
        entered.set(field, textOf(field));
    };
    const input = (event: Event) => {
      const field = event.target;
      if (!isTextField(field) || marked(field, "data-not-a-draft")) return;
      const before = entered.get(field);
      lastTyped.set(field, textOf(field));
      if (before !== undefined && textOf(field) === before) typed.delete(field);
      else typed.add(field);
      tell();
    };
    const focusOut = (event: Event) => {
      const field = event.target;
      if (!isTextField(field)) return;
      if (marked(field, "data-saves-on-blur")) {
        typed.delete(field);
        entered.delete(field);
      }
      tell();
    };
    // A field taken off the page (an editor closed) holds nothing more, nor
    // one the page emptied (React writes a controlled field's value into
    // its attribute, and a textarea's into its text).
    const changed = new MutationObserver(() => {
      if (typed.size > 0) tell();
    });
    changed.observe(document.body, {
      childList: true,
      subtree: true,
      characterData: true,
      attributes: true,
      attributeFilter: ["value", "data-saved-text"],
    });

    const asked = events.unsavedInputAsked.listen(async (event) => {
      if (event.payload.leave_field) await fieldSaved();
      tell();
      void commands.answerUnsavedInput(event.payload.asked, told);
    });

    const drafts = onDraftsChange(tell);
    tell();

    document.addEventListener("focusin", focusIn, true);
    document.addEventListener("input", input, true);
    document.addEventListener("focusout", focusOut, true);
    return () => {
      changed.disconnect();
      drafts();
      void asked.then((stop) => stop());
      if (looking !== undefined) clearInterval(looking);
      document.removeEventListener("focusin", focusIn, true);
      document.removeEventListener("input", input, true);
      document.removeEventListener("focusout", focusOut, true);
    };
  }, []);
}
