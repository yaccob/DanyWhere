import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useTranslation } from "react-i18next";
import "./App.css";
import { commands, type EditorView, type Sheet } from "@/bindings";
import { FindBar } from "./components/editor/FindBar";
import { FoundMarks } from "./components/editor/FoundMarks";
import { useEditorFind } from "./components/editor/useEditorFind";
import NoticeChip from "./components/footer/NoticeChip";
import { NoticePanel } from "./components/notices/NoticePanel";
import { Button } from "./components/ui/Button";
import { Input } from "./components/ui/Input";
import { useLanguageDirection } from "./hooks/useLanguageDirection";
import { useOsType } from "./hooks/useOsType";
import { useOwnSelectionNote } from "./hooks/useOwnSelectionNote";
import { useUnsavedInputNote } from "./hooks/useUnsavedInputNote";
import { useWindowKeys } from "./hooks/useWindowKeys";
import { useWindowSearchAsk } from "./stores/windowSearchStore";
import { useWindowUseNote } from "./hooks/useWindowUseNote";
import { keepSheets, type SheetKeeper } from "@/lib/editorSheet";
import {
  editorUndo,
  type Place,
  type Stand,
  type Written,
} from "@/lib/editorUndo";
import { behind } from "@/lib/textFind";
import { textUndoOf } from "@/lib/windowKeys";
import { openModalDialogs } from "@/stores/navigationRequestStore";

/** How long the parts of one "Undo" of the menu bar may take to come: the
 * system can tell several changes of its own for one. */
const ONE_UNDO_MS = 100;

const isEmpty = ({ title, text }: Sheet): boolean => !title && !text;

const whole = ({ title = "", text = "" }: Sheet): Written => ({ title, text });

/** Which way the system goes in its own list of changes, if it does. */
const historyOf = (inputType: string): "undo" | "redo" | null =>
  inputType === "historyUndo"
    ? "undo"
    : inputType === "historyRedo"
      ? "redo"
      : null;

/** A click beside the fields, on a button too, leaves the cursor in the field
 * it is in, as a toolbar does, so a dictation under way still lands there. */
const keepCursor = (event: React.MouseEvent): void => {
  if (!(event.target as Element).closest("input, textarea"))
    event.preventDefault();
};

/** The sheet itself, from what the backend kept. The fields hold what is
 * written, not React; undo and redo are the window's own (`editorUndo`). */
