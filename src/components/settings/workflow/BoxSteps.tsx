/**
 * DanyWhere: the field of a box's steps on the page "Workflow" (W11): the
 * steps of the exit in their order, each with what it does; the steps
 * every such exit has (finish, recognize, into History, the recordings'
 * own) grey and fixed; the steps that deliver may be removed, added and
 * moved among themselves, post-processing removed and added right after
 * the recognition. A step holds only the values in which it differs from
 * the workflow's defaults ("Deviate in", "Default"), and the exit may
 * differ in what becomes of the pieces. A dictation's end reads every exit
 * of the same end alike, so each change goes for the whole end
 * (`set_steps_of_end`, `set_pieces_of_end`). A post-processing step may
 * hold a prompt of the library of its own (`prompt_id`), else it runs with
 * the defaults' prompts. An exit that ends as an end, hold or instruction
 * shortcut carries that entry's name (History and a refusal show it),
 * kept in its entry of the lists (`exit.entry`, `set_profile_entry`).
 * "Check names" (`check_names`) is added right after the recognition, only
 * in an end without post-processing (grey with its reason where the end
 * post-processes), and says whom it asks and, where the text leaves this
 * computer, that it does although the end doesn't post-process, or that
 * nobody is asked, since the speech model takes the word lists itself
 * (`src/lib/checkNames.ts`).
 */
