// DanyWhere: a function that stays the same one from render to render and
// always runs the newest render's code. A long list hands such functions to
// its rows, so a row whose own values didn't change isn't drawn again
// (`React.memo`). For events only: called while rendering it would still run
// the render before.
import { useCallback, useLayoutEffect, useRef } from "react";

export const useSteady = <Args extends unknown[], Answer>(
  run: (...args: Args) => Answer,
): ((...args: Args) => Answer) => {
  const newest = useRef(run);
  useLayoutEffect(() => {
    newest.current = run;
  });
  return useCallback((...args: Args) => newest.current(...args), []);
};