function EditorSheet({
  kept,
  onFind,
}: {
  kept: EditorView;
  /** What the window's ⌘F does. */
  onFind: React.MutableRefObject<(() => void) | null>;
}) {
  const { t } = useTranslation();
  const os = useOsType();
  const title = useRef<HTMLInputElement>(null);
  const text = useRef<HTMLTextAreaElement>(null);
  const keeper = useRef<SheetKeeper | null>(null);
  // Where the cursor was as the text was left.
  const cursor = useRef<[number, number] | null>(null);
  const pressed = useRef(false);
  // The field one wrote in last.
  const lastField = useRef<HTMLElement | null>(null);
  // The place the search went to while the cursor was in its bar. Where the
  // cursor comes back by itself, it goes behind that place: a dictation must
  // not take away what nobody saw selected.
  const unseen = useRef<Place | null>(null);
  const [empty, setEmpty] = useState(isEmpty(kept.sheet));
  const [cleared, setCleared] = useState(kept.cleared);
  const [isKept, setIsKept] = useState(true);
  const [setAside, setSetAside] = useState(kept.set_aside);
  const [undo] = useState(() =>
    editorUndo(whole(kept.sheet), kept.cleared && whole(kept.cleared)),
  );
  // While the page itself writes into the fields, which they tell as typed.
  const writing = useRef(false);
  const composing = useRef(false);
  const lastOfSystem = useRef(-Infinity);

  useEffect(() => {
    const keeping = keepSheets((fine, place) => {
      setIsKept(fine);
      if (place) setSetAside(place);
    });
    keeper.current = keeping;
    return () => keeping.stop();
  }, []);

  // A new start begins at the text's end; from then on the field keeps the
  // cursor where it is.
  useEffect(() => {
    const area = text.current;
    if (!area) return;
    area.focus();
    area.setSelectionRange(area.value.length, area.value.length);
    area.scrollTop = area.scrollHeight;
  }, []);

  /** The next one to come back to a field finds `place` marked there. */
  const leave = useCallback((place: Place) => {
    unseen.current = place;
    lastField.current = place.field === "title" ? title.current : text.current;
    if (place.field === "text") cursor.current = [place.from, place.to];
  }, []);
  const select = useCallback(
    (place: Place) => {
      leave(place);
      const field = place.field === "title" ? title.current : text.current;
      unseen.current = null;
      field?.focus({ preventScroll: true });
      field?.setSelectionRange(place.from, place.to);
    },
    [leave],
  );

  // Closed, the window only hides: opened again, one goes on in the text.
  useEffect(() => {
    const left = () =>
      void getCurrentWindow()
        .isVisible()
        .then((visible) => {
          const area = text.current;
          if (visible || !area) return;
          if (unseen.current) {
            const end = cursor.current?.[1] ?? area.selectionEnd;
            cursor.current = [end, end];
          }
          area.focus();
        });
    window.addEventListener("blur", left);
    return () => window.removeEventListener("blur", left);
  }, []);

  // Where nothing has the focus, as after a notice that had it and is gone,
  // the paste keys of a dictation would write nowhere: the key that comes
  // brings the focus back first, and so does the window coming in front.
  useEffect(() => {
    const backToField = () => {
      if (document.activeElement !== document.body) return;
      if (openModalDialogs().length > 0) return;
      if (unseen.current) select(behind(unseen.current));
      else (lastField.current ?? text.current)?.focus();
    };
    window.addEventListener("keydown", backToField, true);
    window.addEventListener("focus", backToField);
    return () => {
      window.removeEventListener("keydown", backToField, true);
      window.removeEventListener("focus", backToField);
    };
  }, [select]);

  const find = useEditorFind(title, text, whole(kept.sheet), select, leave);
  const { ask, isIn, isOpen, undo: undoSought, written: sheetWritten } = find;
  useEffect(() => {
    onFind.current = ask;
    return () => {
      onFind.current = null;
    };
  }, [ask, onFind]);
  const inTitle = useMemo(
    () => find.places.filter(({ field }) => field === "title"),
    [find.places],
  );
  const inText = useMemo(
    () => find.places.filter(({ field }) => field === "text"),
    [find.places],
  );

  const keep = useCallback(
    (sheet: Written, cleared: Written | null) => {
      setEmpty(isEmpty(sheet));
      setCleared(cleared);
      sheetWritten();
      keeper.current?.keep({ sheet, cleared });
    },
    [sheetWritten],
  );

  /** Both fields as they stood then, the cursor where it was. */
  const show = useCallback(
    ({ sheet, cleared, place }: Stand) => {
      if (!title.current || !text.current) return;
      const field = place.field === "title" ? title.current : text.current;
      // Out of the field and back: only then does it scroll to the cursor.
      field.blur();
      title.current.value = sheet.title;
      text.current.value = sheet.text;
      field.setSelectionRange(place.from, place.to);
      // Its place was one of the text that goes.
      cursor.current = null;
      field.focus();
      keep(sheet, cleared);
    },
    [keep],
  );

  const step = useCallback(
    (does: "undo" | "redo"): boolean => {
      const stand = undo.step(does);
      if (stand) show(stand);
      return stand !== null;
    },
    [show, undo],
  );

  /** The system's own step, by the menu bar: it takes back what was sought
   * while the cursor is in the search's field. */
  const systemStep = useCallback(
    (does: "undo" | "redo", at: number): boolean => {
      const isNew = at - lastOfSystem.current > ONE_UNDO_MS;
      lastOfSystem.current = at;
      return isNew && (isIn() ? undoSought(does) : step(does));
    },
    [isIn, step, undoSought],
  );
  const onSystemStep = useCallback(
    (event: Event) => {
      const does = historyOf((event as InputEvent).inputType);
      if (!does) return;
      event.preventDefault();
      systemStep(does, event.timeStamp);
    },
    [systemStep],
  );

  // What is written, and the menu bar's "Undo" and "Redo", which reach the
  // fields as the system's own: those play its list back onto what stands
  // there now, so the window's step comes in their place.
  useEffect(() => {
    const [name, body] = [title.current, text.current];
    if (!name || !body) return;
    const placeIn = (field: EventTarget | null): Place => {
      const at = field === name ? name : body;
      return {
        field: at === name ? "title" : "text",
        from: at.selectionStart ?? 0,
        to: at.selectionEnd ?? 0,
      };
    };
    const before = (event: InputEvent) => {
      if (writing.current) return;
      if (historyOf(event.inputType)) return onSystemStep(event);
      // What an input method is still about has its cursor inside.
      if (!event.isComposing || !composing.current)
        undo.writingAt(placeIn(event.target));
      composing.current = event.isComposing;
    };
    const written = (event: Event) => {
      if (writing.current) return;
      const { inputType = "" } = event as InputEvent;
      const does = historyOf(inputType);
      if (does) {
        // One that couldn't be stopped.
        const sought = isIn();
        const done = systemStep(does, event.timeStamp);
        if (sought) {
          const { sheet } = undo.now();
          name.value = sheet.title;
          body.value = sheet.text;
        } else if (!done) show(undo.now());
        return;
      }
      // The cursor is behind what was written now.
      cursor.current = null;
      const sheet = { title: name.value, text: body.value };
      undo.wrote(sheet, placeIn(event.target), inputType);
      keep(sheet, null);
    };
    for (const field of [name, body]) {
      field.addEventListener("beforeinput", before as EventListener);
      field.addEventListener("input", written);
    }
    return () => {
      for (const field of [name, body]) {
        field.removeEventListener("beforeinput", before as EventListener);
        field.removeEventListener("input", written);
      }
    };
  }, [isIn, keep, onSystemStep, show, systemStep, undo]);

  const clear = () => {
    const area = text.current;
    if (!area) return;
    writing.current = true;
    area.focus();
    area.select();
    // As if it was typed: the menu bar offers "Undo" for such a change only.
    document.execCommand?.("delete");
    writing.current = false;
    show(undo.clear());
  };

  const onKeyDown = (event: React.KeyboardEvent) => {
    const does = textUndoOf(event.nativeEvent, os);
    if (!does) return;
    event.preventDefault();
    if (isIn()) undoSought(does);
    else step(does);
  };

  return (
    // Every character is kept as it is written: nothing here is a draft.
    <div
      data-not-a-draft
      onKeyDown={onKeyDown}
      onFocus={(event) => {
        const at: EventTarget = event.target;
        if (at !== title.current && at !== text.current) return;
        lastField.current = event.target;
        unseen.current = null;
      }}
      className={`flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-4 ${isOpen ? "[@media(height<240px)]:gap-1.5 [@media(height<240px)]:p-2" : ""}`}
    >
      <div className="flex shrink-0 items-center gap-3">
        <label className="flex min-w-0 flex-1 items-center gap-2 text-sm">
          {/* The smallest window at 200 % has 180 pixels: the title's field
           * needs them. */}
          <span className="shrink-0 text-ink-2 max-[240px]:sr-only">
            {t("editor.title")}
          </span>
          <span className="relative flex min-w-0 max-w-md flex-1">
            {isOpen && (
              <FoundMarks
                field={title}
                text={find.sheet.title}
                found={inTitle}
                at={find.at < inTitle.length ? find.at : -1}
                shows={find.shows}
                className="whitespace-pre px-2 py-1 text-sm font-semibold"
              />
            )}
            <Input
              ref={title}
              type="text"
              dir="auto"
              defaultValue={kept.sheet.title}
              placeholder={t("editor.name")}
              className="relative w-full min-w-0 select-text"
              variant="compact"
            />
          </span>
        </label>
        {cleared ? (
          <Button
            variant="secondary"
            size="sm"
            className="shrink-0 whitespace-nowrap"
            onClick={() => step("undo")}
          >
            {t("editor.undo")}
          </Button>
        ) : (
          <Button
            variant="secondary"
            size="sm"
            className="shrink-0 whitespace-nowrap"
            onClick={clear}
            disabled={empty}
          >
            {t("editor.clear")}
          </Button>
        )}
      </div>
      {(!isKept || setAside) && (
        <p role="alert" className="shrink-0 break-words text-sm text-error">
          {isKept
            ? t("editor.setAside", { file: setAside })
            : t("editor.notSaved")}
        </p>
      )}
      {isOpen && <FindBar find={find} onSystemStep={onSystemStep} />}
      <div
        className={`relative flex min-h-16 flex-1 flex-col ${isOpen ? "[@media(height<240px)]:min-h-14" : ""}`}
      >
        {isOpen && (
          <FoundMarks
            field={text}
            text={find.sheet.text}
            found={inText}
            at={find.at - inTitle.length}
            shows={find.shows}
            className="wrap-break-word whitespace-pre-wrap px-3 py-2 text-base"
          />
        )}
        <textarea
          ref={text}
          dir="auto"
          aria-label={t("editor.text")}
          defaultValue={kept.sheet.text}
          onBlur={({ currentTarget: area }) => {
            cursor.current = [area.selectionStart, area.selectionEnd];
            pressed.current = false;
          }}
          onPointerDown={() => {
            pressed.current = true;
          }}
          onFocus={({ currentTarget: area }) => {
            // A click chooses its own place.
            if (pressed.current) return;
            // WebKit puts it at the top where Tab comes back to the text, right
            // after this event. A click that brings the window in front comes
            // after it too.
            setTimeout(() => {
              if (
                cursor.current &&
                !pressed.current &&
                document.activeElement === area
              )
                area.setSelectionRange(...cursor.current);
            });
          }}
          className="relative min-h-0 w-full flex-1 resize-none select-text rounded-md border border-line-strong bg-wash px-3 py-2 text-base text-text focus:border-logo-primary focus:outline-none"
        />
      </div>
    </div>
  );
}

