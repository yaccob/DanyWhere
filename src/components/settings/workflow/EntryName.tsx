import React, { useId } from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit } from "@/bindings";
import { useDraft } from "@/hooks/useDraft";
import { nameToStore } from "@/lib/endKeys";
import type { Scope } from "@/lib/profileScope";
import { holdKeyDefaultName } from "@/lib/startKeys";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { Input } from "../../ui/Input";
import {
  describeShortcutRefusal,
  writeEntry,
} from "../profiles/scope/profileWriter";
import type { Values } from "./WorkflowDefaults";

type ListEntry = { id: string; name: string; shortcut: string };

/** The name of the end, hold or instruction shortcut an exit ends as, in
 * its entry of the lists: empty, it is shown by its keys (a hold shortcut
 * as its keys held), and a name typed that is those keys stores none. */
export const EntryName: React.FC<{
  entry: NonNullable<EditableExit["entry"]>;
  scope: Scope;
  values: Values;
  os: OSType;
}> = ({ entry, scope, values, os }) => {
  const { t } = useTranslation();
  const fieldId = useId();
  const list = Array.isArray(values[entry.list])
    ? (values[entry.list] as ListEntry[])
    : [];
  const held = list.find((item) => item.id === entry.id);
  const stored = held?.name ?? "";
  const { draft: name, type, put, isTyped } = useDraft(stored);
  if (!held) return null;
  const format = (keys: string) => formatKeyCombination(keys, os, t);
  const followed =
    entry.list === "hold_keys"
      ? holdKeyDefaultName(held as never, format, (shortcut) =>
          t("settings.endKeys.held", { shortcut }),
        )
      : format(held.shortcut);
  const store = () => {
    if (!isTyped()) return;
    const next = nameToStore(name, followed);
    put(next);
    if (next !== stored)
      void writeEntry(
        scope,
        entry.list,
        entry.id,
        { ...held, name: next },
        describeShortcutRefusal,
      );
  };
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={fieldId} className="text-xs text-ink-3">
        {t("settings.endKeys.name")}
      </label>
      <Input
        id={fieldId}
        variant="compact"
        data-saves-on-blur
        value={name}
        placeholder={followed}
        onChange={(event) => type(event.target.value)}
        onBlur={store}
        onKeyDown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
        }}
      />
    </div>
  );
};
