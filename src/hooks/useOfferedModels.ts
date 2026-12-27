import { useEffect, useState } from "react";
import { commands, events } from "@/bindings";

/** DanyWhere: the speech models the server in use writes text with now, by
 * the ids the app knows them under; none without a session. For the lists
 * outside the page Models, where a model that lies here too stands once for
 * each place (`lib/modelChoice`). Asked while `asking`, and again whenever
 * the place of a dictation may have changed. */
export const useOfferedModels = (asking = true): readonly string[] => {
  const [offered, setOffered] = useState<readonly string[]>([]);
  const [changed, setChanged] = useState(0);
  useEffect(() => {
    const unlisten = events.dictationPlaceChanged.listen(() =>
      setChanged((n) => n + 1),
    );
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);
  useEffect(() => {
    if (!asking) return;
    let current = true;
    void askOfferedModels().then((models) => {
      if (current) setOffered(models);
    });
    return () => {
      current = false;
    };
  }, [asking, changed]);
  return offered;
};

/** The same, asked once; none where nobody answers. */
export const askOfferedModels = async (): Promise<readonly string[]> => {
  try {
    const places = await commands.getModelPlaces(null);
    return places?.server?.models ?? [];
  } catch {
    return [];
  }
};
