import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { KeyedText } from "@/components/shared/KeyedText";
import { samePress } from "@/lib/keyPress";
import { marked } from "@/lib/keyedText";
import { spokenKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { PRESSED_KEY } from "@/lib/workflowDiagram/fromView";
import { Dropdown } from "../../ui/Dropdown";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { FormRow } from "./FormRow";

const B = "settings.workflow.box";

/**
 * DanyWhere: which key the action "press a key" presses: first in the list the
 * key of the box itself (`own`), so that the action goes on being right where
 * that one changes, then those the program can press on this computer
 * (`appendKeyOptions`), Escape among them, which "Choose Key" can't record: there
 * it ends the recording, as at a trigger. Any other is pressed for it, as for a
 * box. One this computer can't press is stored all the same, and the box says so
 * with whatever else keeps it from running. `chosen`: the action was only just
 * added, and the list has the focus.
 */
export const SentKey: React.FC<{
  stored: string;
  own: string | null;
  os: OSType;
  chosen: boolean;
  onChange: (key: string) => void;
  onCapturing?: (capturing: boolean) => void;
}> = ({ stored, own, os, chosen, onChange, onCapturing }) => {
  const { t } = useTranslation();
  const [offered, setOffered] = useState<string[]>([]);
  useEffect(() => {
    let current = true;
    commands
      .appendKeyOptions()
      .then((keys) => current && setOffered(keys))
      .catch((error) => console.error("Couldn't read the keys:", error));
    return () => {
      current = false;
    };
  }, []);
  const row = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (chosen)
      row.current
        ?.querySelector<HTMLElement>("[role=combobox]")
        ?.focus({ preventScroll: true });
  }, [chosen]);
  const usual = [...(own === null ? [] : [PRESSED_KEY]), ...offered];
  const inList = (key: string) => usual.find((one) => samePress(one, key));
  const all = inList(stored) || !stored ? usual : [...usual, stored];
  const choose = (key: string) => {
    if (!samePress(key, stored)) onChange(inList(key) ?? key);
  };
  const label = t("settings.workflow.possible.whichKey");
  const pressed = t("settings.workflow.steps.pressedKey");
  const record = t("settings.workflow.edit.chooseKey");
  const ofAction = (value: string) =>
    t(`${B}.ownValue`, { name: t(`${B}.actions.send_key`), value });
  return (
    <div ref={row}>
      <FormRow grouped label={label}>
        <Dropdown
          ariaLabel={ofAction(label)}
          compact
          options={all.map((value) => ({
            value,
            label: (
              <KeyedText
                text={
                  value !== PRESSED_KEY
                    ? marked(value)
                    : `${pressed} ${own ? marked(own) : ""}`
                }
              />
            ),
            text:
              value === PRESSED_KEY
                ? pressed
                : spokenKeyCombination(value, os, t),
          }))}
          selectedValue={inList(stored) ?? (stored || null)}
          onSelect={choose}
        />
        <AddKeyButton
          captureId={(at) => `workflow_sent:${at}`}
          label={record}
          name={ofAction(record)}
          pressKeys={t("settings.workflow.edit.pressKeys")}
          onAdd={choose}
          onCapturingChange={onCapturing}
          lookUp
        />
      </FormRow>
    </div>
  );
};
