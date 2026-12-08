// DanyWhere (user, 2026-12-08: "es gibt nichts, woran ich es erkennen
// könnte"): where a dictation's text was computed while a DanyWhere server
// was set. The step of a transcription says it (`VersionStep.server`:
// whether the server computed it, or why this computer did, and whether the
// recording reached the server); a step made without a server set says
// nothing, and History shows nothing new for it.
//
// Pure logic for the row's sign, the step's line (`stepLine`), the tooltip of
// the row's time and the page "Server" ("Last dictation").
import type { HistoryEntry, StepServer, VersionStep } from "@/bindings";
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

/** Hebrew and Arabic letters: text of a language written from right to
 * left. */
const RIGHT_TO_LEFT = /[֐-ࣿיִ-﷿ﹰ-﻿]/u;

/** `name` as a run with a direction of its own (first strong isolate, pop
 * directional isolate). In a sentence written from right to left, a Latin
 * name otherwise takes the digits after it into its run, and the step's
 * time is drawn before the name ("… on the server 10:31, name"). */
const isolated = (name: string): string => (name === "" ? name : `⁨${name}⁩`);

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
    server: RIGHT_TO_LEFT.test(made) ? isolated(name) : name,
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
