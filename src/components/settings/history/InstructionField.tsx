// DanyWhere: the field for an instruction of one's own when post-processing
// a version in History (user, 2026-11-29), for example "translate it into
// English". It runs with the active prompts of what is in use, a profile or
// the defaults, as a spoken instruction does in a dictation (option i), and
// its hint names neither. The instruction is typed, or
// dictated with the field's microphone button (option b): that starts an
// ordinary dictation whose text comes back into the field instead of being
// pasted (`field_dictation`), so the microphone, sounds, overlay and Escape
// work as in every dictation. What stands in it and the dictation belong to
// the page (`useEntryWorks.ts`), so both go on while another entry shows.
import React, { useEffect, useId, useRef, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";
import { Mic, Square } from "lucide-react";
import { cancelOnEscape } from "@/lib/escapeLayers";
import { notify } from "@/stores/noticeStore";
import { Button } from "../../ui/Button";
import type { FieldDictation } from "./fieldDictation";
import { isSaveShortcut } from "./versions";

const KEYS = "settings.history.instructionField";

export interface InstructionFieldProps {
  /** The entry the instruction is for. */
  entryId: number;
  /** What stands in the field. */
  text: string;
  onChange: (text: string) => void;
  /** The page's dictation into such a field, this one's or another's. */
  dictation: FieldDictation;
  /** The text box, for who opens the field to lead into it. A field that
   * shows again with its entry takes the focus from nobody. */
  boxRef: React.RefObject<HTMLTextAreaElement>;
  /** Post-processes the version shown with `instruction` (trimmed). */
  onRun: (instruction: string) => void;
  /** Closes the field. */
  onCancel: () => void;
}

export const InstructionField: React.FC<InstructionFieldProps> = ({
  entryId,
  text,
  onChange,
  dictation,
  boxRef,
  onRun,
  onCancel,
}) => {
  const { t } = useTranslation();
  const dictatedInto = useSyncExternalStore(
    dictation.subscribe,
    dictation.entry,
  );
  const listening = dictatedInto === entryId;
  const dictating = dictatedInto !== null;
  const fieldRef = useRef<HTMLDivElement>(null);
  const boxId = useId();
  const hintId = useId();
  const instruction = text.trim();

  // Shown again, the caret stands behind what was typed.
  useEffect(() => {
    const box = boxRef.current;
    box?.setSelectionRange(box.value.length, box.value.length);
  }, [boxRef]);

  // The dictation over, the keyboard goes on in the field, unless it is
  // somewhere else by now: in the list, or in another entry's field.
  const listened = useRef(listening);
  useEffect(() => {
    const ended = listened.current && !listening;
    listened.current = listening;
    if (!ended) return;
    const active = document.activeElement;
    if (
      active === null ||
      active === document.body ||
      fieldRef.current?.contains(active)
    ) {
      boxRef.current?.focus({ preventScroll: true });
    }
  }, [listening, boxRef]);

  // Escape closes the field, except during a dictation into this one or
  // another: there Escape ends the dictation, as in every dictation.
  useEffect(() => {
    if (dictating) return;
    return cancelOnEscape(window, onCancel);
  }, [dictating, onCancel]);

  const run = () => {
    if (instruction) onRun(instruction);
  };

  const toggleDictation = async () => {
    if (await dictation.toggle(entryId)) return;
    notify({ cause: "person", title: t(`${KEYS}.dictateFailed`) });
  };

  const micLabel = listening
    ? t(`${KEYS}.stopDictating`)
    : t(`${KEYS}.dictate`);

  return (
    <div ref={fieldRef} className="flex w-full flex-col gap-1.5 pt-1">
      <label htmlFor={boxId} className="text-xs font-medium text-ink-2">
        {t(`${KEYS}.label`)}
      </label>
      <div className="flex items-start gap-1.5">
        <textarea
          ref={boxRef}
          id={boxId}
          value={text}
          rows={2}
          onChange={(event) => onChange(event.target.value)}
          onKeyDown={(event) => {
            if (isSaveShortcut(event)) {
              event.preventDefault();
              run();
            }
          }}
          placeholder={t(`${KEYS}.placeholder`)}
          aria-describedby={hintId}
          className="min-w-0 flex-1 resize-y rounded-md border border-line bg-background px-2 py-1 text-sm focus:outline-none focus:ring-1 focus:ring-logo-primary"
        />
        <button
          type="button"
          onClick={() => void toggleDictation()}
          aria-pressed={listening}
          aria-label={micLabel}
          title={micLabel}
          className={`p-1.5 rounded-md flex items-center justify-center transition-colors cursor-pointer ${
            listening
              ? "text-logo-primary"
              : "text-ink-3 hover:text-logo-primary"
          }`}
        >
          {listening ? (
            <Square width={16} height={16} aria-hidden="true" />
          ) : (
            <Mic width={16} height={16} aria-hidden="true" />
          )}
        </button>
      </div>
      <p id={hintId} className="text-xs text-ink-3">
        {t(`${KEYS}.hint`)}
      </p>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          variant="primary"
          onClick={run}
          disabled={instruction.length === 0}
        >
          {t(`${KEYS}.run`)}
        </Button>
        <Button size="sm" variant="secondary" onClick={onCancel}>
          {t(`${KEYS}.cancel`)}
        </Button>
      </div>
    </div>
  );
};
