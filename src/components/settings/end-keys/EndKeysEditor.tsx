import React, { useCallback, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, Trash2 } from "lucide-react";
import type { EndKey, LLMPrompt, PostProcessMode } from "@/bindings";
import { Input } from "../../ui/Input";
import { Dropdown } from "../../ui/Dropdown";
import { AppendTextInput, useAppendParts, useAppendWords } from "../AppendText";
import { EndKeyShortcut } from "./EndKeyShortcut";
import { AddKeyButton } from "./AddKeyButton";
import {
  HintIcon,
  KEY_ROW_COLUMNS,
  KEY_ROW_DELETE,
  KEY_ROW_FRAME,
  KEY_ROW_SLOT,
  KeyCap,
  ProblemLines,
  RowMark,
} from "./keyRows";
import type { ShownProblem } from "./describeEndKeyError";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { cancelOnEscape } from "@/lib/escapeLayers";
import { useOsType } from "@/hooks/useOsType";
import { useAccessibility } from "@/hooks/useAccessibility";
import { useSettings } from "@/hooks/useSettings";
import {
  canRemove,
  contextReach,
  endStepWords,
  endSteps,
  nameToStore,
  newEndKey,
  postProcessBox,
  postProcessingOn,
  removeEndKey,
  sendContextHintKey,
  updateEndKey,
  type ContextReach,
  type FormatShortcut,
} from "@/lib/endKeys";
import { holdKeyDefaultName } from "@/lib/startKeys";

/** The three lists of this shape: end shortcuts; hold shortcuts, which
 * end a recording when released; instruction shortcuts, which switch to a
 * spoken instruction during a recording and, held, end it when released
 * (qa 2026-11-26_1810, "Schnittstelle Phase 2"). */
export type EndKeysKind = "end" | "hold" | "instruction";

/** What an entry's box "Post-process" does (`postProcessBox`). */
type PostProcessBox = ReturnType<typeof postProcessBox>;

/** What differs between the three lists: their texts, the ids of new
 * entries and how the backend registers an entry for its capture. */
const KINDS: Record<
  EndKeysKind,
  {
    add: string;
    addPressKeys: string;
    /** Why the last entry can't go; none for a list that may be empty. */
    lastOne: string | null;
    shortcutHint: string;
    idPrefix: string;
    capturePrefix: string;
    /** Whether its entries have the box "Post-process": end and hold
     * shortcuts; an instruction shortcut always asks for it. */
    postProcessBox: boolean;
  }
> = {
  end: {
    add: "settings.endKeys.add",
    addPressKeys: "settings.endKeys.addPressKeys",
    lastOne: "settings.endKeys.lastOne",
    shortcutHint: "settings.endKeys.shortcutHint",
    idPrefix: "end",
    capturePrefix: "end_key",
    postProcessBox: true,
  },
  hold: {
    add: "settings.holdKeys.add",
    addPressKeys: "settings.holdKeys.addPressKeys",
    lastOne: "settings.startKeys.lastOne",
    shortcutHint: "settings.holdKeys.shortcutHint",
    idPrefix: "hold",
    capturePrefix: "hold_key",
    postProcessBox: true,
  },
  instruction: {
    add: "settings.instructionKeys.add",
    addPressKeys: "settings.instructionKeys.addPressKeys",
    // The list may be empty.
    lastOne: null,
    shortcutHint: "settings.instructionKeys.shortcutHint",
    idPrefix: "instruction",
    capturePrefix: "instruction_key",
    postProcessBox: false,
  },
};

interface EndKeysEditorProps {
  /** The entries, in their order. */
  value: EndKey[];
  /** The changed list. */
  onChange: (next: EndKey[]) => Promise<void> | void;
  /** End shortcuts (the default), hold or instruction shortcuts. */
  kind?: EndKeysKind;
  /** Whether an entry may go; by default while another stays. Hold
   * shortcuts may go while a start or hold shortcut stays, instruction
   * shortcuts always. */
  removable?: boolean;
  /** The grey lines of an entry: which other lists have its keys. Behind
   * the info icon of its row, and under its open editor. */
  hintsOf?: (entry: EndKey) => string[];
  /** What is wrong with an entry, shown under its row, open or not. */
  problemsOf?: (entry: EndKey) => ShownProblem[];
  disabled?: boolean;
}

