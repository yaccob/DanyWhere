// DanyWhere: a list of History's entries with what it holds at once, not
// only after the page is drawn: several things may be told in between.
import { useCallback, useRef, useState } from "react";
import type { HistoryEntry } from "@/bindings";

export type ChangeList = (
  change: (list: HistoryEntry[]) => HistoryEntry[],
) => void;

/** The list to draw, what changes it, and the list as it is now. */
export const useEntryList = (): [
  HistoryEntry[],
  ChangeList,
  { readonly current: HistoryEntry[] },
] => {
  const [list, setList] = useState<HistoryEntry[]>([]);
  const now = useRef(list);
  const change = useCallback<ChangeList>((next) => {
    now.current = next(now.current);
    setList(now.current);
  }, []);
  return [list, change, now];
};
