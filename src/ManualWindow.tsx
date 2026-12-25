import { useCallback, useEffect, useRef, useState } from "react";
import "./App.css";
import NoticeChip from "./components/footer/NoticeChip";
import {
  ManualPage,
  type ManualFrame,
  type ManualPlace,
} from "./components/manual/ManualPage";
import { NoticePanel } from "./components/notices/NoticePanel";
import { useLanguageDirection } from "./hooks/useLanguageDirection";
import { useUnsavedInputNote } from "./hooks/useUnsavedInputNote";
import { useWindowKeys } from "./hooks/useWindowKeys";
import { useWindowUseNote } from "./hooks/useWindowUseNote";
import { lastRead } from "@/lib/lastRead";
import { useNavigationRequest } from "@/stores/navigationRequestStore";

/** DanyWhere: the manual window: the user manual with its chapters and its
 * search, beside the settings it explains (user, 2026-12-23). Made the first
 * time somebody asks for it (`app_ports::windows`); closing hides it. Asked
 * for without a chapter it comes where one read last. */
export default function ManualWindow() {
  useWindowUseNote();
  // It has no field of its own, but every window answers a restart.
  useUnsavedInputNote();
  const direction = useLanguageDirection();
  const manual = useRef<ManualFrame>(null);
  const search = useCallback(() => manual.current?.search() ?? false, []);
  useWindowKeys(true, search);

  // Nowhere yet where a chapter waits already: it comes with the effect
  // below, and nothing else is loaded before it.
  const [place, setPlace] = useState<ManualPlace | null>(() =>
    useNavigationRequest.getState().requested ? null : lastRead(),
  );
  /** What its search was asked for last, by a button of another window. */
  const [searched, setSearched] = useState<{ typed: string } | null>(null);
  const requested = useNavigationRequest((s) => s.requested);
  useEffect(() => {
    if (requested?.kind !== "manual") return;
    useNavigationRequest.getState().done();
    const { page, search } = requested;
    if (search !== undefined) setSearched({ typed: search });
    // A new place each time: the same chapter asked for again shows again.
    setPlace((now) => (page ? { page, top: 0 } : (now ?? lastRead())));
  }, [requested]);

  // Once the manual is there to be asked.
  const shown = place !== null;
  useEffect(() => {
    if (searched && shown) manual.current?.search(searched.typed || undefined);
  }, [searched, shown]);

  return (
    <>
      <div
        dir={direction}
        className="flex h-screen select-none flex-col overflow-hidden"
      >
        {place && <ManualPage api={manual} place={place} />}
        <div className="flex shrink-0 border-t border-line px-4 py-2 text-xs empty:hidden">
          <NoticeChip />
        </div>
      </div>
      <NoticePanel />
    </>
  );
}
