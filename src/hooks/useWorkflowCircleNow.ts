import { useEffect, useState } from "react";
import { commands, events, type WorkflowCircleNow } from "@/bindings";

/**
 * DanyWhere: the circle without a recording the workflow whose keys apply is
 * in now, and whose keys those are; null until it is known. It listens first
 * and then asks, and what was told meanwhile counts.
 */
export const useWorkflowCircleNow = (): WorkflowCircleNow | null => {
  const [now, setNow] = useState<WorkflowCircleNow | null>(null);
  useEffect(() => {
    let current = true;
    let told = false;
    const stop = events.workflowCircleChanged.listen(({ payload }) => {
      told = true;
      setNow(payload.now);
    });
    stop
      .then(() => commands.getWorkflowCircleNow())
      .then((asked) => {
        if (current && !told) setNow(asked ?? null);
      })
      // Without an answer the next change says it.
      .catch(() => {});
    return () => {
      current = false;
      void stop.then((unlisten) => unlisten());
    };
  }, []);
  return now;
};
