// DanyWhere: whether a model of a DanyWhere server's own post-processes the
// dictations, as the application's settings alone say it. A copy of the
// core's rule `needs_no_provider`, with `server_set` below it
// (src-tauri/crates/danywhere-core/src/post_process_place.rs) and
// `server_in_use` (…/danywhere-core/src/speech_server.rs): a server is in
// use (its address is entered and the switch "Use Server" is on) and the
// setting `server_post_processing` names a model of the server's own. Such
// a model post-processes the dictations of every profile, also of one that
// has no provider set up, so the settings window shows post-processing as
// set up then (user, 2026-12-08). Whether a session with the server is open
// and whether the server offers the model right now doesn't count for it.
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
    "server_post_processing" | "server_address" | "server_enabled"
  >
>;

/** The id of the server's model that post-processes with `settings`, as
 * the server's offer names it; `null` while none does. */
export const serverModelInUse = (
  settings: ServerModelSettings | null | undefined,
): string | null => {
  // `server_in_use`: an address without the spaces around it, and the
  // switch "Use Server", which is on as it comes.
  const inUse =
    (settings?.server_enabled ?? true) &&
    (settings?.server_address ?? "").trim() !== "";
  const setting = settings?.server_post_processing;
  return inUse && setting?.kind === "model" ? setting.id : null;
};
