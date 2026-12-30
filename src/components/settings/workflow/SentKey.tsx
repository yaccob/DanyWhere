import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type AppendKey } from "@/bindings";
import { samePress } from "@/lib/keyPress";
import type { OSType } from "@/lib/utils/keyboard";
import { PRESSED_KEY, sentKey } from "@/lib/workflowDiagram/fromView";
import { Dropdown } from "../../ui/Dropdown";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { FormRow } from "./FormRow";

const B = "settings.workflow.box";

/** The keys the list has for everyone, as a file calls them. */
const STORED: Record<AppendKey, string> = {
  enter: "Enter",
  tab: "Tab",
  shift_enter: "Shift+Enter",
  cmd_enter: "Cmd+Enter",
  ctrl_enter: "Ctrl+Enter",
};

/** Escape, which "Choose Key" can't record: there it ends the recording, as
 * at a trigger. */
const ESCAPE = "Escape";

/**
 * DanyWhere: which key the action "press a key" presses: first in the list the
 * key of the box itself (`own`), so that the action goes on being right where
 * that one changes, then the usual ones; any other is pressed for it, as for a
 * box, and Escape, which only the list has. Whether this system can press it
 * the box says, as whatever keeps it from running. `chosen`: the action was
 * only just added, and the list has the focus.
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
  const [offered, setOffered] = useState<AppendKey[]>([]);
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
  const usual = [
    ...(own ? [PRESSED_KEY] : []),
    ...offered.map((key) => STORED[key]),
    ESCAPE,
  ];
  const inList = (key: string) => usual.find((one) => samePress(one, key));
  const all = inList(stored) || !stored ? usual : [...usual, stored];
  const choose = (key: string) => {
    if (!samePress(key, stored)) onChange(inList(key) ?? key);
  };
  const label = t("settings.workflow.possible.whichKey");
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
            label: sentKey(value, own, os, t),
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
