// DanyWhere: the notices above History's list that offer "Undo", in a place
// that is always there, so that none of them moves the list under the mouse:
// a line of one height which holds how long entries stay (`HistoryKeepLine`)
// while there is no notice. The one that ends last shows, the newest as a
// rule; with more of them a button says how many and opens them all over the
// list, where those that end first are the lowest, so that none that ends
// moves another.
import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown } from "lucide-react";
import { useHistoryClearStore } from "@/stores/historyClearStore";
import { useHistoryEntryStore } from "@/stores/historyEntryStore";
import { useHistoryPlaceStore } from "@/stores/historyPlaceStore";
import { useHistoryVersionStore } from "@/stores/historyVersionStore";
import type { EntryWorks } from "./entryWork";
import { HistoryClearNotice } from "./HistoryClearNotice";
import { HistoryEntryNotice } from "./HistoryEntryNotice";
import { HistoryKeepLine } from "./HistoryKeepLine";
import { HistoryPlaceNotice } from "./HistoryPlaceNotice";
import type { TextMatcher } from "./historySearch";
import { HistoryVersionNotice } from "./HistoryVersionNotice";
import { HiddenNotice } from "./UndoNotice";

interface Shown {
  key: string;
  /** When it ends, in the window's clock. */
  expiresAt: number;
  notice: React.ReactNode;
}

export const HistoryNotices: React.FC<{
  works: EntryWorks;
  /** The search's text, if History is searched. */
  matcher: TextMatcher | null;
  /** A deleted entry is back. */
  onEntryBack: (id: number) => void;
}> = ({ works, matcher, onEntryBack }) => {
  const { t } = useTranslation();
  const cleared = useHistoryClearStore((state) => state.notice);
  const entries = useHistoryEntryStore((state) => state.notices);
  const place = useHistoryPlaceStore((state) => state.notice);
  const hidePlace = useHistoryPlaceStore((state) => state.hide);
  const versions = useHistoryVersionStore((state) => state.notices);
  const hideVersion = useHistoryVersionStore((state) => state.hide);

  const all: Shown[] = [];
  if (cleared) {
    all.push({
      key: "clear",
      expiresAt: cleared.expiresAt,
      notice: <HistoryClearNotice notice={cleared} />,
    });
  }
  if (place && !place.away) {
    all.push({
      key: "place",
      expiresAt: place.expiresAt,
      notice: <HistoryPlaceNotice notice={place} />,
    });
  }
  for (const notice of versions) {
    // Its time neither ends nor shows while "Undo" is under way.
    if (notice.away || notice.undoing) continue;
    all.push({
      key: `version-${notice.key}`,
      expiresAt: notice.expiresAt,
      notice: (
        <HistoryVersionNotice notice={notice} works={works} matcher={matcher} />
      ),
    });
  }
  for (const notice of entries) {
    all.push({
      key: `entry-${notice.batch}`,
      expiresAt: notice.expiresAt,
      notice: (
        <HistoryEntryNotice
          notice={notice}
          works={works}
          onBack={onEntryBack}
        />
      ),
    });
  }
  // Of two that end at once the one added later comes first.
  const shown = all.sort((a, b) => a.expiresAt - b.expiresAt).reverse();
  const count = shown.length;

  const [asked, setAsked] = useState(false);
  // Open until it is closed, also with one left: what lies under it would
  // else come under the mouse as another ends.
  const open = asked && count > 0;
  const several = count > 1 || open;
  const box = useRef<HTMLDivElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (count === 0) setAsked(false);
  }, [count]);

  // As high as it ever was while open, for the same reason.
  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    if (open) {
      element.style.minHeight = `${element.offsetHeight}px`;
    } else {
      element.style.minHeight = "";
      element.scrollTop = 0;
    }
  }, [open, count]);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (!box.current?.contains(event.target as Node)) setAsked(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (box.current?.contains(document.activeElement)) {
        toggle.current?.focus();
      }
      setAsked(false);
    };
    // Tab led on to something else, or an arrow key along the rows under
    // them; the focus "Undo" gives an entry leaves them open.
    const onKeyUp = (event: KeyboardEvent) => {
      if (!["Tab", "ArrowDown", "ArrowUp"].includes(event.key)) return;
      if (!box.current?.contains(document.activeElement)) setAsked(false);
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    document.addEventListener("keyup", onKeyUp);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("keyup", onKeyUp);
    };
  }, [open]);

  return (
    // Where the page scrolls as a whole, in a small window with large text,
    // it stays in sight above the list.
    <div
      data-history-notices=""
      className="relative z-30 flex min-h-11 flex-none flex-col justify-center narrow:min-h-14 narrow:low:sticky narrow:low:top-0 narrow:low:bg-background"
    >
      <div className={count > 0 ? "invisible" : ""}>
        <HistoryKeepLine />
      </div>
      {place?.away && (
        <HiddenNotice expiresAt={place.expiresAt} onOver={hidePlace} />
      )}
      {versions
        .filter((notice) => notice.away && !notice.undoing)
        .map((notice) => (
          <HiddenNotice
            key={notice.key}
            expiresAt={notice.expiresAt}
            onOver={() => hideVersion(notice.key)}
          />
        ))}
      {count > 0 && (
        <div
          ref={box}
          className={`absolute inset-x-4 top-0 rounded-lg bg-background narrow:inset-x-0 ${
            open
              ? "max-h-[50vh] overflow-y-auto shadow-lg"
              : "h-11 overflow-hidden narrow:h-14"
          }`}
        >
          {/* Outside the notices: a screen reader reads each of them once
              and not again as their number changes. */}
          {several && (
            <button
              ref={toggle}
              type="button"
              aria-expanded={open}
              aria-label={
                open
                  ? t("settings.history.showLess")
                  : t("settings.models.showMore", { count: count - 1 })
              }
              title={
                open
                  ? t("settings.history.showLess")
                  : t("settings.models.showMore", { count: count - 1 })
              }
              onClick={() => setAsked(!open)}
              className="absolute start-1.5 top-2 z-10 flex h-7 min-w-10 cursor-pointer items-center justify-center rounded-md text-xs tabular-nums text-ink-2 hover:bg-wash focus:outline-hidden focus-visible:ring-2 focus-visible:ring-logo-primary narrow:top-3.5"
            >
              {count > 1 && <span dir="ltr">{`+${count - 1}`}</span>}
              <ChevronDown
                width={14}
                height={14}
                aria-hidden="true"
                className={open ? "rotate-180" : ""}
              />
            </button>
          )}
          <div
            className={`flex flex-col gap-1 ${several ? "[&_[role=status]]:ps-13" : ""}`}
          >
            {shown.map(({ key, notice }, index) => (
              <div
                key={key}
                // Tab leads to those below too, which then show.
                onFocus={index > 0 ? () => setAsked(true) : undefined}
              >
                {notice}
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
};