/**
 * DanyWhere: the list of end shortcuts (end_keys.rs, qa 2026-11-22_2134),
 * of hold or of instruction shortcuts (qa 2026-11-26_1810), each with its
 * name, its own key combination, its "Append" field, and whether it sends
 * context and the Collected Context ("Send Collected Context"), each of
 * which counts only when the dictation is post-processed, so the two boxes
 * show only where they can have an effect (`contextReach`): where that is
 * only after an instruction shortcut, a sentence under them says so, and
 * where they can't, a hidden box keeps what is stored. An end
 * or hold shortcut has the box "Post-process" (sidecar qa 2026-12-06_0545,
 * question 1 (a)), which counts while the mode of the level being edited
 * is "On Request"; with "Never" or "Always" it is greyed out and says why.
 * An instruction shortcut has none: it always asks. Without a name
 * of its own an end or instruction shortcut is called by its combination,
 * a hold shortcut "<keys> held" (an instruction shortcut works tapped too,
 * so "held" misled; user, 2026-11-28). A controlled component: the list
 * comes in and a changed one goes out, so it can edit the defaults or a
 * profile's own list alike.
 *
 * Each entry is one compact row (sidecar qa
 * 2026-12-02_2350_einstellungen-struktur-vorschlaege, V2): its name, what
 * follows, its combination, its mark and rightmost its delete button, as
 * in every list (sidecar qa 2026-12-06_0545, question 3). What follows an
 * end or hold shortcut is the sequence of its steps (user, 2026-12-11,
 * 271 a): "Post-process: Auf Englisch ▸ Insert ▸ The ↩ key", the first
 * where it is post-processed without an instruction shortcut
 * (`endKeyPostProcesses`, which a mark said before); an instruction
 * shortcut's row says only what is appended, since it always asks for
 * post-processing. The mark "Context" shows where context goes along
 * without an instruction shortcut (user, 2026-12-06; `contextReach`). An
 * end or hold shortcut's editor has, beside its box "Post-process", the
 * prompt of the library it post-processes with
 * (272 a), and "Append" takes several key presses. A click on the
 * row opens its editor below it, one at a time; a second click or Escape
 * closes it. A new entry opens with its name field focused. Hints wait
 * behind the row's info icon; problems show under the row even while it
 * is closed.
 */
