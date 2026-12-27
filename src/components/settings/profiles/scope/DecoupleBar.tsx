// DanyWhere: the quiet bar after a coupled value was changed in a profile
// (P7.3, sketch "profilblick_leiste"): "“Paste Method” now applies only to
// “Work”. [Change the Default Instead] [Undo]". It goes after a few seconds
// or with the next click elsewhere.
import React, { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { Info } from "lucide-react";
import { commands, type JsonValue, type PlannedChange } from "@/bindings";
import { useSettingsStore } from "@/stores/settingsStore";
import { useWorkflowGuard } from "@/stores/workflowGuardStore";
import { useProfiles } from "@/hooks/useProfiles";
import { saving } from "@/lib/fieldSaves";
import { entriesOf } from "@/lib/profileScope";
import { Button } from "@/components/ui/Button";
import { DECOUPLE_BAR_MS, useDecoupleBar } from "./decoupleBarStore";
import { kindOf } from "./fieldKinds";
import { plannedReset, runCoupling } from "./profileWriter";
import { useValueLabels } from "./useValueLabels";

export const DecoupleBar: React.FC<{ profileId: string }> = ({ profileId }) => {
  const { t } = useTranslation();
  const bar = useDecoupleBar((s) => s.bar);
  const hide = useDecoupleBar((s) => s.hide);
  const { profiles, displayName } = useProfiles();
  const { fieldLabel, entryName } = useValueLabels();
  const ref = useRef<HTMLDivElement>(null);
  const shown = bar !== null && bar.profileId === profileId;
  // The profile's values, to name an entry it has (or the defaults have).
  const profileValues = useSettingsStore(
    (s) =>
      s.settings?.profiles?.find((p) => p.id === profileId)?.values as
        | Record<string, unknown>
        | undefined,
  );

  // Gone after a while, or with the next click outside it.
  useEffect(() => {
    if (!shown) return;
    const timer = window.setTimeout(hide, DECOUPLE_BAR_MS);
    const onPointerDown = (event: PointerEvent) => {
      if (ref.current && !ref.current.contains(event.target as Node)) hide();
    };
    // Registered after the click that changed the value has passed.
    const listen = window.setTimeout(
      () => document.addEventListener("pointerdown", onPointerDown, true),
      0,
    );
    return () => {
      window.clearTimeout(timer);
      window.clearTimeout(listen);
      document.removeEventListener("pointerdown", onPointerDown, true);
    };
  }, [shown, bar?.shownAt, hide]);

  // A bar of another profile's page is old news here.
  useEffect(() => {
    if (bar && bar.profileId !== profileId) hide();
  }, [bar, profileId, hide]);

  if (!shown || !bar) return null;
  const profile = profiles.find((p) => p.id === profileId);
  if (!profile) return null;

  const setting =
    bar.entry === undefined
      ? fieldLabel(bar.field)
      : `${fieldLabel(bar.field)}: ${entryName(
          bar.field,
          bar.entry,
          undefined,
          profileValues,
        )}`;

  /** The default takes the profile's value, the profile follows it again. */
  const changeDefault = () => {
    hide();
    if (bar.entry === undefined) {
      void runCoupling(
        () => commands.useProfileValueAsDefault(profileId, bar.field),
        [{ kind: "use_as_default", id: profileId, field: bar.field }],
      );
      return;
    }
    const entry = bar.entry;
    const layered = useSettingsStore.getState().settings?.profiles ?? [];
    const values = layered.find((p) => p.id === profileId)?.values as
      | Record<string, unknown>
      | undefined;
    const value = entriesOf(kindOf(bar.field), values?.[bar.field]).find(
      ([id]) => id === entry,
    )?.[1];
    void runCoupling(async () => {
      const set = await commands.setProfileEntry(
        { kind: "defaults" },
        bar.field,
        entry,
        (value ?? null) as JsonValue,
      );
      if (set.status === "error") return set;
      return commands.resetProfileEntry(profileId, bar.field, entry);
    }, [
      {
        kind: "set_entry",
        scope: { kind: "defaults" },
        field: bar.field,
        entry_id: entry,
        entry: (value ?? null) as JsonValue,
      },
      plannedReset(profileId, [bar.field], entry),
    ]);
  };

  /** What brings back the workflow this value's change replaced after the
   * question, with the value, as the page Workflow's own undo has it. */
  const replacedWorkflow = () => {
    const last = useWorkflowGuard.getState().replaced;
    const isThis = (change: PlannedChange) =>
      "scope" in change &&
      change.scope.kind === "profile" &&
      change.scope.id === profileId &&
      "field" in change &&
      change.field === bar.field &&
      ("entry_id" in change ? change.entry_id : undefined) === bar.entry;
    return last?.planned.some(isThis) ? last.undo : null;
  };

  /** Couples the value again: back to the default it had before. A workflow
   * its change replaced comes back with it; where something changed since,
   * the program refuses that, and the value goes back alone. */
  const undo = async () => {
    hide();
    const entry = bar.entry;
    const workflow = replacedWorkflow();
    if (workflow !== null) {
      const back = await saving(commands.undoWorkflowTemplate(workflow)).catch(
        () => null,
      );
      if (back?.status === "ok") {
        await useSettingsStore.getState().refreshSettings();
        return;
      }
    }
    void runCoupling(
      () =>
        entry === undefined
          ? commands.resetProfileValues(profileId, [bar.field])
          : commands.resetProfileEntry(profileId, bar.field, entry),
      [plannedReset(profileId, [bar.field], entry)],
    );
  };

  return (
    <div
      ref={ref}
      role="status"
      className="sticky bottom-[calc(0.5rem+var(--undo-notices-room,0px))] z-10 mx-auto flex w-full max-w-3xl flex-wrap items-center gap-2 rounded-lg border border-line bg-background px-3 py-2 text-sm shadow-md"
    >
      <Info className="size-4 shrink-0 text-logo-primary" aria-hidden="true" />
      <span className="min-w-0 flex-1">
        {t("settings.profileView.bar.onlyFor", {
          setting,
          name: displayName(profile),
        })}
      </span>
      <Button variant="secondary" size="sm" onClick={changeDefault}>
        {t("settings.profileView.bar.changeDefault")}
      </Button>
      <Button variant="ghost" size="sm" onClick={() => void undo()}>
        {t("settings.profileView.bar.undo")}
      </Button>
    </div>
  );
};
