import React, { useId } from "react";
import { useTranslation } from "react-i18next";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { Dropdown } from "../../ui/Dropdown";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { FieldSection } from "./FieldSection";
import { menuFor } from "./fieldStyle";
import { FormRow } from "./FormRow";
import { isBothHalves, type EventHere, type FormEvent } from "./possibleHere";
import { TakesFromTyping } from "./TakesFromTyping";

const P = "settings.workflow.possible";

/** The names of a tap's two halves, as its form and a screen reader say them. */
export const halfTitle = (
  on: "press" | "release",
  t: (key: string) => string,
): string => {
  const moment = t(`settings.workflow.box.moments.${on}`);
  return moment.charAt(0).toLocaleUpperCase() + moment.slice(1);
};

/**
 * DanyWhere: the one form of a key in a state, for one that is there
 * (`BoxField`), whose changes are stored at once, and for a new one
 * (`StateExitField`), which is there only with "Add" (user, 2026-12-28): its
 * key, what happens to it, all of it, what can't be grey with why, its
 * actions, of a tap apart as it goes down and as it goes up, and where it
 * leads. `actions` are `ActionsPart`s, `foot` what one does with the key; for
 * a new one where it leads stands there too, and `leads` is what a new state
 * it leads to needs, if any.
 */
export const KeyForm: React.FC<{
  testId: string;
  /** The key; empty while none is chosen. */
  keys: string;
  /** Keys that can be meant without pressing one: those down there. */
  among?: readonly string[];
  captureId?: (now: number) => string;
  onKey: (keys: string) => void;
  /** Another key goes for its press and its release: the button says so. */
  changesBoth?: boolean;
  events: readonly EventHere[];
  /** Empty while none is chosen. */
  on: FormEvent | "";
  onEvent: (on: FormEvent) => void;
  /** Whether the key is taken from the app in front while the state applies. */
  taken: boolean;
  os: OSType;
  onCapturing: (capturing: boolean) => void;
  /** What a change of the key does beside, said below its button. */
  keyNote?: React.ReactNode;
  /** What is to be said of this key alone, and its hold time. */
  notes?: React.ReactNode;
  actions: React.ReactNode;
  leads: React.ReactNode;
  foot: React.ReactNode;
}> = ({
  testId,
  keys,
  among = [],
  captureId,
  onKey,
  changesBoth = false,
  events,
  on,
  onEvent,
  taken,
  os,
  onCapturing,
  keyNote,
  notes,
  actions,
  leads,
  foot,
}) => {
  const { t } = useTranslation();
  const named = (which: string) => formatKeyCombination(which, os, t);
  const options = events.map(({ on: value, cannot }) => ({
    value,
    // Both of its meanings have one name.
    label: t(`${P}.events.${value === "hold" ? "time" : value}`),
    description: cannot
      ? t(`settings.workflow.form.cannot.${cannot}`, {
          keys: named(keys),
          tap: t(`${P}.events.tap`),
          press: halfTitle("press", t),
          release: halfTitle("release", t),
        })
      : [
          t(`${P}.eventIs.${value}`),
          // Both of them are added at once, and are two boxes from then on.
          ...(isBothHalves(value)
            ? [t("settings.workflow.form.cannot.twoBoxes")]
            : []),
        ].join(" "),
    disabled: cannot !== null,
  }));
  const change = t(
    `settings.workflow.${changesBoth ? "form.changeKeyBoth" : "edit.changeKey"}`,
  );
  const chosen = options.find(({ value }) => value === on);
  return (
    <div className="space-y-2" data-testid={testId}>
      <FormRow
        grouped
        label={
          keys && among.length < 2
            ? t("settings.workflow.edit.key", { keys: named(keys) })
            : // That none is chosen stands with "Add", which waits for it.
              t(`${P}.whichKey`)
        }
      >
        {(among.length > 1 || (among.length > 0 && !keys)) && (
          <Dropdown
            ariaLabel={t(`${P}.whichKey`)}
            compact
            placeholder={t("settings.workflow.form.choose")}
            options={among.map((value) => ({ value, label: named(value) }))}
            selectedValue={keys}
            onSelect={onKey}
          />
        )}
        {captureId && (
          <AddKeyButton
            captureId={captureId}
            label={keys ? change : t("settings.workflow.edit.chooseKey")}
            name={
              keys
                ? t("settings.workflow.box.ownValue", {
                    name: change,
                    value: named(keys),
                  })
                : undefined
            }
            pressKeys={t("settings.workflow.edit.pressKeys")}
            onAdd={onKey}
            onCapturingChange={onCapturing}
          />
        )}
      </FormRow>
      {keyNote}
      <FormRow label={t("settings.workflow.edit.event")}>
        <Dropdown
          ariaLabel={t("settings.workflow.edit.event")}
          compact
          placeholder={t("settings.workflow.form.choose")}
          options={options}
          menuClassName={menuFor(options)}
          selectedValue={on}
          onSelect={(value) => value !== on && onEvent(value as FormEvent)}
        />
      </FormRow>
      {chosen?.disabled && (
        <p role="status" className="text-error" data-testid="event-cannot">
          {chosen.description}
        </p>
      )}
      {taken && <TakesFromTyping keys={keys} os={os} />}
      {notes}
      <FieldSection>{actions}</FieldSection>
      {leads && <FieldSection>{leads}</FieldSection>}
      {foot}
    </div>
  );
};

/** The actions of a key, of a tap those of one half, whose name then stands
 * above them; `marked`: that half is the box one clicked. */
export const ActionsPart: React.FC<{
  half: "press" | "release" | null;
  marked?: boolean;
  children: React.ReactNode;
}> = ({ half, marked = false, children }) => {
  const { t } = useTranslation();
  const id = useId();
  return (
    <section
      aria-labelledby={half ? id : undefined}
      aria-label={half ? undefined : t("settings.workflow.box.stepsTitle")}
      aria-current={marked || undefined}
      data-testid="box-steps"
      data-half={half ?? undefined}
      className={
        half
          ? `-mx-2 rounded px-2 py-1 ${marked ? "bg-[var(--form-under)] [--form-under:color-mix(in_srgb,var(--color-logo-primary)_15%,var(--color-background))]" : ""}`
          : undefined
      }
    >
      {half && (
        <p id={id} className="font-semibold">
          {halfTitle(half, t)}
        </p>
      )}
      {children}
    </section>
  );
};