export const EndKeysEditor: React.FC<EndKeysEditorProps> = ({
  value,
  onChange,
  kind = "end",
  removable,
  hintsOf,
  problemsOf,
  disabled = false,
}) => {
  const { t } = useTranslation();
  const osType = useOsType();
  const { runsWithoutAccessibility } = useAccessibility();
  const { getSetting } = useSettings();
  // Where the selected text goes along, which differs by system.
  const contextHint = t(sendContextHintKey(osType, runsWithoutAccessibility));
  const texts = KINDS[kind];
  // The mode of the level being edited (the page's scope: the defaults or
  // a profile) says what the box "Post-process" does; instruction keys
  // have none.
  const mode = getSetting("post_process_mode");
  const box = texts.postProcessBox ? postProcessBox(mode) : null;
  // The prompt library all profiles share, for an end's own prompt.
  const library = getSetting("post_process_prompts") ?? [];
  // The level's instruction shortcuts, after which an end or hold shortcut
  // without its box sends context with "On Request"; for the instruction
  // shortcuts' own list, the list being edited.
  const instructionKeys =
    (kind === "instruction" ? value : getSetting("instruction_keys")) ?? [];
  const format = useCallback<FormatShortcut>(
    (keys) => formatKeyCombination(keys, osType, t),
    [osType, t],
  );
  const followed = useCallback(
    (entry: EndKey) =>
      kind === "hold"
        ? holdKeyDefaultName(entry, format, (shortcut) =>
            t("settings.endKeys.held", { shortcut }),
          )
        : format(entry.shortcut),
    [kind, format, t],
  );
  const change = (id: string, part: Partial<EndKey>) =>
    onChange(updateEndKey(value, id, part));
  const mayGo = removable ?? canRemove(value);

  // The open row, if any; a new entry's before it arrives from the backend.
  const [openId, setOpenId] = useState<string | null>(null);
  // The new entry whose name field takes the focus once it shows.
  const [focusNameOf, setFocusNameOf] = useState<string | null>(null);
  // A combination is being recorded: Escape belongs to it, not to the row.
  const [capturing, setCapturing] = useState(false);
  const toggles = useRef(new Map<string, HTMLButtonElement>());
  const openShows = openId !== null && value.some((e) => e.id === openId);

  // Escape closes the open row and gives the focus back to it; heard on the
  // window like a dropdown's (`cancelOnEscape`), so an open list in the
  // editor closes first.
  useEffect(() => {
    if (!openShows || capturing || openId === null) return;
    const id = openId;
    return cancelOnEscape(window, () => {
      setOpenId(null);
      toggles.current.get(id)?.focus();
    });
  }, [openShows, capturing, openId]);

  const toggle = (id: string) => {
    setFocusNameOf(null);
    setOpenId((open) => (open === id ? null : id));
  };

  return (
    <div className="flex flex-col divide-y divide-line">
      {value.length > 0 && (
        <ul className="flex flex-col divide-y divide-line">
          {value.map((entry) => (
            <KeyRow
              key={entry.id}
              entry={entry}
              kind={kind}
              keys={format(entry.shortcut)}
              followed={followed(entry)}
              hints={hintsOf?.(entry) ?? []}
              problems={problemsOf?.(entry) ?? []}
              contextHint={contextHint}
              reach={contextReach(mode, kind, entry, instructionKeys)}
              box={box}
              mode={mode}
              library={library}
              open={openId === entry.id}
              focusName={focusNameOf === entry.id}
              onNameFocused={() => setFocusNameOf(null)}
              toggleRef={(element) => {
                if (element) toggles.current.set(entry.id, element);
                else toggles.current.delete(entry.id);
              }}
              onToggle={() => toggle(entry.id)}
              onCapturingChange={setCapturing}
              removable={mayGo}
              onChange={(part) => change(entry.id, part)}
              onDelete={() => {
                if (openId === entry.id) setOpenId(null);
                return onChange(removeEndKey(value, entry.id));
              }}
              disabled={disabled}
            />
          ))}
        </ul>
      )}
      <div className="px-4 py-3">
        <AddKeyButton
          captureId={(now) => `${texts.capturePrefix}:${texts.idPrefix}_${now}`}
          label={t(texts.add)}
          pressKeys={t(texts.addPressKeys)}
          onCapturingChange={setCapturing}
          onAdd={(shortcut, now) => {
            const added = newEndKey(value, shortcut, now, texts.idPrefix);
            // It opens once the list with it is back, its name to type.
            setOpenId(added.id);
            setFocusNameOf(added.id);
            return onChange([...value, added]);
          }}
          disabled={disabled}
        />
      </div>
    </div>
  );
};

interface KeyRowProps {
  entry: EndKey;
  kind: EndKeysKind;
  /** Its combination as this system writes it. */
  keys: string;
  /** The name it follows without one of its own. */
  followed: string;
  /** Its grey lines, e.g. that a start shortcut has its keys. */
  hints: string[];
  /** What is wrong with it. */
  problems: ShownProblem[];
  /** "Send Context"'s tooltip: what goes along on this system. */
  contextHint: string;
  /** Whether its context can go along (`contextReach`): its boxes show
   * only where it can, its mark only where it goes without more. */
  reach: ContextReach;
  /** What its box "Post-process" does under the level's mode; none for an
   * instruction shortcut. */
  box: PostProcessBox | null;
  /** The level's post-processing mode, which decides with the box whether
   * a dictation that ends with it is post-processed (`endSteps`). */
  mode: PostProcessMode | null | undefined;
  /** The prompt library, for its own prompt's name. */
  library: readonly LLMPrompt[];
  open: boolean;
  /** Its name field takes the focus when it shows (a new entry). */
  focusName: boolean;
  onNameFocused: () => void;
  toggleRef: (element: HTMLButtonElement | null) => void;
  onToggle: () => void;
  onCapturingChange: (capturing: boolean) => void;
  /** It isn't the last one, so it may go. */
  removable: boolean;
  onChange: (part: Partial<EndKey>) => Promise<void> | void;
  onDelete: () => Promise<void> | void;
  disabled: boolean;
}

