/**
 * DanyWhere: the actions of a key that is there, in its form (`KeyForm`), of a
 * tap those of one half: `ActionRows` with what a change of them is, stored at
 * once. For one that begins a recording it is asked at which moment of the key
 * it applies (`ActionMoment`), and all actions of a tap's half can apply at the
 * other one (`AllAtOther`). An action the box can't be without as long as it
 * leads where it does stays, and the page says why (`NotChanged`). Each change goes for the box and for no other one that
 * does the same. What the box could do beside is `AddAction`'s.
 */
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import type { DrawAction, Drawn } from "@/lib/workflowDiagram/draw";
import { ActionMoment } from "./ActionMoment";
import {
  actionNames,
  ActionRows,
  openedMoved,
  type ActionsAround,
} from "./ActionRows";
import { AddAction } from "./AddAction";
import { AllAtOther } from "./AllAtOther";
import {
  allAtOther,
  effect,
  phaseThrough,
  removing,
  starts,
} from "./boxActions";
import { cannotWords } from "./cannotWords";
import { phaseOfCircle } from "./circleFacts";
import { useEndless } from "./endless";
import { ActionsPart } from "./KeyForm";
import { movingAll, stepsOfBox, useForThisBox } from "./sharedEnd";
import { asksForEnd, doingNow } from "./stateExit";
import { lacks, moved, phaseOf, stepsOf, type Step } from "./stepsOfExit";
import type { AddedExit } from "./NewCommandField";
import { leadsElsewhere, NotChanged } from "./NotChanged";
import { foresee } from "./useForeseen";
import { quotedList, several, type WorkflowEdit } from "./workflowEdits";

const B = "settings.workflow.box";

interface Props extends ActionsAround {
  /** Every exit the box stands for: a change goes for all. */
  exits: readonly EditableExit[];
  /** Which half of a tap it is; null where it isn't one. */
  half: "press" | "release" | null;
  /** Whether it is the box that was clicked. */
  marked: boolean;
  /** The box's actions, as the picture draws them. */
  drawn: readonly DrawAction[];
  /** The other ways to the release of this tap, which a change leaves alone. */
  others: readonly EditableExit[];
  editing: WorkflowEditing;
  /** The picture the box stands in. */
  picture: Drawn;
  /** The steps opened, by their place among the exit's steps. */
  opened: readonly number[];
  onOpened: (opened: number[]) => void;
  onEdit: (edit: WorkflowEdit, saved?: string) => Promise<boolean>;
  onAdded: (added: AddedExit) => void;
  onCapturing: (capturing: boolean) => void;
}

/** What the rows of a box's actions need, those of the picture and the
 * others alike. */
const useBoxRows = ({
  exits,
  editing,
  picture,
  onOpened,
  onEdit,
  opened,
  ...around
}: Pick<
  Props,
  | "exits"
  | "editing"
  | "picture"
  | "opened"
  | "onOpened"
  | "onEdit"
  | keyof ActionsAround
>) => {
  const { t } = useTranslation();
  const [exit] = exits;
  const steps = stepsOf(exit);
  const runs = phaseOfCircle(editing, exit.from);
  const { why } = cannotWords({
    runs,
    editing,
    drawn: picture,
    scope: around.scope,
    os: around.os,
    t,
  });
  const without = steps.map((_, at) => removing(steps, at, runs));
  /** Changes the order or the number of the steps; one opened stays open
   * where it goes. */
  const rearrange = async (
    next: Step[],
    where: (at: number) => number | null,
  ): Promise<boolean> => {
    if (!(await onEdit(stepsOfBox(exits, next)))) return false;
    onOpened(
      opened.map(where).filter((at): at is number => at !== null && at >= 0),
    );
    return true;
  };
  const rows = {
    ...around,
    steps,
    phase: phaseOf(exit),
    cannotGo: (at: number) => without[at].cannot,
    why,
    onMove: (at: number, by: 1 | -1) =>
      void rearrange(moved(steps, at, by), openedMoved(at, by)),
    onChange: (at: number, next: Step) =>
      onEdit(
        stepsOfBox(
          exits,
          steps.map((one, i) => (i === at ? next : one)),
        ),
      ),
    opened,
    onOpened,
  };
  /** The steps without the action at `at`, one opened staying open. */
  const goWithout = async (at: number, says?: string): Promise<boolean> => {
    const { steps: next } = without[at];
    if (!next) return false;
    // An instruction's beginning goes with the end before it.
    const alone = next.length === steps.length - 1;
    const edit = several(doingNow({ exits, does: effect(next, false) }));
    if (!(await onEdit(edit, says))) return false;
    onOpened(
      alone
        ? opened.filter((o) => o !== at).map((o) => (o > at ? o - 1 : o))
        : [],
    );
    return true;
  };
  return { steps, runs, why, without, rearrange, goWithout, rows };
};

