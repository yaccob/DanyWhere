// DanyWhere: the setting chosen in the search (`components/SettingsSearch.tsx`)
// on its page: it scrolls into view, lights up for a moment and gets the
// focus. Every row and group says its title (`data-setting-row`,
// `data-setting-group`), so the pages need nothing else for it.
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { viewportHeight } from "@/components/settings/profiles/scope/useJumpHighlight";
import { HIGHLIGHT_MS, scrollBehavior, scrollBlock } from "@/lib/settingJump";
import { prefersReducedMotion } from "@/lib/utils/motion";
import { openModalDialogs } from "@/stores/navigationRequestStore";
import { useSettingHunt } from "@/stores/settingHuntStore";

/** How long a row is waited for: the page Workflow reads its workflow first. */
const HUNT_MS = 10_000;
/** After it the next best title counts too: a page may show a row only once
 * its data is there. */
const NEXT_BEST_AFTER_MS = 800;

const FOCUSABLE = [
  "a[href]",
  "button:not([disabled], [data-explains])",
  "input:not([disabled])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  '[tabindex]:not([tabindex="-1"], [data-explains])',
].join(",");

/** The row or group titled by one of `titles`, the first one that shows. */
const findRow = (titles: readonly string[]): HTMLElement | null => {
  const root =
    openModalDialogs().pop() ??
    document.querySelector("[data-scrolls-page]") ??
    document;
  const all = Array.from(
    root.querySelectorAll<HTMLElement>(
      "[data-setting-row], [data-setting-group]",
    ),
  ).filter((element) => element.getClientRects().length > 0);
  for (const title of titles)
    for (const kind of ["settingRow", "settingGroup"] as const) {
      const row = all.find(({ dataset }) => dataset[kind] === title);
      if (row) return row;
    }
  return null;
};

const dialogIsReady = (row: HTMLElement): boolean => {
  const dialog = row.closest('[role="dialog"]');
  return !dialog || dialog.contains(document.activeElement);
};

/** The control of `row` that gets the focus; the group itself where there is
 * no one control. */
const controlOf = (row: HTMLElement): HTMLElement => {
  if (row.dataset.settingRow === undefined) return row;
  if (row.matches(FOCUSABLE)) return row;
  const control = Array.from(row.querySelectorAll<HTMLElement>(FOCUSABLE)).find(
    (element) => !element.closest("[data-row-action]"),
  );
  return control ?? row;
};

/** Until every key is up, an Enter still held from the search presses
 * nothing: looking for a setting never changes one. */
const holdBackHeldKey = () => {
  const events = ["keydown", "keyup", "pointerdown"] as const;
  const hear = (event: Event) => {
    if (event.type === "keydown" && (event as KeyboardEvent).repeat) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    for (const name of events) window.removeEventListener(name, hear, true);
  };
  for (const name of events) window.addEventListener(name, hear, true);
};

let unlight: (() => void) | null = null;

/** Lights `row` up, and names it for a screen reader while it is lit, which
 * says it before the control in it. */
const light = (row: HTMLElement, title: string) => {
  unlight?.();
  row.dataset.lit = "";
  const named = !row.hasAttribute("role") && !row.matches(FOCUSABLE);
  if (named) {
    row.setAttribute("role", "group");
    row.setAttribute("aria-label", title);
  }
  const off = () => {
    clearTimeout(timer);
    unlight = null;
    delete row.dataset.lit;
    if (!named) return;
    row.removeAttribute("role");
    row.removeAttribute("aria-label");
  };
  const timer = setTimeout(off, HIGHLIGHT_MS);
  unlight = off;
};

const show = (row: HTMLElement) => {
  row.scrollIntoView({
    block: scrollBlock(row.offsetHeight, viewportHeight(row)),
    behavior: scrollBehavior(prefersReducedMotion()),
  });
  light(row, row.dataset.settingRow ?? row.dataset.settingGroup ?? "");
  const control = controlOf(row);
  if (control === row && !row.matches(FOCUSABLE)) row.tabIndex = -1;
  holdBackHeldKey();
  control.focus({ preventScroll: true });
};

/** Shows the setting looked for once the window shows its page, `shownKey`
 * (`locationKey`). Whoever does something else meanwhile keeps the focus. */
export const useFoundSetting = (shownKey: string | null): void => {
  const { t } = useTranslation();
  const hunt = useSettingHunt((state) => state.hunt);
  useEffect(() => {
    if (!hunt || hunt.page !== shownKey) return;
    const { done } = useSettingHunt.getState();
    const titles = hunt.rows.map((key) => t(key));
    let frame = 0;
    let seen: HTMLElement | null = null;
    const look = () => {
      const waited = Date.now() - hunt.askedAt;
      if (waited > HUNT_MS) {
        done();
        return;
      }
      const row = findRow(
        waited > NEXT_BEST_AFTER_MS ? titles : titles.slice(0, 1),
      );
      // A frame later, once the page is laid out; and once a dialog that opened
      // for it took the focus, which it would else take from the row. One that
      // was open already may have lost it with what it showed before.
      if (
        row &&
        row === seen &&
        (dialogIsReady(row) || waited > NEXT_BEST_AFTER_MS)
      ) {
        done();
        show(row);
        return;
      }
      seen = row;
      frame = requestAnimationFrame(look);
    };
    frame = requestAnimationFrame(look);
    const events = ["pointerdown", "keydown", "wheel"] as const;
    const giveUp = (event: Event) => {
      if (event.type === "keydown" && (event as KeyboardEvent).repeat) return;
      done();
    };
    for (const name of events) window.addEventListener(name, giveUp, true);
    return () => {
      cancelAnimationFrame(frame);
      for (const name of events) window.removeEventListener(name, giveUp, true);
    };
  }, [hunt, shownKey, t]);
};
