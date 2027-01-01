import React, { useEffect, useLayoutEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { X } from "lucide-react";
import { cancelOnEscape } from "@/lib/escapeLayers";
import { leaveField } from "@/lib/fieldSaves";
import { KeyedText } from "@/components/shared/KeyedText";
import { useMoreToScroll } from "@/hooks/useMoreToScroll";
import { Button } from "../../ui/Button";
import { FloatingMenus } from "../../ui/Dropdown";
import { MoreRows } from "../../ui/MoreRows";
import { FIELD_BUTTON } from "./fieldStyle";
import type { Message } from "./useWorkflowChanges";

/** What takes the focus as the field opens by keyboard. */
const FOCUSABLE =
  'button:not([disabled]), input:not([disabled]), [tabindex="0"]';

/**
 * DanyWhere: the small field at a clicked box or circle of the diagram
 * (user, 2026-12-23: "dass man direkt ein Kästchen oder einen Kreis oder
 * was anklickt und dort bearbeiten kann"): its title and cross, what one can
 * change, and what came of a change made in it. `WorkflowPicture` puts it beside
 * the box, and by its title the person puts it elsewhere. What is higher
 * than its place scrolls inside, with an arrow at the edge behind which it
 * goes on, and a list opened in it lies over it.
 */
export const WorkflowField: React.FC<{
  title: string;
  /** The title as it is shown, with the keys in it marked. */
  shown?: string;
  /** What those look like. */
  look?: React.CSSProperties;
  /** Holds a new box, which is there only with "Add": its edge is dashed. */
  draft: boolean;
  onClose: () => void;
  /** Said in its place, with the way back, while a circle of the picture is
   * chosen: the field would cover the circles. */
  line?: { text: string; onStop: () => void } | null;
  /** A field in it records a key: Escape is that one's. */
  capturing: boolean;
  /** Whether it was opened by keyboard and so takes the focus. */
  takesFocus: boolean;
  /** What it held went in and what comes next isn't there yet: it stays as it
   * is, and nothing in it is pressed twice. */
  waits?: boolean;
  message: Message | null;
  /** Said while the diagram is still being drawn after a change. */
  busy?: string | null;
  children: React.ReactNode;
}> = ({
  title,
  shown = title,
  look,
  draft,
  onClose,
  line = null,
  capturing,
  takesFocus,
  waits = false,
  message,
  busy = null,
  children,
}) => {
  const { t } = useTranslation();
  const field = useRef<HTMLElement>(null);
  const [body, more] = useMoreToScroll<HTMLDivElement>();
  // Whether the keys are on something in it: a step taken away takes its
  // button along, and the focus stays in the field.
  const focused = useRef(false);

  const escape = useRef(onClose);
  escape.current = line?.onStop ?? onClose;
  const inPicking = line !== null;
  useEffect(() => {
    if (capturing) return;
    let end = () => {};
    const listen = () => {
      end = cancelOnEscape(window, () => {
        // What is typed is saved, as by every other way out of the field.
        leaveField();
        escape.current();
        // It only ended a part: the next Escape is the field's again.
        if (inPicking) listen();
      });
    };
    listen();
    return () => end();
  }, [capturing, inPicking]);

  // The keyboard goes to the picture while a circle of it is chosen, and
  // then back to the button it began at. Not as the effect before is
  // cleaned up: React puts the focus back where it was before a commit.
  const last = useRef<HTMLElement | null>(null);
  const from = useRef<HTMLElement | null>(null);
  useLayoutEffect(() => {
    if (inPicking) {
      from.current = last.current;
      return;
    }
    from.current?.focus({ preventScroll: true });
    from.current = null;
  }, [inPicking]);

  useEffect(() => {
    if (!takesFocus) return;
    const first = body.current?.querySelector<HTMLElement>(FOCUSABLE);
    (first ?? field.current)?.focus({ preventScroll: true });
  }, [takesFocus]);

  useEffect(() => {
    const away = (event: PointerEvent) => {
      if (!field.current?.contains(event.target as Node))
        focused.current = false;
    };
    document.addEventListener("pointerdown", away, true);
    return () => document.removeEventListener("pointerdown", away, true);
  }, []);
  useLayoutEffect(() => {
    const on = document.activeElement;
    if (focused.current && (on === null || on === document.body))
      field.current?.focus({ preventScroll: true });
  });

  const lowHides = !message?.refused;
  return (
    <section
      ref={field}
      role="dialog"
      aria-label={title}
      aria-busy={busy !== null}
      tabIndex={-1}
      data-testid="workflow-field"
      className={`flex min-h-0 flex-col rounded-lg border border-line-strong bg-background text-sm shadow-lg focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary ${draft ? "border-dashed" : ""}`}
      // The Enter that opened the field, still held down, presses nothing in
      // it.
      onKeyDownCapture={(event) => {
        if (!event.repeat || event.key !== "Enter") return;
        if (!(event.target as Element).closest("button")) return;
        event.preventDefault();
        event.stopPropagation();
      }}
      // A text that Enter stores is left for that; the keyboard stays there.
      onKeyDown={(event) => {
        if (event.key !== "Enter") return;
        const on = document.activeElement;
        if (on === null || on === document.body)
          (event.target as HTMLElement).focus({ preventScroll: true });
      }}
      onFocus={(event) => {
        focused.current = true;
        last.current = event.target;
      }}
      onBlur={(event) => {
        if (
          event.relatedTarget &&
          !field.current?.contains(event.relatedTarget as Node)
        )
          focused.current = false;
      }}
    >
      {line && (
        <div className="flex flex-wrap items-center gap-2 px-3 py-1.5">
          <p role="status">{line.text}</p>
          <Button variant="secondary" size="sm" onClick={line.onStop}>
            {t("settings.workflow.edit.cancel")}
          </Button>
        </div>
      )}
      <div
        data-field-title=""
        className={`${line ? "hidden" : "flex"} touch-none cursor-move select-none items-start justify-between gap-2 px-3 pt-2 pb-1`}
      >
        <p className="min-w-0 font-semibold break-words">
          <KeyedText text={shown} look={look} />
        </p>
        <button
          type="button"
          className={FIELD_BUTTON}
          aria-label={t("settings.workflow.edit.close")}
          title={t("settings.workflow.edit.close")}
          onClick={onClose}
        >
          <X className="size-3.5" aria-hidden="true" />
        </button>
      </div>
      <div
        className={`${line ? "hidden" : "flex"} relative min-h-0 flex-1 flex-col overflow-hidden rounded-b-lg`}
      >
        {/* A row the keys lead to comes to a stop clear of the arrows. */}
        <div
          ref={body}
          data-field-body=""
          // React 18 knows no `inert` and writes only a text.
          {...(waits && { inert: "" })}
          hidden={line !== null}
          className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-contain scroll-py-9 px-3 pb-2"
        >
          <div data-field-content="" className="space-y-2">
            <FloatingMenus.Provider value={true}>
              {children}
            </FloatingMenus.Provider>
          </div>
        </div>
        {more.above && <MoreRows edge="above" />}
        {more.below && <MoreRows edge="below" />}
      </div>
      {(message || busy) && (
        <div
          // In a low window the field has no line to spare for what the picture
          // shows as well; what one can still do there no picture shows, so
          // that stands on one line.
          className={`flex flex-wrap items-baseline gap-x-2 border-t border-line px-3 py-1.5 ${lowHides ? "low:contents" : "low:flex-nowrap"}`}
        >
          <p
            role="status"
            data-testid="workflow-message"
            className={`${message?.refused ? "text-error" : "text-ink-2"} ${lowHides ? "low:sr-only" : ""}`}
          >
            {[message?.text, busy].filter(Boolean).join(" ")}
          </p>
        </div>
      )}
    </section>
  );
};