/** DanyWhere: the editor window: a title and a text one types and dictates
 * as in any other application (user, 2026-12-23). A dictation in it is an
 * entry of History like any other, with the window's title; what is typed
 * stands here only. Made the first time somebody asks for it
 * (`app_ports::windows`); closing hides it. */
export default function EditorWindow() {
  useWindowUseNote();
  useUnsavedInputNote();
  useOwnSelectionNote();
  const find = useRef<(() => void) | null>(null);
  // ⌘F never leaves this window; behind a dialog it does nothing.
  const search = useCallback(() => {
    if (openModalDialogs().length === 0) find.current?.();
    return true;
  }, []);
  useWindowKeys(true, search);
  const direction = useLanguageDirection();
  const [kept, setKept] = useState<EditorView | null>(null);
  // Asked for by macOS's menu bar; once the sheet is there to search in.
  const asked = useWindowSearchAsk((state) => state.asked);
  useEffect(() => {
    if (!asked || !find.current) return;
    useWindowSearchAsk.getState().done();
    search();
  }, [asked, kept, search]);
  useEffect(() => {
    let here = true;
    void commands.getEditorSheet().then((answer) => {
      // Never an empty sheet in its place: that would be kept over it.
      if (here && answer.status === "ok") setKept(answer.data);
    });
    return () => {
      here = false;
    };
  }, []);

  return (
    <>
      <div
        dir={direction}
        onMouseDown={keepCursor}
        className="flex h-screen select-none flex-col overflow-hidden"
      >
        {kept && <EditorSheet kept={kept} onFind={find} />}
        <div className="flex shrink-0 border-t border-line px-4 py-2 text-xs empty:hidden">
          <NoticeChip />
        </div>
      </div>
      <NoticePanel />
    </>
  );
}
