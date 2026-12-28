/**
 * DanyWhere: the field of the workflow's defaults on the page "Workflow"
 * (W11), on six tabs (`workflowDefaults.ts`). Each tab shows first what
 * differs from the factory, with the factory's value beside it, "Change"
 * and "From the Factory"; the rest on a click, or everything at once by the
 * switch above. The layer's values are read and written as the other pages
 * read and write them (`scopeValues`, `writeValue`, so the other pages show
 * the same); the workflow's own defaults and its hold time go through
 * `edit_workflow` like every other change of the workflow. The factory's
 * values are the defaults of `get_default_settings`; one that isn't known
 * (they didn't load) is no difference and is never written. A value without
 * effect is grey and says why.
 */
import { choiceLines, modelOf, placedName } from "@/lib/modelChoice";
import { useOfferedModels } from "@/hooks/useOfferedModels";
import React, {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import type { AudioDevice, WorkflowEditing } from "@/bindings";
import { commands } from "@/bindings";
import { LANGUAGES, languageName } from "@/lib/constants/languages";
import { scopePage } from "@/lib/navigation";
import { pageOfValue } from "@/lib/profileFields";
import {
  DEFAULTS_SCOPE,
  sameValue,
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import {
  deviceLabel,
  isDefaultDevice,
  isUsualMicrophone,
} from "@/lib/displayNames";
import { normalizedOrder, type PromptOrderEntry } from "@/lib/promptLibrary";
import { DEFAULT_DEVICE } from "@/lib/valueLabels";
import type { OSType } from "@/lib/utils/keyboard";
import { useDraft } from "@/hooks/useDraft";
import { useIsLaptop } from "@/hooks/useIsLaptop";
import { useModelStore } from "@/stores/modelStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { Switch } from "../../ui/Switch";
import { useOpenLocation } from "../profiles/scope/SettingsScope";
import { writeValue } from "../profiles/scope/profileWriter";
import { useValueLabels } from "../profiles/scope/useValueLabels";
import {
  DEFAULTS_TABS,
  PIECE_AFTER,
  greyReason,
  rowsOn,
  type DefaultsRow,
  type DefaultsTab,
} from "./defaultsTable";
import {
  PREVIEW_FIELD,
  PreviewModelLines,
  usePreviewModel,
} from "./PreviewModelDownload";
import type { WorkflowEdit } from "./workflowEdits";

export type Values = Record<string, unknown>;

/** A value of the defaults one looks for: each time an object of its own. */
export interface LookedFor {
  tab: DefaultsTab;
  field?: string;
}

interface Props {
  scope: Scope;
  editing: WorkflowEditing;
  os: OSType;
  /** Where one looks for a value, which then shows also where it doesn't
   * differ; else it opens at the first tab. A new one while it is open leads
   * to that value. */
  lookedFor?: LookedFor;
  /** Makes a change of the workflow; true where it went in. */
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
}

export const K = "settings.workflow.defaults";

/** The workflow's own values of `defaults` and its hold time, by the
 * rows' names. */
const workflowValues = (
  defaults: WorkflowEditing["defaults"],
  holdMs: number | undefined,
): Values => ({
  earlier_dictations: defaults.earlier_dictations,
  text_along: defaults.pieces.text.along,
  text_after: defaults.pieces.text.after,
  context_along: defaults.pieces.context.along,
  context_after: defaults.pieces.context.after,
  hold_ms: holdMs,
});

/** The fixed choices of a field, as stored. */
const FIXED: Record<string, readonly unknown[]> = {
  sound_theme: ["marimba", "pop", "custom"],
  overlay_style: ["none", "minimal", "live"],
  overlay_position: ["top", "bottom"],
  language_detection: ["when_needed", "always"],
  chinese_script: [
    "as_transcribed",
    "simplified",
    "traditional_tw",
    "traditional_hk",
  ],
  context_scope: ["window", "app"],
  typing_tool: ["auto", "wtype", "kwtype", "dotool", "ydotool", "xdotool"],
  clipboard_handling: ["dont_modify", "copy_to_clipboard"],
  text_after: PIECE_AFTER,
  context_after: PIECE_AFTER,
};

/** The paste methods `os` offers, as the page Advanced offers them. */
const pasteMethods = (os: OSType): string[] => [
  "ctrl_v",
  ...(os === "macos" ? [] : ["direct"]),
  "none",
  ...(os === "macos" ? [] : ["ctrl_shift_v", "shift_insert"]),
  ...(os === "linux" ? ["external_script"] : []),
];

/** A value of a row in words: a number with its unit, the workflow's own
 * values by their names, the layer's as the other pages name them. */
export const useRowText = () => {
  const { t, i18n } = useTranslation();
  const labels = useValueLabels();
  return useCallback(
    (row: DefaultsRow, value: unknown, values: Values): string => {
      if (row.kind === "number" && typeof value === "number") {
        const shown = +(value * (row.number?.scale ?? 1)).toFixed(3);
        const unit = row.number?.unit;
        return unit
          ? t(`${K}.withUnit`, {
              value: shown.toLocaleString(i18n.language),
              unit: t(`${K}.units.${unit}`),
            })
          : shown.toLocaleString(i18n.language);
      }
      if (row.workflow) {
        if (typeof value === "boolean")
          return t(`settings.profileView.value.${value ? "on" : "off"}`);
        return t(`${K}.after.${String(value)}`);
      }
      return labels.valueLabel(row.field, value, values);
    },
    [t, i18n.language, labels],
  );
};

export const WorkflowDefaults: React.FC<Props> = ({
  scope,
  editing,
  os,
  lookedFor,
  onEdit,
}) => {
  const { t, i18n } = useTranslation();
  const id = useId();
  const labels = useValueLabels();
  const rowText = useRowText();
  const openLocation = useOpenLocation();
  const settings = useSettingsStore((s) => s.settings);
  const factorySettings = useSettingsStore((s) => s.defaultSettings);
  const models = useModelStore((s) => s.models);
  const [tab, setTab] = useState<DefaultsTab>(lookedFor?.tab ?? "recording");
  const [all, setAll] = useState(false);
  const [restShown, setRestShown] = useState(lookedFor !== undefined);
  const [open, setOpen] = useState<string | null>(null);
  const tabRefs = useRef<Record<string, HTMLButtonElement | null>>({});

  const values: Values = useMemo(() => {
    const layer =
      (settings &&
        scopeValues(settings as unknown as LayeredSettings, scope)) ??
      {};
    const model = models.find(
      (m) => m.id === modelOf(String(layer.selected_model ?? "")),
    );
    return {
      ...layer,
      ...workflowValues(editing.defaults, editing.hold_ms),
      model_translates: model?.supports_translation ?? false,
    };
  }, [settings, scope, editing, models]);
  const modelLines = useModelLines(values.selected_model);
  const library = settings?.post_process_prompts;
  const factory: Values = useMemo(() => {
    const layer =
      (factorySettings &&
        scopeValues(
          factorySettings as unknown as LayeredSettings,
          DEFAULTS_SCOPE,
        )) ??
      {};
    const order = layer.post_process_prompt_order as
      | PromptOrderEntry[]
      | undefined;
    return {
      ...layer,
      // Every order covers the library, the person's own prompts too.
      post_process_prompt_order: order && normalizedOrder(library ?? [], order),
      ...workflowValues(editing.factory, factorySettings?.hold_threshold_ms),
    };
  }, [factorySettings, library, editing]);

  // The overlay's hint about the missing model leads to the switch, which is
  // on from the factory: its row stands in sight, not among what is folded
  // away. Once there it stays until the tab is left, so that the download's
  // end takes nothing away from under the mouse.
  const preview = usePreviewModel(
    values,
    values[PREVIEW_FIELD] === true && values.overlay_style === "live",
  );
  const layerKey = scope.kind === "profile" ? scope.id : scope.kind;
  const [previewUpIn, setPreviewUpIn] = useState<string | null>(null);

  const laptop = useIsLaptop(os);
  const inDefaults = scope.kind === "defaults";
  const rows = rowsOn(os, laptop).filter(
    (row) =>
      !(inDefaults && row.profileOnly) ||
      ((values[row.field] as unknown[] | undefined) ?? []).length > 0,
  );
  // A factory value may be none (`null`: no microphone chosen), never missing.
  const known = (row: DefaultsRow) => factory[row.field] !== undefined;
  const differs = (row: DefaultsRow) =>
    known(row) &&
    !sameRowValue(row.field, values[row.field], factory[row.field]);
  const rowsOf = (of: DefaultsTab) => rows.filter((row) => row.tab === of);
  const differing = (of: DefaultsTab) => rowsOf(of).filter(differs);

  const [shownFor, setShownFor] = useState(lookedFor);
  if (shownFor !== lookedFor) {
    setShownFor(lookedFor);
    if (lookedFor) {
      setTab(lookedFor.tab);
      setRestShown(true);
      setPreviewUpIn(null);
      setOpen(null);
    }
  }

  /** Leaving a tab closes what was open in it. */
  const showTab = (next: DefaultsTab) => {
    if (next === tab) return;
    setTab(next);
    setRestShown(false);
    setPreviewUpIn(null);
    setOpen(null);
  };

  const label = (row: DefaultsRow) =>
    row.ownLabel
      ? t(`${K}.labels.${row.ownLabel}`)
      : labels.fieldLabel(row.field);

  const text = (row: DefaultsRow, value: unknown) =>
    rowText(row, value, values);

  /** Stores a value; true where it went in. */
  const write = (row: DefaultsRow, value: unknown): Promise<boolean> => {
    if (!row.workflow) return writeValue(scope, row.field, value);
    const pieces = {
      text: {
        along: values.text_along as boolean,
        after: values.text_after as string,
      },
      context: {
        along: values.context_along as boolean,
        after: values.context_after as string,
      },
    };
    switch (row.workflow) {
      case "earlier_dictations":
        return onEdit({
          op: "set_earlier_dictations",
          value: value as boolean,
        });
      case "hold_ms":
        return onEdit({ op: "set_hold_ms", ms: value as number });
      case "text_along":
        pieces.text.along = value as boolean;
        break;
      case "text_after":
        pieces.text.after = value as string;
        break;
      case "context_along":
        pieces.context.along = value as boolean;
        break;
      case "context_after":
        pieces.context.after = value as string;
        break;
    }
    return onEdit({ op: "set_default_pieces", pieces });
  };

  const onTabKey = (event: React.KeyboardEvent) => {
    const at = DEFAULTS_TABS.indexOf(tab);
    const to =
      event.key === "ArrowRight"
        ? (at + 1) % DEFAULTS_TABS.length
        : event.key === "ArrowLeft"
          ? (at + DEFAULTS_TABS.length - 1) % DEFAULTS_TABS.length
          : event.key === "Home"
            ? 0
            : event.key === "End"
              ? DEFAULTS_TABS.length - 1
              : null;
    if (to === null) return;
    event.preventDefault();
    const next = DEFAULTS_TABS[to];
    showTab(next);
    tabRefs.current[next]?.focus();
  };

  const rowView = (row: DefaultsRow) => (
    <ValueRow
      key={row.field}
      row={row}
      label={label(row)}
      value={values[row.field]}
      read={editing}
      factory={factory[row.field]}
      differs={differs(row)}
      grey={greyReason(row, values)}
      text={(value) => text(row, value)}
      open={open === row.field}
      onOpen={(opened) => setOpen(opened ? row.field : null)}
      onWrite={(value) => write(row, value)}
      onPage={
        openLocation && !(inDefaults && row.profileOnly)
          ? () => openLocation(scopePage(scope, pageOfValue(row.field)))
          : null
      }
      choices={choicesOf(row, values, os, modelLines, i18n.language)}
      hint={
        row.hint && !(inDefaults && row.profileOnly)
          ? t(`${K}.hints.${row.hint}`)
          : null
      }
    >
      {row.field === PREVIEW_FIELD && values[row.field] === true && (
        <PreviewModelLines of={preview} />
      )}
    </ValueRow>
  );

  const inTab = rowsOf(tab);
  // Without the factory's values nothing is said of differences.
  const compared = inTab.every(known);
  const together = all || !compared;
  const shownFirst = together ? inTab : inTab.filter(differs);
  const asFactory = together ? [] : inTab.filter((row) => !differs(row));
  const isPreview = (row: DefaultsRow) => row.field === PREVIEW_FIELD;
  // Unfolded, the row is in sight where it is.
  if (
    preview.missing &&
    !restShown &&
    previewUpIn !== layerKey &&
    asFactory.some(isPreview)
  )
    setPreviewUpIn(layerKey);
  const previewUp = previewUpIn === layerKey;
  const needed = previewUp ? asFactory.filter(isPreview) : [];
  const rest = asFactory.filter((row) => !needed.includes(row));
  const differCount = inTab.filter(differs).length;

  return (
    <section
      className="space-y-3 text-sm"
      aria-label={t(`${K}.title`)}
      data-testid="workflow-defaults"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div
          role="radiogroup"
          aria-label={t(`${K}.mode`)}
          className="flex gap-1"
        >
          {[false, true].map((everything) => (
            <button
              key={String(everything)}
              type="button"
              role="radio"
              aria-checked={all === everything}
              className={`px-2 py-1 rounded border border-line ${
                all === everything ? "bg-brand/15 font-semibold" : ""
              }`}
              onClick={() => setAll(everything)}
            >
              {t(everything ? `${K}.everything` : `${K}.onlyDiffering`)}
            </button>
          ))}
        </div>
      </div>
      <p className="text-ink-2">{t(`${K}.intro`)}</p>
      <div
        role="tablist"
        aria-label={t(`${K}.title`)}
        className="flex flex-wrap gap-1"
      >
        {DEFAULTS_TABS.map((name) => {
          const n = differing(name).length;
          const tabLabel = t(`${K}.tabs.${name}`);
          return (
            <button
              key={name}
              ref={(element) => {
                tabRefs.current[name] = element;
              }}
              id={`${id}-tab-${name}`}
              type="button"
              role="tab"
              aria-selected={tab === name}
              aria-controls={`${id}-panel`}
              aria-label={
                n
                  ? t(`${K}.tabDiffering`, { tab: tabLabel, count: n })
                  : undefined
              }
              tabIndex={tab === name ? 0 : -1}
              className={`px-2 py-1 rounded-t border-b-2 ${
                tab === name
                  ? "border-brand font-semibold"
                  : "border-transparent"
              }`}
              onClick={() => showTab(name)}
              onKeyDown={onTabKey}
            >
              {n ? t(`${K}.tabCount`, { tab: tabLabel, count: n }) : tabLabel}
            </button>
          );
        })}
      </div>
      <div
        id={`${id}-panel`}
        role="tabpanel"
        aria-labelledby={`${id}-tab-${tab}`}
        className="space-y-2"
      >
        <p className="text-ink-2">{t(`${K}.tabIntro.${tab}`)}</p>
        {compared && (
          <p className="text-ink-3">
            {t(`${K}.summary`, { count: inTab.length, differ: differCount })}
          </p>
        )}
        {!together && (
          <>
            <p className="font-semibold">
              {t(`${K}.differs`, { count: shownFirst.length })}
            </p>
            {shownFirst.length === 0 && (
              <p className="text-ink-2">{t(`${K}.nothingDiffers`)}</p>
            )}
          </>
        )}
        <ul className="space-y-2">{shownFirst.map(rowView)}</ul>
        {needed.length > 0 && (
          <ul className="space-y-2">{needed.map(rowView)}</ul>
        )}
        {rest.length > 0 && (
          <>
            <Button
              variant="secondary"
              size="sm"
              aria-expanded={restShown}
              onClick={() => setRestShown(!restShown)}
            >
              {t(restShown ? `${K}.hideRest` : `${K}.showRest`, {
                count: rest.length,
              })}
            </Button>
            {restShown && <ul className="space-y-2">{rest.map(rowView)}</ul>}
          </>
        )}
      </div>
    </section>
  );
};

/** One choice of a select: the value as stored, and its name. */
export interface Choice {
  value: unknown;
  label?: string;
}

/** DanyWhere: the speech models a select offers beside `chosen`, the models
 * here and the chosen one: a model the server offers too once for each
 * place (`lib/modelChoice`). */
export const useModelLines = (chosen: unknown): readonly Choice[] => {
  const { t } = useTranslation();
  const models = useModelStore((s) => s.models);
  const offered = useOfferedModels();
  const choice = typeof chosen === "string" ? chosen : "";
  return choiceLines(
    models.filter((m) => m.is_downloaded || m.id === modelOf(choice)),
    offered,
    choice,
  ).map((line) => ({
    value: line.choice,
    label: placedName(t, line.model.name, line.place),
  }));
};

/** The choices a select row offers now, beside the value it holds. */
export const choicesOf = (
  row: DefaultsRow,
  values: Values,
  os: OSType,
  modelLines: readonly Choice[],
  language: string,
): Choice[] | null => {
  if (row.kind !== "select") return null;
  const fixed = FIXED[row.field];
  if (fixed) return fixed.map((value) => ({ value }));
  switch (row.field) {
    case "paste_method":
      return pasteMethods(os).map((value) => ({ value }));
    case "selected_language":
      return [
        { value: "auto" },
        ...LANGUAGES.map((l) => ({
          value: l.code,
          label: languageName(l.code, language),
        })),
      ];
    case "selected_model":
      return [{ value: "" }, ...modelLines];
    case "active_word_list_id":
      return [
        { value: null },
        ...((values.word_lists as { id: string }[] | undefined) ?? []).map(
          (list) => ({ value: list.id }),
        ),
      ];
    case "post_process_provider_id":
      return (
        (values.post_process_providers as { id: string }[] | undefined) ?? []
      ).map((p) => ({ value: p.id }));
    default:
      // The devices, read when the control opens (`DeviceChoices`).
      return [];
  }
};

const DEVICE_FIELDS = new Set([
  "selected_microphone",
  "clamshell_microphone",
  "selected_output_device",
]);

/** Whether `value` of the device setting `field` is the system's default
 * device. */
const isSystemDefault = (field: string, value: unknown): boolean =>
  isDefaultDevice(value) && !isUsualMicrophone(field, value);

/** Whether two values of `field` mean the same thing: for audio devices,
 * every stored form of the system's default device does. */
const sameRowValue = (field: string, a: unknown, b: unknown): boolean =>
  DEVICE_FIELDS.has(field) &&
  isSystemDefault(field, a) &&
  isSystemDefault(field, b)
    ? true
    : sameValue(a, b);

const ValueRow: React.FC<{
  row: DefaultsRow;
  label: string;
  value: unknown;
  read: unknown;
  factory: unknown;
  differs: boolean;
  grey: string | null;
  text: (value: unknown) => string;
  open: boolean;
  onOpen: (open: boolean) => void;
  onWrite: (value: unknown) => Promise<boolean>;
  onPage: (() => void) | null;
  choices: Choice[] | null;
  hint: string | null;
  /** What stands under a value that has an effect. */
  children?: React.ReactNode;
}> = ({
  row,
  label,
  value,
  read,
  factory,
  differs,
  grey,
  text,
  open,
  onOpen,
  onWrite,
  onPage,
  choices,
  hint,
  children,
}) => {
  const { t } = useTranslation();
  const labelId = useId();
  return (
    <li
      className={`rounded border border-line p-2 space-y-1 ${grey ? "opacity-60" : ""}`}
      aria-disabled={grey ? true : undefined}
      data-setting-row={label}
      data-testid={`defaults-row-${row.field}`}
    >
      <div className="flex flex-wrap items-center gap-2">
        <span id={labelId} className="font-medium">
          {label}
        </span>
        <span>{text(value)}</span>
        {differs && (
          <span className="text-ink-3">
            {t(`${K}.fromFactory`, { value: text(factory) })}
          </span>
        )}
        <span className="flex-1" />
        <Button
          variant="secondary"
          size="sm"
          aria-expanded={row.kind === "page" ? undefined : open}
          aria-label={t(`${K}.changeOf`, { name: label })}
          onClick={() => (row.kind === "page" ? onPage?.() : onOpen(!open))}
          disabled={row.kind === "page" && !onPage}
        >
          {row.kind !== "page" && open ? t(`${K}.close`) : t(`${K}.change`)}
        </Button>
        {differs && (
          <Button
            variant="secondary"
            size="sm"
            aria-label={t(`${K}.factoryOf`, { name: label })}
            onClick={() => void onWrite(factory)}
          >
            {t(`${K}.factory`)}
          </Button>
        )}
      </div>
      {grey && <p className="text-ink-2">{t(`${K}.why.${grey}`)}</p>}
      {hint && <p className="text-ink-3">{hint}</p>}
      {open && row.kind !== "page" && (
        <ValueControl
          row={row}
          label={label}
          value={value}
          read={read}
          choices={choices}
          text={text}
          onWrite={onWrite}
        />
      )}
      {!grey && children}
    </li>
  );
};

/** The control that changes one value: a switch, a choice, a number or a
 * text. */
export const ValueControl: React.FC<{
  row: DefaultsRow;
  label: string;
  value: unknown;
  /** What `value` was read with (`useDraft`). */
  read?: unknown;
  choices: Choice[] | null;
  text: (value: unknown) => string;
  /** Stores the value; false where it wasn't stored. */
  onWrite: (value: unknown) => Promise<boolean>;
}> = ({ row, label, value, read, choices, text, onWrite }) => {
  const { t } = useTranslation();
  const scale = row.number?.scale ?? 1;
  const shownOf = (v: unknown) =>
    typeof v === "number" ? String(+(v * scale).toFixed(3)) : "";
  const shownAtStart =
    row.kind === "number"
      ? shownOf(value)
      : row.kind === "words"
        ? (Array.isArray(value) ? value : []).join(", ")
        : String(value ?? "");
  const {
    draft: typed,
    type,
    put,
    back,
    isTyped,
  } = useDraft(shownAtStart, read);
  // A field only entered and left writes nothing: only a text changed
  // against the one shown is written, never the value rounded or held to
  // the field's limits on its own.
  const untouched = typed === shownAtStart;
  /** Stores what was typed; not stored, the field shows what is. */
  const store = (next: unknown) =>
    void onWrite(next).then((done) => {
      if (!done) back();
    });
  const [devices, setDevices] = useState<AudioDevice[] | null>(null);
  useEffect(() => {
    if (!DEVICE_FIELDS.has(row.field)) return;
    let current = true;
    const read =
      row.field === "selected_output_device"
        ? commands.getAvailableOutputDevices()
        : commands.getAvailableMicrophones();
    void read
      .then((answer) => {
        if (current && answer.status === "ok") setDevices(answer.data);
      })
      .catch(() => undefined);
    return () => {
      current = false;
    };
  }, [row.field]);

  if (row.kind === "bool")
    return (
      <Switch
        ariaLabel={label}
        checked={value === true}
        onChange={(checked) => void onWrite(checked)}
      />
    );
  if (row.kind === "number") {
    const commit = () => {
      if (!isTyped()) return;
      put(typed);
      if (untouched) return;
      const shown = Number(typed);
      if (typed.trim() === "" || !Number.isFinite(shown)) {
        put(shownOf(value));
        return;
      }
      const { min, max } = row.number!;
      const stored = +(Math.min(max, Math.max(min, shown)) / scale).toFixed(6);
      if (stored !== value) store(stored);
    };
    return (
      <input
        type="number"
        data-saves-on-blur
        aria-label={label}
        min={row.number?.min}
        max={row.number?.max}
        step={row.number?.step}
        className="w-28 px-2 py-1 rounded border border-line bg-transparent"
        value={typed}
        onChange={(event) => type(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") commit();
        }}
      />
    );
  }
  if (row.kind === "text")
    return (
      <input
        type="text"
        data-saves-on-blur
        aria-label={label}
        className="w-full px-2 py-1 rounded border border-line bg-transparent"
        value={typed}
        onChange={(event) => type(event.target.value)}
        onBlur={() => {
          put(typed);
          if (untouched) return;
          const next = typed.trim() === "" ? null : typed;
          if (next !== value) store(next);
        }}
      />
    );
  if (row.kind === "words")
    return (
      <input
        type="text"
        data-saves-on-blur
        aria-label={label}
        className="w-full px-2 py-1 rounded border border-line bg-transparent"
        value={typed}
        onChange={(event) => type(event.target.value)}
        onBlur={() => {
          put(typed);
          if (untouched) return;
          // Emptied, it is a list without words: none is removed.
          store(
            typed
              .split(",")
              .map((word) => word.trim())
              .filter((word) => word !== ""),
          );
        }}
      />
    );
  const isDevice = DEVICE_FIELDS.has(row.field);
  // The closed lid's microphone alone has a choice of its own for nothing
  // stored, so its system default is stored by name.
  const clamshell = row.field === "clamshell_microphone";
  const systemDefault = clamshell ? DEFAULT_DEVICE : null;
  const shownValue =
    isDevice && isSystemDefault(row.field, value) ? systemDefault : value;
  const options: Choice[] = isDevice
    ? [
        ...(clamshell ? [{ value: null }] : []),
        { value: systemDefault, label: deviceLabel(DEFAULT_DEVICE, t) },
        ...(devices ?? [])
          .filter((device) => !isDefaultDevice(device.name))
          .map((device) => ({ value: device.name, label: device.name })),
      ]
    : (choices ?? []);
  // The value held stays a choice, also where it is none of them now.
  if (
    !options.some((choice) => sameRowValue(row.field, choice.value, shownValue))
  )
    options.unshift({ value: shownValue });
  return (
    <Dropdown
      ariaLabel={label}
      compact
      options={options.map((choice) => ({
        value: JSON.stringify(choice.value ?? null),
        label: choice.label ?? text(choice.value),
      }))}
      selectedValue={JSON.stringify(shownValue ?? null)}
      onSelect={(chosen) => onWrite(JSON.parse(chosen))}
    />
  );
};
