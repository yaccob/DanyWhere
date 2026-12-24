// DanyWhere: the search in the editor window's sheet: ⌘F (Ctrl+F) opens a bar
// that finds words in the title and the text. The place it is at is the
// selection of its field, as in any text editor: the field shows it once it
// has the cursor, and what is dictated or typed then goes in its place. Where
// nobody saw it selected there, it goes behind it.
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import { useOsType } from "@/hooks/useOsType";
import { editorUndo, type Place, type Written } from "@/lib/editorUndo";
import {
  behind,
  firstPlace,
  nextPlace,
  placeAt,
  placesOf,
  type FindWay,
} from "@/lib/textFind";
import { isComposingKeyEvent } from "@/lib/utils/keyboard";
import { findStepOf, writesText } from "@/lib/windowKeys";
import { openModalDialogs } from "@/stores/navigationRequestStore";

type Field = HTMLInputElement | HTMLTextAreaElement;

export interface EditorFind {
  isOpen: boolean;
  query: string;
  /** Every place found, the title's first, and which one is selected (-1:
   * none). */
  places: Place[];
  at: number;
  /** The sheet the places are in. */
  sheet: Written;
  /** Changes with each ask to bring the place at `at` in sight. */
  shows: number;
  bar: RefObject<HTMLDivElement>;
  field: RefObject<HTMLInputElement>;
  /** ⌘F: opens the bar, or goes back to its field. */
  ask: () => void;
  seek: (query: string, inputType: string) => void;
  step: (way: FindWay) => void;
  close: () => void;
  /** Whether the cursor is in the bar's field. */
  isIn: () => boolean;
  /** One step back or forth in what was sought. */
  undo: (does: "undo" | "redo") => boolean;
  /** Something else stands in the sheet now. */
  written: () => void;
}

/** `select`: puts the cursor into a field of the sheet, `place` marked.
 * `leave`: `place` is to be marked once somebody comes back to its field. */
