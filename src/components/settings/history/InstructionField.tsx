// DanyWhere: the field for an instruction of one's own when post-processing
// a version in History (user, 2026-11-29), for example "translate it into
// English". It runs with the profile's active prompts, as a spoken
// instruction does in a dictation (option i). The instruction is typed, or
// dictated with the field's microphone button (option b): that starts an
// ordinary dictation whose text comes back into the field instead of being
// pasted (`field_dictation`), so the microphone, sounds, overlay and Escape
// work as in every dictation.
import React, { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Mic, Square } from "lucide-react";
import { commands, events } from "@/bindings";
import { cancelOnEscape } from "@/lib/escapeLayers";
import { notify } from "@/stores/noticeStore";
import { Button } from "../../ui/Button";
import { isSaveShortcut } from "./versions";

const KEYS = "settings.history.instructionField";

export interface InstructionFieldProps {
  /** Post-processes the version shown with `instruction` (trimmed). */
  onRun: (instruction: string) => void;
  /** Closes the field. */
  onCancel: () => void;
}

/** `text` with `dictated` after it, a space between them. */
export const withDictated = (text: string, dictated: string): string => {
  const before = text.trimEnd();
  return before ? `${before} ${dictated}` : dictated;
};

export const InstructionField: React.FC<InstructionFieldProps> = ({
  onRun,
  onCancel,
}) => {
  const { t } = useTranslation();
  const [text, setText] = useState("");
  const [listening, setListening] = useState(false);
  const boxRef = useRef<HTMLTextAreaElement>(null);
  const boxId = useId();
  const hintId = useId();
  const instruction = text.trim();

  useEffect(() => {
    boxRef.current?.focus({ preventScroll: true });
  }, []);

  // The dictation's text, or that none came.
  useEffect(() => {
    const unlisten = events.fieldDictation.listen((event) => {
      setListening(false);
      const dictated = event.payload.text?.trim();
      if (dictated) setText((current) => withDictated(current, dictated));
      boxRef.current?.focus({ preventScroll: true });
    });
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);

  // A field closed while it dictates gives its wait up: the dictation then
  // goes its usual way instead of into a field that is gone.
  const listeningRef = useRef(false);
  useEffect(() => {
    listeningRef.current = listening;
  }, [listening]);
  useEffect(
    () => () => {
      if (listeningRef.current) void commands.releaseFieldDictation();
    },
    [],
  );

  // Escape closes the field, except while it dictates: there Escape ends
  // the dictation, as in every dictation.
  useEffect(() => {
    if (listening) return;
    return cancelOnEscape(window, onCancel);
  }, [listening, onCancel]);

  const run = () => {
    if (instruction) onRun(instruction);
  };

  const toggleDictation = async () => {
    if (listening) {
      await commands.stopFieldDictation();
      return;
    }
    const started = await commands.dictateIntoField();
    if (started.status === "ok") {
      setListening(true);
    } else {
      notify({ cause: "person", title: t(`${KEYS}.dictateFailed`) });
    }
  };

  const micLabel = listening
    ? t(`${KEYS}.stopDictating`)
    : t(`${KEYS}.dictate`);

  return (
    <div className="flex w-full flex-col gap-1.5 pt-1">
      <label htmlFor={boxId} className="text-xs font-medium text-ink-2">
        {t(`${KEYS}.label`)}
      </label>
      <div className="flex items-start gap-1.5">
        <textarea
          ref={boxRef}
          id={boxId}
          value={text}
          rows={2}
          onChange={(event) => setText(event.target.value)}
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
