import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ValueWords } from "@/lib/workflowDiagram/fromView";
import { useSettingsStore } from "@/stores/settingsStore";
import { Button } from "../../ui/Button";
import { phaseOfCircle } from "./circleFacts";
import { circleName, stateOption } from "./circleNames";
import type { Chosen } from "./followPicture";
import { HeldInstead } from "./HeldInstead";
import { ImpossibleHere } from "./ImpossibleHere";
import { KeyForm } from "./KeyForm";
import { NewActions } from "./NewActions";
import { hasBegun, isIdle, useNewExitDraft } from "./newExitDrafts";
import type { NewExitProps } from "./NewCommandField";
import { LeadsTo } from "./LeadsTo";
import { NewStateForm } from "./NewStateForm";
import { eventsForNew, keysDownAt, keysFor } from "./possibleHere";
import {
  addingOf,
  chosenOf,
  effectInto,
  filled,
  impossible,
  NEW,
  NOTHING_CHOSEN,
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
  const ask = { toRest, noKey };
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
  const reasons = useRef<HTMLDivElement>(null);
  const reason = why ? JSON.stringify(why) : refused;
  useEffect(() => {
    if (reason !== null) bringAbove(reasons.current);
  }, [reason]);
  const isNew = now.to === NEW;
  const downHere = keysDownAt(editing, from);
  const choosesKey = on === "tap" || on === "press";
  /** Cancelled or added, the draft is over: the next exit begins afresh. */
  const over = () => setForm(fresh);
  const add = async () => {
    if (!edit || why || refused || !(await onEdit(edit))) return;
    over();
    onAdded({
      from,
      on: on === "tap" ? "press" : on,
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
  const target = t(
    `settings.workflow.${on === "tap" ? "form.thenTo" : "edit.target"}`,
  );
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
      {isNew && !(why && "keys" in why) && (
        <NewStateForm
          now={now}
          form={form}
          put={put}
          editing={editing}
          drawn={drawn}
          os={os}
          prompts={prompts}
          onCapturing={onCapturing}
        />
      )}
    </>
  );
  const foot = (
    <>
      {/* In sight however long the form is and wherever one scrolled it, and
          with the buttons why one of them can't be pressed. A low window has
          no room for both beside the form: there the buttons stay, and the
          reason is brought above them as it comes. */}
      <div
        data-form-foot=""
        className="sticky bottom-0 z-10 -mb-2 space-y-1 bg-background pt-1 pb-2 low:contents"
      >
        <div ref={reasons} className="space-y-1">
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
        </div>
        <div
          data-form-foot=""
          className="flex flex-wrap gap-2 low:sticky low:bottom-0 low:z-10 low:-mb-2 low:bg-background low:pt-1 low:pb-2"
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
        </div>
      </div>
    </>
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
          // What can happen to it is another matter than to the one before.
          on:
            on === "press" || downHere.some((key) => key.keys === captured)
              ? on
              : "",
        })
      }
      events={eventsForNew(downHere, keys)}
      on={on}
      onEvent={(value) =>
        put({
          on: value,
          // A key that is up stays chosen for the other way to press it.
          keys:
            choosesKey && (value === "tap" || value === "press") ? keys : "",
          // Only a tap has two moments: what stands at the second one alone
          // goes to the one there is.
          ...(on === "tap" &&
            value !== "tap" &&
            now.does.steps.length === 0 &&
            now.late.steps.length > 0 && {
              does: "",
              own: now.late.steps,
              late: null,
            }),
        })
      }
      taken={!atRest && choosesKey && !why}
      os={os}
      onCapturing={onCapturing}
      actions={
        <NewActions
          {...{ now, put, from, runs, editing, drawn, scope, os, prompts }}
          parameters={editing.parameters}
          valueWords={valueWords}
          earlier={editing.defaults.earlier_dictations}
          onCapturing={onCapturing}
        />
      }
      leads={leads}
      foot={foot}
    />
  );
};

/** Scrolls the field so far that `reasons` stand above the buttons, from
 * their first line on where they are higher than that. */
const bringAbove = (reasons: HTMLElement | null) => {
  const body = reasons?.closest("[data-field-body]");
  const buttons = reasons?.nextElementSibling;
  if (!reasons || !body || !buttons) return;
  const at = reasons.getBoundingClientRect();
  const low = at.bottom - buttons.getBoundingClientRect().top;
  const high = at.top - body.getBoundingClientRect().top;
  if (low > 0 || high < 0) body.scrollTop += Math.min(Math.max(low, 0), high);
};

/** The refusals of a way on which a key stays down for good. */
const RESTLESS = /^(rest-with-key-down:|breaks:.*no-way-to-rest)/;

const NO_PROMPTS: { id: string; name: string }[] = [];
