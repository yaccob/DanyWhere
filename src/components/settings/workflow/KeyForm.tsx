import React from "react";
import { useTranslation } from "react-i18next";
import { KeyedText } from "@/components/shared/KeyedText";
import { either, marked } from "@/lib/keyedText";
import { identicalPress } from "@/lib/keyPress";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { capStyle } from "@/lib/workflowDiagram/caps";
import type { Palette } from "@/lib/workflowDiagram/draw";
import { OTHER_KEY } from "@/lib/workflowDiagram/fromView";
import { Dropdown } from "../../ui/Dropdown";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { FieldSection } from "./FieldSection";
import { FIELD_BUTTON, menuFor } from "./fieldStyle";
import { FormRow } from "./FormRow";
import { isBothHalves, type EventHere, type FormEvent } from "./possibleHere";
import { TakesFromTyping } from "./TakesFromTyping";

const P = "settings.workflow.possible";

/**
 * DanyWhere: the one form of a key in a state, for one that is there
 * (`BoxField`), whose changes are stored at once, and for a new one
 * (`StateExitField`), which is there only with "Add" (user, 2026-12-28): its
 * key or several any of which does it, one row for each, what happens to it, all of it, what can't be grey with why, its
 * actions, of a tap those as it goes up, and where it leads. `actions` is an
 * `ActionsPart`, `foot` what one does with the key; for
 * a new one where it leads stands there too, and `leads` is what a new state
 * it leads to needs, if any.
 */
export const KeyForm: React.FC<{
  testId: string;
  /** The combinations it is on, any of which does it; none while its key is
   * still to be chosen. */
  all: readonly string[];
  /** Keys that can be meant without pressing one: those down there. */
  among?: readonly string[];
  captureId?: (now: number) => string;
  /** Gives it these, one chosen, changed, gone or added. */
  onKeys: (all: string[]) => void;
  /** What is to be said of one of several, at its row. */
  noteOf?: (keys: string) => React.ReactNode;
  events: readonly EventHere[];
  /** Empty while none is chosen. */
  on: FormEvent | "";
  /** The picture's colours, in which its key is drawn by that event. */
  palette: Palette;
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
  all,
  among = [],
  captureId,
  onKeys,
  noteOf,
  events,
  on,
  palette,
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
  const shown = all.length > 0 ? all : [""];
  const [keys] = shown;
  const named = (which: string) => formatKeyCombination(which, os, t);
  const options = events.map(({ on: value, cannot }) => ({
    value,
    label: t(`${P}.events.${value}`),
    description: cannot
      ? t(`settings.workflow.form.cannot.${cannot}`, {
          keys: either(shown.map(named)),
          press: t(`${P}.events.press`),
          release: t("settings.workflow.form.addRelease"),
        })
      : [
          t(`${P}.eventIs.${value}`),
          // Both of them are added at once, and are two boxes from then on
          // where a press can stand by itself.
          ...(isBothHalves(value) && events.some((one) => one.on === "press")
            ? [t("settings.workflow.form.twoBoxes")]
            : []),
        ].join(" "),
    disabled: cannot !== null,
  }));
  const look = on ? capStyle(palette, on) : undefined;
  const change = t("settings.workflow.edit.changeKey");
  const pressKeys = t("settings.workflow.edit.pressKeys");
  /** Whether its key is one of a list, those that are down there. */
  const fromList = among.length > (keys ? 1 : 0) && all.length < 2;
  const chosen = options.find(({ value }) => value === on);
  return (
    <div className="space-y-2" data-testid={testId}>
      <FormRow
        grouped={!keys}
        label={
          keys && !fromList
            ? t("settings.workflow.edit.key", { keys: "" })
            : // That none is chosen stands with "Add", which waits for it.
              t(`${P}.whichKey`)
        }
      >
        {fromList && (
          <Dropdown
            ariaLabel={t(`${P}.whichKey`)}
            compact
            options={among.map((value) => ({
              value,
              label: <KeyedText text={marked(value)} look={look} />,
              text: named(value),
            }))}
            selectedValue={keys}
            onSelect={(next) => onKeys([next])}
          />
        )}
        {shown.map((one) => (
          <div
            key={one}
            role={one ? "group" : undefined}
            aria-label={
              one && t("settings.workflow.edit.key", { keys: named(one) })
            }
            className={`flex flex-wrap items-center gap-x-2 ${all.length > 1 ? "basis-full" : ""}`}
          >
            {captureId ? (
              <AddKeyButton
                captureId={captureId}
                label={
                  !one ? (
                    t("settings.workflow.edit.chooseKey")
                  ) : fromList ? (
                    change
                  ) : (
                    <KeyedText text={marked(one)} look={look} />
                  )
                }
                name={
                  one
                    ? t("settings.workflow.box.ownValue", {
                        name: change,
                        value: named(one),
                      })
                    : undefined
                }
                pressKeys={pressKeys}
                onAdd={(next) => {
                  if (!identicalPress(one, next))
                    onKeys(shown.map((key) => (key === one ? next : key)));
                }}
                onCapturingChange={onCapturing}
              />
            ) : (
              <KeyedText text={marked(one)} look={look} />
            )}
            {all.length > 1 && (
              <button
                type="button"
                className={FIELD_BUTTON}
                aria-label={t("settings.workflow.box.removeStep", {
                  step: named(one),
                })}
                onClick={() => onKeys(all.filter((other) => other !== one))}
              >
                ×
              </button>
            )}
            {noteOf?.(one)}
          </div>
        ))}
        {keys && captureId && keys !== OTHER_KEY && (
          <AddKeyButton
            captureId={captureId}
            label={`+ ${t("settings.workflow.list.key")}`}
            pressKeys={pressKeys}
            onAdd={(next) => onKeys([...all, next])}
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
      {taken &&
        all.map((one) => <TakesFromTyping key={one} keys={one} os={os} />)}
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
