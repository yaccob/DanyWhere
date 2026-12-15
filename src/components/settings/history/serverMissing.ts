// DanyWhere: why an entry without text has none while the server can't
// take a dictation now (finding 3 of the sidecar's
// qa/2026-12-12_1257_auftrag-testerweg-probe-mit-zweitem-google-konto.md):
// signed out, not let in, busy, not reached, no model for the languages. It
// is the place a dictation would go now (`danywhere_core::dictation_place`,
// the footer's line), so the entry says what keeps "Transcribe Again" from
// working now and where it is mended, in the sentence the notice and the
// page Server say for the same reason (`lib/serverNeeded.ts`).
import type { DictationPlace, ServerNeeded } from "@/bindings";
import type { Translate } from "@/lib/displayNames";
import { reasonSentence, signInHelps } from "@/lib/serverNeeded";

/** What is missing for the server to take a dictation now: the reason the
 * notice names. */
export type ServerMissing = ServerNeeded;

/** What is missing by the place a dictation would go now; `null` where
 * nothing of the server is (it takes dictations, this computer does, or no
 * server is in use). */
export const serverMissingOf = (
  place: DictationPlace | null,
): ServerMissing | null =>
  place?.kind === "waits_in_history" ? place.reason : null;

/** The sentence an entry without text says for what is missing. */
export const missingText = (t: Translate, missing: ServerMissing): string =>
  t("settings.history.missingBecause", {
    reason: reasonSentence(t, missing),
  });

/** Its button's label: it opens the page Server, where one signs in. */
export const missingButton = (missing: ServerMissing): string =>
  signInHelps(missing)
    ? "errors.serverNeededSignIn"
    : "errors.serverDidNotTranscribeOpen";
