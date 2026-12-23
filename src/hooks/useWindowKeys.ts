import { useEffect } from "react";
import { events } from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import { quitOnceSaved } from "@/lib/fieldSaves";
import { pressWindowKey } from "@/lib/windowKeys";

/** DanyWhere: listens for the window's own keys (`lib/windowKeys.ts`) while
 * the app's page is there. Before everything on the page, so that no element
 * that keeps its keys to itself keeps these. And for the Quit of macOS's menu
 * bar, which asks the window first (`QuitAsked`). */
export function useWindowKeys(pagesShown: boolean): void {
  const os = useOsType();
  useEffect(() => {
    const onKey = (event: KeyboardEvent) =>
      pressWindowKey(event, os, pagesShown);
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [os, pagesShown]);
  useEffect(() => {
    const asked = events.quitAsked.listen(() => void quitOnceSaved());
    return () => void asked.then((stop) => stop());
  }, []);
}
