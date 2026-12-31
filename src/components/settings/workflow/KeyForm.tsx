import React from "react";
import { useTranslation } from "react-i18next";
import { KeyedText } from "@/components/shared/KeyedText";
import { marked } from "@/lib/keyedText";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { Dropdown } from "../../ui/Dropdown";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { FieldSection } from "./FieldSection";
import { menuFor } from "./fieldStyle";
import { FormRow } from "./FormRow";
import { isBothHalves, type EventHere, type FormEvent } from "./possibleHere";
import { TakesFromTyping } from "./TakesFromTyping";

const P = "settings.workflow.possible";

/**
 * DanyWhere: the one form of a key in a state, for one that is there
 * (`BoxField`), whose changes are stored at once, and for a new one
 * (`StateExitField`), which is there only with "Add" (user, 2026-12-28): its
 * key, what happens to it, all of it, what can't be grey with why, its
 * actions, of a tap those as it goes up, and where it leads. `actions` is an
 * `ActionsPart`, `foot` what one does with the key; for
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
  events: readonly EventHere[];
  /** Empty while none is chosen. */
  on: FormEvent | "";
  onEvent: (on: FormEvent) => void;
  /** Whether the key is taken from the app in front while the state applies. */
  taken: boolean;
  os: OSType;
  onCapturing: (capturing: boolean) => void;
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
  events,
  on,
  onEvent,
  taken,
  os,
  onCapturing,
  notes,
  actions,
  leads,
  foot,
}) => {
  const { t } = useTranslation();
  const named = (which: string) => formatKeyCombination(which, os, t);
  const options = events.map(({ on: value, cannot }) => ({
    value,
    label: t(`${P}.events.${value}`),
    description: cannot
      ? t(`settings.workflow.form.cannot.${cannot}`, {
          keys: named(keys),
          press: t(`${P}.events.press`),
          release: t("settings.workflow.form.addRelease"),
        })
      : [
          t(`${P}.eventIs.${value}`),
          // Both of them are added at once, and are two boxes from then on
          // where a press can stand by itself.
          ...(isBothHalves(value) && events.some((one) => one.on === "press")
            ? [t("settings.workflow.form.cannot.twoBoxes")]
            : []),
        ].join(" "),
    disabled: cannot !== null,
  }));
  const change = t("settings.workflow.edit.changeKey");
  const chosen = options.find(({ value }) => value === on);
  return (
    <div className="space-y-2" data-testid={testId}>
      <FormRow
        grouped
        label={
          keys && among.length < 2
            ? t("settings.workflow.edit.key", { keys: marked(keys) })
            : // That none is chosen stands with "Add", which waits for it.
              t(`${P}.whichKey`)
        }
      >
        {(among.length > 1 || (among.length > 0 && !keys)) && (
          <Dropdown
            ariaLabel={t(`${P}.whichKey`)}
            compact
            options={among.map((value) => ({
              value,
              label: <KeyedText text={marked(value)} />,
              text: named(value),
            }))}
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
      <FormRow label={t("settings.workflow.edit.event")}>
        <Dropdown
          ariaLabel={t("settings.workflow.edit.event")}
          compact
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

/** The actions of a key. */
export const ActionsPart: React.FC<{ children: React.ReactNode }> = ({
  children,
}) => {
  const { t } = useTranslation();
  return (
    <section
      aria-label={t("settings.workflow.box.stepsTitle")}
      data-testid="box-steps"
    >
      {children}
    </section>
  );
};
