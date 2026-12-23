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
 * `read`: what the stored value was read with, where that is read again after
 * each change. A text stored and at once taken back is no other stored value
 * than before; the new reading alone says that it is gone.
 *
 * `back` is for a text that wasn't stored: the field shows what is, as it is
 * by then. `isTyped` says whether something was typed since the field got its
 * text: a field stored by Enter and then left has nothing more to store.
 *
 * A page that turns to another profile keeps its fields: the text belongs
 * to the one it was typed for, so the field shows what is stored in the
 * other. `goTo` in `App.tsx` leaves the field before
 * (`leaveField`, `lib/fieldSaves.ts`), which stores it there.
 */
export const useDraft = (stored: string, read?: unknown) => {
  const [draft, setDraft] = useState(stored);
  const typing = useRef(false);
  const scope = useSettingsScope();
  const place = scope?.kind === "profile" ? scope.id : scope?.kind;
  const typedFor = useRef(place);
  const now = useRef(stored);
  now.current = stored;
  useEffect(() => {
    if (typedFor.current !== place) typing.current = false;
    typedFor.current = place;
    if (!typing.current) setDraft(stored);
  }, [stored, place, read]);
  const type = useCallback((text: string) => {
    typing.current = true;
    setDraft(text);
  }, []);
  const put = useCallback((text: string) => {
    typing.current = false;
    setDraft(text);
  }, []);
  const back = useCallback(() => put(now.current), [put]);
  const isTyped = useCallback(() => typing.current, []);
  return { draft, type, put, back, isTyped };
};