import React, { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type CheckAsks,
  type EditableExit,
  type ParameterView,
} from "@/bindings";
import {
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { useAskedScope } from "@/hooks/useAskedScope";
import { useDraft } from "@/hooks/useDraft";
import { useIsLaptop } from "@/hooks/useIsLaptop";
import { getTranslatedModelName } from "@/lib/utils/modelTranslation";
import { useModelStore } from "@/stores/modelStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { nameToStore } from "@/lib/endKeys";
import { holdKeyDefaultName } from "@/lib/startKeys";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { Input } from "../../ui/Input";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import {
  describeShortcutRefusal,
  writeEntry,
} from "../profiles/scope/profileWriter";
import { useValueLabels } from "../profiles/scope/useValueLabels";
import {
  DEFAULTS_ROWS,
  PIECE_AFTER,
  isFieldHiddenOn,
  type DefaultsRow,
} from "./defaultsTable";
import {
  K,
  ValueControl,
  choicesOf,
  useRowText,
  type Values,
} from "./WorkflowDefaults";
import type { WorkflowEdit } from "./workflowEdits";
import {
  STEP as CHECK_NAMES,
  mayCheckNames,
  postProcesses,
  checkNamesWords,
  withCheckNames,
  type CheckNamesWords,
} from "@/lib/checkNames";

type Step = Record<string, unknown> & { do: string };

const B = "settings.workflow.box";

/** The steps that deliver the text: removed, added and moved freely
 * among themselves (`edit::carried_out`). */
const DELIVERING = new Set(["insert", "clipboard", "type_text", "send_key"]);
/** Removed and added, but only right after the recognition. */
const POST_PROCESS = "post_process";
const ADDABLE = [
  CHECK_NAMES,
  POST_PROCESS,
  "insert",
  "clipboard",
  "type_text",
  "send_key",
];
/** The steps that post-process, and so may hold a prompt of their own. */
const WITH_PROMPT = new Set([POST_PROCESS, "post_process_with_instruction"]);
/** The choice "as the defaults' prompts". */
const DEFAULT_PROMPT = "";

/** A step new on the page, as the file writes it. */
const newStep = (action: string): Step =>
  action === "type_text"
    ? { do: action, text: " " }
    : action === "send_key"
      ? { do: action, key: "enter" }
      : { do: action };

interface Props {
  exit: EditableExit;
  /** How many exits the end reads alike, this one among them. */
  sameEnd: number;
  parameters: ParameterView[];
  scope: Scope;
  os: OSType;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
}

type PiecesOverride = {
  text?: { along?: boolean; after?: string };
  context?: { along?: boolean; after?: string };
};

export const BoxSteps: React.FC<Props> = ({
  exit,
  sameEnd,
  parameters,
  scope,
  os,
  onEdit,
}) => {
  const { t, i18n } = useTranslation();
  const id = useId();
  const labels = useValueLabels();
  const rowText = useRowText();
  const settings = useSettingsStore((s) => s.settings);
  const models = useModelStore((s) => s.models);
  const laptop = useIsLaptop(os);
  const values: Values =
    (settings && scopeValues(settings as unknown as LayeredSettings, scope)) ??
    {};
  const steps: Step[] = Array.isArray(exit.steps)
    ? (exit.steps as unknown as Step[])
    : [];
  const recognizing = steps.find((step) => step.do === "recognize");
  const ownModel = (recognizing?.values as Values | undefined)?.selected_model;
  const checkNames = useCheckNamesWords(
    scope,
    typeof ownModel === "string" ? ownModel : null,
    typeof values.selected_model === "string" ? values.selected_model : "",
  );
  const pieces: PiecesOverride =
    exit.pieces && typeof exit.pieces === "object"
      ? (exit.pieces as PiecesOverride)
      : {};

  const setSteps = (next: Step[]) =>
    void onEdit({ op: "set_steps_of_end", exit: exit.id, steps: next });
  const actionName = (action: string) =>
    t(`${B}.actions.${action}`, { defaultValue: action });
  const rowOf = (field: string): DefaultsRow =>
    DEFAULTS_ROWS.find((row) => row.field === field && !row.workflow) ?? {
      field,
      tab: "recording",
      kind: "page",
    };
  const fieldName = (field: string) => {
    const row = rowOf(field);
    return row.ownLabel
      ? t(`${K}.labels.${row.ownLabel}`)
      : labels.fieldLabel(field);
  };

  const library = (settings?.post_process_prompts ?? []) as {
    id: string;
    name: string;
  }[];
  const promptName = (id: string) =>
    library.find((prompt) => prompt.id === id)?.name ?? t(`${B}.promptMissing`);
  const defaultPrompts = t(`${B}.defaultIs`, {
    value: labels.valueLabel(
      "post_process_prompt_order",
      values.post_process_prompt_order,
      values,
    ),
  });
  const promptOptions = (chosen: string) => [
    { value: DEFAULT_PROMPT, label: defaultPrompts },
    ...library.map((prompt) => ({ value: prompt.id, label: prompt.name })),
    ...(chosen !== DEFAULT_PROMPT &&
    !library.some((prompt) => prompt.id === chosen)
      ? [{ value: chosen, label: t(`${B}.promptMissing`) }]
      : []),
  ];
  const withPrompt = (at: number, prompt: string) =>
    steps.map((step, i) => {
      if (i !== at) return step;
      const { prompt_id: _old, ...rest } = step;
      return prompt === DEFAULT_PROMPT ? rest : { ...rest, prompt_id: prompt };
    }) as Step[];

  const withValues = (at: number, own: Record<string, unknown> | null) =>
    steps.map((step, i) => {
      if (i !== at) return step;
      const { values: _old, ...rest } = step;
      return own && Object.keys(own).length ? { ...rest, values: own } : rest;
    }) as Step[];
  const ownOf = (step: Step) =>
    (step.values && typeof step.values === "object"
      ? step.values
      : {}) as Record<string, unknown>;

  const moves = (at: number, by: number) => {
    const to = at + by;
    return DELIVERING.has(steps[at]?.do) && DELIVERING.has(steps[to]?.do ?? "");
  };
  const move = (at: number, by: number) => {
    const next = [...steps];
    [next[at], next[at + by]] = [next[at + by], next[at]];
    setSteps(next);
  };
  const add = (action: string) => {
    if (action === CHECK_NAMES) {
      setSteps(withCheckNames(steps, () => newStep(action)));
      return;
    }
    if (action === POST_PROCESS) {
      const at = steps.findIndex((step) => step.do === "recognize");
      const next = [...steps];
      next.splice(at + 1, 0, newStep(action));
      setSteps(next);
      return;
    }
    setSteps([...steps, newStep(action)]);
  };
  const checks = steps.some((step) => step.do === CHECK_NAMES);
  const addable = ADDABLE.filter((action) =>
    action === CHECK_NAMES
      ? mayCheckNames(steps) || (postProcesses(steps) && !checks)
      : action !== POST_PROCESS ||
        (steps.some((step) => step.do === "recognize") &&
          !steps.some((step) => step.do.startsWith(POST_PROCESS)) &&
          !checks),
  );

  const setPieces = (
    kind: "text" | "context",
    part: "along" | "after",
    chosen: unknown,
  ) => {
    const next: PiecesOverride = structuredClone(pieces);
    const rule = { ...(next[kind] ?? {}) };
    if (chosen === null) delete rule[part];
    else (rule as Record<string, unknown>)[part] = chosen;
    if (Object.keys(rule).length) next[kind] = rule;
    else delete next[kind];
    void onEdit({
      op: "set_pieces_of_end",
      exit: exit.id,
      pieces: Object.keys(next).length ? next : null,
    });
  };

  return (
    <section
      className="space-y-2"
      aria-labelledby={`${id}-steps`}
      data-testid="box-steps"
    >
      {exit.entry && (
        <EntryName entry={exit.entry} scope={scope} values={values} os={os} />
      )}
      <p id={`${id}-steps`} className="font-semibold">
        {t(`${B}.stepsTitle`)}
      </p>
      {steps.length === 0 ? (
        <p className="text-ink-2">{t(`${B}.noSteps`)}</p>
      ) : (
        <>
          {sameEnd > 1 && (
            <p className="text-ink-3">
              {t(`${B}.allWays`, { count: sameEnd })}
            </p>
          )}
          <ol className="space-y-2">
            {steps.map((step, at) => {
              const name = actionName(step.do);
              const removable =
                DELIVERING.has(step.do) ||
                step.do === POST_PROCESS ||
                step.do === CHECK_NAMES;
              const own = ownOf(step);
              const offered = parameters.filter(
                (p) =>
                  p.actions.includes(step.do) &&
                  !(p.name in own) &&
                  !isFieldHiddenOn(p.name, os, laptop),
              );
              return (
                <li
                  key={`${at}-${step.do}`}
                  aria-label={t(`${B}.stepLabel`, { n: at + 1, step: name })}
                  className={`rounded border border-line p-2 space-y-1 ${
                    removable ? "" : "opacity-70"
                  }`}
                >
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-medium">{name}</span>
                    <span className="text-ink-2">
                      {t(`${B}.does.${step.do}`, { defaultValue: "" })}
                    </span>
                    {!removable && (
                      <span className="text-ink-3">{t(`${B}.always`)}</span>
                    )}
                    <span className="flex-1" />
                    {moves(at, -1) && (
                      <Button
                        variant="secondary"
                        size="sm"
                        aria-label={t(`${B}.up`, { step: name })}
                        onClick={() => move(at, -1)}
                      >
                        ↑
                      </Button>
                    )}
                    {moves(at, 1) && (
                      <Button
                        variant="secondary"
                        size="sm"
                        aria-label={t(`${B}.down`, { step: name })}
                        onClick={() => move(at, 1)}
                      >
                        ↓
                      </Button>
                    )}
                    {removable && (
                      <Button
                        variant="secondary"
                        size="sm"
                        aria-label={t(`${B}.removeStep`, { step: name })}
                        onClick={() =>
                          setSteps(steps.filter((_, i) => i !== at))
                        }
                      >
                        {t(`${B}.remove`)}
                      </Button>
                    )}
                  </div>
                  {step.do === CHECK_NAMES && checkNames && (
                    <CheckNamesLines words={checkNames} />
                  )}
                  {step.do === "type_text" && (
                    <input
                      type="text"
                      aria-label={t(`${B}.text`)}
                      className="px-2 py-1 rounded border border-line bg-transparent"
                      defaultValue={String(step.text ?? "")}
                      onBlur={(event) => {
                        if (
                          event.target.value !== step.text &&
                          event.target.value
                        )
                          setSteps(
                            steps.map((s, i) =>
                              i === at ? { ...s, text: event.target.value } : s,
                            ),
                          );
                      }}
                    />
                  )}
                  {step.do === "send_key" && (
                    <div className="flex flex-wrap items-center gap-2">
                      <span>
                        {t(`${B}.keyOf`, {
                          key: formatKeyCombination(
                            String(step.key ?? ""),
                            os,
                            t,
                          ),
                        })}
                      </span>
                      <AddKeyButton
                        captureId={(now) =>
                          `workflow-step:${exit.id}:${at}:${now}`
                        }
                        label={t(`${B}.changeStepKey`)}
                        pressKeys={t("settings.workflow.edit.pressKeys")}
                        onAdd={async (key) =>
                          setSteps(
                            steps.map((s, i) => (i === at ? { ...s, key } : s)),
                          )
                        }
                      />
                    </div>
                  )}
                  {WITH_PROMPT.has(step.do) &&
                    (() => {
                      const chosen =
                        typeof step.prompt_id === "string"
                          ? step.prompt_id
                          : DEFAULT_PROMPT;
                      return (
                        <div className="flex flex-wrap items-center gap-2 pl-3">
                          {chosen !== DEFAULT_PROMPT && (
                            <span>
                              {t(`${B}.ownValue`, {
                                name: t(`${B}.prompt`),
                                value: promptName(chosen),
                              })}
                            </span>
                          )}
                          <span id={`${id}-prompt-${at}`}>
                            {t(`${B}.prompt`)}
                          </span>
                          <Dropdown
                            ariaLabelledBy={`${id}-prompt-${at}`}
                            compact
                            options={promptOptions(chosen)}
                            selectedValue={chosen}
                            onSelect={(prompt) => {
                              if (prompt !== chosen)
                                setSteps(withPrompt(at, prompt));
                            }}
                          />
                        </div>
                      );
                    })()}
                  {Object.entries(own).map(([field, value]) => {
                    const row = rowOf(field);
                    const label = fieldName(field);
                    return (
                      <div key={field} className="space-y-1 pl-3">
                        <div className="flex flex-wrap items-center gap-2">
                          <span>
                            {t(`${B}.ownValue`, {
                              name: label,
                              value: rowText(row, value, values),
                            })}
                          </span>
                          <span className="text-ink-3">
                            {t(`${B}.defaultIs`, {
                              value: rowText(row, values[field], values),
                            })}
                          </span>
                          <Button
                            variant="secondary"
                            size="sm"
                            aria-label={t(`${B}.backToDefaultOf`, {
                              name: label,
                            })}
                            onClick={() => {
                              const { [field]: _gone, ...rest } = own;
                              setSteps(withValues(at, rest));
                            }}
                          >
                            {t(`${B}.backToDefault`)}
                          </Button>
                        </div>
                        {row.kind !== "page" && (
                          <ValueControl
                            row={row}
                            label={label}
                            value={value}
                            choices={choicesOf(
                              row,
                              values,
                              os,
                              models,
                              i18n.language,
                            )}
                            text={(v) => rowText(row, v, values)}
                            onWrite={(next) =>
                              setSteps(
                                withValues(at, { ...own, [field]: next }),
                              )
                            }
                          />
                        )}
                      </div>
                    );
                  })}
                  {offered.length > 0 && (
                    <Dropdown
                      ariaLabel={t(`${B}.deviateIn`)}
                      compact
                      placeholder={t(`${B}.deviatePlaceholder`)}
                      options={offered.map((p) => ({
                        value: p.name,
                        label: fieldName(p.name),
                      }))}
                      selectedValue={null}
                      onSelect={(field) =>
                        setSteps(
                          withValues(at, {
                            ...own,
                            [field]: values[field] ?? null,
                          }),
                        )
                      }
                    />
                  )}
                </li>
              );
            })}
          </ol>
          <Dropdown
            ariaLabel={t(`${B}.addStep`)}
            compact
            placeholder={t(`${B}.add`)}
            options={addable.map((action) => {
              // Offered grey where the end post-processes: its
              // post-processing gets the word lists itself.
              const grey = action === CHECK_NAMES && !mayCheckNames(steps);
              return {
                value: action,
                label: actionName(action),
                disabled: grey,
                description: grey
                  ? t("settings.workflow.checkNames.besidePostProcess")
                  : undefined,
              };
            })}
            selectedValue={null}
            onSelect={add}
          />
        </>
      )}
      {exit.end !== null && (
        <div className="space-y-1">
          <p className="font-semibold">{t(`${B}.piecesTitle`)}</p>
          {Object.keys(pieces).length === 0 && (
            <p className="text-ink-2">{t(`${B}.piecesAsDefaults`)}</p>
          )}
          {(["text", "context"] as const).map((kind) => (
            <div key={kind} className="flex flex-wrap items-center gap-2">
              {(["along", "after"] as const).map((part) => {
                const label = t(
                  `${K}.labels.${kind}${part === "along" ? "Along" : "After"}`,
                );
                const held = pieces[kind]?.[part];
                const options = [
                  { value: "null", label: t(`${B}.asWorkflow`) },
                  ...(part === "along"
                    ? [true, false].map((on) => ({
                        value: JSON.stringify(on),
                        label: t(`${B}.${on ? "on" : "off"}`),
                      }))
                    : PIECE_AFTER.map((after) => ({
                        value: JSON.stringify(after),
                        label: t(`${K}.after.${after}`),
                      }))),
                ];
                return (
                  <React.Fragment key={part}>
                    <span>{label}</span>
                    <Dropdown
                      ariaLabel={label}
                      compact
                      options={options}
                      selectedValue={
                        held === undefined ? "null" : JSON.stringify(held)
                      }
                      onSelect={(chosen) =>
                        setPieces(kind, part, JSON.parse(chosen))
                      }
                    />
                  </React.Fragment>
                );
              })}
            </div>
          ))}
        </div>
      )}
    </section>
  );
};

type ListEntry = { id: string; name: string; shortcut: string };

/** The name of the end, hold or instruction shortcut an exit ends as, in
 * its entry of the lists: empty, it is shown by its keys (a hold shortcut
 * as its keys held), and a name typed that is those keys stores none. */
const EntryName: React.FC<{
  entry: NonNullable<EditableExit["entry"]>;
  scope: Scope;
  values: Values;
  os: OSType;
}> = ({ entry, scope, values, os }) => {
  const { t } = useTranslation();
  const fieldId = useId();
  const list = Array.isArray(values[entry.list])
    ? (values[entry.list] as ListEntry[])
    : [];
  const held = list.find((item) => item.id === entry.id);
  const stored = held?.name ?? "";
  const { draft: name, type, put } = useDraft(stored);
  if (!held) return null;
  const format = (keys: string) => formatKeyCombination(keys, os, t);
  const followed =
    entry.list === "hold_keys"
      ? holdKeyDefaultName(held as never, format, (shortcut) =>
          t("settings.endKeys.held", { shortcut }),
        )
      : format(held.shortcut);
  const store = () => {
    const next = nameToStore(name, followed);
    put(next);
    if (next !== stored)
      void writeEntry(
        scope,
        entry.list,
        entry.id,
        { ...held, name: next },
        describeShortcutRefusal,
      );
  };
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={fieldId} className="text-xs text-ink-3">
        {t("settings.endKeys.name")}
      </label>
      <Input
        id={fieldId}
        variant="compact"
        value={name}
        placeholder={followed}
        onChange={(event) => type(event.target.value)}
        onBlur={store}
        onKeyDown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
        }}
      />
    </div>
  );
};