/** One entry: its summary row, which opens and closes its editor below it,
 * and its problems. */
const KeyRow: React.FC<KeyRowProps> = ({
  entry,
  kind,
  keys,
  followed,
  hints,
  problems,
  contextHint,
  reach,
  box,
  mode,
  library,
  open,
  focusName,
  onNameFocused,
  toggleRef,
  onToggle,
  onCapturingChange,
  removable,
  onChange,
  onDelete,
  disabled,
}) => {
  const { t } = useTranslation();
  const ids = useId();
  const labelId = `${ids}-name`;
  const wordsId = `${ids}-words`;
  const marksId = `${ids}-marks`;
  const editorId = `${kind}-key-editor-${entry.id}`;
  const shownName = entry.name.trim() !== "" ? entry.name : followed;
  const texts = KINDS[kind];
  const deleteLabel = t("settings.endKeys.delete", { name: shownName });

  return (
    <li id={`${kind}-key-row-${entry.id}`}>
      {/* The whole row opens and closes the editor for the pointer; the
          button inside it is the one for the keyboard and screen readers. */}
      <div
        className={`${KEY_ROW_FRAME} cursor-pointer transition-colors hover:bg-wash/60`}
        onClick={onToggle}
      >
        <button
          ref={toggleRef}
          type="button"
          aria-expanded={open}
          aria-controls={open ? editorId : undefined}
          aria-labelledby={labelId}
          aria-describedby={`${wordsId} ${marksId}`}
          onClick={(event) => {
            event.stopPropagation();
            onToggle();
          }}
          className={`${KEY_ROW_COLUMNS} min-w-0 flex-1 cursor-pointer rounded-md py-1 text-start focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary`}
        >
          <span className="flex min-w-0 flex-col">
            <span id={labelId} className="truncate text-sm font-medium">
              {shownName}
            </span>
            {box ? (
              <StepsLine
                id={wordsId}
                entry={entry}
                mode={mode}
                library={library}
                why={t(box.hint ?? "settings.endKeys.postProcessHint")}
              />
            ) : (
              <AppendWordsLine id={wordsId} value={entry.append_text} />
            )}
          </span>
          <KeyCap keys={keys} />
          {/* DanyWhere: whether context goes along, which counts only with
              post-processing (user, 2026-12-06). Whether it is
              post-processed says the first step of its sequence, since
              stage 1 of the workflows (user, 2026-12-11, 271 a). The mark
              shows only where context goes along without more
              (`contextReach` "yes"); after an instruction shortcut only,
              its editor says so. */}
          <span
            id={marksId}
            className="flex min-w-0 flex-col gap-0.5 text-xs text-ink-2"
          >
            {entry.send_context && reach === "yes" && (
              <RowMark
                name="context"
                label={t("settings.endKeys.contextShort")}
                title={contextHint}
              />
            )}
          </span>
        </button>
        <span className={KEY_ROW_SLOT}>
          <HintIcon hints={hints} />
        </span>
        <span className={KEY_ROW_SLOT}>
          <ChevronDown
            className={`size-4 text-ink-3 transition-transform ${
              open ? "rotate-180" : ""
            }`}
            aria-hidden="true"
          />
        </span>
        <span className={KEY_ROW_SLOT}>
          {/* Deletes without opening the row. */}
          <button
            type="button"
            disabled={disabled || !removable}
            onClick={(event) => {
              event.stopPropagation();
              void onDelete();
            }}
            aria-label={deleteLabel}
            title={
              removable || texts.lastOne === null
                ? deleteLabel
                : t(texts.lastOne)
            }
            className={KEY_ROW_DELETE}
          >
            <Trash2 className="h-4 w-4" aria-hidden="true" />
          </button>
        </span>
      </div>
      <ProblemLines problems={problems} />
      {open && (
        <EndKeyEditor
          id={editorId}
          labelledBy={labelId}
          entry={entry}
          kind={kind}
          followed={followed}
          shownName={shownName}
          hints={hints}
          contextHint={contextHint}
          reach={reach}
          box={box}
          mode={mode}
          library={library}
          focusName={focusName}
          onNameFocused={onNameFocused}
          onCapturingChange={onCapturingChange}
          onChange={onChange}
          disabled={disabled}
        />
      )}
    </li>
  );
};

