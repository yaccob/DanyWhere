import { useEffect, useRef, useState } from "react";
import { commands, events, type DictationPlace } from "@/bindings";
import { useModelStore } from "@/stores/modelStore";

/**
 * DanyWhere: where a dictation with the selected model is transcribed now
 * (`danywhere_core::dictation_place`), as the tray's line says it: asked
 * when the window opens and when the model it shows changes; every other
 * change (the server's link, the sign-in, a download, the settings) the
 * backend tells as `DictationPlaceChanged`. `null` while there is nothing
 * to say. The footer's line shows it, and History says by it why an entry
 * has no text.
 */
export const useDictationPlace = (): DictationPlace | null => {
  const [place, setPlace] = useState<DictationPlace | null>(null);
  const currentModel = useModelStore((store) => store.currentModel);
  // Counts what the backend told, so an answer asked for before a newer
  // event doesn't take that event's place.
  const told = useRef(0);

  useEffect(() => {
    let current = true;
    const toldBefore = told.current;
    Promise.resolve()
      .then(() => commands.getDictationPlace())
      .then((now) => {
        if (current && told.current === toldBefore) setPlace(now ?? null);
      })
      // Without an answer the place stays what it was.
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [currentModel]);

  useEffect(() => {
    const stop = events.dictationPlaceChanged.listen(({ payload }) => {
      told.current += 1;
      setPlace(payload.place);
    });
    return () => {
      stop.then((unlisten) => unlisten());
    };
  }, []);

  return place;
};