/** Whom "Check names" asks, and where the text leaves this computer
 * although the end doesn't post-process, a hint in yellow; or why it
 * checks nothing. */
const CheckNamesLines: React.FC<{ words: CheckNamesWords }> = ({ words }) => {
  const { t } = useTranslation();
  if (words.kind === "not")
    return (
      <p className="pl-3 text-ink-2" data-testid="check-names-not">
        {t("settings.workflow.checkNames.notChecking", {
          reason: words.reason,
        })}
      </p>
    );
  return (
    <>
      <p className="pl-3" data-testid="check-names-who">
        {t("settings.workflow.checkNames.goesTo", { who: words.who })}
      </p>
      {words.leaves && (
        <p
          className="pl-3 text-warning"
          role="note"
          data-testid="check-names-sends-text"
        >
          {t("settings.workflow.checkNames.sendsText", { who: words.who })}
        </p>
      )}
    </>
  );
};

/** Whom the check of the names asks in `scope`, or that it asks nobody
 * since the speech model takes the word lists itself: the exit's own model
 * `ownModel`, else the scope's `scopeModel`. Asked again whenever the
 * settings or the place of a dictation change; `null` until the backend
 * answered both. */
const useCheckNamesWords = (
  scope: Scope,
  ownModel: string | null,
  scopeModel: string,
): CheckNamesWords | null => {
  const { t } = useTranslation();
  const settings = useSettingsStore((s) => s.settings);
  const models = useModelStore((s) => s.models);
  const { placeChanged } = useAskedScope();
  const key = JSON.stringify(scope);
  const [answer, setAnswer] = useState<{
    asks: CheckAsks;
    takesLists: boolean;
  } | null>(null);
  useEffect(() => {
    let current = true;
    const asked = JSON.parse(key) as Scope;
    void Promise.all([
      commands.getWordListCheckAsks(asked),
      commands.getModelTakesWordLists(asked, ownModel),
    ]).then(([asks, takesLists]) => {
      if (current) setAnswer({ asks, takesLists });
    });
    return () => {
      current = false;
    };
  }, [key, ownModel, settings, placeChanged]);
  const id = ownModel ?? scopeModel;
  const model = models.find((m) => m.id === id);
  return checkNamesWords(
    answer?.asks ?? null,
    settings?.post_process_providers ?? [],
    t,
    answer?.takesLists ? (model ? getTranslatedModelName(model, t) : id) : null,
  );
};
