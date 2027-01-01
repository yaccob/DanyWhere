/**
 * DanyWhere: the actions of a box that is there, in its form (`KeyForm`):
 * `ActionRows` with what a change of them is, stored at once. Each change goes
 * for the box and for no other one that does the same. What the box could do
 * beside is `AddAction`'s.
 */
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import type { DrawAction, Drawn } from "@/lib/workflowDiagram/draw";
import { phaseShown } from "@/lib/workflowDiagram/fromView";
import { ActionRows, openedMoved, type ActionsAround } from "./ActionRows";
import { AddAction } from "./AddAction";
import { without } from "./boxActions";
import type { CirclePhase } from "./circleFacts";
import { ActionsPart } from "./KeyForm";
import { stepsOfBox } from "./sharedEnd";
import { lacks, moved, stepsOf, type Step } from "./stepsOfExit";
import type { WorkflowEdit } from "./workflowEdits";

const B = "settings.workflow.box";

interface Props extends ActionsAround {
  /** Every exit the box stands for: a change goes for all. */
  exits: readonly EditableExit[];
  /** What runs where it stands. */
  runs: CirclePhase;
  /** The box's actions, as the picture draws them. */
  drawn: readonly DrawAction[];
  editing: WorkflowEditing;
  /** The picture the box stands in. */
  picture: Drawn;
  /** The steps opened, by their place among the exit's steps. */
  opened: readonly number[];
  onOpened: (opened: number[]) => void;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
}

/** What the rows of a box's actions need, those of the picture and the
 * others alike. */
const useBoxRows = ({
  exits,
  runs,
  onOpened,
  onEdit,
  opened,
  ...around
}: Pick<
  Props,
  "exits" | "runs" | "opened" | "onOpened" | "onEdit" | keyof ActionsAround
>) => {
  const [exit] = exits;
  const steps = stepsOf(exit);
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
    phase: phaseShown(runs),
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
  return { steps, rearrange, rows };
};

/** The steps of a box that stand in no box (recognizing, History), which are
 * listed under "More". */
export const UnseenSteps: React.FC<Parameters<typeof useBoxRows>[0]> = (
  props,
) => <ActionRows {...useBoxRows(props).rows} only="unseen" />;

export const BoxSteps: React.FC<Props> = ({ drawn, ...props }) => {
  const { t } = useTranslation();
  const { exits, runs, editing, picture, scope, os, prompts, onEdit } = props;
  const { steps, rearrange, rows } = useBoxRows(props);
  const [exit] = exits;
  /** An action that was chosen and still lacks its text or its key, and where
   * it goes. */
  const [begun, setBegun] = useState<{ step: Step; at: number } | null>(null);
  const list = useRef<HTMLDivElement>(null);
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
    const next = without(steps, at);
    const went = await rearrange(next, (o) => next.indexOf(steps[o]));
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

  return (
    <ActionsPart>
      {steps.length + drawn.length === 0 && exit.to !== exit.from && (
        <p className="text-ink-2">
          {t(`${B}.noSteps`, { add: t(`${B}.addStep`) })}
        </p>
      )}
      <div ref={list}>
        <ActionRows
          {...rows}
          drawn={drawn}
          onRemove={(at) => void remove(at)}
        />
      </div>
      {begun && (
        <ActionRows
          {...rows}
          steps={[begun.step]}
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
      <AddAction
        exits={exits}
        runs={runs}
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
