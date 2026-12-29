/**
 * DanyWhere: the actions of a key that is there, in its form (`KeyForm`), of a
 * tap those of one half: `ActionRows` with what a change of them is, stored at
 * once. For one that begins a recording it is asked at which moment of the key
 * it applies (`ActionMoment`), and all actions of a tap's half can apply at the
 * other one (`AllAtOther`). Where boxes after it need the recording an action
 * begins, the page asks first where the box leads without it, and says what
 * goes (`WhereItLeads`). A dictation's end reads every exit of the same end
 * alike, so each change goes for the whole end (`set_steps_of_end`). Below the
 * list stands which key arrives twice (`SentTwice`). What the box could do
 * beside is `AddAction`'s.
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
import { AddAction, WhereItLeads } from "./AddAction";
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
import { circleName } from "./circleNames";
import { useEndless } from "./endless";
import { ActionsPart } from "./KeyForm";
import { hasBegun, useNewExitDraft } from "./newExitDrafts";
import { SentTwice } from "./SentTwice";
import { movingAll, sentTwice, stepsOfBox, useForThisBox } from "./sharedEnd";
import {
  asksForEnd,
  changingOf,
  doingNow,
  filled,
  followsOn,
  NEW,
  NOTHING_CHOSEN,
  type StateExit,
} from "./stateExit";
import {
  hasNoText,
  moved,
  phaseOf,
  sendsPressed,
  stepsOf,
  type Step,
} from "./stepsOfExit";
import type { AddedExit } from "./NewCommandField";
import { foresee, goesWith, type Went } from "./useForeseen";
import { quotedList, several, type WorkflowEdit } from "./workflowEdits";

const B = "settings.workflow.box";

/** Whether a recording would run on in some state no key ends it in. */
const leavesNoEnd = (foreseen: Awaited<ReturnType<typeof foresee>>): boolean =>
  typeof foreseen === "object" && (foreseen?.without_end.length ?? 0) > 0;

interface Props extends ActionsAround {
  /** Every exit the box stands for: a change goes for all. */
  exits: readonly EditableExit[];
  /** Which half of a tap it is; null where it isn't one. */
  half: "press" | "release" | null;
  /** Whether it is the box that was clicked. */
  marked: boolean;
  /** The box's actions, as the picture draws them. */
  drawn: readonly DrawAction[];
  /** The other ways to this end, in words (`otherWays`). */
  ways: string;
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

const isNothing = (went: Went) => went.circles.length + went.exits.length === 0;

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
    /** One that opens. */
    also: number[] = [],
  ): Promise<boolean> => {
    if (!(await onEdit(stepsOfBox(exits, next)))) return false;
    onOpened([
      ...opened.map(where).filter((at): at is number => at !== null && at >= 0),
      ...also,
    ]);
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
  const goWithout = async (at: number): Promise<boolean> => {
    const { steps: next } = without[at];
    if (!next) return false;
    // An instruction's beginning goes with the end before it.
    const alone = next.length === steps.length - 1;
    return rearrange(next, (o) =>
      o === at || !alone ? null : o > at ? o - 1 : o,
    );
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
  ways,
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
  /** The question where the box leads without the action at `does`. */
  const [form, setForm] = useNewExitDraft<StateExit>(
    half ? `away-${half}` : "away",
    NOTHING_CHOSEN,
    (form) => hasBegun(form, NOTHING_CHOSEN),
  );
  /** A text to append that was chosen and isn't typed yet, and where it goes. */
  const [begun, setBegun] = useState<{ step: Step; at: number } | null>(null);
  /** The action only just added, by its place: its key is a proposal. */
  const [chosen, setChosen] = useState<number | null>(null);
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
  /** Takes the action at `at` away, or asks first; whether it went. */
  const removeNow = async (at: number): Promise<boolean> => {
    const { steps: next } = without[at];
    if (!next) return false;
    setForm(NOTHING_CHOSEN);
    setChosen(null);
    const changed = { exits, does: effect(next, false) };
    const edit = forThis(several(doingNow(changed)));
    // Something else runs then, or a recording has no end any more: that is
    // said first.
    const foreseen = await foresee(scope, edit);
    const code =
      phaseThrough(next, runs) !== phaseThrough(steps, runs) &&
      typeof foreseen === "string"
        ? foreseen
        : null;
    // Where nothing goes with it there is nothing to ask: it leads on where
    // the page would propose, and the page says so.
    const from = exits.map((one) => one.from);
    const proposed =
      code === null ? null : changingOf(editing, from, NOTHING_CHOSEN, changed);
    const then = proposed && (await foresee(scope, forThis(proposed)));
    const { to } = filled(editing, from, NOTHING_CHOSEN, { changed });
    if (
      proposed &&
      to !== NEW &&
      typeof then !== "string" &&
      isNothing(goesWith(then)) &&
      isNothing(goesWith(then).by_command) &&
      !leavesNoEnd(then)
    )
      return onEdit(
        proposed,
        // The others that go are named, beside the way back.
        [
          along(at).length > 0
            ? t("settings.workflow.edit.told.wentWith", {
                what: quotedList(along(at), t, i18n.language),
              })
            : "",
          t(`${B}.${along(at).length > 0 ? "leadsNowTo" : "leadsNow"}`, {
            circle: circleName(Number(to), picture, t, "to"),
          }),
        ]
          .filter(Boolean)
          .join(" "),
      );
    if (code !== null) setForm({ ...NOTHING_CHOSEN, does: String(at) });
    else if (leavesNoEnd(foreseen))
      setForm({
        ...NOTHING_CHOSEN,
        does: String(at),
        to: String(followsOn(editing, exit).to),
      });
    else return goWithout(at);
    return false;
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
    // Asked or turned down, the question or the reason stands there first.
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
      {ways && (
        <p className="mb-1" data-testid="shared-end">
          {t(`${B}.sharedEnd`, { ways })}
        </p>
      )}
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
          chosen={chosen}
          onMove={(at, by) => {
            setChosen(null);
            rows.onMove(at, by);
          }}
          onChange={(at, step) => {
            setChosen(null);
            return rows.onChange(at, step);
          }}
          onRemove={(at) => void remove(at)}
          below={(step, at, name) => {
            const next = without[at].steps;
            return (
              <>
                {starts(step) && (
                  <ActionMoment
                    step={step}
                    name={name}
                    exits={exits}
                    // A change of an end's steps goes for all of that end.
                    editing={exit.end === null ? alone : editing}
                    drawn={picture}
                    scope={scope}
                    os={os}
                    why={why}
                    onEdit={onEdit}
                    onMoved={onAdded}
                  />
                )}
                {form.does === String(at) && next && (
                  <WhereItLeads
                    changed={{ exits, does: effect(next, false) }}
                    asks="without"
                    along={along(at)}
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
              </>
            );
          }}
        />
      </div>
      <SentTwice keys={sentTwice(exits, editing)} os={os} />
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
        ways={ways}
        onSteps={(next) => {
          const place = next.findIndex((step, i) => step !== steps[i]);
          // A text is there only once it is typed.
          if (next[place] && hasNoText(next[place]))
            return setBegun({ step: next[place], at: place });
          const added = next[place];
          const asks = added?.do === "send_key" && !sendsPressed(added);
          setChosen(asks ? place : null);
          void rearrange(
            next,
            (o) => (o >= place ? o + 1 : o),
            asks ? [place] : [],
          );
        }}
        onEdit={onEdit}
        onAdded={onAdded}
        onCapturing={onCapturing}
      />
    </ActionsPart>
  );
};
