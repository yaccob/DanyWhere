import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { cancelOnEscape } from "@/lib/escapeLayers";
import type { Scope } from "@/lib/profileScope";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { useSettingJump } from "../profiles/scope/settingJumpStore";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import {
  insteadAt,
  offersAt,
  phaseThrough,
  SWITCH,
  type Effect,
  type Offer,
} from "./boxActions";
import { actionNames, useLayerValues } from "./ActionRows";
import { cannotWords } from "./cannotWords";
import { phaseOfCircle, type CirclePhase } from "./circleFacts";
import {
  alongInWords,
  circleName,
  stateOption,
  withoutEndInWords,
} from "./circleNames";
import { effectOptions, phaseShown } from "./effectWords";
import { useEndless } from "./endless";
import { bringIntoSight } from "./fieldScroll";
import { FIELD_BUTTON, menuFor } from "./fieldStyle";
import { FormFoot } from "./FormFoot";
import { HeldInstead } from "./HeldInstead";
import { ImpossibleHere } from "./ImpossibleHere";
import { LeadsTo } from "./LeadsTo";
import type { AddedExit } from "./NewCommandField";
import { hasBegun, useNewExitDraft } from "./newExitDrafts";
import { NewStateForm } from "./NewStateForm";
import { doesThere, useForThisBox } from "./sharedEnd";
import {
  asksForEnd,
  beginsElsewhere,
  changingOf,
  doingNow,
  filled,
  followsOn,
  impossible,
  leadingTo,
  NEW,
  NOTHING_CHOSEN,
  targetsOf,
  type Changed,
  type StateExit,
} from "./stateExit";
import { stepsOf, type Step } from "./stepsOfExit";
import { surelyDownAt } from "./possibleHere";
import { foresee, goesWith, useForeseen, type Went } from "./useForeseen";
import { useRefusal } from "./useRefusal";
import {
  listOf,
  wordsOf,
  quotedList,
  refusalSentence,
  several,
  type WorkflowEdit,
} from "./workflowEdits";

const B = "settings.workflow.box";

/** `offers` as a list shows them: first what can be, by what the key then does,
 * then what can't, grey with why. An action beside others is called by its
 * name. */
const useOffered = (
  offers: Offer[],
  steps: readonly Step[],
  runs: CirclePhase,
  ways: string,
  {
    editing,
    drawn,
    scope,
    os,
    prompts,
  }: {
    editing: WorkflowEditing;
    drawn: Drawn;
    scope: Scope;
    os: OSType;
    prompts: { id: string; name: string }[];
  },
) => {
  const { t } = useTranslation();
  const { named, why } = cannotWords({ runs, editing, drawn, scope, os, t });
  // A whole effect says all the box then does.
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
  const effectOf = (value: string) =>
    offers.find((offer) => valueOf(offer) === value)?.effect ?? null;
  return { options, effectOf };
};

const NEVER = "neverPostProcesses";

/** The list "+ Add an action", the same for a key that is there and for a new
 * one. */
const ActionList: React.FC<{
  offers: readonly Offer[];
  options: ReturnType<typeof useOffered>["options"];
  scope: Scope;
  selected?: string | null;
  onChoose: (value: string) => void;
}> = ({ offers, options, scope, selected = null, onChoose }) => {
  const { t } = useTranslation();
  return (
    <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
      <Dropdown
        ariaLabel={t(`${B}.addStep`)}
        compact
        placeholder={`+ ${t(`${B}.addStep`)}`}
        options={options}
        menuClassName={menuFor(options)}
        selectedValue={selected}
        onSelect={onChoose}
      />
      {/* What is grey for that alone is switched on there. */}
      {offers.some(({ cannot }) => cannot?.because === NEVER) && (
        <button
          type="button"
          className={FIELD_BUTTON}
          onClick={() =>
            useSettingJump.getState().request({
              profileId: scope.kind === "profile" ? scope.id : null,
              field: "post_process_mode",
            })
          }
        >
          {t("settings.workflow.bar.postProcess", {
            mode: t("settings.postProcessing.mode.options.never"),
          })}
        </button>
      )}
    </div>
  );
};

/** "+ Add an action" at a key that isn't there yet, where `runs` runs: nothing
 * is stored, so what is chosen is what the key then does. What it could do
 * instead of all it does, such as to discard the recording it is proposed to
 * end, is in the same list, with what it replaces. */
export const AddToNew: React.FC<
  {
    from: readonly number[];
    steps: Step[];
    runs: CirclePhase;
    keys: string;
    /** `instead`: it replaces all the key does. */
    onChoose: (does: Effect, instead: boolean) => void;
  } & Parameters<typeof useOffered>[4]
