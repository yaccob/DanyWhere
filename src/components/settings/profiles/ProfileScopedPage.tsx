// DanyWhere: a page of a profile (Profile settings › Work › Advanced; qa
// 2026-11-19_1711 sketch 2, P4, P7.3, P8): the same page as under the
// defaults, in the profile's scope, so every setting shows its chain and
// state; "Page to Defaults" on top with the legend behind an info button
// next to it (V3 of qa 2026-12-02_2350, before: two lines at the page's
// end), the quiet bar of P7.3.
import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link2, Link2Off, RotateCcw } from "lucide-react";
import { commands } from "@/bindings";
import { useIsLaptop } from "@/hooks/useIsLaptop";
import { useOsType } from "@/hooks/useOsType";
import { useProfiles } from "@/hooks/useProfiles";
import { useScopedState } from "@/hooks/useScopedDraft";
import { useSettingsStore } from "@/stores/settingsStore";
import { pageLabelKey, type DefaultsPage } from "@/lib/navigation";
import { pageOfValue, resetPlan } from "@/lib/profileFields";
import { ownValues, type LayeredProfile } from "@/lib/profileScope";
import { isFieldHiddenOn } from "../workflow/defaultsTable";
import { Button } from "@/components/ui/Button";
import { InfoTooltip } from "@/components/ui/InfoTooltip";
import { SettingsScopeProvider } from "./scope/SettingsScope";
import { DecoupleBar } from "./scope/DecoupleBar";
import { ResetDialog } from "./scope/ResetDialog";
import { plannedReset, runCoupling } from "./scope/profileWriter";
import { useValueLabels } from "./scope/useValueLabels";

interface ProfileScopedPageProps {
  profileId: string;
  page: DefaultsPage;
  children: React.ReactNode;
}

/** The legend of the chains and the petrol edge (sketch 2), for the info
 * button's tooltip. */
const Legend: React.FC = () => {
  const { t } = useTranslation();
  return (
    <span className="block space-y-1">
      <span className="flex items-center gap-1.5">
        <Link2 className="size-3.5 shrink-0" aria-hidden="true" />
        {t("settings.profileView.legend.coupled")}
      </span>
      <span className="flex items-center gap-1.5">
        <Link2Off className="size-3.5 shrink-0" aria-hidden="true" />
        {t("settings.profileView.legend.own")}
      </span>
      <span className="block pt-1">
        {t("settings.profileView.legend.hint")}
      </span>
    </span>
  );
};

export const ProfileScopedPage: React.FC<ProfileScopedPageProps> = ({
  profileId,
  page,
  children,
}) => {
  const { t } = useTranslation();
  const os = useOsType();
  const laptop = useIsLaptop(os);
  const { profiles, displayName } = useProfiles();
  const { ownValueLabel } = useValueLabels();
  const layered = useSettingsStore(
    (s) => (s.settings?.profiles ?? []) as unknown as readonly LayeredProfile[],
  );
  // Asked for this page of this profile, and for no other.
  const [asking, setAsking] = useScopedState(false, `${profileId}/${page}`);
  const [busy, setBusy] = useState(false);
  const profile = profiles.find((p) => p.id === profileId);
  const stored = layered.find((p) => p.id === profileId);
  if (!profile || !stored) return null;

  const own = ownValues(stored).filter(
    (value) => !isFieldHiddenOn(value.field, os, laptop),
  );
  const plan = resetPlan(own, page);
  const named = own
    .filter((value) => pageOfValue(value.field, value.entry) === page)
    .map((value) => ownValueLabel(value, stored.values));

  const reset = async () => {
    setBusy(true);
    setAsking(false);
    const planned = [
      ...(plan.fields.length > 0
        ? [plannedReset(profileId, plan.fields, undefined)]
        : []),
      ...plan.entries.map(({ field, entry }) =>
        plannedReset(profileId, [field], entry),
      ),
    ];
    try {
      await runCoupling(async () => {
        if (plan.fields.length > 0) {
          const result = await commands.resetProfileValues(
            profileId,
            plan.fields,
          );
          if (result.status === "error") return result;
        }
        for (const { field, entry } of plan.entries) {
          const result = await commands.resetProfileEntry(
            profileId,
            field,
            entry,
          );
          if (result.status === "error") return result;
        }
        return { status: "ok" as const, data: null };
      }, planned);
    } finally {
      setBusy(false);
    }
  };

  return (
    <SettingsScopeProvider scope={{ kind: "profile", id: profileId }}>
      <div className="max-w-3xl w-full mx-auto px-4 flex flex-none items-center justify-end gap-2">
        <InfoTooltip
          label={t("settings.profileView.legend.label")}
          title={t("settings.profileView.legend.label")}
          text={<Legend />}
          placement="below"
        />
        <Button
          variant="secondary"
          size="sm"
          disabled={plan.count === 0}
          // Not switched off meanwhile: a question before the change gives
          // the keyboard back to it.
          aria-disabled={busy}
          onClick={() => {
            if (busy) return;
            if (plan.count > 1) setAsking(true);
            else void reset();
          }}
        >
          <span className="inline-flex items-center gap-1">
            <RotateCcw className="size-3.5" aria-hidden="true" />
            {t("settings.profileView.page.reset")}
          </span>
        </Button>
      </div>
      {children}
      <DecoupleBar profileId={profileId} />
      <ResetDialog
        open={asking}
        title={t("settings.profileView.page.resetTitle", {
          page: t(pageLabelKey(page)),
          name: displayName(profile),
        })}
        values={named}
        busy={busy}
        onConfirm={() => void reset()}
        onClose={() => setAsking(false)}
      />
    </SettingsScopeProvider>
  );
};
