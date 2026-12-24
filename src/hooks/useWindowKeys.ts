import { useEffect } from "react";
import { events } from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import { saveBeforeQuit } from "@/lib/fieldSaves";
import { pressWindowKey } from "@/lib/windowKeys";

/** DanyWhere: listens for the window's own keys (`lib/windowKeys.ts`) while
 * the window's page is there. Before everything on the page, so that no
 * element that keeps its keys to itself keeps these. And for a Quit, which
 * asks each window first, also one that doesn't show (`QuitAsked`).
 * `search`: the window's own search (`pressWindowKey`), the same function
 * each time. */
export function useWindowKeys(
  pagesShown: boolean,
  search?: () => boolean,
): void {
  const os = useOsType();
  useEffect(() => {
    const onKey = (event: KeyboardEvent) =>
      pressWindowKey(event, os, pagesShown, search);
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [os, pagesShown, search]);
  useEffect(() => {
    const asked = events.quitAsked.listen(() => void saveBeforeQuit());
    return () => void asked.then((stop) => stop());
  }, []);
}