> = ({ from, steps, runs, keys, onChoose, ...told }) => {
  const { t, i18n } = useTranslation();
  const { editing, os, prompts } = told;
  const here = {
    keys: keys || null,
    passesKeys: os === "macos",
    neverPostProcesses:
      useLayerValues(told.scope).post_process_mode === "never",
    runs,
  };
  const added = offersAt(editing, from, steps, here);
  const instead = insteadAt(editing, from, steps, added, here);
  const others = instead.map(({ effect }) => effect);
  const other = (value: string) => others.find(({ id }) => id === value);
  const offers = added.filter(
    ({ action, cannot }) =>
      cannot === null || !instead.some((one) => one.action === action),
  );
  const { options, effectOf } = useOffered(offers, steps, runs, "", told);
  const replaces = t(`${B}.replaces`, {
    what: quotedList(
      actionNames(steps, phaseShown(runs), { prompts, os }, t),
      t,
      i18n.language,
    ),
  });
  const replaced = useOffered(instead, [], runs, "", told).options.map(
    ({ description, ...one }) => ({
      ...one,
      description: [replaces, description].filter(Boolean).join(" "),
    }),
  );
  return (
    <ActionList
      offers={offers}
      options={[...options, ...replaced]}
      scope={told.scope}
      onChoose={(value) => {
        const does = effectOf(value) ?? other(value);
        if (does) onChoose(does, !effectOf(value));
      }}
    />
  );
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
  /** Which half of a tap it is; null where it isn't one. */
  half: "press" | "release" | null;
  /** Every exit the box stands for: a change goes for all. */
  exits: readonly EditableExit[];
  editing: WorkflowEditing;
  drawn: Drawn;
  scope: Scope;
  os: OSType;
  prompts: { id: string; name: string }[];
  /** The other ways to this end, in words (`otherWays`). */
  ways: string;
  /** Gives the box these steps, where nothing else runs after them. */
  onSteps: (steps: Step[]) => void;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
  onAdded: (exit: AddedExit) => void;
  onCapturing: (capturing: boolean) => void;
}> = ({
  half,
  exits,
  editing,
  drawn,
  scope,
  os,
  prompts,
  ways,
  onSteps,
  onEdit,
  onAdded,
  onCapturing,
}) => {
  const endless = useEndless();
  const forThis = useForThisBox();
  const list = useRef<HTMLDivElement>(null);
  const [form, setForm] = useNewExitDraft<StateExit>(
    half ? `action-${half}` : "action",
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
    byCommand: own.on === "command",
    passesKeys: os === "macos",
    neverPostProcesses: useLayerValues(scope).post_process_mode === "never",
  });

  const { options, effectOf } = useOffered(offers, steps, runs, ways, {
    editing,
    drawn,
    scope,
    os,
    prompts,
  });

  const choose = async (value: string) => {
    const effect = effectOf(value);
    if (!effect) return;
    setForm(NOTHING_CHOSEN);
    if (phaseThrough(effect.steps, runs) === phaseThrough(steps, runs))
      return onSteps(effect.steps);
    const edit = forThis(several(doingNow({ exits, does: effect })));
    // Where the program didn't say, making it then says what is wrong.
    const then = await foresee(scope, edit);
    if (typeof then === "string") return put({ does: value });
    // Where it leads stays. A recording nothing ends yet asks for the key that
    // does, at the state it goes on in once this one's is up.
    const next = asksForEnd(
      editing,
      exits,
      phaseThrough(effect.steps, runs),
      endless(then),
    );
    if ((await onEdit(edit)) && next) onAdded(next);
  };

  const wanted = offers.find(({ effect }) => effect?.id === form.does)?.effect;
  return (
    <>
      <div
        ref={list}
        className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1"
      >
        <ActionList
          offers={offers}
          options={options}
          scope={scope}
          selected={wanted ? form.does : null}
          onChoose={(value) => void choose(value)}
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

/** Asks where a box leads whose state doesn't fit what it does from now on,
 * since it gets an action (`with`) or one is taken away (`without`): first why
 * it doesn't, then the states that do, a new one among them, and what goes with
 * the change. Where a key is only to lead elsewhere (`new`) it asks for what a
 * new state needs, and says what goes. */
export const WhereItLeads: React.FC<{
  changed: Changed;
  asks?: "with" | "without" | "new";
  /** The other actions that go with the one taken away, by their names. */
  along?: readonly string[];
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
  asks = "with",
  along = [],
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
  const takesAway = asks === "without";
  const from = changed.exits.map((exit) => exit.from);
  const now = filled(editing, from, form, { changed });
  const onlyLeads = asks === "new";
  // The state chosen is the one it leads to then, or the program says why not.
  const to = onlyLeads ? form.to : now.to;
  const why = onlyLeads ? null : impossible(editing, from, form, { changed });
  const change = onlyLeads
    ? leadingTo(editing, form, changed)
    : changingOf(editing, from, form, changed);
  const forThis = useForThisBox();
  const edit = change && forThis(change);
  const code = useRefusal(scope, edit);
  const foreseen = useForeseen(scope, editing, edit);
  const went = goesWith(foreseen);
  const inWords = (what: Went) =>
    alongInWords(what, editing.exits, drawn, os, t);
  /** What goes, each state with the keys it has, since its number alone says
   * nothing to a person. */
  const goes = new Intl.ListFormat(i18n.language, {
    type: "conjunction",
  }).format([
    ...along.map((text) => t("settings.workflow.possible.quoted", { text })),
    ...wordsOf(inWords(went), t),
  ]);
  const unseen = listOf(inWords(went.by_command), t, i18n.language);
  const endless =
    takesAway || onlyLeads
      ? withoutEndInWords(foreseen, editing, drawn, t)
      : [];
  const begins =
    to === NEW && now.phase !== "idle" && now.down.length === 0
      ? beginsElsewhere(editing, changed.exits[0], Number(now.back.to))
      : null;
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
  const asked = useRef<HTMLDivElement>(null);
  useEffect(() => bringIntoSight(asked.current), []);
  const refused =
    !why && code !== null
      ? refusalSentence(code, t, scope.kind === "defaults", os)
      : null;
  const said = why ? [why] : [refused, goes, unseen, ...endless];
  const capturing = (now: boolean) => {
    onCapturing(now);
    if (now) setListens(false);
    else setTimeout(() => setListens(true), 0);
  };
  return (
    <div
      ref={asked}
      role="group"
      aria-label={t("settings.workflow.edit.target")}
      data-testid="action-leads"
      className="mt-2 space-y-2 border-s-2 border-logo-primary ps-3"
    >
      {!onlyLeads && (
        <p role="status">
          {t(
            `${B}.${
              takesAway
                ? now.phase === "idle"
                  ? "leadsWithout"
                  : "runsOnWithout"
                : now.phase === "idle"
                  ? "needsNone"
                  : "needsRecording"
            }`,
            {
              circle: circleName(
                followsOn(editing, changed.exits[0]).to,
                drawn,
                t,
                "in",
              ),
            },
          )}
        </p>
      )}
      {!onlyLeads && (
        <LeadsTo
          label={t("settings.workflow.form.thenTo")}
          ariaLabel={t("settings.workflow.form.thenTo")}
          options={targetsOf(editing, from, form, { changed }).map((value) =>
            value === NEW
              ? { value, label: t("settings.workflow.edit.newCircle") }
              : stateOption(Number(value), drawn, t),
          )}
          selected={to}
          onSelect={(value) => put({ to: value })}
        />
      )}
      {to === NEW && (
        <NewStateForm
          {...{ now, from, form, put, editing, drawn, os, prompts }}
          onCapturing={capturing}
        />
      )}
      {begins !== null && (
        <p role="status" className="text-ink-2" data-testid="action-ends-there">
          {t(`${B}.endsElsewhere`, {
            circle: circleName(Number(now.back.to), drawn, t, "in"),
            start: circleName(begins, drawn, t, "in"),
            keys: formatKeyCombination(now.keys, os, t),
          })}
        </p>
      )}
      {to !== NEW && now.on === "tap" && !takesAway && !why && (
        <p className="text-ink-2">
          {t("settings.workflow.possible.tapped", {
            keys: formatKeyCombination(now.keys, os, t),
          })}
        </p>
      )}
      <FormFoot
        reason={said.some(Boolean) ? JSON.stringify(said) : null}
        says={
          <>
            <ImpossibleHere
              why={why}
              os={os}
              onInstead={put}
              toBox={() => undefined}
            />
            {why?.kind === "needsHeld" && (
              <HeldInstead
                {...{ editing, drawn, os }}
                circle={Number(to)}
                down={now.down}
                onInstead={(free) => put({ to: String(free) })}
              />
            )}
            {refused !== null && (
              <p
                role="status"
                className="text-error"
                data-testid="workflow-refused"
              >
                {refused}
              </p>
            )}
            {goes !== "" && !why && (
              <p role="status" data-testid="action-goes-along">
                {t(`${B}.goesWithIt`, { what: goes })}
              </p>
            )}
            {unseen !== "" && !why && (
              <p role="status" data-testid="action-leaves-picture">
                {t("settings.workflow.edit.told.onlyByCommand", {
                  what: unseen,
                })}
              </p>
            )}
            {endless.length > 0 && !why && (
              <p role="status" data-testid="action-leaves-no-end">
                {t(`${B}.noEndThen`, {
                  circle: new Intl.ListFormat(i18n.language, {
                    type: "conjunction",
                  }).format(endless),
                })}
              </p>
            )}
          </>
        }
      >
        <Button
          size="sm"
          disabled={!edit || why !== null || code !== null}
          onClick={() =>
            edit && void onAdd(edit, to === NEW && now.down.length > 0)
          }
        >
          {t(
            takesAway
              ? `${B}.removeConfirm`
              : `settings.workflow.edit.${onlyLeads && to !== NEW ? "change" : "addConfirm"}`,
          )}
        </Button>
        <Button variant="secondary" size="sm" onClick={onCancel}>
          {t("settings.workflow.edit.cancel")}
        </Button>
      </FormFoot>
    </div>
  );
};
