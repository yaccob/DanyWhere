// DanyWhere: the explanation of the notice "Server Needed for Dictation"
// (`NoticeCode::ServerNeededForDictation`): this computer has no files of
// the dictation's speech model and the server can't take it, so the
// recording goes to History untranscribed (user, 2026-12-11). The backend
// puts the reason's id in the notice's detail; the explanation names the
// reason first, then what to do. An id this app doesn't know, or none,
// reads as "unknown", so the raw id never shows. On a computer that runs no
// speech models (`speech_here`) the backend puts "/server_only" after the
// id: a download wouldn't help there, so the explanation doesn't offer one.
import type { Translate } from "./displayNames";
import { SERVER_PAGE, type SettingsLocation } from "./navigation";
import type { OpenPageAction } from "./noticeActions";

/** The reason ids the backend sends, as the keys of their sentences under
 * errors.serverNeededReason. */
const REASONS = new Map<string, string>([
  ["no_server", "noServer"],
  ["not_here", "notHere"],
  ["not_signed_in", "notSignedIn"],
  ["not_unlocked", "notUnlocked"],
  ["sign_in_expired", "signInExpired"],
  ["sign_in_misconfigured", "signInMisconfigured"],
  ["key_refused", "keyRefused"],
  ["unreachable", "unreachable"],
  ["busy", "busy"],
  ["not_offered", "notOffered"],
  ["no_model_for_languages", "noModelForLanguages"],
  ["unknown", "unknown"],
]);

/** The model is chosen for this computer and its files aren't here. */
const NOT_HERE = "not_here";

/** The page the model is downloaded on. */
const MODELS_PAGE: SettingsLocation = { kind: "defaults", page: "models" };

/** The reasons a new sign-in mends: nobody signed in, or the sign-in has
 * ended (finding 3 of the sidecar's
 * qa/2026-12-12_1257_auftrag-testerweg-probe-mit-zweitem-google-konto.md). */
const SIGNED_OUT = new Set(["not_signed_in", "sign_in_expired"]);

/** The reasons whose notice has a title of its own, by their key under
 * errors.serverNeededTitles: the overlay shows a notice's title alone, so
 * what the person can tell apart and act on reads there already, in the
 * words the tray's and the footer's line use (`reasonLabel`). */
const OWN_TITLES = new Map<string, string>([
  ["not_here", "notHere"],
  ["not_signed_in", "notSignedIn"],
  ["sign_in_expired", "signInExpired"],
  ["not_unlocked", "notUnlocked"],
  ["sign_in_misconfigured", "signInMisconfigured"],
  ["key_refused", "keyRefused"],
  ["unreachable", "unreachable"],
  ["busy", "busy"],
  ["no_model_for_languages", "noModelForLanguages"],
]);

/** The key of the reason `id` under errors.serverNeededReason; an id this
 * app doesn't know reads as "unknown". */
const reasonKey = (id: string): string => REASONS.get(id) ?? "unknown";

/** The one sentence that says what happened and what the person can do,
 * for the reason `id`: the same in the notice, on the page Server and in
 * History's entry. */
export const reasonSentence = (t: Translate, id: string): string =>
  t(`errors.serverNeededReason.${reasonKey(id)}`);

/** The same reason in a few words, for the tray's and the footer's line
 * (`tray.reason…`, which the tray reads too). */
export const reasonLabel = (t: Translate, id: string): string => {
  const key = reasonKey(id);
  return t(`tray.reason${key.charAt(0).toUpperCase()}${key.slice(1)}`);
};

/** Whether signing in again is what helps for the reason `id`. */
export const signInHelps = (id: string): boolean => SIGNED_OUT.has(id);

/** The reason's id in a notice's `detail`, and whether this computer runs
 * speech models at all. */
const read = (detail?: string | null) => {
  const [id = "", where] = (detail ?? "").split("/");
  return { id, serverOnly: where === "server_only" };
};

/** Two sentences one after the other: Japanese and Chinese put no space
 * between them, and theirs end in "。". */
const joined = (first: string, second: string): string =>
  `${first}${first.endsWith("。") ? "" : " "}${second}`;

/** The notice's explanation for the reason id in its `detail`: the
 * reason's sentence, then the general sentences, which for a sign-in that
 * is missing say to sign in. */
export const serverNeededExplanation = (
  t: Translate,
  detail?: string | null,
): string => {
  const { id, serverOnly } = read(detail);
  const general = t(
    id === NOT_HERE
      ? "errors.recordingKeptModelNotHere"
      : SIGNED_OUT.has(id)
        ? "errors.serverNeededForDictationSignIn"
        : serverOnly
          ? "errors.serverNeededForDictationServerOnly"
          : "errors.serverNeededForDictation",
  );
  return joined(reasonSentence(t, id), general);
};

/** The explanation of the notice "Server Didn't Transcribe"
 * (`NoticeCode::ServerDidNotTranscribe`), raised on a computer with the
 * dictation's model, which wrote the text: the reason's sentence, the same
 * as for a dictation without the model's files, then that this computer
 * transcribed. Without a reason (an app from before it) its general text. */
export const serverDidNotTranscribeExplanation = (
  t: Translate,
  detail?: string | null,
): string => {
  const { id } = read(detail);
  if (!id) return t("errors.serverDidNotTranscribe");
  return joined(reasonSentence(t, id), t("errors.serverDidNotTranscribeHere"));
};

/** The notice's own title for the reason id in its `detail`, as a text
 * key; `null` keeps the notice's general title. */
export const serverNeededTitle = (detail?: string | null): string | null => {
  const own = OWN_TITLES.get(read(detail).id);
  return own ? `errors.serverNeededTitles.${own}` : null;
};

/** The page where the reason `id` is mended, and its button's text key. */
export const reasonPage = (
  id: string,
): { label: string; location: SettingsLocation } =>
  id === NOT_HERE
    ? { label: "settings.models.title", location: MODELS_PAGE }
    : {
        label: SIGNED_OUT.has(id)
          ? "errors.serverNeededSignIn"
          : "errors.serverDidNotTranscribeOpen",
        location: SERVER_PAGE,
      };

/** The notice's button for the reason id in its `detail`: it opens the page
 * Models where a model chosen for this computer isn't on it, else the
 * page Server, where the person signs in, and says so when signing in is
 * what helps. */
export const serverNeededAction = (detail?: string | null): OpenPageAction => ({
  kind: "open_page",
  ...reasonPage(read(detail).id),
});
