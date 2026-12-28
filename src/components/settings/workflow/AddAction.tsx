import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type EditableExit, type WorkflowEditing } from "@/bindings";
import { cancelOnEscape } from "@/lib/escapeLayers";
import type { Scope } from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { isOther, keyInWords } from "./anyOtherKey";
import {
  offersAt,
  phaseThrough,
  SWITCH,
  type Cannot,
  type Offer,
} from "./boxActions";
import { phaseOfCircle } from "./circleFacts";
import { alongInWords, stateOption } from "./circleNames";
import { effectOptions } from "./effectWords";
import { menuFor } from "./fieldStyle";
import { HeldInstead } from "./HeldInstead";
import { ImpossibleHere } from "./ImpossibleHere";
import { LeadsTo } from "./LeadsTo";
import type { AddedExit } from "./NewCommandField";
import { hasBegun, useNewExitDraft } from "./newExitDrafts";
import { NewStateForm } from "./NewStateForm";
import { doesThere } from "./sharedEnd";
import {
  changingOf,
  doingNow,
  filled,
  followsOn,
  goesWith,
  hasAnEnd,
  impossible,
  NEW,
  NOTHING_CHOSEN,
  targetsOf,
  type Changed,
  type StateExit,
} from "./stateExit";
import { stepsOf, type Step } from "./stepsOfExit";
import { useRefusal } from "./useRefusal";
import {
  listOf,
  refusalSentence,
  several,
  type WorkflowEdit,
} from "./workflowEdits";

const B = "settings.workflow.box";

/** The names of the actions a box can't do, in the picture's words where it
 * has one. */
const SEEN: Record<string, string> = {
  start_recording: "startText",
  start_instruction: "startInstruction",
  start_secret: "startTextAhead",
  reveal_recording: "showText",
  stop_recording: "finishText",
  discard_recording: "discardRecording",
};

/**
 * DanyWhere: "+ Add an action" at every box, whatever it does already and
 * also where it only leads on (user, 2026-12-28): all there is, what can't
 * be there grey with why (`boxActions.ts`). An action after which something
 * else runs, as after a start, needs a state that fits: where the program
 * takes the one the box leads to, it stays; else it is asked here where the
 * box leads from now on, a new state proposed, and nothing is changed before.
 */
