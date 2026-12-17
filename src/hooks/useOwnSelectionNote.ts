// DanyWhere: tells the backend what this window has selected, on Linux,
// where the primary selection under Wayland names no owner: a request for
// "Add to Text" or "Add to Context" then knows a selection made here as
// DanyWhere's own (`note_own_selection`). Only a selection that isn't
// empty is told, since the system's selection stays when the window's is
// gone; a password field's never.
import { useEffect } from "react";
import { type } from "@tauri-apps/plugin-os";
import { commands } from "@/bindings";

/** How long the selection has to rest before it is told. */
export const SETTLE_MS = 200;

/** Fields whose selected text the system's selection takes. */
const TEXT_INPUTS = new Set(["text", "search", "url", "tel", "email"]);

/** What this window has selected now: in a text field, its selected
 * part; else the document's selection. */
export function selectedHere(): string {
  const field = document.activeElement;
  if (
    field instanceof HTMLTextAreaElement ||
    (field instanceof HTMLInputElement && TEXT_INPUTS.has(field.type))
  ) {
    const { selectionStart: start, selectionEnd: end } = field;
    if (start !== null && end !== null && end > start)
      return field.value.slice(start, end);
  }
  if (field instanceof HTMLInputElement && field.type === "password") return "";
  return document.getSelection()?.toString() ?? "";
}

export function useOwnSelectionNote(): void {
  useEffect(() => {
    if (type() !== "linux") return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let told = "";
    const changed = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        const text = selectedHere();
        // Gone here: the next selection is told, the same text too, since
        // the backend forgets it once the system's selection is another.
        if (text.trim() === "") {
          told = "";
          return;
        }
        if (text === told) return;
        told = text;
        void commands.noteOwnSelection(text);
      }, SETTLE_MS);
    };
    document.addEventListener("selectionchange", changed);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("selectionchange", changed);
    };
  }, []);
}
