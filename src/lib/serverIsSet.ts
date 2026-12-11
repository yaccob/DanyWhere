// DanyWhere: whether the application's settings set a server up that a
// dictation may run through, of either kind. A copy of the core's two
// rules, `server_in_use` (src-tauri/crates/danywhere-core/src/speech_server.rs)
// for a DanyWhere server and `sharplight_in_use`
// (src-tauri/crates/danywhere-core/src/sharplight_server.rs) for a
// Sharplight server: the setting `server_kind` chooses the kind, the switch
// "Use Server" (`server_enabled`) is on, and that kind's address
// (`server_address` or `sharplight_address`) isn't blank; the other kind's
// address doesn't count. Whether the server answers right now, or offers
// the model, doesn't count either.
import type { AppSettings } from "@/bindings";

/** The settings the rule reads: the application's, so a scope's settings
 * hold them as the stored ones do. */
export type ServerSettings = Partial<
  Pick<
    AppSettings,
    "server_kind" | "server_enabled" | "server_address" | "sharplight_address"
  >
>;

/** True while `settings` set a server up, as the backend decides it. */
export const serverIsSet = (
  settings: ServerSettings | null | undefined,
): boolean => {
  // As they come: a DanyWhere server, and the switch "Use Server" on. The
  // settings the backend sends always hold both addresses; one that is
  // missing counts as blank.
  if (!(settings?.server_enabled ?? true)) return false;
  const address =
    (settings?.server_kind ?? "danywhere") === "sharplight"
      ? settings?.sharplight_address
      : settings?.server_address;
  return (address ?? "").trim() !== "";
};