export const AddAction: React.FC<{
  /** Every exit the box stands for: a change goes for all. */
  exits: readonly EditableExit[];
  editing: WorkflowEditing;
  drawn: Drawn;
  scope: Scope;
  os: OSType;
  prompts: { id: string; name: string }[];
  /** The other ways to this end, in words (`otherWays`). */
  ways: string;
  neverPostProcesses: boolean;
  /** Gives the box these steps, where nothing else runs after them. */
  onSteps: (steps: Step[]) => void;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
  onAdded: (exit: AddedExit) => void;
  onCapturing: (capturing: boolean) => void;
}> = ({
  exits,
  editing,
  drawn,
  scope,
  os,
  prompts,
  ways,
  neverPostProcesses,
  onSteps,
  onEdit,
  onAdded,
  onCapturing,
}) => {
  const { t } = useTranslation();
  const list = useRef<HTMLDivElement>(null);
  const [form, setForm] = useNewExitDraft<StateExit>(
    "action",
    NOTHING_CHOSEN,
    (form) => hasBegun(form, NOTHING_CHOSEN),
  );
  const put = (part: Partial<StateExit>) =>
    setForm((now) => ({ ...now, ...part }));
  const own = exits[0];
  const from = exits.map((exit) => exit.from);
  const steps = stepsOf(own);
  const runs = phaseOfCircle(editing, own.from);
  const offers = offersAt(editing, from, steps, {
    keys: own.keys,
    passesKeys: os === "macos",
    neverPostProcesses,
  });

  const named = (action: string) =>
    SEEN[action]
      ? t(
          `settings.workflow.steps.${
            action === "stop_recording" && runs === "instruction"
              ? "finishInstruction"
              : SEEN[action]
          }`,
        )
      : t(`${B}.actions.${action}`, { defaultValue: action });
  const why = ({ because, action }: Cannot) =>
    because === "neverPostProcesses"
      ? refusalSentence("post-process-never", t, scope.kind === "defaults", os)
      : because === "takeAwayFirst" && action === "post_process"
        ? // Its post-processing gets the word lists itself.
          t("settings.workflow.checkNames.besidePostProcess")
        : t(
            `${B}.cannot.${because}`,
            action ? { action: named(action) } : undefined,
          );
  // A whole effect says all the box then does; an action beside others is
  // called by its name.
  const whole = effectOptions(
    offers.flatMap(({ effect }) => (effect ? [effect] : [])),
    runs,
    false,
    { editing, drawn, os, t, prompts },
  );
  const more = steps.some((step) => step.do === "recognize");
  const valueOf = ({ action, effect }: Offer) => effect?.id ?? `no ${action}`;
  const options = offers.map((offer) => {
    const value = valueOf(offer);
    const all = whole.find((one) => one.value === value);
    if (offer.cannot)
      return {
        value,
        label: named(offer.action),
        disabled: true,
        description: why(offer.cannot),
      };
    return more || offer.action === "pass_key" || !all
      ? {
          value,
          label: named(offer.action),
          description: doesThere(offer.action, ways, t),
        }
      : all;
  });

  const choose = async (value: string) => {
    const effect = offers.find((offer) => valueOf(offer) === value)?.effect;
    if (!effect) return;
    setForm(NOTHING_CHOSEN);
    if (phaseThrough(effect.steps, runs) === phaseThrough(steps, runs))
      return onSteps(effect.steps);
    const edit = several(doingNow({ exits, does: effect }));
    const code = await commands
      .checkWorkflowEdit(scope, edit as never)
      // Making it then says what is wrong.
      .catch(() => null);
    if (code !== null) return put({ does: value });
    // Where it leads stays. A recording nothing ends yet asks for the key that
    // does, at the state it goes on in once this one's is up.
    const { by, to } = followsOn(editing, own);
    const asks =
      phaseThrough(effect.steps, runs) !== "idle" && !hasAnEnd(editing, to);
    if (!(await onEdit(edit)) || !asks) return;
    onAdded({
      from: by === own ? from : [by.from],
      on: by.on,
      key: by.keys ?? "",
      thenState: true,
      whole: true,
    });
  };

  const wanted = offers.find(({ effect }) => effect?.id === form.does)?.effect;
  return (
    <>
      <div
        ref={list}
        className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1"
      >
        <Dropdown
          ariaLabel={t(`${B}.addStep`)}
          compact
          placeholder={`+ ${t(`${B}.addStep`)}`}
          options={options}
          menuClassName={menuFor(options)}
          selectedValue={wanted ? form.does : null}
          onSelect={(value) => void choose(value)}
        />
      </div>
      {wanted && wanted.id !== SWITCH && (
        <WhereItLeads
          changed={{ exits, does: wanted }}
          {...{ form, put, editing, drawn, scope, os, prompts, onCapturing }}
          onAdd={async (edit, thenState) => {
            if (!(await onEdit(edit))) return;
            setForm(NOTHING_CHOSEN);
            if (thenState)
              onAdded({ from, on: own.on, key: own.keys ?? "", thenState });
          }}
          onCancel={() => {
            setForm(NOTHING_CHOSEN);
            list.current
              ?.querySelector<HTMLElement>("[role=combobox]")
              ?.focus({ preventScroll: true });
          }}
        />
      )}
    </>
  );
};

/** Asks where a box leads that gets an action its state doesn't fit: first
 * why it doesn't, then the states that do, a new one among them. */
