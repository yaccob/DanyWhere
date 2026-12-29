/**
 * DanyWhere: the actions of a key in its form, one line each, as the picture
 * draws them: the same words, what it is done with below, in the same order
 * (user, 2026-12-23 and 2026-12-27). Beside each line is what one can do with
 * it: move it, take it away, or why it can't go. A click on the line opens what
 * the step holds of its own (`StepDetails`). For a key that is there and for a
 * new one (`KeyForm`); what a change does is up to those (`BoxSteps`,
 * `NewActions`).
 */
import React, { useId } from "react";
import { useTranslation } from "react-i18next";
import type { ParameterView } from "@/bindings";
import {
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import { BULLET, type DrawAction } from "@/lib/workflowDiagram/draw";
import {
  actionsOfSteps,
  inOneLine,
  type Phase,
  type T,
  type ValueWords,
} from "@/lib/workflowDiagram/fromView";
import { useSettingsStore } from "@/stores/settingsStore";
import type { Cannot } from "./boxActions";
import { CheckNamesLines, useCheckNamesWords } from "./checkNamesLines";
import { FIELD_BUTTON } from "./fieldStyle";
import { StepDetails } from "./StepDetails";
import {
  asDrawn,
  CHECK_NAMES,
  moves,
  ownOf,
  type Step,
  lacks,
  standsInNoBox,
} from "./stepsOfExit";
import { useNotDoneYet } from "./notDoneYet";
import type { Values } from "./WorkflowDefaults";
import { inQuotes } from "./workflowEdits";

const B = "settings.workflow.box";

/** The values of the layer the workflow is of. */
export const useLayerValues = (scope: Scope): Values => {
  const settings = useSettingsStore((s) => s.settings);
  return (
    (settings && scopeValues(settings as unknown as LayeredSettings, scope)) ??
    {}
  );
};

/** What the two kinds of form know of the workflow around their key. */
export interface ActionsAround {
  parameters: ParameterView[];
  prompts: { id: string; name: string }[];
  valueWords?: ValueWords;
  scope: Scope;
  os: OSType;
  /** Whether earlier dictations go along where a step doesn't say. */
  earlier: boolean;
}

/** The actions `steps` stand for, by the names the picture has for them, each
 * once. */
export const actionNames = (
  steps: readonly Step[],
  phase: Phase,
  {
    prompts,
    os,
    valueWords,
  }: Pick<ActionsAround, "prompts" | "os" | "valueWords">,
  t: T,
): string[] => [
  ...new Set(
    actionsOfSteps(steps.map(asDrawn), phase, { prompts }, os, t, valueWords)
      .filter((action) => action !== null)
      .map(({ does }) => does),
  ),
];

export const ActionRows: React.FC<
  ActionsAround & {
    steps: Step[];
    /** What runs where the key moves. */
    phase: Phase;
    /** The steps with a line in the picture, or those without one. */
    only?: "seen" | "unseen";
    /** The box's actions, as the picture draws them. */
    drawn?: readonly DrawAction[];
    /** Why the action at a place can't be taken away; null where it can. */
    cannotGo: (at: number) => Cannot | null;
    why: (
      cannot: Cannot,
      called?: (action: string) => string | undefined,
    ) => string;
    onMove: (at: number, by: 1 | -1) => void;
    onRemove: (at: number) => void;
    onChange: (at: number, step: Step) => Promise<boolean>;
    /** The steps opened, by their place. */
    opened: readonly number[];
    onOpened: (opened: number[]) => void;
    /** The one only just chosen, by its place. */
    chosen?: number | null;
    /** What stands below an action beside that. */
    below?: (step: Step, at: number, name: string) => React.ReactNode;
  }
> = ({
  steps,
  phase,
  only = "seen",
  drawn = [],
  cannotGo,
  why,
  onMove,
  onRemove,
  onChange,
  opened,
  onOpened,
  chosen = null,
  below,
  parameters,
  prompts,
  valueWords,
  scope,
  os,
  earlier,
}) => {
  const { t } = useTranslation();
  const values = useLayerValues(scope);
  const recognizing = steps.find((step) => step.do === "recognize");
  const ownModel = recognizing && ownOf(recognizing).selected_model;
  const checkNames = useCheckNamesWords(
    scope,
    typeof ownModel === "string" ? ownModel : null,
    typeof values.selected_model === "string" ? values.selected_model : "",
  );
  const actionName = (action: string) =>
    t(`${B}.actions.${action}`, { defaultValue: action });
  /** The action whose × was pressed though it can't go: why stands there. */
  const reasons = useId();

  const actions = actionsOfSteps(
    steps.map(asDrawn),
    phase,
    { prompts },
    os,
    t,
    valueWords,
  );
  useNotDoneYet(steps.some((step) => !!lacks(step)));
  const separator = t("settings.workflow.steps.separator");
  // What stands in no box goes with the end it belongs to, as one says it.
  const goesAlong =
    steps.some(standsInNoBox) &&
    t(`${B}.alwaysAlong`, {
      what: steps
        .filter(standsInNoBox)
        .map((step) => actionName(step.do))
        .join(separator),
    });
  const seen = new Set<string>();
  /** The box's actions that stand for a step below. */
  const taken = new Set<DrawAction>();
  const rows = steps.flatMap((step, at) => {
    const own = actions[at];
    const line = own && inOneLine(own, t);
    const again = line !== null && seen.has(line);
    if (line !== null) seen.add(line);
    // Two steps that say the same stand in the picture once; what can be
    // taken away has its line here all the same.
    const inPicture = (line !== null && !again) || cannotGo(at) === null;
    if (inPicture !== (only === "seen")) return [];
    // The box may say more of it: which pieces go along.
    const there = drawn.find(
      (one) =>
        !taken.has(one) &&
        one.does === own?.does &&
        own.with.every((word, i) => one.with[i] === word),
    );
    if (there) taken.add(there);
    const name = lacks(step)
      ? actionName(step.do)
      : (own?.does ?? actionName(step.do));
    return [{ step, at, name, more: (there ?? own)?.with ?? [] }];
  });
  // What the box says beside its steps: what becomes of its pieces.
  const beside = only === "seen" ? drawn.filter((one) => !taken.has(one)) : [];

  const mover = (at: number, by: 1 | -1, name: string) => {
    const label = t(`${B}.${by < 0 ? "up" : "down"}`, {
      step: inQuotes(name),
    });
    return (
      moves(steps, at, by) && (
        <button
          type="button"
          className={FIELD_BUTTON}
          aria-label={label}
          title={label}
          onClick={() => onMove(at, by)}
        >
          {by < 0 ? "↑" : "↓"}
        </button>
      )
    );
  };
  if (rows.length + beside.length === 0) return null;
  return (
    <ol data-testid={only === "unseen" ? "box-steps-unseen" : undefined}>
      {rows.map(({ step, at, name, more }, index) => {
        const isOpen = opened.includes(at);
        const cannot = cannotGo(at);
        const goes = cannot === null;
        return (
          <li
            key={`${at} ${step.do}`}
            className={
              lacks(step)
                ? "rounded border border-dashed border-logo-primary px-1"
                : undefined
            }
            aria-label={
              only === "seen"
                ? t(`${B}.stepLabel`, { n: index + 1, step: name })
                : name
            }
          >
            <div className="flex items-start gap-1">
              <button
                type="button"
                aria-expanded={isOpen}
                className="min-w-0 flex-1 rounded px-1 py-0.5 text-start cursor-pointer hover:bg-wash focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary"
                onClick={() =>
                  onOpened(
                    isOpen ? opened.filter((o) => o !== at) : [...opened, at],
                  )
                }
              >
                <span
                  className={`block ps-3 -indent-3 ${goes ? "" : "text-ink-2"}`}
                >
                  {BULLET}
                  {name}
                </span>
                {!isOpen && more.length > 0 && (
                  <span className="block ps-3 text-ink-2">
                    {more.join(separator)}
                  </span>
                )}
              </button>
              {mover(at, -1, name)}
              {mover(at, 1, name)}
              {(only === "seen" || goes) && (
                <button
                  type="button"
                  data-removes={at}
                  aria-disabled={!goes}
                  aria-describedby={goes ? undefined : `${reasons}-${at}`}
                  className={`${FIELD_BUTTON} aria-disabled:opacity-50`}
                  aria-label={t(`${B}.removeStep`, { step: inQuotes(name) })}
                  title={t(`${B}.removeStep`, { step: inQuotes(name) })}
                  onClick={() => goes && onRemove(at)}
                >
                  ×
                </button>
              )}
            </div>
            {lacks(step) && (
              <p
                role="status"
                className="text-ink-2"
                data-testid="action-lacks"
              >
                {t(`${B}.${lacks(step)}Missing`)}
              </p>
            )}
            {only === "seen" && cannot && (
              <p
                id={`${reasons}-${at}`}
                className="ps-4 pb-1 text-ink-2"
                data-testid="action-stays"
              >
                {why(cannot, (action) => {
                  // As the line it stands in calls it.
                  const other = steps.findIndex((one) => one.do === action);
                  const does = actions[other]?.does;
                  return does && inQuotes(does);
                })}
              </p>
            )}
            {only === "seen" && step.do === "stop_recording" && goesAlong && (
              <p
                className="ps-4 pb-1 text-ink-2"
                data-testid="action-always-along"
              >
                {goesAlong}
              </p>
            )}
            {below?.(step, at, name)}
            {step.do === CHECK_NAMES && checkNames && (
              <CheckNamesLines words={checkNames} />
            )}
            {isOpen && (
              <StepDetails
                step={step}
                name={actionName(step.do)}
                fixed={!goes}
                parameters={parameters}
                values={values}
                earlier={earlier}
                os={os}
                onChange={(next) => onChange(at, next)}
                chosen={chosen === at}
              />
            )}
          </li>
        );
      })}
      {beside.map((one) => (
        <li key={one.does} className="py-0.5 ps-4 pe-1 -indent-3 text-ink-2">
          {BULLET}
          {inOneLine(one, t)}
        </li>
      ))}
    </ol>
  );
};

/** Where the steps opened stand once the one at `at` changed places with the
 * one `by` on. */
export const openedMoved =
  (at: number, by: 1 | -1) =>
  (o: number): number =>
    o === at ? at + by : o === at + by ? at : o;
