// DanyWhere: whether a model of a server's own post-processes the
// dictations, as the application's settings alone say it. A copy of the
// core's rule `needs_no_provider`, with `server_set` below it
// (src-tauri/crates/danywhere-core/src/post_process_place.rs), which holds
// for either kind of server: a DanyWhere server in use
// (`speech_server::server_in_use`: the settings choose that kind, its
// address `server_address` is entered and the switch "Use Server" is on) or
// a Sharplight server in use (`sharplight_server::sharplight_in_use`: the
// settings choose that kind, its own address `sharplight_address` isn't
// blank and the same switch is on); and the setting
// `server_post_processing` names a model of the server's own. Such a model
// post-processes the dictations of every profile, also of one that has no
// provider set up, so the settings window shows post-processing as set up
// then (user, 2026-12-08). Whether the link to the server stands and
// whether the server offers the model right now doesn't count for it.
//
// Handing on to the profile's provider ("forward") and "off" don't count:
// both need the profile's provider. Nor does it count where only the
// profile's provider is asked: the setup's sample ("Try it"), "Disconnect"
// and the LLM check of the word lists.
import type { AppSettings } from "@/bindings";

/** The settings the rule reads: the application's, so a scope's settings
 * (`scopedSettings`) hold them as the stored ones do. */
export type ServerModelSettings = Partial<
  Pick<
    AppSettings,
    | "server_post_processing"
    | "server_address"
    | "server_enabled"
    | "server_kind"
    | "sharplight_address"
  >
>;

/** A Sharplight server's address as it comes: DanyWhere's own
 * (`sharplight_server::FACTORY_ADDRESS`). Settings without the field read
 * it as the backend does (`default_sharplight_address`). */
const SHARPLIGHT_FACTORY_ADDRESS = "https://api.danywhere.net/v1";

/** The id of the server's model that post-processes with `settings`, as
 * the server's offer names it; `null` while none does. */
export const serverModelInUse = (
  settings: ServerModelSettings | null | undefined,
): string | null => {
  // `server_set`: the kind of server chosen, a DanyWhere server as it
  // comes, at its own address without the spaces around it (a DanyWhere
  // server's is empty as it comes, a Sharplight server's DanyWhere's own),
  // and the switch "Use Server", which is on as it comes and holds for
  // both.
  const address =
    (settings?.server_kind ?? "danywhere") === "sharplight"
      ? (settings?.sharplight_address ?? SHARPLIGHT_FACTORY_ADDRESS)
      : (settings?.server_address ?? "");
  const inUse = (settings?.server_enabled ?? true) && address.trim() !== "";
  const setting = settings?.server_post_processing;
  return inUse && setting?.kind === "model" ? setting.id : null;
};

/** What a provider that is set up is for while a model of the server's own
 * post-processes: it steps in when the server doesn't post-process, or it
 * isn't asked to post-process dictations at all (the LLM check of the word
 * lists goes on asking it). */
export type ProviderBesideServer = "steps_in" | "not_asked";

/** What a ready provider is for with `settings`, by the application's
 * setting `server_post_processing_fallback` (the core's `ServerFallback`,
 * and `falls_back` in src-tauri/src/actions/on_server.rs): with the
 * provider as the way back it steps in, with the text as dictated (as it
 * comes) it isn't asked. `null` while no model of the server's own
 * post-processes: then the provider does what it always did. Whether the
 * provider is ready is the caller's to know. */
export const providerBesideServer = (
  settings:
    | (ServerModelSettings &
        Partial<Pick<AppSettings, "server_post_processing_fallback">>)
    | null
    | undefined,
): ProviderBesideServer | null => {
  if (serverModelInUse(settings) === null) return null;
  return settings?.server_post_processing_fallback === "profile_provider"
    ? "steps_in"
    : "not_asked";
};