const WhereItLeads: React.FC<{
  changed: Changed;
  form: StateExit;
  put: (part: Partial<StateExit>) => void;
  editing: WorkflowEditing;
  drawn: Drawn;
  scope: Scope;
  os: OSType;
  prompts: { id: string; name: string }[];
  onAdd: (edit: WorkflowEdit, thenState: boolean) => Promise<void>;
  onCancel: () => void;
  onCapturing: (capturing: boolean) => void;
}> = ({
  changed,
  form,
  put,
  editing,
  drawn,
  scope,
  os,
  prompts,
  onAdd,
  onCancel,
  onCapturing,
}) => {
  const { t, i18n } = useTranslation();
  const from = changed.exits.map((exit) => exit.from);
  const now = filled(editing, from, form, { changed });
  const why = impossible(editing, from, form, { changed });
  const edit = changingOf(editing, from, form, changed);
  const code = useRefusal(scope, edit);
  const went = edit && goesWith(editing, edit);
  const goes =
    went && went.circles.length + went.exits.length > 0
      ? listOf(
          alongInWords(went, editing.exits, drawn, os, t),
          t,
          i18n.language,
        )
      : "";
  // Escape ends the question alone. While a field in it records a key it is
  // that one's; the field around listens again right after that, so this waits
  // to be the one in front.
  const [listens, setListens] = useState(true);
  const cancel = useRef(onCancel);
  cancel.current = onCancel;
  useEffect(
    () =>
      listens ? cancelOnEscape(window, () => cancel.current()) : undefined,
    [listens],
  );
  const capturing = (now: boolean) => {
    onCapturing(now);
    if (now) setListens(false);
    else setTimeout(() => setListens(true), 0);
  };
  return (
    <div
      role="group"
      aria-label={t("settings.workflow.edit.target")}
      data-testid="action-leads"
      className="mt-2 space-y-2 border-s-2 border-logo-primary ps-3"
    >
      <p role="status">
        {t(`${B}.${now.phase === "idle" ? "needsNone" : "needsRecording"}`)}
      </p>
      <LeadsTo
        ariaLabel={t("settings.workflow.edit.target")}
        options={targetsOf(editing, from, form, { changed }).map((value) =>
          value === NEW
            ? { value, label: t("settings.workflow.edit.newCircle") }
            : stateOption(Number(value), drawn, t),
        )}
        selected={now.to}
        onSelect={(value) => put({ to: value })}
      />
      {now.to === NEW && (
        <NewStateForm
          {...{ now, form, put, editing, drawn, os, prompts }}
          onCapturing={capturing}
        />
      )}
      {now.to !== NEW && now.on === "tap" && !isOther(now.keys) && !why && (
        <p className="text-ink-2">
          {t("settings.workflow.possible.tapped", {
            keys: keyInWords(now.keys, os, t),
          })}
        </p>
      )}
      <ImpossibleHere
        why={why}
        os={os}
        onInstead={put}
        toBox={() => undefined}
      />
      {why?.kind === "needsHeld" && (
        <HeldInstead
          {...{ editing, drawn, os }}
          circle={Number(now.to)}
          down={now.down}
          onInstead={(free) => put({ to: String(free) })}
        />
      )}
      {!why && code !== null && (
        <p role="status" className="text-error" data-testid="workflow-refused">
          {refusalSentence(code, t, scope.kind === "defaults", os)}
        </p>
      )}
      {goes !== "" && !why && (
        <p role="status" data-testid="action-goes-along">
          {t(`${B}.goesWithIt`, { what: goes })}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          disabled={!edit || why !== null || code !== null}
          onClick={() =>
            edit && void onAdd(edit, now.to === NEW && now.down.length > 0)
          }
        >
          {t("settings.workflow.edit.addConfirm")}
        </Button>
        <Button variant="secondary" size="sm" onClick={onCancel}>
          {t("settings.workflow.edit.cancel")}
        </Button>
      </div>
    </div>
  );
};