/** The steps of a box that stand in no box (recognizing, History), which are
 * listed under "More". */
export const UnseenSteps: React.FC<Parameters<typeof useBoxRows>[0]> = (
  props,
) => {
  const { rows, goWithout } = useBoxRows(props);
  return (
    <ActionRows {...rows} only="unseen" onRemove={(at) => void goWithout(at)} />
  );
};

export const BoxSteps: React.FC<Props> = ({
  half,
  marked,
  drawn,
  others,
  onAdded,
  ...props
}) => {
  const { t, i18n } = useTranslation();
  const { exits, editing, picture, scope, os, prompts, onEdit, onCapturing } =
    props;
  const { steps, runs, why, without, rearrange, goWithout, rows } =
    useBoxRows(props);
  const [exit] = exits;
  /** The action that couldn't go as long as the box leads where it does, by its
   * place (`NotChanged`). */
  const [stuck, setStuck] = useState<number | null>(null);
  useEffect(() => setStuck(null), [editing]);
  /** An action that was chosen and still lacks its text or its key, and where
   * it goes. */
  const [begun, setBegun] = useState<{ step: Step; at: number } | null>(null);
  const endless = useEndless();
  const forThis = useForThisBox();
  /** This tap without those that share its release. */
  const alone = {
    ...editing,
    exits: editing.exits.filter((one) => !others.includes(one)),
  };
  const list = useRef<HTMLDivElement>(null);
  /** The other actions that go with the one at `at`. */
  const along = (at: number): string[] => {
    const next = without[at].steps ?? [];
    return actionNames(
      steps.filter((step, i) => i !== at && !next.includes(step)),
      phaseOf(exit),
      props,
      t,
    );
  };
  /** The box without the action at `at` and those that go with it. */
  const withoutIt = (at: number) => ({
    exits,
    does: effect(without[at].steps ?? [], false),
  });
  /** What is said once it went: the others that went too are named. */
  const saidOf = (at: number) =>
    along(at).length > 0
      ? t("settings.workflow.edit.told.wentWith", {
          what: quotedList(along(at), t, i18n.language),
        })
      : undefined;
  /** Takes the action at `at` away and nothing else, or says why it can't go;
   * whether it went. */
  const removeNow = async (at: number): Promise<boolean> => {
    const { steps: next } = without[at];
    if (!next) return false;
    setStuck(null);
    const changed = withoutIt(at);
    if (
      phaseThrough(next, runs) !== phaseThrough(steps, runs) &&
      typeof (await foresee(scope, forThis(several(doingNow(changed))))) ===
        "string" &&
      leadsElsewhere(editing, changed)
    ) {
      setStuck(at);
      return false;
    }
    return goWithout(at, saidOf(at));
  };
  // Each × pressed while the program still answers for the one before goes
  // after it, with the steps as they are then.
  const waiting = useRef<{ steps: Step[]; after: WorkflowEditing | null }>({
    steps: [],
    after: null,
  });
  const isRemoving = useRef(false);
  const [, lookAgain] = useState(0);
  const remove = async (at: number) => {
    if (isRemoving.current) {
      waiting.current.steps.push(steps[at]);
      return;
    }
    isRemoving.current = true;
    const went = await removeNow(at);
    isRemoving.current = false;
    // Turned down, the reason stands there first.
    if (went) waiting.current.after = editing;
    else waiting.current.steps = [];
    // The page may have read the workflow again before this went on.
    lookAgain((n) => n + 1);
  };
  useEffect(() => {
    const { after, steps: wanted } = waiting.current;
    if (after === null || after === editing || isRemoving.current) return;
    waiting.current.after = null;
    const [first, ...rest] = wanted;
    waiting.current.steps = rest;
    const at = steps.findIndex(
      (step) => JSON.stringify(step) === JSON.stringify(first),
    );
    if (first && at >= 0) void remove(at);
  });

  const all = half && steps.length > 0 ? allAtOther(alone, exit) : null;
  const moveAll = async () => {
    if (!all || all.cannot) return;
    const { at } = all;
    // As after an action added: a recording nothing ends yet asks for that.
    const edit = forThis(movingAll(all));
    const then = await foresee(scope, edit);
    const next = asksForEnd(
      editing,
      at,
      phaseThrough(all.steps, phaseOfCircle(editing, at[0].from)),
      endless(then),
    );
    if (!(await onEdit(edit))) return;
    props.onOpened([]);
    onAdded(
      next ?? {
        from: at.map(({ from }) => from),
        on: at[0].on,
        key: at[0].keys ?? "",
      },
    );
  };

  return (
    <ActionsPart half={half} marked={marked}>
      {steps.length === 0 && drawn.length === 0 && (
        <p className="text-ink-2">
          {half
            ? t("settings.workflow.form.noAction")
            : t(`${B}.noSteps`, { add: t(`${B}.addStep`) })}
        </p>
      )}
      <div ref={list}>
        <ActionRows
          {...rows}
          drawn={drawn}
          onRemove={(at) => void remove(at)}
          below={(step, at, name) => {
            return (
              <>
                {starts(step) && (
                  <ActionMoment
                    step={step}
                    name={name}
                    exits={exits}
                    editing={alone}
                    drawn={picture}
                    scope={scope}
                    os={os}
                    why={why}
                    onEdit={onEdit}
                    onMoved={onAdded}
                  />
                )}
                {stuck === at && (
                  <NotChanged
                    changed={withoutIt(at)}
                    along={along(at)}
                    editing={editing}
                    drawn={picture}
                    scope={scope}
                    os={os}
                    onLead={async (edit) => {
                      if (await onEdit(edit, saidOf(at))) setStuck(null);
                    }}
                    onCancel={() => {
                      setStuck(null);
                      list.current
                        ?.querySelector<HTMLElement>(`[data-removes="${at}"]`)
                        ?.focus({ preventScroll: true });
                    }}
                  />
                )}
              </>
            );
          }}
        />
      </div>
      {begun && (
        <ActionRows
          {...rows}
          steps={[begun.step]}
          cannotGo={() => null}
          opened={[0]}
          onOpened={() => setBegun(null)}
          chosen={0}
          onRemove={() => setBegun(null)}
          onChange={async (_, step) => {
            const { at } = begun;
            const went = await rearrange(
              [...steps.slice(0, at), step, ...steps.slice(at)],
              (o) => (o >= at ? o + 1 : o),
            );
            if (went) setBegun(null);
            return went;
          }}
        />
      )}
      {/* One that begins a recording has its moment beside it already. */}
      {half && all && !steps.every(starts) && (
        <AllAtOther
          half={half}
          why={all.cannot && why(all.cannot)}
          onMove={() => void moveAll()}
        />
      )}
      <AddAction
        half={half}
        exits={exits}
        editing={editing}
        drawn={picture}
        scope={scope}
        os={os}
        prompts={prompts}
        onSteps={(next) => {
          const place = next.findIndex((step, i) => step !== steps[i]);
          // It is there only once nothing of it is missing.
          if (next[place] && lacks(next[place]))
            return setBegun({ step: next[place], at: place });
          void rearrange(next, (o) => (o >= place ? o + 1 : o));
        }}
        onEdit={onEdit}
      />
    </ActionsPart>
  );
};
