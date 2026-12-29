import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import type { ValueWords } from "@/lib/workflowDiagram/fromView";
import { useSettingsStore } from "@/stores/settingsStore";
import { Button } from "../../ui/Button";
import { phaseOfCircle } from "./circleFacts";
import { circleName, stateOption } from "./circleNames";
import { useEndless } from "./endless";
import { bringAboveFeet } from "./fieldScroll";
import type { Chosen } from "./followPicture";
import { FormFoot } from "./FormFoot";
import { HeldInstead } from "./HeldInstead";
import { ImpossibleHere } from "./ImpossibleHere";
import { KeyForm } from "./KeyForm";
import { NewActions } from "./NewActions";
import { hasBegun, isIdle, useNewExitDraft } from "./newExitDrafts";
import type { NewExitProps } from "./NewCommandField";
import { LeadsTo } from "./LeadsTo";
import { NewStateForm } from "./NewStateForm";
import {
  eventsForNew,
  isAmong,
  isBothHalves,
  keysDownAt,
  keysFor,
  stillDown,
} from "./possibleHere";
import {
  addingOf,
  chosenOf,
  effectInto,
  filled,
  impossible,
  NEW,
  NOTHING_CHOSEN,
  quietIn,
  releaseForm,
  targetsOf,
  type Impossible,
  type StateExit,
} from "./stateExit";
import type { Step } from "./stepsOfExit";
import { useRefusal } from "./useRefusal";
import { refusalSentence } from "./workflowEdits";

/** A release to be added: its key, and what it is to do where that was chosen
 * before. */
export interface Releasing {
  keys: string;
  does?: Step[];
}

/**
 * DanyWhere: in the field at a state a new key, in the form every key has
 * (`KeyForm`): what happens to it, what it does and where it leads
 * (`stateExit.ts`). A key that is up is tapped, which makes
 * its press and its release at once, or pressed down, for one that does
 * something else while it is held. A new state no key is down in comes with
 * its way out; a recording started there says in the same form how it ends.
 * Where it leads stands with "Add" and stays in sight with it (`FormFoot`),
 * what a new state needs before it, at the end of what scrolls.
 * What is chosen and not added stays at the state until it is added or
 * cancelled (`newExitDrafts.ts`).
 */
export const StateExitField: React.FC<
  NewExitProps & {
    /** The page asks for a way back to rest here, so it is proposed. */
    toRest: boolean;
    /** No key is proposed: the state has none, and the one that would be may
     * just have been taken away. */
    noKey?: boolean;
    /** Opened to add the release of this key, with what was chosen for it
     * already; null: for any key. */
    releasing?: Releasing | null;
    valueWords?: ValueWords;
    /** Closes the field without an exit added; `onClose`: once one was. */
    onCancel: () => void;
    /** Opens another part of the picture in the place of this one. */
    onOpen: (part: Chosen) => void;
  }
