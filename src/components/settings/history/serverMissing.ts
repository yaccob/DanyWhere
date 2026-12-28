// DanyWhere: why an entry without text has none (finding 3 of the
// sidecar's qa/2026-12-12_1257_auftrag-testerweg-probe-mit-zweitem-google-konto.md):
// the reason the dictation's notice named when it ended, kept with the
// entry (`DictationRecord::server_needed`) until it is transcribed, said in
// the notice's sentence (`lib/serverNeeded.ts`), with the way to where it
// is mended. It is what happened to this dictation, not what the server
// does now: an entry from before has none, and none is guessed.
import type { HistoryEntry } from "@/bindings";
import type { Translate } from "@/lib/displayNames";
import { reasonPage, reasonSentence } from "@/lib/serverNeeded";

/** Why the server didn't write the entry's text, by the reason's id; a kind
 * this app doesn't know reads as unknown where it is said. */
export type ServerMissing = string;

/** What the entry keeps of why the server didn't write its text; `null`
 * for a file's entry, one from before and one transcribed since. */
export const serverMissingOf = (entry: HistoryEntry): ServerMissing | null =>
  entry.source_name ? null : (entry.dictation?.server_needed ?? null);

/** The sentence an entry without text says for what is missing. */
export const missingText = (t: Translate, missing: ServerMissing): string =>
  t("settings.history.missingBecause", {
    reason: reasonSentence(t, missing),
  });

/** Its button's label. */
export const missingButton = (missing: ServerMissing): string =>
  reasonPage(missing).label;

/** The page the button opens: Server, where one signs in, or Models where
 * the model chosen for this computer isn't on it. */
export const missingPage = (missing: ServerMissing) =>
  reasonPage(missing).location;
