import React, { useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useTranslation } from "react-i18next";
import { isAmong } from "@/lib/keyPress";
import type { ValueWords } from "@/lib/workflowDiagram/fromView";
import { useSettingsStore } from "@/stores/settingsStore";
import { Button } from "../../ui/Button";
import { canBeLedTo } from "./circleFacts";
import { stateOption } from "./circleNames";
import { bringAboveFeet } from "./fieldScroll";
import type { Chosen } from "./followPicture";
import { FormFoot } from "./FormFoot";
import { ImpossibleHere } from "./ImpossibleHere";
import { KeyForm } from "./KeyForm";
import { NewActions } from "./NewActions";
import { hasBegun, useNewExitDraft } from "./newExitDrafts";
import type { NewExitProps } from "./NewCommandField";
import { LeadsTo } from "./LeadsTo";
import { NewStateForm } from "./NewStateForm";
import {
  eventsForNew,
  isBothHalves,
  keysDownAt,
  keysFor,
} from "./possibleHere";
import {
  addingOf,
  filled,
  impossible,
  lacking,
  NEW,
  NOTHING_CHOSEN,
  releaseForm,
  restAndNewFirst,
  type Impossible,
  type Releasing,
  type StateExit,
} from "./stateExit";
import { useRefusal } from "./useRefusal";
import { quotedList, refusalSentence } from "./workflowEdits";

/**
 * DanyWhere: in the field at a state a new box, in the form every key has
 * (`KeyForm`): its key, what happens to it, what it does and where it leads
 * (`stateExit.ts`). It begins empty and holds what was chosen, no choice moves
 * another, and "Add" goes once key, event and target are chosen (user,
 * 2026-12-29). A key that is up is tapped, which makes its press and its
 * release at once, or pressed down, for one that does something else while it
 * is held. A new state is empty but for its name.
 * Where it leads stands with "Add" and stays in sight with it (`FormFoot`).
 * What is chosen and not added stays at the state until it is added or
 * cancelled (`newExitDrafts.ts`).
 */