> = ({
  circle,
  editing,
  drawn,
  scope,
  os,
  onEdit,
  picking,
  onPicking,
  onTarget,
  onCapturing,
  onClose,
  onCancel,
  onAdded,
  onOpen,
  toRest,
  noKey = false,
  releasing = null,
  valueWords,
}) => {
  const { t } = useTranslation();
  const prompts = useSettingsStore(
    (s) => s.settings?.post_process_prompts ?? NO_PROMPTS,
  );
  const from = circle.circles;
  const atRest = from.includes(0);
  const isEndless = useEndless()(null);
  const ask = { toRest, noKey, endless: from.some(isEndless) };
  const fresh: StateExit =
    releasing === null ? NOTHING_CHOSEN : releaseForm(releasing);
  const chosen = (form: StateExit) => chosenOf(editing, from, form, ask);
  const [form, setForm] = useNewExitDraft<StateExit>(
    isIdle(editing, circle) ? "state" : "key",
    fresh,
    (form) => hasBegun(chosen(form), chosen(fresh)),
  );
  const put = (part: Partial<StateExit>) =>
    setForm((now) => ({ ...now, ...part }));

  /** A state chosen in the picture that the actions don't fit. */
  const [misfit, setMisfit] = useState<number | null>(null);
  useEffect(() => {
    onTarget(
      picking
        ? (to) => {
            const does = effectInto(editing, from, form, to, ask);
            const then = { ...form, ...does, to: String(to) };
            // Where its actions don't fit the state, it leads where it led,
            // and why is said.
            const fits = filled(editing, from, then, ask).to === then.to;
            setMisfit(fits ? null : to);
            if (fits) setForm(then);
            onPicking(false);
          }
        : null,
    );
    return () => onTarget(null);
  });

  const now = filled(editing, from, form, ask);
  const { on, keys } = now;
  const edit = addingOf(editing, from, form, ask);
  // Whatever the lists offer, the program has the last word, before one adds.
  const code = useRefusal(scope, edit);
  // A key that stays down where nothing lets go of it can go to a new state.
  const stays =
    now.to !== NEW &&
    now.down.length > 0 &&
    code !== null &&
    RESTLESS.test(code);
  const why: Impossible | null =
    impossible(editing, from, form, ask) ??
    (stays ? { kind: "restKeys", keys: now.down } : null);
  const refused =
    why === null && code !== null
      ? refusalSentence(code, t, scope.kind === "defaults", os)
      : null;
  const isNew = now.to === NEW;
  const downHere = keysDownAt(editing, from);
  const choosesKey = isBothHalves(on) || on === "press";
  /** Cancelled or added, the draft is over: the next exit begins afresh. */
  const over = () => setForm(fresh);
  const add = async () => {
    if (!edit || why || refused || !(await onEdit(edit))) return;
    over();
    onAdded({
      from,
      on: isBothHalves(on) ? "press" : on,
      key: keys,
      // Its release is the next thing to add, at the state it leads to.
      thenState: isNew && now.down.length > 0,
      ...(on === "press" && form.late?.length && { late: form.late }),
    });
    onClose();
  };

  const toBox = (exit: string) => {
    const box = drawn.boxes.find(({ exits }) => exits.includes(exit));
    return box && (() => onOpen({ kind: "box", k: box.k }));
  };

  const runs = phaseOfCircle(editing, from[0] ?? 0);
  /** It ends the recording here, and one runs in other states too, where a key
   * chosen for this one does nothing. */
  const endsOnlyHere =
    keys !== "" &&
    runs !== "idle" &&
    now.phase === "idle" &&
    quietIn(editing, runs).some((other) => !from.includes(Number(other)));
  const target = t(
    `settings.workflow.${isBothHalves(on) ? "form.thenTo" : "edit.target"}`,
  );
  /** What a new state needs, brought into sight once one chooses that; where
   * it is proposed, the form stays where one works in it. */
  const newState = useRef<HTMLDivElement>(null);
  const choseNew = useRef(false);
  useEffect(() => {
    if (isNew && choseNew.current) bringAboveFeet(newState.current);
    choseNew.current = false;
  }, [isNew]);
  const leads = (
    <>
      <LeadsTo
        label={target}
        ariaLabel={target}
        options={targetsOf(editing, from, form, ask).map((value) =>
          value === NEW
            ? { value, label: t("settings.workflow.edit.newCircle") }
            : stateOption(Number(value), drawn, t),
        )}
        selected={now.to}
        onSelect={(value) => {
          setMisfit(null);
          choseNew.current = value === NEW;
          put({ to: value });
        }}
        onPick={() => onPicking(true)}
      />
      {misfit !== null && (
        <p role="status" className="text-error" data-testid="workflow-misfit">
          {t(
            `settings.workflow.form.${phaseOfCircle(editing, misfit) === "idle" ? "recordsNoneThere" : "recordsThere"}`,
            { circle: circleName(misfit, drawn, t, "in") },
          )}
        </p>
      )}
    </>
  );
  const foot = (
    <FormFoot
      leads={leads}
      reason={why ? JSON.stringify(why) : refused}
      says={
        <>
          {!keys && (
            <p className="text-ink-2">{t("settings.workflow.edit.noKeyYet")}</p>
          )}
          <ImpossibleHere why={why} os={os} onInstead={put} toBox={toBox} />
          {why?.kind === "needsHeld" && (
            <HeldInstead
              editing={editing}
              drawn={drawn}
              os={os}
              circle={Number(now.to)}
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
        </>
      }
    >
      <Button
        size="sm"
        disabled={!edit || why !== null || refused !== null}
        onClick={() => void add()}
      >
        {t("settings.workflow.edit.addConfirm")}
      </Button>
      <Button
        variant="secondary"
        size="sm"
        onClick={() => {
          over();
          onCancel();
        }}
      >
        {t("settings.workflow.edit.cancel")}
      </Button>
    </FormFoot>
  );
  return (
    <KeyForm
      testId="workflow-add"
      keys={keys}
      among={choosesKey ? [] : keysFor(on, downHere).map((key) => key.keys)}
      // Rest takes no letter alone where it could never be typed again
      // (`key_combo::registration`); any other state does.
      captureId={(at) => `${atRest ? "workflow" : "workflow_state"}:new:${at}`}
      onKey={(captured) =>
        put({
          keys: captured,
          // What can happen to it is another matter than to the one before,
          // but for what a key that is up can do too.
          on:
            on === "press" ||
            on === "hold" ||
            downHere.some((key) => key.keys === captured)
              ? on
              : "",
        })
      }
      events={eventsForNew(downHere, keys, runs)}
      on={on}
      onEvent={(value) =>
        put({
          on: value,
          // The key stays, for what can happen to it; to one that is only
          // proposed there may happen what the event is for another.
          keys:
            isAmong(downHere, keys) ===
            (value === "time" || value === "release")
              ? keys
              : "",
          // Only a tap has two moments: what stands at the second one alone
          // goes to the one there is.
          ...(isBothHalves(on) &&
            !isBothHalves(value) &&
            now.does.steps.length === 0 &&
            now.late.steps.length > 0 && {
              does: "",
              own: now.late.steps,
              late: null,
            }),
        })
      }
      notes={
        keys !== "" &&
        form.keys === keys &&
        form.on !== on &&
        stillDown(downHere, keys) && (
          <p role="status" data-testid="key-already-down">
            {t("settings.workflow.form.downAlready", {
              keys: formatKeyCombination(keys, os, t),
              event: t(`settings.workflow.possible.events.${on}`),
            })}
          </p>
        )
      }
      taken={!atRest && choosesKey && !why}
      os={os}
      onCapturing={onCapturing}
      actions={
        <>
          <NewActions
            {...{ now, put, from, runs, editing, drawn, scope, os, prompts }}
            parameters={editing.parameters}
            valueWords={valueWords}
            earlier={editing.defaults.earlier_dictations}
          />
          {endsOnlyHere && (
            <p className="text-ink-2" data-testid="ends-only-here">
              {t("settings.workflow.form.endsOnlyHere", {
                keys: formatKeyCombination(keys, os, t),
              })}
            </p>
          )}
        </>
      }
      leads={
        isNew &&
        !(why && "keys" in why) && (
          <NewStateForm
            part={newState}
            now={now}
            from={from}
            form={form}
            put={put}
            editing={editing}
            drawn={drawn}
            os={os}
            prompts={prompts}
            onCapturing={onCapturing}
          />
        )
      }
      foot={foot}
    />
  );
};

/** The refusals of a way on which a key stays down for good. */
const RESTLESS = /^(rest-with-key-down:|breaks:.*no-way-to-rest)/;

const NO_PROMPTS: { id: string; name: string }[] = [];
