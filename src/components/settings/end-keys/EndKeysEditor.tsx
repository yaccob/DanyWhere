import React, { useCallback, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, Trash2 } from "lucide-react";
import type { EndKey } from "@/bindings";
import { Input } from "../../ui/Input";
import { AppendTextInput, useAppendWords } from "../AppendText";
import { EndKeyShortcut } from "./EndKeyShortcut";
import { AddKeyButton } from "./AddKeyButton";
import {
  HintIcon,
  KEY_ROW_COLUMNS,
  KEY_ROW_FRAME,
  KEY_ROW_SLOT,
  KeyCap,
  ProblemLines,
} from "./keyRows";
import type { ShownProblem } from "./describeEndKeyError";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { cancelOnEscape } from "@/lib/escapeLayers";
import { useOsType } from "@/hooks/useOsType";
import { useAccessibility } from "@/hooks/useAccessibility";
import {
  canRemove,
  nameToStore,
  newEndKey,
  removeEndKey,
  sendContextHintKey,
  updateEndKey,
  type FormatShortcut,
} from "@/lib/endKeys";
import { holdKeyDefaultName } from "@/lib/startKeys";

/** The three lists of this shape: end shortcuts; hold shortcuts, which
 * end a recording when released; instruction shortcuts, which switch to a
 * spoken instruction during a recording and, held, end it when released
 * (qa 2026-11-26_1810, "Schnittstelle Phase 2"). */
export type EndKeysKind = "end" | "hold" | "instruction";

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
  }
> = {
  end: {
    add: "settings.endKeys.add",
    addPressKeys: "settings.endKeys.addPressKeys",
    lastOne: "settings.endKeys.lastOne",
    shortcutHint: "settings.endKeys.shortcutHint",
    idPrefix: "end",
    capturePrefix: "end_key",
  },
  hold: {
    add: "settings.holdKeys.add",
    addPressKeys: "settings.holdKeys.addPressKeys",
    lastOne: "settings.startKeys.lastOne",
    shortcutHint: "settings.holdKeys.shortcutHint",
    idPrefix: "hold",
    capturePrefix: "hold_key",
  },
  instruction: {
    add: "settings.instructionKeys.add",
    addPressKeys: "settings.instructionKeys.addPressKeys",
    // The list may be empty.
    lastOne: null,
    shortcutHint: "settings.instructionKeys.shortcutHint",
    idPrefix: "instruction",
    capturePrefix: "instruction_key",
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
 * context, which counts only when the dictation is post-processed. No entry
 * says whether it post-processes ("Schnittstelle Phase 2"). Without a name
 * of its own an end or instruction shortcut is called by its combination,
 * a hold shortcut "<keys> held" (an instruction shortcut works tapped too,
 * so "held" misled; user, 2026-11-28). A controlled component: the list
 * comes in and a changed one goes out, so it can edit the defaults or a
 * profile's own list alike.
 *
 * Each entry is one compact row (sidecar qa
 * 2026-12-02_2350_einstellungen-struktur-vorschlaege, V2): its name, its
 * combination, what follows in words and whether it sends context. A click
 * on the row opens its editor below it, one at a time; a second click or
 * Escape closes it. A new entry opens with its name field focused. Hints
 * wait behind the row's info icon; problems show under the row even while
 * it is closed.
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
  // Where the selected text goes along, which differs by system.
  const contextHint = t(sendContextHintKey(osType, runsWithoutAccessibility));
  const texts = KINDS[kind];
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
                setOpenId(null);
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
  const contextId = `${ids}-context`;
  const editorId = `${kind}-key-editor-${entry.id}`;
  const shownName = entry.name.trim() !== "" ? entry.name : followed;
  const words = useAppendWords(entry.append_text);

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
          aria-describedby={`${wordsId} ${contextId}`}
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
            <span id={wordsId} className="min-h-4 truncate text-xs text-ink-3">
              {words ?? ""}
            </span>
          </span>
          <KeyCap keys={keys} />
          <span id={contextId} className="text-xs text-ink-2">
            {entry.send_context && (
              <span
                className="inline-flex items-center gap-1"
                title={contextHint}
              >
                <Check
                  className="size-3.5 shrink-0 text-logo-primary"
                  aria-hidden="true"
                />
                {t("settings.endKeys.contextShort")}
              </span>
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
          focusName={focusName}
          onNameFocused={onNameFocused}
          onCapturingChange={onCapturingChange}
          removable={removable}
          onChange={onChange}
          onDelete={onDelete}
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
  focusName: boolean;
  onNameFocused: () => void;
  onCapturingChange: (capturing: boolean) => void;
  /** It isn't the last one, so it may go. */
  removable: boolean;
  onChange: (part: Partial<EndKey>) => Promise<void> | void;
  onDelete: () => Promise<void> | void;
  disabled: boolean;
}

/** The editor of one entry, as it was before the rows (name, combination,
 * delete; "Append"; "Send Context"; the hints), below its open row. */
const EndKeyEditor: React.FC<EndKeyEditorProps> = ({
  id,
  labelledBy,
  entry,
  kind,
  followed,
  shownName,
  hints,
  contextHint,
  focusName,
  onNameFocused,
  onCapturingChange,
  removable,
  onChange,
  onDelete,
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
        <button
          type="button"
          disabled={disabled || !removable}
          onClick={() => void onDelete()}
          aria-label={t("settings.endKeys.delete", { name: shownName })}
          title={
            removable || texts.lastOne === null
              ? t("settings.endKeys.delete", { name: shownName })
              : t(texts.lastOne)
          }
          className="p-1 mb-1 rounded-md text-ink-3 hover:text-text hover:bg-logo-primary/10 disabled:opacity-40 disabled:cursor-not-allowed"
        >
          <Trash2 className="h-4 w-4" />
        </button>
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
      {/* DanyWhere: whether a dictation is post-processed no key says any
          more (qa 2026-11-26_1841, variant b): an instruction shortcut or
          the profile's mode does. Send Context stays per key (recommendation
          3 i) and counts only then, which its tooltip says. */}
      <div className="flex flex-wrap items-center gap-4 text-sm">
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
      </div>
      {hints.map((hint) => (
        <p key={hint} className="text-xs text-ink-3">
          {hint}
        </p>
      ))}
    </div>
  );
};
