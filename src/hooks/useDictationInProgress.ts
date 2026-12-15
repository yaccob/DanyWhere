import { useEffect, useRef, useState } from "react";
import { commands, events, type DictationInProgress } from "@/bindings";

/**
 * DanyWhere: the dictation between the end of its recording and its
 * History entry (`danywhere_core::dictation_flow::in_progress`): asked when
 * the page opens, every change after that told by the backend as
 * `DictationInProgressChanged`. `null` while none is in progress.
 */
export const useDictationInProgress = (): DictationInProgress | null => {
  const [dictation, setDictation] = useState<DictationInProgress | null>(null);
  // Counts what the backend told, so an answer asked for before a newer
  // event doesn't take that event's place.
  const told = useRef(0);

  useEffect(() => {
    let current = true;
    const toldBefore = told.current;
    Promise.resolve()
      .then(() => commands.getDictationInProgress())
      .then((now) => {
        if (current && told.current === toldBefore) setDictation(now ?? null);
      })
      // Without an answer nothing shows until the next change.
      .catch(() => {});
    return () => {
      current = false;
    };
  }, []);

  useEffect(() => {
    const stop = events.dictationInProgressChanged.listen(({ payload }) => {
      told.current += 1;
      setDictation(payload.dictation);
    });
    return () => {
      stop.then((unlisten) => unlisten());
    };
  }, []);

  return dictation;
};
