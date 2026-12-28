import React, { useEffect, useId, useRef } from "react";
import { useTranslation } from "react-i18next";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { useSettingsStore } from "@/stores/settingsStore";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { Input } from "../../ui/Input";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { LeadsTo } from "./BoxField";
import { CIRCLE_NAME_MAX, phaseOfCircle } from "./circleFacts";
import { stateOption } from "./circleNames";
import { EarlierDictations } from "./EarlierDictations";
import { effectOptions } from "./effectWords";
import { menuFor } from "./fieldStyle";
import type { Chosen } from "./followPicture";
import { FormRow } from "./FormRow";
import { HeldInstead } from "./HeldInstead";
import { ImpossibleHere } from "./ImpossibleHere";
import { hasBegun, isIdle, useNewExitDraft } from "./newExitDrafts";
import type { NewExitProps } from "./NewCommandField";
import { NewStatePart } from "./NewStatePart";
import { eventsHere, keysDownAt, keysFor } from "./possibleHere";
import {
  addingOf,
  chosenOf,
  effectInto,
  effectsOf,
  endingsOf,
  filled,
  impossible,
  NEW,
  NOTHING_CHOSEN,
  targetsOf,
  waysBackTo,
  type Impossible,
  type StateExit,
} from "./stateExit";
import { useRefusal } from "./useRefusal";
import { refusalSentence } from "./workflowEdits";
import { TakesFromTyping } from "./TakesFromTyping";

const P = "settings.workflow.possible";

/**
 * DanyWhere: in the field at a state, a new way out of it on a key: what
 * happens to the key, which is what can happen to it there, what it does and
 * where it leads (`stateExit.ts`). A key that is up is tapped, which makes
 * its press and its release at once, or pressed down, for one that does
 * something else while it is held. A new state no key is down in comes with
 * its way out; a recording started there says in the same form how it ends.
 * What is chosen and not added goes with the field (`newExitDrafts.ts`).
 */
