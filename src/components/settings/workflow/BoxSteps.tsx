/**
 * DanyWhere: the steps of a box in the field at it (W11), as the picture
 * draws them: the same words, one action per bullet with what it is done with
 * below it, in the same order (user, 2026-12-23 and 2026-12-27). Beside each line is what one can do with it: move it, take it
 * away; a click on the line opens what the step holds of its own
 * (`StepDetails`). The steps that stand in no box (recognizing, History)
 * are listed under "More" (`only="unseen"`). A dictation's end reads every
 * exit of the same end alike, so each change goes for the whole end
 * (`set_steps_of_end`).
 */
import React from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, ParameterView } from "@/bindings";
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
  type ValueWords,
} from "@/lib/workflowDiagram/fromView";
import { useSettingsStore } from "@/stores/settingsStore";
import { Dropdown } from "../../ui/Dropdown";
import { CheckNamesLines, useCheckNamesWords } from "./checkNamesLines";
import { FIELD_BUTTON } from "./fieldStyle";
import { doesThere } from "./sharedEnd";
import { StepDetails } from "./StepDetails";
import {
  addable,
  added,
  asDrawn,
  CHECK_NAMES,
  moved,
  moves,
  ownOf,
  phaseOf,
  removable,
  stepsOf,
  type Step,
} from "./stepsOfExit";
import type { Values } from "./WorkflowDefaults";
import type { WorkflowEdit } from "./workflowEdits";

const B = "settings.workflow.box";

interface Props {
  exit: EditableExit;
  /** The steps with a line in the picture, or those without one. */
  only: "seen" | "unseen";
  /** The box's actions, as the picture draws them. */
  drawn: readonly DrawAction[];
  /** The other ways to this end, in words (`otherWays`). */
  ways: string;
  parameters: ParameterView[];
  prompts: { id: string; name: string }[];
  valueWords?: ValueWords;
  scope: Scope;
  os: OSType;
  /** The steps opened, by their place among the exit's steps. */
  opened: readonly number[];
  onOpened: (opened: number[]) => void;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
  onCapturing?: (capturing: boolean) => void;
}

export const BoxSteps: React.FC<Props> = ({
  exit,
  only,
  drawn,
  ways,
  parameters,
  prompts,
  valueWords,
  scope,
  os,
  opened,
  onOpened,
  onEdit,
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

  const setSteps = (next: Step[]) =>
    onEdit({ op: "set_steps_of_end", exit: exit.id, steps: next });
  /** Changes the order or the number of the steps; one opened stays open
   * where it goes. */
  const rearrange = (next: Step[], where: (at: number) => number | null) => {
    void onEdit({
      op: "set_steps_of_end",
      exit: exit.id,
      steps: next,
    }).then((done) => {
      if (!done) return;
      onOpened(
        opened.map(where).filter((at): at is number => at !== null && at >= 0),
      );
    });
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
    const inPicture = (line !== null && !again) || removable(step);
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
  // What the box says beside its steps: that a tap keeps the recording
  // running, and what becomes of its pieces.
  const beside = drawn.filter((one) => !taken.has(one));

  const row = (
    { step, at, name, more }: (typeof rows)[number],
    index: number,
  ) => {
    const isOpen = opened.includes(at);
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
              className={`block ps-3 -indent-3 ${removable(step) ? "" : "text-ink-2"}`}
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
          {removable(step) && (
            <button
              type="button"
              className={FIELD_BUTTON}
              aria-label={t(`${B}.removeStep`, { step: name })}
              title={t(`${B}.removeStep`, { step: name })}
              onClick={() =>
                rearrange(
                  steps.filter((_, i) => i !== at),
                  (o) => (o === at ? null : o > at ? o - 1 : o),
                )
              }
            >
              ×
            </button>
          )}
        </div>
        {step.do === CHECK_NAMES && checkNames && (
          <CheckNamesLines words={checkNames} />
        )}
        {isOpen && (
          <StepDetails
            step={step}
            name={actionName(step.do)}
            captureId={(now) => `workflow-step:${exit.id}:${at}:${now}`}
            fixed={!removable(step)}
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
        <p className="text-ink-2">{t(`${B}.noSteps`)}</p>
      )}
      <ol>
        {rows.map(row)}
        {beside.map((one) => (
          <li key={one.does} className="py-0.5 ps-4 pe-1 -indent-3 text-ink-2">
            {BULLET}
            {inOneLine(one, t)}
          </li>
        ))}
      </ol>
      {addable(steps).length > 0 && steps.length > 0 && (
        <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1">
          <Dropdown
            ariaLabel={t(`${B}.addStep`)}
            compact
            placeholder={`+ ${t(`${B}.addStep`)}`}
            options={addable(steps).map(({ action, grey }) => ({
              value: action,
              label: actionName(action),
              disabled: grey,
              // Its post-processing gets the word lists itself.
              description: grey
                ? t("settings.workflow.checkNames.besidePostProcess")
                : doesThere(action, ways, t),
            }))}
            selectedValue={null}
            onSelect={(action) => {
              const next = added(steps, action);
              const place = next.findIndex((step, i) => step !== steps[i]);
              rearrange(next, (o) => (o >= place ? o + 1 : o));
            }}
          />
        </div>
      )}
    </section>
  );
};
