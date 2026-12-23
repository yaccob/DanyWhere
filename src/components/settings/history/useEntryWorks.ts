// DanyWhere: what the user has under way in History's entries, for as long
// as the page is open: what they type (`entryWork.ts`) and the dictation
// into an instruction (`fieldDictation.ts`). Both stay the same objects, so
// handing them to the rows draws none anew.
import { useEffect, useState } from "react";
import { events } from "@/bindings";
import { holdDrafts } from "@/lib/heldDrafts";
import { EntryWorks } from "./entryWork";
import { FieldDictation } from "./fieldDictation";

/** `text` with `dictated` after it, a space between them. */
export const withDictated = (text: string, dictated: string): string => {
  const before = text.trimEnd();
  return before ? `${before} ${dictated}` : dictated;
};

export const useEntryWorks = (): {
  works: EntryWorks;
  dictation: FieldDictation;
} => {
  const [under] = useState(() => {
    const works = new EntryWorks();
    const dictation = new FieldDictation((id, dictated) =>
      works.change(id, {
        instruction: withDictated(works.of(id).instruction, dictated),
      }),
    );
    return { works, dictation };
  });
  const { works, dictation } = under;

  // What is typed into an entry that doesn't show is in no field: a restart
  // would lose it all the same (`useUnsavedInputNote`).
  useEffect(() => holdDrafts(works), [works]);

  // The dictation's text, or that none came; the page left, the dictation
  // goes its usual way.
  useEffect(() => {
    const unlisten = events.fieldDictation.listen((event) =>
      dictation.end(event.payload.text),
    );
    return () => {
      void unlisten.then((stop) => stop());
      dictation.release();
    };
  }, [dictation]);

  return under;
};
