import { useCallback, useEffect, useRef, useState } from "react";

/**
 * DanyWhere: the text of a field that is stored once it is left. It follows
 * the stored value, which may change elsewhere (another window, the tray, a
 * refused save), except while somebody types in it: what is typed stays
 * until the field is left, and is what counts then.
 *
 * `type` takes what the person types, `put` any other text the field gets
 * (what it was left with, a value put back), which ends the typing.
 */
export const useDraft = (stored: string) => {
  const [draft, setDraft] = useState(stored);
  const typing = useRef(false);
  useEffect(() => {
    if (!typing.current) setDraft(stored);
  }, [stored]);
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
