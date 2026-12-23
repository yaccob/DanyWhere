import { useCallback, useEffect, useRef, useState } from "react";
import { useSettingsScope } from "@/components/settings/profiles/scope/SettingsScope";

/**
 * DanyWhere: the text of a field that is stored once it is left. It follows
 * the stored value, which may change elsewhere (another window, the tray, a
 * refused save), except while somebody types in it: what is typed stays
 * until the field is left, and is what counts then.
 *
 * `type` takes what the person types, `put` any other text the field gets
 * (what it was left with, a value put back), which ends the typing.
 *
 * A page that turns to another profile keeps its fields: the text belongs
 * to the one it was typed for, so the field shows what is stored in the
 * other. `leaveFieldTypedIn` has it stored before.
 */
export const useDraft = (stored: string) => {
  const [draft, setDraft] = useState(stored);
  const typing = useRef(false);
  const scope = useSettingsScope();
  const place = scope?.kind === "profile" ? scope.id : scope?.kind;
  const typedFor = useRef(place);
  useEffect(() => {
    if (typedFor.current !== place) typing.current = false;
    typedFor.current = place;
    if (!typing.current) setDraft(stored);
  }, [stored, place]);
  const type = useCallback((text: string) => {
    typing.current = true;
    setDraft(text);
  }, []);
  const put = useCallback((text: string) => {
    typing.current = false;
    setDraft(text);
  }, []);
  return { draft, type, put };
};

/** Leaves the field somebody types in, which stores its text where it is
 * stored as it is left: for a change of the page that no click or key in
 * the page caused (the tray, a notice), since a field that goes away stores
 * nothing. A button keeps the keyboard's place. */
export const leaveFieldTypedIn = () => {
  const field = document.activeElement;
  if (field instanceof HTMLElement && field.matches("input, textarea"))
    field.blur();
};
