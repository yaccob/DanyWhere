// DanyWhere: why an entry without text has none while the server can't
// take a dictation now (finding 3 of the sidecar's
// qa/2026-12-12_1257_auftrag-testerweg-probe-mit-zweitem-google-konto.md):
// signed out, not unlocked yet, or no connection. It is the place a
// dictation would go now (`danywhere_core::dictation_place`, the footer's
// line), so the entry says what keeps "Transcribe Again" from working now
// and where it is mended.
import type { DictationPlace } from "@/bindings";

/** What is missing for the server to take a dictation now. */
export type ServerMissing = "signed_out" | "not_unlocked" | "not_connected";

/** What is missing by the place a dictation would go now; `null` where
 * nothing of the server is (it takes dictations, this computer does, or no
 * server is in use). */
export const serverMissingOf = (
  place: DictationPlace | null,
): ServerMissing | null => {
  switch (place?.kind) {
    case "signed_out_no_files":
      return "signed_out";
    case "not_unlocked_no_files":
      return "not_unlocked";
    case "server_not_connected_no_files":
      return "not_connected";
    default:
      return null;
  }
};

/** The sentence an entry without text says for what is missing. */
export const MISSING_TEXT: Record<ServerMissing, string> = {
  signed_out: "settings.history.missingSignedOut",
  not_unlocked: "settings.history.missingNotUnlocked",
  not_connected: "settings.history.missingNotConnected",
};

/** Its button's label: it opens the page Server, where one signs in. */
export const MISSING_BUTTON: Record<ServerMissing, string> = {
  signed_out: "errors.serverNeededSignIn",
  not_unlocked: "errors.serverDidNotTranscribeOpen",
  not_connected: "errors.serverDidNotTranscribeOpen",
};
