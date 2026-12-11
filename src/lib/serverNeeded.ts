// DanyWhere: the explanation of the notice "Server Needed for Dictation"
// (`NoticeCode::ServerNeededForDictation`): this computer has no files of
// the dictation's speech model and the server can't take it, so the
// recording goes to History untranscribed (user, 2026-12-11). The backend
// puts the reason's id in the notice's detail; the explanation names the
// reason first, then what to do. An id this app doesn't know, or none,
// reads as "unknown", so the raw id never shows.
import type { Translate } from "./displayNames";

/** The reason ids the backend sends, as the keys of their sentences under
 * errors.serverNeededReason. */
const REASONS = new Map<string, string>([
  ["no_server", "noServer"],
  ["not_signed_in", "notSignedIn"],
  ["not_unlocked", "notUnlocked"],
  ["sign_in_expired", "signInExpired"],
  ["key_refused", "keyRefused"],
  ["unreachable", "unreachable"],
  ["busy", "busy"],
  ["not_offered", "notOffered"],
  ["no_model_for_languages", "noModelForLanguages"],
  ["unknown", "unknown"],
]);

/** The notice's explanation for the reason id in its `detail`: the
 * reason's sentence, then the general sentences. Japanese and Chinese put
 * no space between sentences, and theirs end in "。". */
export const serverNeededExplanation = (
  t: Translate,
  detail?: string | null,
): string => {
  const reason = t(
    `errors.serverNeededReason.${REASONS.get(detail ?? "") ?? "unknown"}`,
  );
  const general = t("errors.serverNeededForDictation");
  return `${reason}${reason.endsWith("。") ? "" : " "}${general}`;
};