interface EndKeyEditorProps {
  id: string;
  /** The row's name, which names the editor too. */
  labelledBy: string;
  entry: EndKey;
  kind: EndKeysKind;
  /** The name it follows without one of its own. */
  followed: string;
  shownName: string;
  /** Grey lines under it, e.g. that a start shortcut has its keys. */
  hints: string[];
  /** "Send Context"'s tooltip: what goes along on this system. */
  contextHint: string;
  /** Whether its context can go along (`contextReach`). */
  reach: ContextReach;
  /** What its box "Post-process" does; none for an instruction shortcut. */
  box: PostProcessBox | null;
  /** The level's post-processing mode: with "Never" no prompt is chosen. */
  mode: PostProcessMode | null | undefined;
  /** The prompt library, whose prompts an end may post-process with. */
  library: readonly LLMPrompt[];
  focusName: boolean;
  onNameFocused: () => void;
  onCapturingChange: (capturing: boolean) => void;
  onChange: (part: Partial<EndKey>) => Promise<void> | void;
  disabled: boolean;
}

/** The editor of one entry, below its open row: name and combination;
 * "Append"; "Post-process" (end and hold shortcuts), "Send Context" and
 * "Send Collected Context" where they can have an effect (`reach`); the
 * hints. Its delete button is in the row. */
