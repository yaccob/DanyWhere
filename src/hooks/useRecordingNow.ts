import { useEffect, useState } from "react";
import { commands, events } from "@/bindings";

/** DanyWhere: whether a recording runs now. It listens first and then asks,
 * and what was told meanwhile counts. */
export const useRecordingNow = (): boolean => {
  const [runs, setRuns] = useState(false);
  useEffect(() => {
    let current = true;
    let told = false;
    const stop = events.recordingStateEvent.listen(({ payload }) => {
      told = true;
      setRuns(payload.phase === "started" || payload.phase === "locked");
    });
    stop
      .then(() => commands.isRecording())
      .then((asked) => {
        if (current && !told) setRuns(asked === true);
      })
      // Without an answer the next change says it.
      .catch(() => {});
    return () => {
      current = false;
      void stop.then((unlisten) => unlisten());
    };
  }, []);
  return runs;
};
