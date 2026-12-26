// DanyWhere: what the notice says when the backend refuses to couple values
// of a profile to the defaults again (`profile_layers::reset_or_name`): that
// nothing was reset, which value can't follow, why, and what the person can
// do. Not a hook: `runCoupling` tells it.
import i18n from "i18next";
import type { AppSettings, ResetRefused } from "@/bindings";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import type { LayeredSettings } from "@/lib/profileScope";
import { ownValueLabel } from "@/lib/valueLabels";
import { osType } from "../../end-keys/keyRefLabel";
import { kindOf } from "./fieldKinds";

type Translate = (key: string, options?: Record<string, unknown>) => string;

/** The title and the text of the notice for `refused`, a reset in profile
 * `id` of `settings`, which are as they were before it; `why` is the reason
 * as a sentence. `null` where no value is to blame. */
export const resetRefusalText = (
  refused: ResetRefused,
  id: string | undefined,
  settings: AppSettings | null,
  why: string,
): { title: string; detail: string } | null => {
  if (!refused.value) return null;
  const t: Translate = (key, options) => i18n.t(key, options);
  const layered = (settings ?? {}) as unknown as LayeredSettings;
  const { field, entry } = refused.value;
  const value = ownValueLabel(
    {
      t,
      exists: (key) => i18n.exists(key),
      kindOf,
      defaults: layered.default_values ?? {},
      providers: settings?.post_process_providers,
      formatShortcut: (keys) => formatKeyCombination(keys, osType(), t),
    },
    { field, entry: entry ?? undefined },
    layered.profiles?.find((profile) => profile.id === id)?.values ?? {},
  );
  return {
    title: t("settings.profileView.errors.resetRefused", { value }),
    detail: t("settings.profileView.errors.resetRefusedHelp", { reason: why }),
  };
};
