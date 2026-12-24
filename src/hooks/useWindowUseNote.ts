// DanyWhere: tells the backend that somebody works in this window, a key,
// a click, a scroll or a touch, at most every TOLD_EVERY_MS
// (`note_window_use`): a restart into a package Homebrew, apt or dnf
// replaced waits while the window is in use, and goes ahead once it was
// left alone for ten minutes (`updates::replaced::WindowUse`).
import { useEffect } from "react";
import { commands } from "@/bindings";

/** As the core's `WINDOW_USE_TOLD_EVERY`. */
export const TOLD_EVERY_MS = 30_000;

const USES = ["keydown", "pointerdown", "wheel", "touchstart"] as const;

/** Tells of work in `page`, the window's own or that of a frame in it, whose
 * keys and clicks never reach the window around it; what it returns ends
 * that. */
export function noteUseOf(page: Document): () => void {
  let toldAt: number | undefined;
  const used = () => {
    const now = Date.now();
    if (toldAt !== undefined && now - toldAt < TOLD_EVERY_MS) return;
    toldAt = now;
    void commands.noteWindowUse();
  };
  for (const use of USES)
    page.addEventListener(use, used, { capture: true, passive: true });
  return () => {
    for (const use of USES)
      page.removeEventListener(use, used, { capture: true });
  };
}

export function useWindowUseNote(): void {
  useEffect(() => noteUseOf(document), []);
}
