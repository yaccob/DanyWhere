import React from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import type { Scope } from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { keyOfBox, phaseShown } from "@/lib/workflowDiagram/fromView";
import { useSettingJump } from "../profiles/scope/settingJumpStore";
import { Dropdown } from "../../ui/Dropdown";
import {
  BESIDE,
  discardsTyped,
  insteadAt,
  offersAt,
  phaseThrough,
  type Effect,
  type Offer,
} from "./boxActions";
import { actionNames, useLayerValues } from "./ActionRows";
import { cannotWords } from "./cannotWords";
import type { CirclePhase, Here } from "./circleFacts";
import { effectOptions } from "./effectWords";
import { FIELD_BUTTON, menuFor } from "./fieldStyle";
import { doingNow } from "./stateExit";
import { stepsOf, type Step } from "./stepsOfExit";
import { TypedDiscardedHint } from "./TypedKeysHint";
import { quotedList, several, type WorkflowEdit } from "./workflowEdits";

const B = "settings.workflow.box";

/** `offers` as a list shows them: first what can be, by what the key then does,
 * then what can't, grey with why. An action beside others is called by its
 * name. */
const useOffered = (
  offers: Offer[],
  steps: readonly Step[],
  runs: CirclePhase,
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
  const { named, why } = cannotWords({ runs, scope, os, t });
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
    return more || BY_NAME.includes(offer.action) || !all
      ? {
          value,
          label: named(offer.action),
        }
      : all;
  });
  const effectOf = (value: string) =>
    offers.find((offer) => valueOf(offer) === value)?.effect ?? null;
  /** What appends what was typed, at an end that discards it. */
  const appending = discardsTyped(editing, steps)
    ? offers.find(({ action }) => action === "append_typed")?.effect?.id
    : undefined;
  return { options, effectOf, appending };
};

/** What goes beside whatever a box does is called by its name alone. */
const BY_NAME = ["pass_key", ...BESIDE];

const NEVER = "neverPostProcesses";

/** The list "+ Add an action", the same for a key that is there and for a new
 * one. */
const ActionList: React.FC<{
  offers: readonly Offer[];
  options: ReturnType<typeof useOffered>["options"];
  appending: ReturnType<typeof useOffered>["appending"];
  scope: Scope;
  selected?: string | null;
  onChoose: (value: string) => void;
}> = ({ offers, options, appending, scope, selected = null, onChoose }) => {
  const { t } = useTranslation();
  return (
    <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
      {appending && <TypedDiscardedHint onAppend={() => onChoose(appending)} />}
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

/** "+ Add an action" at a key that isn't there yet: nothing is stored, so what is chosen is what the key then does. What it could do
 * instead of all it does, such as to discard the recording it is proposed to
 * end, is in the same list, with what it replaces. */
export const AddToNew: React.FC<
  {
    here: Here;
    steps: Step[];
    keys: string;
    /** `instead`: it replaces all the key does. */
    onChoose: (does: Effect, instead: boolean) => void;
  } & Parameters<typeof useOffered>[3]
> = ({ here, steps, keys, onChoose, ...told }) => {
  const { t, i18n } = useTranslation();
  const { editing, os, prompts } = told;
  const { phase: runs } = here;
  const own = {
    keys: keys || null,
    passesKeys: os === "macos",
    neverPostProcesses:
      useLayerValues(told.scope).post_process_mode === "never",
  };
  const added = offersAt(editing, here, steps, own);
  const instead = insteadAt(editing, here, steps, added, own);
  const others = instead.map(({ effect }) => effect);
  const other = (value: string) => others.find(({ id }) => id === value);
  const offers = added.filter(
    ({ action, cannot }) =>
      cannot === null || !instead.some((one) => one.action === action),
  );
  const { options, effectOf, appending } = useOffered(
    offers,
    steps,
    runs,
    told,
  );
  const replaces = t(`${B}.replaces`, {
    what: quotedList(
      actionNames(steps, phaseShown(runs), { prompts, os }, t),
      t,
      i18n.language,
    ),
  });
  const replaced = useOffered(instead, [], runs, told).options.map(
    ({ description, ...one }) => ({
      ...one,
      description: [replaces, description].filter(Boolean).join(" "),
    }),
  );
  return (
    <ActionList
      offers={offers}
      options={[...options, ...replaced]}
      appending={appending}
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
  /** Every exit the box stands for: a change goes for all. */
  exits: readonly EditableExit[];
  /** What runs where it stands. */
  runs: CirclePhase;
  editing: WorkflowEditing;
  drawn: Drawn;
  scope: Scope;
  os: OSType;
  prompts: { id: string; name: string }[];
  /** Gives the box these steps, where nothing else runs after them. */
  onSteps: (steps: Step[]) => void;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
}> = ({ exits, runs, editing, drawn, scope, os, prompts, onSteps, onEdit }) => {
  const own = exits[0];
  const steps = stepsOf(own);
  const offers = offersAt(
    editing,
    { circles: exits.map((exit) => exit.from), phase: runs },
    steps,
    {
      keys: own.keys,
      ownKey: keyOfBox(own),
      passesKeys: os === "macos",
      neverPostProcesses: useLayerValues(scope).post_process_mode === "never",
    },
  );

  const { options, effectOf, appending } = useOffered(offers, steps, runs, {
    editing,
    drawn,
    scope,
    os,
    prompts,
  });

  const choose = async (value: string) => {
    const does = effectOf(value);
    if (!does) return;
    if (phaseThrough(does.steps, runs) === phaseThrough(steps, runs))
      return onSteps(does.steps);
    await onEdit(several(doingNow({ exits, does })));
  };
  return (
    <>
      <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1">
        <ActionList
          offers={offers}
          options={options}
          appending={appending}
          scope={scope}
          selected={null}
          onChoose={(value) => void choose(value)}
        />
      </div>
    </>
  );
};
