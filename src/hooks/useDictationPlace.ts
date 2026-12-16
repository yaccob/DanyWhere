import { useEffect, useRef, useState } from "react";
import {
  commands,
  events,
  type DictationPlace,
  type LineRecipient,
} from "@/bindings";
import { useModelStore } from "@/stores/modelStore";

/** The one line about a dictation as it would start now: where its speech
 * is transcribed (`null` while there is nothing to say) and whom its text
 * goes to (`danywhere_core::words_go`; empty where it stays here). */
export interface DictationLine {
  place: DictationPlace | null;
  textTo: LineRecipient[];
}

/**
 * DanyWhere: where a dictation with the selected model is transcribed now
 * (`danywhere_core::dictation_place`) and whom its text goes to
 * (`danywhere_core::words_go`), as the tray's line says it: asked when the
 * window opens and when the model it shows changes; every other change the
 * backend tells as `DictationPlaceChanged`, from each look of the tray: the
 * server's link, the sign-in, a download, and each stored change of the
 * settings (the post-processing's provider, model, key and mode, the
 * names' check, the server's post-processing, the profile in use), after
 * which the tray looks again (`tray::AfterChange`). The footer's line shows
 * it.
 */
export const useDictationLine = (): DictationLine => {
  const [line, setLine] = useState<DictationLine>({
    place: null,
    textTo: [],
  });
  const currentModel = useModelStore((store) => store.currentModel);
  // Counts what the backend told, so an answer asked for before a newer
  // event doesn't take that event's place.
  const told = useRef(0);

  useEffect(() => {
    let current = true;
    const toldBefore = told.current;
    Promise.resolve()
      .then(() =>
        Promise.all([
          commands.getDictationPlace(),
          commands.getDictationTextTo(),
        ]),
      )
      .then(([place, textTo]) => {
        if (current && told.current === toldBefore) {
          setLine({ place: place ?? null, textTo: textTo ?? [] });
        }
      })
      // Without an answer the line stays what it was.
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [currentModel]);

  useEffect(() => {
    const stop = events.dictationPlaceChanged.listen(({ payload }) => {
      told.current += 1;
      setLine({ place: payload.place, textTo: payload.text_to ?? [] });
    });
    return () => {
      stop.then((unlisten) => unlisten());
    };
  }, []);

  return line;
};

/**
 * DanyWhere: where a dictation with the selected model is transcribed now
 * ([`useDictationLine`]'s place); `null` while there is nothing to say.
 * History says by it why an entry has no text, the page Server what holds.
 */
export const useDictationPlace = (): DictationPlace | null =>
  useDictationLine().place;