const EndKeyEditor: React.FC<EndKeyEditorProps> = ({
  id,
  labelledBy,
  entry,
  kind,
  followed,
  shownName,
  hints,
  contextHint,
  reach,
  box,
  mode,
  library,
  focusName,
  onNameFocused,
  onCapturingChange,
  onChange,
  disabled,
}) => {
  const { t } = useTranslation();
  const texts = KINDS[kind];
  // The field shows the own name or the one it follows as plain text; it
  // is stored when the field loses focus, as nothing when it is the
  // followed one or blank, so the name follows the combination.
  const [name, setName] = useState(shownName);
  useEffect(() => setName(shownName), [shownName]);
  const nameId = `${kind}-key-name-${entry.id}`;

  // A new entry shows while its list is still being saved, its field
  // disabled; the focus waits until it can be typed into.
  useEffect(() => {
    if (!focusName || disabled) return;
    document.getElementById(nameId)?.focus();
    onNameFocused();
  }, [focusName, disabled, onNameFocused, nameId]);

  const storeName = () => {
    const next = nameToStore(name, followed);
    setName(next === "" ? followed : next);
    if (next !== entry.name) void onChange({ name: next });
  };

  return (
    <div
      id={id}
      role="group"
      aria-labelledby={labelledBy}
      className="mx-4 mb-3 flex flex-col gap-2 rounded-md border border-line bg-wash/40 px-3 py-3"
    >
      <div className="flex items-end gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <label htmlFor={nameId} className="text-xs text-ink-3">
            {t("settings.endKeys.name")}
          </label>
          <Input
            id={nameId}
            variant="compact"
            className="min-w-0 w-full"
            value={name}
            onChange={(event) => setName(event.target.value)}
            onBlur={storeName}
            onKeyDown={(event) => {
              if (event.key === "Enter") event.currentTarget.blur();
            }}
            disabled={disabled}
          />
        </div>
        <EndKeyShortcut
          captureId={`${texts.capturePrefix}:${entry.id}`}
          value={entry.shortcut}
          onChange={(shortcut) => onChange({ shortcut })}
          hint={t(texts.shortcutHint)}
          onCapturingChange={onCapturingChange}
          disabled={disabled}
        />
      </div>
      <div className="flex flex-col gap-1">
        <span
          className="text-xs text-ink-3"
          title={t("settings.endKeys.appendDescription")}
        >
          {t("settings.endKeys.append")}
        </span>
        <AppendTextInput
          value={entry.append_text}
          onChange={(append_text) => onChange({ append_text })}
          disabled={disabled}
        />
      </div>
      {/* DanyWhere: "Post-process" asks for post-processing where the
          level's mode is "On Request" (sidecar qa 2026-12-06_0545); Send
          Context stays per key (recommendation 3 i) and counts only when the
          dictation is post-processed, which its tooltip says. The two
          context boxes show only where they can have an effect (`reach`);
          hidden, they keep what is stored and show it again. */}
      <div className="flex flex-wrap items-center gap-4 text-sm">
        {box && (
          <label
            className={`flex items-center gap-2 ${
              box.counts ? "cursor-pointer" : "cursor-not-allowed text-ink-3"
            }`}
            title={t("settings.endKeys.postProcessHint")}
          >
            <input
              type="checkbox"
              className="accent-logo-primary"
              checked={entry.post_processes}
              disabled={disabled || !box.counts}
              onChange={(event) =>
                // The prompt goes only with the box, so unticking it takes
                // the prompt off too: nothing stays stored unseen.
                void onChange(
                  event.target.checked
                    ? { post_processes: true }
                    : { post_processes: false, prompt_id: "" },
                )
              }
            />
            {t("settings.endKeys.postProcess")}
          </label>
        )}
        {box && (
          <PromptChoice
            entry={entry}
            library={library}
            usable={postProcessingOn({ post_process_mode: mode })}
            onChange={onChange}
            disabled={disabled}
          />
        )}
        {reach !== "never" && (
          <label
            className="flex items-center gap-2 cursor-pointer"
            title={contextHint}
          >
            <input
              type="checkbox"
              className="accent-logo-primary"
              checked={entry.send_context}
              disabled={disabled}
              onChange={(event) =>
                void onChange({ send_context: event.target.checked })
              }
            />
            {t("settings.endKeys.sendContext")}
          </label>
        )}
        {/* DanyWhere: whether the Collected Context goes along, beside
            Send Context and shown, greyed out and saved as it is; it too
            counts only when the dictation is post-processed. */}
        {reach !== "never" && (
          <label
            className="flex items-center gap-2 cursor-pointer"
            title={t("settings.endKeys.sendCollectedContextHint")}
          >
            <input
              type="checkbox"
              className="accent-logo-primary"
              checked={entry.send_collected_context}
              disabled={disabled}
              onChange={(event) =>
                void onChange({ send_collected_context: event.target.checked })
              }
            />
            {t("settings.endKeys.sendCollectedContext")}
          </label>
        )}
      </div>
      {reach === "after_instruction" && (
        <p className="text-xs text-ink-3">
          {t("settings.endKeys.contextAfterInstruction")}
        </p>
      )}
      {/* With "Never" the mode's sentence says enough (`box.hint`, or the
          instruction shortcuts' card). */}
      {reach === "never" && mode === "with_instruction_key" && (
        <p className="text-xs text-ink-3">
          {t("settings.endKeys.contextOnlyWithPostProcessing")}
        </p>
      )}
      {box?.hint && <p className="text-xs text-ink-3">{t(box.hint)}</p>}
      {hints.map((hint) => (
        <p key={hint} className="text-xs text-ink-3">
          {hint}
        </p>
      ))}
    </div>
  );
};

/** The value of the choice "Only the profile's prompts". */
const PROFILE_ONLY = "";