export function useEditorFind(
  title: RefObject<HTMLInputElement>,
  text: RefObject<HTMLTextAreaElement>,
  kept: Written,
  select: (place: Place) => void,
  leave: (place: Place) => void,
): EditorFind {
  const os = useOsType();
  const bar = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const [isOpen, setIsOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [sheet, setSheet] = useState(kept);
  const [asked, setAsked] = useState(0);
  const [shows, setShows] = useState(0);
  // Where the sheet's cursor is, also while it is in the bar's field.
  const [cursor, setCursor] = useState<Place>(() => ({
    field: "text",
    from: kept.text.length,
    to: kept.text.length,
  }));
  const cursorNow = useRef(cursor);
  // Where the search for what is typed next begins.
  const start = useRef(cursor);
  const [queries] = useState(() => editorUndo({ title: "", text: "" }, null));

  const hold = useCallback((place: Place) => {
    cursorNow.current = place;
    setCursor(place);
  }, []);

  /** The sheet's cursor, asked where it is now. */
  const here = useCallback((): Place => {
    const at = document.activeElement as Field | null;
    if (at && (at === title.current || at === text.current))
      cursorNow.current = {
        field: at === title.current ? "title" : "text",
        from: at.selectionStart ?? 0,
        to: at.selectionEnd ?? 0,
      };
    return cursorNow.current;
  }, [text, title]);

  const written = useCallback(() => {
    setSheet({
      title: title.current?.value ?? "",
      text: text.current?.value ?? "",
    });
    hold(here());
  }, [here, hold, text, title]);

  const isIn = useCallback(
    () => field.current !== null && document.activeElement === field.current,
    [],
  );

  /** The place is the sheet's selection from now on. */
  const go = useCallback(
    (place: Place) => {
      hold(place);
      setShows((now) => now + 1);
      if (bar.current?.contains(document.activeElement)) leave(place);
      else select(place);
    },
    [hold, leave, select],
  );

  const placesNow = useCallback(
    (sought: string) =>
      placesOf(
        {
          title: title.current?.value ?? "",
          text: text.current?.value ?? "",
        },
        sought,
      ),
    [text, title],
  );

  const show = useCallback(
    (sought: string) => {
      setQuery(sought);
      go(firstPlace(placesNow(sought), start.current) ?? start.current);
    },
    [go, placesNow],
  );

  const seek = useCallback(
    (sought: string, inputType: string) => {
      queries.wrote(
        { title: sought, text: "" },
        { field: "title", from: sought.length, to: sought.length },
        inputType,
      );
      show(sought);
    },
    [queries, show],
  );

  const undo = useCallback(
    (does: "undo" | "redo"): boolean => {
      const stand = queries.step(does);
      if (stand) show(stand.sheet.title);
      return stand !== null;
    },
    [queries, show],
  );

  const ask = useCallback(() => {
    if (!isIn()) {
      written();
      const at = here();
      start.current = at;
      const chosen = (
        at.field === "title" ? title.current : text.current
      )?.value
        .slice(at.from, at.to)
        // The field has one line.
        .replace(/\n/g, " ");
      if (chosen) {
        queries.wrote(
          { title: chosen, text: "" },
          { field: "title", from: 0, to: chosen.length },
          "",
        );
        setQuery(chosen);
        setShows((now) => now + 1);
      }
    }
    setIsOpen(true);
    setAsked((now) => now + 1);
  }, [here, isIn, queries, text, title, written]);

  useEffect(() => {
    if (asked === 0) return;
    field.current?.focus();
    field.current?.select();
  }, [asked]);

  const step = useCallback(
    (way: FindWay) => {
      if (!query) return ask();
      if (!isOpen) {
        written();
        setIsOpen(true);
      }
      const place = nextPlace(placesNow(query), here(), way);
      if (!place) return;
      start.current = place;
      go(place);
    },
    [ask, go, here, isOpen, placesNow, query, written],
  );

  const close = useCallback(() => {
    // Asked before the bar goes, which takes its cursor along.
    if (bar.current?.contains(document.activeElement))
      select(cursorNow.current);
    setIsOpen(false);
  }, [select]);

  // Wherever in the window the cursor is.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const way = findStepOf(event, os);
      const closes = isOpen && event.key === "Escape";
      if (!way && !closes) return;
      if (event.defaultPrevented || isComposingKeyEvent(event)) return;
      // A dialog's Escape is its own.
      const behind = openModalDialogs().length > 0;
      if (way || !behind) event.preventDefault();
      if (behind) return;
      if (way) step(way);
      else close();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [close, isOpen, os, step]);

  useEffect(() => {
    if (!isOpen) return;
    // On a button of the bar nothing can be written: it goes into the sheet,
    // and behind the place found, which the sheet doesn't show as selected.
    const toSheet = (event: KeyboardEvent) => {
      if (isIn() || !bar.current?.contains(document.activeElement)) return;
      if (writesText(event)) select(behind(cursorNow.current));
    };
    const moved = () => hold(here());
    window.addEventListener("keydown", toSheet, true);
    document.addEventListener("selectionchange", moved);
    return () => {
      window.removeEventListener("keydown", toSheet, true);
      document.removeEventListener("selectionchange", moved);
    };
  }, [here, hold, isIn, isOpen, select]);

  // Read as the cursor leaves a field: afterwards nobody can ask for it.
  useEffect(() => {
    const fields = [title.current, text.current];
    const left = ({ target }: FocusEvent) => {
      const at = target as Field;
      cursorNow.current = {
        field: at === title.current ? "title" : "text",
        from: at.selectionStart ?? 0,
        to: at.selectionEnd ?? 0,
      };
      start.current = cursorNow.current;
    };
    for (const at of fields)
      at?.addEventListener("blur", left as EventListener);
    return () => {
      for (const at of fields)
        at?.removeEventListener("blur", left as EventListener);
    };
  }, [text, title]);

  const places = useMemo(
    () => (isOpen ? placesOf(sheet, query) : []),
    [isOpen, query, sheet],
  );
  const at = useMemo(() => placeAt(places, cursor), [cursor, places]);

  return {
    isOpen,
    query,
    places,
    at,
    sheet,
    shows,
    bar,
    field,
    ask,
    seek,
    step,
    close,
    isIn,
    undo,
    written,
  };
}
