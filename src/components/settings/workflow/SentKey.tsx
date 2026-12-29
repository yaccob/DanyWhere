import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type AppendKey } from "@/bindings";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { Dropdown } from "../../ui/Dropdown";
import { FormRow } from "./FormRow";

const B = "settings.workflow.box";

/** The keys an action can press, as a file calls them. */
const STORED: Record<AppendKey, string> = {
  enter: "Enter",
  tab: "Tab",
  shift_enter: "Shift+Enter",
  cmd_enter: "Cmd+Enter",
  ctrl_enter: "Ctrl+Enter",
};

/**
 * DanyWhere: which key the action "press a key" presses: one of those the
 * program can press on this system, which it says itself
 * (`append_key_options`). No other can be recorded here: a letter was taken
 * and the form then turned down for it, in words nobody understood (three
 * people, 2026-12-29); what writes one stands below instead. `chosen`: the
 * action was only just added, so that its key is a proposal, and the list has
 * the focus.
 */
export const SentKey: React.FC<{
  stored: string;
  os: OSType;
  chosen: boolean;
  onChange: (key: string) => void;
}> = ({ stored, os, chosen, onChange }) => {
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
  const named = (key: string) => formatKeyCombination(key, os, t);
  const names = offered.map((key) => STORED[key]);
  const same = (one: string) => one.toLowerCase() === stored.toLowerCase();
  const all = names.some(same) || !stored ? names : [...names, stored];
  const label = t("settings.workflow.possible.whichKey");
  return (
    <div ref={row} className="space-y-1">
      <FormRow label={label}>
        <Dropdown
          ariaLabel={t(`${B}.ownValue`, {
            name: t(`${B}.actions.send_key`),
            value: label,
          })}
          compact
          options={all.map((value) => ({ value, label: named(value) }))}
          selectedValue={all.find(same) ?? null}
          onSelect={(key) => !same(key) && onChange(key)}
        />
      </FormRow>
      <p className="text-ink-2" data-testid="sent-key-hint">
        {[
          chosen && t(`${B}.keyProposed`, { key: named(stored) }),
          t(`${B}.keyOnlyThese`, { typeText: t(`${B}.actions.type_text`) }),
        ]
          .filter(Boolean)
          .join(" ")}
      </p>
    </div>
  );
};
