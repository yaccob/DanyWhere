// DanyWhere (user, 2026-12-08: "es gibt nichts, woran ich es erkennen
// könnte"): where a dictation's text was computed while a DanyWhere server
// was set. The step of a transcription says it (`VersionStep.server`:
// whether the server computed it, or why this computer did, and whether the
// recording reached the server); a step made without a server set says
// nothing, and History shows nothing new for it. The step of a
// post-processing says what the server had to do with it in the same form
// (user, 2026-12-08, "63: a"; `serverRole`, `placedStep`).
//
// Pure logic for the row's sign, the step's line (`stepLine`), the line of
// the post-processing (`MadeWithLine`), the line "Sent" (`sent.ts`), the
// tooltip of the row's time and the page "Server" ("Last dictation").
import type { HistoryEntry, StepServer, VersionStep } from "@/bindings";
import { ownRunIn } from "@/lib/bidi";
import type { Translate } from "@/lib/displayNames";

const STEP = "settings.history.versions.step";

/** What a row's sign says: the server wrote the text ("server"); this
 * computer did because the server didn't answer or didn't get it done
 * ("here_instead"); this computer did and nothing went wrong, the server
 * doesn't offer the model or wasn't asked ("here"). */
export type ComputePlace = "server" | "here_instead" | "here";

/** The sign of a step with `server`; null for one made without a server
 * set, which shows none. */
export const computePlace = (
  server: StepServer | null | undefined,
): ComputePlace | null => {
  if (!server) return null;
  switch (server.part) {
    case "ran":
      return "server";
    case "unreachable":
    case "failed":
      return "here_instead";
    case "not_offered":
    case "not_asked":
      return "here";
  }
};

/** The server's name where the step keeps one; null for none, or a blank
 * one. */
export const serverName = (
  server: Pick<StepServer, "name"> | null | undefined,
): string | null => (server?.name?.trim() ? server.name : null);

/** The phrase of `settings.history.versions.step` that says where a step
 * with `server` was computed; its `{{step}}` is the step as named without
 * it, its `{{server}}` the server's name. */
export const placePhraseKey = (server: StepServer): string => {
  switch (server.part) {
    case "ran":
      return serverName(server) === null ? "onServerUnnamed" : "onServer";
    case "unreachable":
      return "hereUnreachable";
    case "failed":
      return "hereFailed";
    case "not_offered":
      return "hereNotOffered";
    case "not_asked":
      return "hereNotAsked";
  }
};

/** `made`, a step as it is named ("Transcribed with …"), with where it was
 * computed; `made` itself for a step made without a server set. */
export const placed = (
  t: Translate,
  made: string,
  server: StepServer | null | undefined,
): string => {
  if (!server) return made;
  const name = serverName(server) ?? "";
  return t(`${STEP}.${placePhraseKey(server)}`, {
    step: made,
    server: ownRunIn(made, name),
  });
};

/** What a DanyWhere server had to do with a post-processing (the step of an
 * AI with `server`): a model of its own ran it, and the step names no
 * provider ("own_model"); it asked the profile's provider, which the step
 * names ("forwarded"); or it was to post-process and didn't, and the
 * profile's provider did, asked from this computer ("provider_instead"). */
export type ServerRole = "own_model" | "forwarded" | "provider_instead";

type PlacedStep = Pick<VersionStep, "by" | "server" | "provider">;

/** The server's part in the post-processing `step`; null for one no server
 * was to run (no `server`, or one that wasn't asked), and for a step that
 * is no post-processing. */
export const serverRole = (step: PlacedStep): ServerRole | null => {
  if (step.by !== "ai" || !step.server) return null;
  switch (step.server.part) {
    case "ran":
      return step.provider?.trim() ? "forwarded" : "own_model";
    case "unreachable":
    case "failed":
    case "not_offered":
      return "provider_instead";
    case "not_asked":
      return null;
  }
};

/** The phrase of `settings.history.versions.step` that says what the server
 * had to do with the post-processing `step` (`{{step}}` the step as named
 * without it, `{{server}}` the server's name); null for one no server was
 * to run. A model of the server's own shares the transcription's phrase
 * ("… on the server …"). Where the profile's provider post-processed
 * instead, no phrase says "on this computer": that provider may be
 * anywhere, and the line "Sent" says where the text went. */
const postProcessPhraseKey = (step: PlacedStep): string | null => {
  const server = step.server;
  const role = serverRole(step);
  if (!server || role === null) return null;
  const named = serverName(server) !== null;
  if (role === "own_model") return named ? "onServer" : "onServerUnnamed";
  if (role === "forwarded") return named ? "viaServer" : "viaServerUnnamed";
  switch (server.part) {
    case "unreachable":
      return "providerUnreachable";
    case "failed":
      return "providerFailed";
    default:
      // The server doesn't offer the chosen model, or hands nothing on to
      // the profile's provider.
      return "providerNotOffered";
  }
};

/** `made`, a step as it is named, with what a DanyWhere server had to do
 * with it: a transcription with where it was computed (`placed`), a
 * post-processing with the server that ran it or handed it on, or with why
 * the profile's provider did it instead. `made` itself for a step made
 * without a server set, and for an edit of the user's. */
export const placedStep = (
  t: Translate,
  made: string,
  step: PlacedStep,
): string => {
  if (step.by === "transcription") return placed(t, made, step.server);
  const key = postProcessPhraseKey(step);
  if (key === null) return made;
  return t(`${STEP}.${key}`, {
    step: made,
    server: ownRunIn(made, serverName(step.server) ?? ""),
  });
};

/** The index of the entry's transcript: of the versions the speech model
 * made, the one it made last (a step without a time counts as the oldest;
 * of equal times, the higher one wins), as the backend finds it
 * (`history_versions::transcript_index`). null once the user deleted every
 * transcription. */
export const transcriptIndex = (
  entry: Pick<HistoryEntry, "versions">,
): number | null => {
  let found: number | null = null;
  let foundAt = Number.NEGATIVE_INFINITY;
  entry.versions.forEach((version, index) => {
    const first = version.steps[0];
    if (first?.by !== "transcription") return;
    const at = first.at ?? Number.NEGATIVE_INFINITY;
    if (found === null || at >= foundAt) {
      found = index;
      foundAt = at;
    }
  });
  return found;
};

/** The step that made the entry's transcript (`transcriptIndex`), with its
 * version's index; null without one. */
export const transcriptStep = (
  entry: Pick<HistoryEntry, "versions">,
): { index: number; step: VersionStep } | null => {
  const index = transcriptIndex(entry);
  const step = index === null ? undefined : entry.versions[index]?.steps[0];
  return index === null || !step ? null : { index, step };
};
