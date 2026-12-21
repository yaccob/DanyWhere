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
 * (`set_steps_of_end`, `set_pieces_of_end`).
 */
import React, { useId } from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, ParameterView } from "@/bindings";
import {
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { useModelStore } from "@/stores/modelStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { useValueLabels } from "../profiles/scope/useValueLabels";
import { DEFAULTS_ROWS, PIECE_AFTER, type DefaultsRow } from "./defaultsTable";
import {
  K,
  ValueControl,
  choicesOf,
  useRowText,
  type Values,
} from "./WorkflowDefaults";
import type { WorkflowEdit } from "./workflowEdits";

type Step = Record<string, unknown> & { do: string };

const B = "settings.workflow.box";

/** The steps that deliver the text: removed, added and moved freely
 * among themselves (`edit::carried_out`). */
const DELIVERING = new Set(["insert", "clipboard", "type_text", "send_key"]);
/** Removed and added, but only right after the recognition. */
const POST_PROCESS = "post_process";
const ADDABLE = [POST_PROCESS, "insert", "clipboard", "type_text", "send_key"];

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
  const values: Values =
    (settings && scopeValues(settings as unknown as LayeredSettings, scope)) ??
    {};
  const steps: Step[] = Array.isArray(exit.steps)
    ? (exit.steps as unknown as Step[])
    : [];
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
    if (action === POST_PROCESS) {
      const at = steps.findIndex((step) => step.do === "recognize");
      const next = [...steps];
      next.splice(at + 1, 0, newStep(action));
      setSteps(next);
      return;
    }
    setSteps([...steps, newStep(action)]);
  };
  const addable = ADDABLE.filter(
    (action) =>
      action !== POST_PROCESS ||
      (steps.some((step) => step.do === "recognize") &&
        !steps.some((step) => step.do.startsWith(POST_PROCESS))),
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
                DELIVERING.has(step.do) || step.do === POST_PROCESS;
              const own = ownOf(step);
              const offered = parameters.filter(
                (p) => p.actions.includes(step.do) && !(p.name in own),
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
            options={addable.map((action) => ({
              value: action,
              label: actionName(action),
            }))}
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
