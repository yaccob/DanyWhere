import { useEffect, useState } from "react";
import { commands } from "@/bindings";

/**
 * DanyWhere: whether the pieces' adding keys can read a selection on this
 * system (`get_selection_on_request`,
 * `danywhere_core::selection_request::reads_on_request`): macOS and Linux
 * yes, Windows not yet. Null while it isn't known, which the settings
 * take as yes, so nothing is switched off for a moment.
 */
export const useSelectionOnRequest = (): boolean | null => {
  const [reads, setReads] = useState<boolean | null>(null);
  useEffect(() => {
    let current = true;
    Promise.resolve()
      .then(() => commands.getSelectionOnRequest())
      .then((answer) => {
        if (current) setReads(answer);
      })
      .catch(() => undefined);
    return () => {
      current = false;
    };
  }, []);
  return reads;
};
