import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { ActionRows, openedMoved, type ActionsAround } from "./ActionRows";
import { AddToNew } from "./AddAction";
import { AllAtOther } from "./AllAtOther";
import {
  canBeSent,
  effectsOf,
  removing,
  type Effect,
  type Cannot,
} from "./boxActions";
import { cannotWords } from "./cannotWords";
import type { CirclePhase } from "./circleFacts";
import { phaseShown } from "./effectWords";
import { ActionsPart } from "./KeyForm";
import { isBothHalves } from "./possibleHere";
import { SentTwice } from "./SentTwice";
import { sentTwiceByNew } from "./sharedEnd";
import type { Filled, StateExit } from "./stateExit";
import { moved, POST_PROCESS, sendsPressed, type Step } from "./stepsOfExit";

const B = "settings.workflow.box";

/**
 * DanyWhere: the actions of a new key in its form, of a tap those of each half,
 * as at one that is there (`BoxSteps`); nothing is stored, a change only is
 * what the form then says (`own` and `late` in `stateExit.ts`).
 */
export const NewActions: React.FC<
  ActionsAround & {
    now: Filled;
    put: (part: Partial<StateExit>) => void;
    /** The states the key moves in, and what runs there. */
    from: readonly number[];
    runs: CirclePhase;
    editing: WorkflowEditing;
    drawn: Drawn;
  }
> = ({ now, put, from, runs, editing, drawn, ...around }) => {
  const { does, late, between } = now;
  const setFirst = (steps: Step[]) => put({ does: "", own: steps });
  const choose = (chosen: Effect) =>
    effectsOf(editing, from).some(({ id }) => id === chosen.id)
      ? put({ does: chosen.id, own: null })
      : setFirst(chosen.steps);
  const setLate = (steps: Step[]) => put({ late: steps });
  const common = { ...around, keys: now.keys, editing, drawn };
  if (!isBothHalves(now.on))
    return (
      <Half
        {...common}
        half={null}
        from={from}
        runs={runs}
        does={does}
        onSteps={setFirst}
        onChoose={choose}
      />
    );
  return (
    <div className="space-y-2">
      <Half
        {...common}
        half="press"
        from={from}
        runs={runs}
        does={does}
        onSteps={setFirst}
        onChoose={choose}
        otherDoes={late.steps.length > 0}
        onOther={() => put({ does: "", own: [], late: does.steps })}
      />
      <Half
        {...common}
        half="release"
        from={NO_STATE}
        runs={between}
        does={late}
        onSteps={setLate}
        onChoose={(chosen) => setLate(chosen.steps)}
        otherDoes={does.steps.length > 0}
        onOther={() => put({ does: "", own: late.steps, late: [] })}
      />
    </div>
  );
};

/** Post-processing stands open at a new key: which prompt, and whether earlier
 * dictations go along, belongs to choosing it. */
const postProcessAt = (steps: readonly Step[]): number[] =>
  steps.flatMap((step, at) => (step.do.startsWith(POST_PROCESS) ? [at] : []));

/** The state a new key is down in has no number yet. */
const NO_STATE: readonly number[] = [];

const Half: React.FC<
  ActionsAround & {
    half: "press" | "release" | null;
    from: readonly number[];
    runs: CirclePhase;
    keys: string;
    /** What it does, as `like` says perhaps as an end there is. */
    does: Effect;
    editing: WorkflowEditing;
    drawn: Drawn;
    onSteps: (steps: Step[]) => void;
    onChoose: (does: Effect) => void;
    /** Whether the other half does something, and all actions go there. */
    otherDoes?: boolean;
    onOther?: () => void;
  }
> = ({
  half,
  from,
  runs,
  keys,
  does,
  editing,
  drawn,
  onSteps,
  onChoose,
  otherDoes = false,
  onOther,
  ...around
}) => {
  const { t } = useTranslation();
  const { scope, os, prompts } = around;
  const { steps } = does;
  const [opened, setOpened] = useState(() => postProcessAt(steps));
  const [chosen, setChosen] = useState<number | null>(null);
  const { why } = cannotWords({ runs, editing, drawn, scope, os, t });
  const without = steps.map((_, at) => removing(steps, at, runs));
  const busy: Cannot = { because: "busyHalf" };
  return (
    <ActionsPart half={half}>
      {steps.length === 0 && (
        <p className="text-ink-2">
          {half
            ? t("settings.workflow.form.noAction")
            : t(`${B}.noSteps`, { add: t(`${B}.addStep`) })}
        </p>
      )}
      <ActionRows
        {...around}
        steps={steps}
        phase={phaseShown(runs)}
        cannotGo={(at) => without[at].cannot}
        why={why}
        onMove={(at, by) => {
          setChosen(null);
          setOpened(opened.map(openedMoved(at, by)));
          onSteps(moved(steps, at, by));
        }}
        onRemove={(at) => {
          const { steps: next } = without[at];
          if (!next) return;
          setChosen(null);
          setOpened(
            next.length < steps.length - 1
              ? []
              : opened.flatMap((o) => (o === at ? [] : o > at ? o - 1 : o)),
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
      {/* The key can be chosen after its action. */}
      {keys && steps.some(sendsPressed) && !canBeSent(keys) && (
        <p className="mt-1 text-ink-2" data-testid="key-not-sent">
          {why({ because: "keyCannotBeSent" })}
        </p>
      )}
      <SentTwice keys={sentTwiceByNew(does, from, keys, editing)} os={os} />
      {half && onOther && steps.length > 0 && (
        <AllAtOther
          half={half}
          why={otherDoes ? why(busy) : null}
          onMove={() => {
            setOpened([]);
            onOther();
          }}
        />
      )}
      <div className="mt-1 flex">
        <AddToNew
          {...{ from, steps, runs, keys, editing, drawn, scope, os, prompts }}
          onChoose={(picked, instead) => {
            const place = picked.steps.findIndex(
              (step, i) => step !== steps[i],
            );
            const stay = instead
              ? []
              : opened.map((o) => (o >= place ? o + 1 : o));
            // It asks for something at once: its text, or which key.
            const added = picked.steps[place];
            const asks =
              added?.do === "type_text" ||
              (!instead && added?.do === "send_key" && !sendsPressed(added))
                ? place
                : null;
            setChosen(asks);
            setOpened([
              ...new Set([
                ...stay,
                ...postProcessAt(picked.steps),
                ...(asks === null ? [] : [asks]),
              ]),
            ]);
            onChoose(picked);
          }}
        />
      </div>
    </ActionsPart>
  );
};
