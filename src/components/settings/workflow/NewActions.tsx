import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { phaseShown } from "@/lib/workflowDiagram/fromView";
import { ActionRows, openedMoved, type ActionsAround } from "./ActionRows";
import { AddToNew } from "./AddAction";
import { effectsOf, without, type Effect } from "./boxActions";
import type { Here } from "./circleFacts";
import { ActionsPart } from "./KeyForm";
import { isBothHalves } from "./possibleHere";
import type { Filled, StateExit } from "./stateExit";
import { lacks, moved, POST_PROCESS, type Step } from "./stepsOfExit";

const B = "settings.workflow.box";

/** Post-processing stands open at a new key: which prompt, and whether earlier
 * dictations go along, belongs to choosing it. */
const postProcessAt = (steps: readonly Step[]): number[] =>
  steps.flatMap((step, at) => (step.do.startsWith(POST_PROCESS) ? [at] : []));

/**
 * DanyWhere: the actions of a new key in its form, one list as at one that is
 * there (`BoxSteps`), of a tap those as its key goes up: its press does nothing,
 * and who wants an action there chooses "press down". Nothing is stored, a
 * change only is what the form then says (`own` in `stateExit.ts`).
 */
export const NewActions: React.FC<
  Omit<ActionsAround, "own"> & {
    now: Filled;
    put: (part: Partial<StateExit>) => void;
    /** Where the key moves. */
    here: Here;
    editing: WorkflowEditing;
    drawn: Drawn;
  }
> = ({ now, put, here: from, editing, drawn, ...given }) => {
  const { keys } = now;
  const { steps } = now.does;
  // Of several, or where several lead, nobody can say which was pressed.
  const isOne = now.all.length < 2 && !from.oneOf?.flat().includes(keys);
  const around = { ...given, own: isOne ? keys : "" };
  // A tap's key goes up out of a state that has no number yet and isn't rest.
  const here = isBothHalves(now.on)
    ? { ...from, circles: from.circles.filter(Boolean) }
    : from;
  const onSteps = (own: Step[]) => put({ does: "", own });
  // Only one that has to name the exit it is like goes by its name: the steps
  // of another by that name may have a key or a text this one still lacks.
  const onChoose = (chosen: Effect) =>
    chosen.like !== null &&
    effectsOf(editing, here).some(({ id }) => id === chosen.id)
      ? put({ does: chosen.id, own: null })
      : onSteps(chosen.steps);
  const { t } = useTranslation();
  const { scope, os, prompts } = around;
  const [opened, setOpened] = useState(() => postProcessAt(steps));
  const [chosen, setChosen] = useState<number | null>(null);
  return (
    <ActionsPart>
      {steps.length === 0 && keys && now.to && (
        <p className="text-ink-2" data-testid="only-leads-on">
          {t(`${B}.noSteps`, { add: t(`${B}.addStep`) })}
        </p>
      )}
      <ActionRows
        {...around}
        steps={steps}
        phase={phaseShown(here.phase)}
        onMove={(at, by) => {
          setChosen(null);
          setOpened(opened.map(openedMoved(at, by)));
          onSteps(moved(steps, at, by));
        }}
        onRemove={(at) => {
          const next = without(steps, at);
          setChosen(null);
          setOpened(
            opened.map((o) => next.indexOf(steps[o])).filter((o) => o >= 0),
          );
          onSteps(next);
        }}
        onChange={async (at, step) => {
          setChosen(null);
          onSteps(steps.map((one, i) => (i === at ? step : one)));
          return true;
        }}
        opened={opened}
        onOpened={setOpened}
        chosen={chosen}
      />
      <div className="mt-1 flex">
        <AddToNew
          {...{ here, steps, keys, editing, drawn, scope, os, prompts }}
          onChoose={(does, instead) => {
            const place = does.steps.findIndex((step, i) => step !== steps[i]);
            const stay = instead
              ? []
              : opened.map((o) => (o >= place ? o + 1 : o));
            // It asks for something at once: its text, or which key.
            const added = does.steps[place];
            const asks =
              added?.do === "type_text" ||
              (!instead && added?.do === "send_key" && lacks(added))
                ? place
                : null;
            setChosen(asks);
            setOpened([
              ...new Set([
                ...stay,
                ...postProcessAt(does.steps),
                ...(asks === null ? [] : [asks]),
              ]),
            ]);
            onChoose(does);
          }}
        />
      </div>
    </ActionsPart>
  );
};
