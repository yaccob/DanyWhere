/**
 * DanyWhere: the steps of a box in the field at it (W11), as the picture
 * draws them: the same words, one action per bullet with what it is done with
 * below it, in the same order (user, 2026-12-23 and 2026-12-27). Beside each
 * line is what one can do with it: move it, take it away, or why it can't go;
 * for one that begins a recording at which moment of the key it applies
 * (`ActionMoment`). A click on the line opens what the step holds of its own
 * (`StepDetails`). Where boxes after it need the recording an action begins,
 * the page asks first where the box leads without it, and says what goes
 * (`WhereItLeads`). The steps that stand in no box (recognizing, History)
 * are listed under "More" (`only="unseen"`). A dictation's end reads every
 * exit of the same end alike, so each change goes for the whole end
 * (`set_steps_of_end`). What the box could do beside is `AddAction`'s.
 */
import React, { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type EditableExit,
  type ParameterView,
  type WorkflowEditing,
} from "@/bindings";
import {
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import {
  BULLET,
  type DrawAction,
  type Drawn,
} from "@/lib/workflowDiagram/draw";
import {
  actionsOfSteps,
  inOneLine,
  type ValueWords,
} from "@/lib/workflowDiagram/fromView";
import { useSettingsStore } from "@/stores/settingsStore";
import { ActionMoment } from "./ActionMoment";
import { AddAction, WhereItLeads } from "./AddAction";
import { effect, starts, withoutAction } from "./boxActions";
import { cannotWords } from "./cannotWords";
import { CheckNamesLines, useCheckNamesWords } from "./checkNamesLines";
import { phaseOfCircle } from "./circleFacts";
import { FIELD_BUTTON } from "./fieldStyle";
import { hasBegun, useNewExitDraft } from "./newExitDrafts";
import { stepsOfBox } from "./sharedEnd";
import { NOTHING_CHOSEN, type StateExit } from "./stateExit";
import { StepDetails } from "./StepDetails";
import {
  asDrawn,
  CHECK_NAMES,
  moved,
  moves,
  ownOf,
  phaseOf,
  stepsOf,
  type Step,
} from "./stepsOfExit";
import type { AddedExit } from "./NewCommandField";
import type { Values } from "./WorkflowDefaults";
import type { WorkflowEdit } from "./workflowEdits";

const B = "settings.workflow.box";

interface Props {
  exit: EditableExit;
  /** Every exit the box stands for, `exit` first: a change goes for all. */
  exits: readonly EditableExit[];
  /** The steps with a line in the picture, or those without one. */
  only: "seen" | "unseen";
  /** The box's actions, as the picture draws them. */
  drawn: readonly DrawAction[];
  /** The other ways to this end, in words (`otherWays`). */
  ways: string;
  editing: WorkflowEditing;
  /** The picture the box stands in. */
  picture: Drawn;
  parameters: ParameterView[];
  prompts: { id: string; name: string }[];
  valueWords?: ValueWords;
  scope: Scope;
  os: OSType;
  /** The steps opened, by their place among the exit's steps. */
  opened: readonly number[];
  onOpened: (opened: number[]) => void;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
  onAdded: (added: AddedExit) => void;
  onCapturing?: (capturing: boolean) => void;
}

export const BoxSteps: React.FC<Props> = ({
  exit,
  exits,
  only,
  drawn,
  ways,
  editing,
  picture,
  parameters,
  prompts,
  valueWords,
  scope,
  os,
  opened,
  onOpened,
  onEdit,
  onAdded,
  onCapturing = () => {},
}) => {
  const { t } = useTranslation();
  const settings = useSettingsStore((s) => s.settings);
  const values: Values =
    (settings && scopeValues(settings as unknown as LayeredSettings, scope)) ??
    {};
  const steps = stepsOf(exit);
  const recognizing = steps.find((step) => step.do === "recognize");
  const ownModel = recognizing && ownOf(recognizing).selected_model;
  const checkNames = useCheckNamesWords(
    scope,
    typeof ownModel === "string" ? ownModel : null,
    typeof values.selected_model === "string" ? values.selected_model : "",
  );
  const actionName = (action: string) =>
    t(`${B}.actions.${action}`, { defaultValue: action });

  const setSteps = (next: Step[]) => onEdit(stepsOfBox(exits, next));
  /** Changes the order or the number of the steps; one opened stays open
   * where it goes. */
  const rearrange = (next: Step[], where: (at: number) => number | null) => {
    void onEdit(stepsOfBox(exits, next)).then((done) => {
      if (!done) return;
      onOpened(
        opened.map(where).filter((at): at is number => at !== null && at >= 0),
      );
    });
  };

  const runs = phaseOfCircle(editing, exit.from);
  const { why } = cannotWords({ runs, editing, drawn: picture, scope, os, t });
  const without = steps.map((_, at) => withoutAction(steps, at, runs));
  const removable = (at: number) => without[at].cannot === null;
  /** The action whose × was pressed though it can't go: why stands there. */
  const [stays, setStays] = useState<Step | null>(null);
  /** The question where the box leads without the action at `does`. */
  const [form, setForm] = useNewExitDraft<StateExit>(
    "away",
    NOTHING_CHOSEN,
    (form) => hasBegun(form, NOTHING_CHOSEN),
  );
  const list = useRef<HTMLOListElement>(null);
  const remove = async (at: number) => {
    const { steps: next } = without[at];
    setStays(next ? null : steps[at]);
    if (!next) return;
    setForm(NOTHING_CHOSEN);
    const code = starts(steps[at])
      ? await commands
          .checkWorkflowEdit(scope, stepsOfBox(exits, next) as never)
          // Making it then says what is wrong.
          .catch(() => null)
      : null;
    if (code !== null) return setForm({ ...NOTHING_CHOSEN, does: String(at) });
    // An instruction's beginning goes with the end before it.
    const alone = next.length === steps.length - 1;
    rearrange(next, (o) => (o === at || !alone ? null : o > at ? o - 1 : o));
  };

  const actions = actionsOfSteps(
    steps.map(asDrawn),
    phaseOf(exit),
    { prompts },
    os,
    t,
    valueWords,
  );
  const separator = t("settings.workflow.steps.separator");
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
    const inPicture = (line !== null && !again) || removable(at);
    if (inPicture !== (only === "seen")) return [];
    // The box may say more of it: which pieces go along.
    const there = drawn.find(
      (one) =>
        !taken.has(one) &&
        one.does === own?.does &&
        own.with.every((word, i) => one.with[i] === word),
    );
    if (there) taken.add(there);
    const name = own?.does ?? actionName(step.do);
    return [{ step, at, name, more: (there ?? own)?.with ?? [] }];
  });
  // What the box says beside its steps: what becomes of its pieces.
  const beside = drawn.filter((one) => !taken.has(one));

  const row = (
    { step, at, name, more }: (typeof rows)[number],
    index: number,
  ) => {
    const isOpen = opened.includes(at);
    const { steps: next, cannot } = without[at];
    return (
      <li
        key={`${at} ${step.do}`}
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
              className={`block ps-3 -indent-3 ${removable(at) ? "" : "text-ink-2"}`}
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
          {moves(steps, at, -1) && (
            <button
              type="button"
              className={FIELD_BUTTON}
              aria-label={t(`${B}.up`, { step: name })}
              title={t(`${B}.up`, { step: name })}
              onClick={() =>
                rearrange(moved(steps, at, -1), (o) =>
                  o === at ? at - 1 : o === at - 1 ? at : o,
                )
              }
            >
              ↑
            </button>
          )}
          {moves(steps, at, 1) && (
            <button
              type="button"
              className={FIELD_BUTTON}
              aria-label={t(`${B}.down`, { step: name })}
              title={t(`${B}.down`, { step: name })}
              onClick={() =>
                rearrange(moved(steps, at, 1), (o) =>
                  o === at ? at + 1 : o === at + 1 ? at : o,
                )
              }
            >
              ↓
            </button>
          )}
          {(only === "seen" || removable(at)) && (
            <button
              type="button"
              data-removes={at}
              aria-disabled={!removable(at)}
              className={`${FIELD_BUTTON} aria-disabled:opacity-50`}
              aria-label={t(`${B}.removeStep`, { step: name })}
              title={t(`${B}.removeStep`, { step: name })}
              onClick={() => void remove(at)}
            >
              ×
            </button>
          )}
        </div>
        {stays === step && cannot && (
          <p role="status" className="ps-4 pb-1 text-ink-2">
            {why(cannot, (action) => {
              // As the line it stands in calls it.
              const other = steps.findIndex((one) => one.do === action);
              return actions[other]?.does;
            })}
          </p>
        )}
        {starts(step) && (
          <ActionMoment
            step={step}
            name={name}
            exits={exits}
            editing={editing}
            why={why}
            onEdit={onEdit}
            onMoved={onAdded}
          />
        )}
        {form.does === String(at) && next && (
          <WhereItLeads
            changed={{ exits, does: effect(next, false) }}
            takesAway
            form={form}
            put={(part) => setForm((now) => ({ ...now, ...part }))}
            editing={editing}
            drawn={picture}
            scope={scope}
            os={os}
            prompts={prompts}
            onCapturing={onCapturing}
            onAdd={async (edit, thenState) => {
              if (!(await onEdit(edit))) return;
              setForm(NOTHING_CHOSEN);
              if (thenState)
                onAdded({
                  from: exits.map(({ from }) => from),
                  on: exit.on,
                  key: exit.keys ?? "",
                  thenState,
                });
            }}
            onCancel={() => {
              setForm(NOTHING_CHOSEN);
              list.current
                ?.querySelector<HTMLElement>(`[data-removes="${at}"]`)
                ?.focus({ preventScroll: true });
            }}
          />
        )}
        {step.do === CHECK_NAMES && checkNames && (
          <CheckNamesLines words={checkNames} />
        )}
        {isOpen && (
          <StepDetails
            step={step}
            name={actionName(step.do)}
            captureId={(now) => `workflow-step:${exit.id}:${at}:${now}`}
            fixed={!removable(at)}
            parameters={parameters}
            values={values}
            os={os}
            onChange={(next) =>
              setSteps(steps.map((one, i) => (i === at ? next : one)))
            }
            onCapturing={onCapturing}
          />
        )}
      </li>
    );
  };

  if (only === "unseen")
    return rows.length ? (
      <ol data-testid="box-steps-unseen">{rows.map(row)}</ol>
    ) : null;
  return (
    <section aria-label={t(`${B}.stepsTitle`)} data-testid="box-steps">
      {ways && (
        <p className="mb-1" data-testid="shared-end">
          {t(`${B}.sharedEnd`, { ways })}
        </p>
      )}
      {steps.length === 0 && drawn.length === 0 && (
        <p className="text-ink-2">
          {t(`${B}.noSteps`, { add: t(`${B}.addStep`) })}
        </p>
      )}
      <ol ref={list}>
        {rows.map(row)}
        {beside.map((one) => (
          <li key={one.does} className="py-0.5 ps-4 pe-1 -indent-3 text-ink-2">
            {BULLET}
            {inOneLine(one, t)}
          </li>
        ))}
      </ol>
      <AddAction
        exits={exits}
        editing={editing}
        drawn={picture}
        scope={scope}
        os={os}
        prompts={prompts}
        ways={ways}
        neverPostProcesses={values.post_process_mode === "never"}
        onSteps={(next) => {
          const place = next.findIndex((step, i) => step !== steps[i]);
          rearrange(next, (o) => (o >= place ? o + 1 : o));
        }}
        onEdit={onEdit}
        onAdded={onAdded}
        onCapturing={onCapturing}
      />
    </section>
  );
};
