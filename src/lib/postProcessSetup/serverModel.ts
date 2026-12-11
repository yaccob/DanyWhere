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
import { localModelName } from "./localModels";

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

/** The names of the models DanyWhere's server post-processes with that the
 * app doesn't run itself, by the server's ids: the server lists its models
 * by the short names its operator gave them, and the app's list of local
 * models names only those it could run here (Gemma 4 26B is the server's
 * model as it comes, the user's 253 a). Model names, not translated. */
const SERVER_MODEL_NAMES: Readonly<Record<string, string>> = {
  "gemma-4-26b-a4b": "Gemma 4 26B",
};

/** A word of a server's short model name as a name reads it: a size or a
 * variant (`26b`, `a4b`, `e4b`) in capitals, a number as it is, any other
 * word with a capital first letter. */
const readableWord = (word: string): string => {
  if (/^\d+(\.\d+)?[bkm]$/i.test(word) || /^[a-z]\d+[a-z]?$/i.test(word))
    return word.toUpperCase();
  return word.charAt(0).toUpperCase() + word.slice(1);
};

/** A short model name `id` made readable (`gemma-4-26b-a4b` → "Gemma 4 26B
 * A4B"), for a model of the server's that neither table names, so that a
 * model the server offers later never shows as its bare alias. A name
 * that isn't a short one (a catalog name with dots, spaces) stays. */
export const readableModelAlias = (id: string): string => {
  const alias = id.trim();
  if (!/^[a-z0-9]+([-_][a-z0-9]+)+$/i.test(alias)) return id;
  return alias.split(/[-_]/).map(readableWord).join(" ");
};

/** The name of the server's model `id`: the app's name of a model it could
 * run itself (`localModelName`), else the name of DanyWhere's server's
 * own, else its short name made readable. The server's list names no
 * model but by its id (`sharplight_client`, `ModelEntry`). */
export const serverModelName = (
  localModels: Parameters<typeof localModelName>[0],
  id: string,
): string => {
  const local = localModelName(localModels, id);
  if (local !== id) return local;
  return SERVER_MODEL_NAMES[id.trim()] ?? readableModelAlias(id);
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