/**
 * DanyWhere: what follows an end or hold shortcut, as the steps of its
 * sequence in one line (user, 2026-12-11, 271 a: "die Zeile einer Taste
 * zeigt ihre Folge"): "Post-process: Auf Englisch ▸ Insert ▸ The ↩ key".
 * The step "Post-process" says in its tooltip why (`why`: its box with
 * "On Request", the mode with "Always"), as the mark did before it. Rust
 * splits what is appended into its parts; until it has answered, the line
 * shows the steps before them.
 */
const StepsLine: React.FC<{
  id: string;
  entry: EndKey;
  mode: PostProcessMode | null | undefined;
  library: readonly LLMPrompt[];
  why: string;
}> = ({ id, entry, mode, library, why }) => {
  const { t, i18n } = useTranslation();
  const os = useOsType();
  const parts = useAppendParts(entry.append_text);
  const steps = endSteps(mode, entry, parts ?? [], library);
  const words = steps.map((step) => endStepWords(step, t, os, i18n.language));
  const separator = t("settings.endKeys.steps.separator");
  return (
    <span
      id={id}
      className="min-h-4 truncate text-xs text-ink-3"
      title={words.join(separator)}
    >
      {steps.map((step, index) => (
        <React.Fragment key={index}>
          {index > 0 && separator}
          <span
            data-step={step.kind}
            title={step.kind === "post_process" ? why : undefined}
          >
            {words[index]}
          </span>
        </React.Fragment>
      ))}
    </span>
  );
};

/** What is appended in words, for an instruction shortcut's row, which
 * always asks for post-processing and ends only when held. */
const AppendWordsLine: React.FC<{ id: string; value: string }> = ({
  id,
  value,
}) => {
  const words = useAppendWords(value);
  return (
    <span
      id={id}
      className="min-h-4 truncate text-xs text-ink-3"
      title={words ?? undefined}
    >
      {words ?? ""}
    </span>
  );
};

/**
 * DanyWhere: the prompt an end or hold shortcut post-processes with, beside
 * its box (user, 2026-12-11, 272 a): only the profile's prompts, or one of
 * the library on top of them, in a spoken instruction's place. Choosing a
 * prompt ticks the box, since the prompt goes only with it; with "Always"
 * the box is greyed and still counts for the prompt. With "Never" nothing
 * is chosen (`usable`). A prompt deleted since shows as "Prompt missing"
 * until another is chosen.
 */
const PromptChoice: React.FC<{
  entry: EndKey;
  library: readonly LLMPrompt[];
  usable: boolean;
  onChange: (part: Partial<EndKey>) => Promise<void> | void;
  disabled: boolean;
}> = ({ entry, library, usable, onChange, disabled }) => {
  const { t } = useTranslation();
  const labelId = useId();
  const id = (entry.prompt_id ?? "").trim();
  const chosen = entry.post_processes ? id : PROFILE_ONLY;
  const options = [
    {
      value: PROFILE_ONLY,
      label: t("settings.endKeys.prompt.profileOnly"),
    },
    ...library.map((prompt) => ({ value: prompt.id, label: prompt.name })),
  ];
  if (chosen !== PROFILE_ONLY && !library.some((p) => p.id === chosen)) {
    options.push({
      value: chosen,
      label: t("settings.endKeys.prompt.missing"),
    });
  }
  return (
    <div
      className="flex min-w-0 items-center gap-2"
      title={t("settings.endKeys.prompt.hint")}
    >
      <span
        id={labelId}
        className={`text-xs ${usable ? "text-ink-3" : "text-ink-3/60"}`}
      >
        {t("settings.endKeys.prompt.label")}
      </span>
      <Dropdown
        ariaLabelledBy={labelId}
        compact
        className="w-52 min-w-0"
        options={options}
        selectedValue={chosen}
        onSelect={(value) => {
          if (value === chosen) return;
          void onChange(
            value === PROFILE_ONLY
              ? { prompt_id: PROFILE_ONLY }
              : { prompt_id: value, post_processes: true },
          );
        }}
        disabled={disabled || !usable}
      />
    </div>
  );
};