export const StateExitField: React.FC<
  NewExitProps & {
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
}) => {
  const { t } = useTranslation();
  const nameId = useId();
  const prompts = useSettingsStore(
    (s) => s.settings?.post_process_prompts ?? NO_PROMPTS,
  );
  const from = circle.circles;
  const atRest = from.includes(0);
  const [form, setForm] = useNewExitDraft<StateExit>(
    isIdle(editing, circle) ? "state" : "key",
    NOTHING_CHOSEN,
    (form) => hasBegun(chosenOf(editing, from, form), NOTHING_CHOSEN),
  );
  const put = (part: Partial<StateExit>) =>
    setForm((now) => ({ ...now, ...part }));

  useEffect(() => {
    onTarget(
      picking
        ? (to) => {
            setForm((now) => ({
              ...now,
              does: effectInto(editing, from, now, to),
              to: String(to),
            }));
            onPicking(false);
          }
        : null,
    );
    return () => onTarget(null);
  });

  const now = filled(editing, from, form);
  const { on, keys, back } = now;
  const { name } = form;
  const edit = addingOf(editing, from, form);
  // Whatever the lists offer, the program has the last word, before one adds.
  const code = useRefusal(scope, edit);
  // A key that stays down where nothing lets go of it can go to a new state.
  const stays =
    now.to !== NEW &&
    now.down.length > 0 &&
    code !== null &&
    RESTLESS.test(code);
  const why: Impossible | null =
    impossible(editing, from, form) ??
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
  const keyed = (which: string) => formatKeyCombination(which, os, t);
  const told = { editing, drawn, os, t, prompts };
  /** Cancelled or added, the draft is over: the next exit begins afresh. */
  const over = (close: () => void) => {
    setForm(NOTHING_CHOSEN);
    close();
  };
  const add = async () => {
    if (!edit || why || refused || !(await onEdit(edit))) return;
    onAdded({
      from,
      on: on === "tap" ? "press" : on,
      key: keys,
      // Its release is the next thing to add, at the state it leads to.
      thenState: isNew && now.down.length > 0,
    });
    over(onClose);
  };

  const toBox = (exit: string) => {
    const box = drawn.boxes.find(({ exits }) => exits.includes(exit));
    return box && (() => onOpen({ kind: "box", k: box.k }));
  };

  const events = eventsHere(downHere).map((value) => ({
    value,
    label: t(`${P}.events.${value}`),
    description: t(`${P}.eventIs.${value}`),
  }));
  const effects = effectOptions(
    effectsOf(editing, from),
    phaseOfCircle(editing, from[0] ?? 0),
    false,
    told,
  );
  const ends = effectOptions(
    endingsOf(editing, now.phase),
    now.phase,
    true,
    told,
  );
  const backs = waysBackTo(editing).map((value) =>
    stateOption(Number(value), drawn, t),
  );

  return (
    <div className="space-y-2" data-testid="workflow-add">
      <FormRow label={t("settings.workflow.edit.event")}>
        <Dropdown
          ariaLabel={t("settings.workflow.edit.newEvent")}
          compact
          options={events}
          menuClassName={menuFor(events)}
          selectedValue={on}
          onSelect={(value) =>
            put({
              on: value as StateExit["on"],
              // A key that is up stays chosen for the other way to press it.
              keys:
                choosesKey && (value === "tap" || value === "press")
                  ? keys
                  : "",
              does: choosesKey ? form.does : "",
              earlier: "",
              to: "",
            })
          }
        />
      </FormRow>
      {choosesKey ? (
        <FormRow
          grouped
          label={
            keys
              ? t("settings.workflow.edit.key", { keys: keyed(keys) })
              : // That none is chosen stands with "Add", which waits for it.
                t(`${P}.whichKey`)
          }
        >
          <AddKeyButton
            // Rest takes no letter alone where it could never be typed again
            // (`key_combo::registration`); any other state does.
            captureId={(at) =>
              `${atRest ? "workflow" : "workflow_state"}:new:${at}`
            }
            label={t(
              keys
                ? "settings.workflow.edit.chooseOtherKey"
                : "settings.workflow.edit.chooseKey",
            )}
            pressKeys={t("settings.workflow.edit.pressKeys")}
            onAdd={(captured) => put({ keys: captured })}
            onCapturingChange={onCapturing}
          />
        </FormRow>
      ) : keysFor(on, downHere).length === 1 ? (
        <p>{t("settings.workflow.edit.key", { keys: keyed(keys) })}</p>
      ) : (
        <FormRow label={t(`${P}.whichKey`)}>
          <Dropdown
            ariaLabel={t(`${P}.whichKey`)}
            compact
            options={keysFor(on, downHere).map((key) => ({
              value: key.keys,
              label: keyed(key.keys),
            }))}
            selectedValue={keys}
            onSelect={(value) => put({ keys: value })}
          />
        </FormRow>
      )}
      {!atRest && choosesKey && !why && <TakesFromTyping keys={keys} os={os} />}
      <FormRow label={t("settings.workflow.edit.does")}>
        <Dropdown
          ariaLabel={t("settings.workflow.edit.does")}
          compact
          options={effects}
          menuClassName={menuFor(effects)}
          selectedValue={now.does.id}
          onSelect={(value) =>
            put({ does: value, earlier: "", to: "", backDoes: "" })
          }
        />
      </FormRow>
      <EarlierDictations
        of={now.does}
        onChange={(earlier) => put({ earlier })}
      />
      <LeadsTo
        ariaLabel={t("settings.workflow.edit.newTarget")}
        options={targetsOf(editing, from, form).map((value) =>
          value === NEW
            ? { value, label: t("settings.workflow.edit.newCircle") }
            : stateOption(Number(value), drawn, t),
        )}
        selected={now.to}
        onSelect={(value) => put({ to: value })}
        onPick={() => onPicking(true)}
      />
      {!isNew && on === "tap" && keys !== "" && !why && (
        <p className="text-ink-2">{t(`${P}.tapped`, { keys: keyed(keys) })}</p>
      )}
      {isNew && !(why && "keys" in why) && (
        <NewStatePart
          why={
            now.down.length === 0
              ? on === "tap" && keys
                ? t(`${P}.newAfterTap`, { keys: keyed(keys) })
                : t(`${P}.newState`)
              : t(`${P}.needsRelease`, { keys: now.down.map(keyed).join(", ") })
          }
        >
          {now.phase === "idle" && (
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
              <label htmlFor={nameId}>
                {t("settings.workflow.edit.newStateName")}
              </label>
              <Input
                id={nameId}
                variant="compact"
                maxLength={CIRCLE_NAME_MAX}
                value={name}
                onChange={(event) => put({ name: event.target.value })}
              />
            </div>
          )}
          {now.down.length === 0 && keys !== "" && (
            <>
              <FormRow
                grouped
                label={t(`${P}.${now.phase === "idle" ? "left" : "ended"}By`, {
                  keys: keyed(back.keys),
                })}
              >
                <AddKeyButton
                  captureId={(at) => `workflow_state:back:${at}`}
                  label={t("settings.workflow.edit.chooseOtherKey")}
                  pressKeys={t("settings.workflow.edit.pressKeys")}
                  onAdd={(captured) => put({ backKeys: captured })}
                  onCapturingChange={onCapturing}
                />
              </FormRow>
              {back.keys !== keys && (
                <TakesFromTyping keys={back.keys} os={os} />
              )}
              {back.does && (
                <FormRow label={t(`${P}.thenText`)}>
                  <Dropdown
                    ariaLabel={t(`${P}.thenText`)}
                    compact
                    options={ends}
                    menuClassName={menuFor(ends)}
                    selectedValue={back.does.id}
                    onSelect={(value) =>
                      put({ backDoes: value, backEarlier: "" })
                    }
                  />
                </FormRow>
              )}
              <EarlierDictations
                of={back.does}
                onChange={(backEarlier) => put({ backEarlier })}
              />
              <FormRow label={t(`${P}.backTo`)}>
                <Dropdown
                  ariaLabel={t(`${P}.backTo`)}
                  compact
                  options={backs}
                  menuClassName={menuFor(backs)}
                  selectedValue={back.to}
                  onSelect={(value) => put({ backTo: value })}
                />
              </FormRow>
            </>
          )}
        </NewStatePart>
      )}
      {/* In sight however long the form is and wherever one scrolled it, and
          with the buttons why one of them can't be pressed. A low window has
          no room for both beside the form: there the buttons stay, and the
          reason is brought above them as it comes. */}
      <div className="sticky bottom-0 z-10 -mb-2 space-y-1 bg-background pt-1 pb-2 low:contents">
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
        <div className="flex flex-wrap gap-2 low:sticky low:bottom-0 low:z-10 low:-mb-2 low:bg-background low:pt-1 low:pb-2">
          <Button
            size="sm"
            disabled={!edit || why !== null || refused !== null}
            onClick={() => void add()}
          >
            {t("settings.workflow.edit.addConfirm")}
          </Button>
          <Button variant="secondary" size="sm" onClick={() => over(onCancel)}>
            {t("settings.workflow.edit.cancel")}
          </Button>
        </div>
      </div>
    </div>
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
