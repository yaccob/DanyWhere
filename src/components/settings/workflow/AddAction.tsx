import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import type { Scope } from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { useSettingJump } from "../profiles/scope/settingJumpStore";
import { Dropdown } from "../../ui/Dropdown";
import {
  insteadAt,
  offersAt,
  phaseThrough,
  type Effect,
  type Offer,
} from "./boxActions";
import { actionNames, useLayerValues } from "./ActionRows";
import { cannotWords } from "./cannotWords";
import { phaseOfCircle, type CirclePhase } from "./circleFacts";
import { effectOptions, phaseShown } from "./effectWords";
import { FIELD_BUTTON, menuFor } from "./fieldStyle";
import { leadsElsewhere, NotChanged } from "./NotChanged";
import { doingNow } from "./stateExit";
import { stepsOf, type Step } from "./stepsOfExit";
import { foresee } from "./useForeseen";
import {
  quotedList,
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
  } & Parameters<typeof useOffered>[3]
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
  const { options, effectOf } = useOffered(offers, steps, runs, told);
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
  editing: WorkflowEditing;
  drawn: Drawn;
  scope: Scope;
  os: OSType;
  prompts: { id: string; name: string }[];
  /** Gives the box these steps, where nothing else runs after them. */
  onSteps: (steps: Step[]) => void;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
}> = ({ exits, editing, drawn, scope, os, prompts, onSteps, onEdit }) => {
  const list = useRef<HTMLDivElement>(null);
  /** The action chosen last, where it can't be as long as the box leads where it
   * does (`NotChanged`). */
  const [stuck, setStuck] = useState<string | null>(null);
  const own = exits[0];
  const steps = stepsOf(own);
  const runs = phaseOfCircle(editing, own.from);
  const offers = offersAt(
    editing,
    exits.map((exit) => exit.from),
    steps,
    {
      keys: own.keys,
      passesKeys: os === "macos",
      neverPostProcesses: useLayerValues(scope).post_process_mode === "never",
    },
  );

  const { options, effectOf } = useOffered(offers, steps, runs, {
    editing,
    drawn,
    scope,
    os,
    prompts,
  });

  const choose = async (value: string) => {
    const does = effectOf(value);
    if (!does) return;
    setStuck(null);
    if (phaseThrough(does.steps, runs) === phaseThrough(steps, runs))
      return onSteps(does.steps);
    const changed = { exits, does };
    const edit = several(doingNow(changed));
    // Where the program didn't say, making it then says what is wrong.
    if (
      typeof (await foresee(scope, edit)) === "string" &&
      leadsElsewhere(editing, changed)
    )
      return setStuck(value);
    await onEdit(edit);
  };
  // Once the box is another one, what was said of it is over.
  useEffect(() => setStuck(null), [editing]);

  const wanted = offers.find(({ effect }) => effect?.id === stuck)?.effect;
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
          selected={wanted ? stuck : null}
          onChoose={(value) => void choose(value)}
        />
      </div>
      {wanted && (
        <NotChanged
          adds
          changed={{ exits, does: wanted }}
          {...{ editing, drawn, scope, os }}
          onLead={async (edit) => {
            if (await onEdit(edit)) setStuck(null);
          }}
          onCancel={() => {
            setStuck(null);
            list.current
              ?.querySelector<HTMLElement>("[role=combobox]")
              ?.focus({ preventScroll: true });
          }}
        />
      )}
    </>
  );
};