export const StateExitField: React.FC<
  NewExitProps & {
    /** Opened to add the release of this key; null: for any key. */
    releasing?: Releasing | null;
    valueWords?: ValueWords;
    /** Closes the field without an exit added; once one was, it stays and
     * goes on at the new box (`onAdded`). */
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
  onCancel,
  onAdded,
  onOpen,
  releasing = null,
  valueWords,
}) => {
  const { t, i18n } = useTranslation();
  const prompts = useSettingsStore(
    (s) => s.settings?.post_process_prompts ?? NO_PROMPTS,
  );
  const { circles: from, called, phase: runs } = circle;
  const atRest = from.includes(0);
  const fresh: StateExit =
    releasing === null ? NOTHING_CHOSEN : releaseForm(releasing);
  const [form, setForm] = useNewExitDraft<StateExit>(
    runs === "idle" ? "state" : "key",
    fresh,
    (form) => hasBegun(form, fresh),
  );
  const put = (part: Partial<StateExit>) =>
    setForm((now) => ({ ...now, ...part }));

  useEffect(() => {
    onTarget(
      picking
        ? (to) => {
            put({ to: String(to) });
            onPicking(false);
          }
        : null,
    );
    return () => onTarget(null);
  });

  /** What went in, which it shows until the new box takes its place. */
  const [added, setAdded] = useState<StateExit | null>(null);
  const now = filled(editing, circle, added ?? form);
  const { on, keys } = now;
  const edit = addingOf(editing, circle, added ?? form);
  // Whatever the lists offer, the program has the last word, before one adds.
  const code = useRefusal(scope, edit);
  const why: Impossible | null = impossible(editing, circle, form);
  const refused =
    why === null && code !== null ? refusalSentence(code, t) : null;
  const putKeys = ([first, ...more]: string[]) => put({ keys: first, more });
  const isNew = now.to === NEW;
  const downHere = keysDownAt(editing, called);
  const events = eventsForNew(downHere, keys, runs);
  const cannot = events.find((event) => event.on === on)?.cannot ?? null;
  const lacks = lacking(now);
  const choosesKey = isBothHalves(on) || on === "press";
  const addable =
    edit !== null && cannot === null && why === null && refused === null;
  /** Cancelled or added, the draft is over: the next exit begins afresh. */
  const over = () => setForm(fresh);
  const add = async () => {
    if (!addable || !(await onEdit(edit))) return;
    // Before the draft is over: the store of the drafts draws at once.
    flushSync(() => setAdded(form));
    over();
    onAdded({
      from,
      state: circle.number,
      on: isBothHalves(on) ? "press" : on,
      key: keys,
    });
  };

  const toBox = (exit: string) => {
    const box = drawn.boxes.find(({ exits }) => exits.includes(exit));
    return box && (() => onOpen({ kind: "box", k: box.k }));
  };

  const target = t("settings.workflow.edit.target");
  /** What is still to be chosen, by the names of its rows. */
  const missing = [
    ...(keys ? [] : [t("settings.workflow.possible.whichKey")]),
    ...(on ? [] : [t("settings.workflow.edit.event")]),
    ...(now.to ? [] : [target]),
  ];
  /** The name of a new state, brought into sight once one chooses that. */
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
        options={restAndNewFirst(canBeLedTo(editing, Number(now.to))).map(
          (value) =>
            value === NEW
              ? { value, label: t("settings.workflow.edit.newCircle") }
              : stateOption(Number(value), drawn, t),
        )}
        selected={now.to}
        onSelect={(value) => {
          choseNew.current = value === NEW;
          put({ to: value });
        }}
        onPick={() => onPicking(true)}
      />
    </>
  );
  const foot = (
    <FormFoot
      leads={leads}
      reason={why ? JSON.stringify(why) : refused}
      says={
        <>
          {missing.length > 0 && (
            <p className="text-ink-2" data-testid="workflow-still-missing">
              {t("settings.workflow.form.stillMissing", {
                what: quotedList(missing, t, i18n.language),
              })}
            </p>
          )}
          {lacks !== null && (
            <p role="status" data-testid="workflow-action-lacks">
              {t(`settings.workflow.box.${lacks}Missing`)}
            </p>
          )}
          <ImpossibleHere why={why} os={os} toBox={toBox} />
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
      <Button size="sm" disabled={!addable} onClick={() => void add()}>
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
  // The key chosen stands among them also where it isn't down.
  const among =
    choosesKey || !on
      ? []
      : [
          ...new Set([
            ...keysFor(on, downHere).map((key) => key.keys),
            ...(keys ? [keys] : []),
          ]),
        ];
  return (
    <KeyForm
      testId="workflow-add"
      all={now.all}
      among={among}
      // Rest takes no letter alone where it could never be typed again
      // (`key_combo::registration`); any other state does.
      captureId={(at) => `${atRest ? "workflow" : "workflow_state"}:new:${at}`}
      onKey={(next) => putKeys([next])}
      // One it has already stands there.
      onKeys={(next) => {
        if (next.every((key, at) => !isAmong(next.slice(0, at), key)))
          putKeys(next);
      }}
      events={events}
      on={on}
      onEvent={(value) => put({ on: value })}
      taken={!atRest && choosesKey && keys !== "" && !why}
      os={os}
      onCapturing={onCapturing}
      actions={
        <NewActions
          {...{ now, put, here: circle, editing, drawn, scope, os, prompts }}
          parameters={editing.parameters}
          valueWords={valueWords}
          earlier={editing.defaults.earlier_dictations}
          onCapturing={onCapturing}
        />
      }
      leads={isNew && <NewStateForm part={newState} form={form} put={put} />}
      foot={foot}
    />
  );
};

const NO_PROMPTS: { id: string; name: string }[] = [];
