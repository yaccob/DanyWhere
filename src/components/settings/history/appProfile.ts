// DanyWhere: History's wand with the profile an entry's application has
// today (src-tauri/crates/danywhere-core/src/entry_app_profile.rs, whose
// `offered` this mirrors): the menu's item for an entry whose application
// is assigned to another profile than the one in use, and why it can't run
// where that profile can't post-process.
import type { AppSettings, HistoryEntry, Profile } from "@/bindings";
import { postProcessingOn } from "@/lib/endKeys";
import { hasActivePrompt } from "@/lib/promptLibrary";
import { serverModelInUse } from "@/lib/postProcessSetup/serverModel";
import { chosenProviderWithModel } from "./postProcessEntry";

/** Why the profile of the entry's application can't post-process: the
 * wand's reasons, applied to that profile. */
export type AppProfileBlock = "off" | "no_provider" | "no_model" | "no_prompt";

/** The menu's item: the profile, the application, and why it can't run
 * (`null`: it can). */
export interface AppProfileOffer {
  profile: Profile;
  /** The application's name as the entry stored it, else its id. */
  app: string;
  blocked: AppProfileBlock | null;
}

type OfferSettings = Partial<AppSettings>;

/** The item for `entry`, or `null`: no application stored, choosing the
 * profile by application off, or the application has the profile in use. */
export const appProfileOffer = (
  settings: OfferSettings | null | undefined,
  entry: Pick<HistoryEntry, "window_context">,
): AppProfileOffer | null => {
  const appId = entry.window_context?.window_app_id;
  if (!settings || !appId || !settings.profile_auto_by_app) return null;
  // As a dictation into it would choose (`app_profiles::dictation_profile`).
  const profile = (settings.profiles ?? []).find((candidate) =>
    (candidate.apps ?? []).includes(appId),
  );
  if (!profile || profile.id === settings.active_profile_id) return null;
  return {
    profile,
    app: entry.window_context.window_app_name?.trim() || appId,
    blocked: blockOf({ ...settings, ...profile.values }),
  };
};

/** Why post-processing with `settings` (that profile's values over the
 * application's) can't run, as the wand checks it for the profile in use
 * (`postProcessAvailability`), with the missing part named; `null`: it
 * can. */
const blockOf = (settings: OfferSettings): AppProfileBlock | null => {
  if (!postProcessingOn(settings)) return "off";
  if (
    !hasActivePrompt(
      settings.post_process_prompts,
      settings.post_process_prompt_order,
    )
  ) {
    return "no_prompt";
  }
  if (
    chosenProviderWithModel(settings) !== null ||
    serverModelInUse(settings) !== null
  ) {
    return null;
  }
  const provider = settings.post_process_providers?.find(
    (candidate) => candidate.id === settings.post_process_provider_id,
  );
  return provider ? "no_model" : "no_provider";
};
