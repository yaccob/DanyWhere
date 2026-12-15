// DanyWhere (V1, V2, V7 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md; user, 2026-12-06): what
// of a History entry left this computer. Every AI step of any version is one
// request to its provider, with what went along (the dictation, its prompts,
// an instruction, the selected text, earlier dictations); a provider on
// this computer (DanyWhere's own model, Apple Intelligence) keeps it here.
// Later dictations that took the entry as context sent it too, each to its
// own provider. A step or a later dictation whose provider isn't known
// counts as gone out: it is the safer thing to say on a company Mac.
// A request that reached a DanyWhere server (user, 2026-12-08, "63: a") left
// this computer for it, whoever post-processed then: a model of the
// server's own, the profile's provider the server asked, or the profile's
// provider asked from this computer where the server didn't get it done.
// The same holds for an entry a later dictation took as context: it went
// where that dictation's request went (user, 2026-12-08, "79"). And a
// request the server handed on carried the profile's API key to the server,
// as did one the server was to hand on and didn't get done, which a step
// says since the user's "102: a" (`keyWentToServer`).
//
// A post-processing that gave no text has no step: its request is kept in
// the entry's record (`DictationRecord.failed_requests`, the backend's
// `failed_request`), with whom it was for and whether it reached them,
// surely ("yes"), maybe (no answer came) or not ("no"). The line names
// every one that went out or may have, so that it never says "nothing"
// where a provider or a server got the dictation. An entry from before
// that was kept reads as what its failure's reason tells (the storage
// does that); one from before records were kept at all (0.9.0) whose
// post-processing gave nothing can't tell, and the line says so instead
// of "nothing" (`unknownWhetherSent`).
import type {
  FailedRequest,
  HistoryEntry,
  Reached,
  SentRequest,
  VersionStep,
} from "@/bindings";
import { providerName, type Translate } from "@/lib/displayNames";
import { APPLE_INTELLIGENCE_PROVIDER_ID } from "@/lib/providerLocation";
import { serverName, serverRole, type ServerRole } from "./computePlace";
import { instructionOf } from "./madeWith";
import { knownTermsCount } from "./requestSections";

/** DanyWhere's own model on this computer, as the settings name it. */
export const LOCAL_PROVIDER_ID = "local";

/** Whether provider `provider` runs on this computer, so nothing sent to it
 * left it: DanyWhere's own model and Apple Intelligence. Any other may be a
 * server elsewhere, and so may a provider not recorded. */
export const runsOnThisComputer = (
  provider: string | null | undefined,
): boolean =>
  provider === LOCAL_PROVIDER_ID || provider === APPLE_INTELLIGENCE_PROVIDER_ID;

/** One kind of thing a request carried, in the order the line names them. */
export type SentItem =
  | { kind: "dictation" }
  | { kind: "prompts"; count: number }
  | { kind: "spokenInstruction" }
  | { kind: "typedInstruction" }
  | { kind: "knownTerms"; count: number }
  | { kind: "selection" }
  | { kind: "earlierDictations"; count: number };

/** Whether the step was recorded with what it ran with (since 2026-11-29):
 * its profile, provider or request, or a DanyWhere server's part in it
 * (a step a model of the server's own ran names no provider). A recorded
 * step without prompts ran with an instruction alone. */
const recorded = (step: VersionStep): boolean =>
  (step.profile ?? null) !== null ||
  (step.provider ?? null) !== null ||
  (step.request ?? null) !== null ||
  (step.server ?? null) !== null;

/** What AI step `step` sent: the dictation (not when an instruction alone
 * reworked the selected text, `selection_use`), its prompts (one by name
 * for a step from before they were recorded), the instruction spoken or
 * typed, the word lists' terms its recorded request carried as known terms
 * (user, 2026-12-08, "88"; a step without a recorded request says nothing
 * of them), the selected text, and the earlier dictations its recorded
 * request took as context. */
export const sentItems = (
  step: VersionStep,
  entry: Pick<HistoryEntry, "spoken_instruction">,
): SentItem[] => {
  const items: SentItem[] = [];
  if (step.selection !== "rework") items.push({ kind: "dictation" });
  const prompts = step.prompts?.length ?? 0;
  if (prompts > 0) items.push({ kind: "prompts", count: prompts });
  else if (!recorded(step) && step.prompt_name?.trim()) {
    items.push({ kind: "prompts", count: 1 });
  }
  const instruction = instructionOf(step, entry);
  if (instruction) {
    items.push({
      kind: instruction.spoken ? "spokenInstruction" : "typedInstruction",
    });
  }
  const terms = step.request ? knownTermsCount(step.request) : 0;
  if (terms > 0) items.push({ kind: "knownTerms", count: terms });
  if (step.selection) items.push({ kind: "selection" });
  const earlier = step.request?.context_entry_ids?.length ?? 0;
  if (earlier > 0) items.push({ kind: "earlierDictations", count: earlier });
  return items;
};

/** DanyWhere: the DanyWhere server an AI step's request reached. */
export interface RequestServer {
  /** The server's name; null where it isn't known. */
  name: string | null;
  /** What the server did with the request: a model of its own
   * post-processed, and no provider got anything ("own_model"); it asked
   * the request's provider ("forwarded"); or it didn't get it done, and
   * this computer asked the request's provider then ("provider_instead"). */
  role: ServerRole;
  /** Whether the step says that the job the server got carried the
   * profile's API key (`StepServer.with_key`, kept since the user's
   * "102: a" of 2026-12-08): a job to hand on to the profile's provider.
   * False for a step from before that was kept, whatever job the server
   * got; where the key went all the same says `keyWentToServer`. */
  withKey: boolean;
}

/** DanyWhere: a DanyWhere server on the way an entry went as context of
 * later dictations: who it is, and what it did with their requests. What
 * their steps say of a key is theirs to show, not this entry's. */
export type ContextServer = Pick<RequestServer, "name" | "role">;

/** One request an AI step of the entry sent. */
export interface SentRequestOfStep {
  /** The version it made, its index in the stack. */
  version: number;
  step: VersionStep;
  /** null for a step from before providers were recorded, and for one a
   * model of a DanyWhere server's own ran (`server`). */
  provider: string | null;
  model: string | null;
  /** The provider runs on this computer. */
  local: boolean;
  /** DanyWhere: the DanyWhere server the request reached; null where none
   * was to run it, or the one that was to never got it. */
  server: RequestServer | null;
  items: SentItem[];
  /** As it went out, word for word; null for a step from before that was
   * recorded (2026-12-06). */
  request: SentRequest | null;
  /** When, in seconds; null where it isn't known. */
  atSeconds: number | null;
}

/** The later dictations that took the entry as context and sent it the same
 * way: to the same provider, and by way of the same DanyWhere server or of
 * none. */
export interface ContextSend {
  /** null: not known (no AI step, or one from before providers were
   * recorded). */
  provider: string | null;
  local: boolean;
  /** DanyWhere: the DanyWhere server their requests reached, and the entry
   * with them; null where none was to run them, or never got them. */
  server: ContextServer | null;
  /** When the later dictations were made, in seconds, oldest first. */
  timestamps: number[];
}

/** DanyWhere: a recording a DanyWhere server got, for its text or for the
 * words it showed while the recording ran (`VersionStep.server.sent`). */
export interface RecordingSend {
  /** The version its transcription made, its index in the stack. */
  version: number;
  /** The server's name; null where it isn't known. */
  server: string | null;
  /** When, in seconds; null where it isn't known. */
  atSeconds: number | null;
}

/** DanyWhere: a post-processing's request that gave no text
 * (`FailedRequest`), as the line says it. */
export interface FailedSend {
  /** The provider it was for: asked from this computer, or by the server
   * it was handed to (`throughServer`); null where none was (a model of
   * the server's own) or its id isn't known. */
  provider: string | null;
  model: string | null;
  /** The provider runs on this computer: nothing sent to it left. */
  local: boolean;
  /** How far it got to the provider; "no" without one. */
  reached: Reached;
  throughServer: boolean;
  /** The server that was to run it; null where none was. */
  server: { name: string | null; reached: Reached; withKey: boolean } | null;
  /** History post-processed the entry again; else its dictation did. */
  fromHistory: boolean;
  atSeconds: number;
}

/** Whether `send` got anything of the entry out of this computer, or may
 * have: to a server, or to a provider elsewhere. */
export const failedSendWentOut = (send: FailedSend): boolean =>
  (send.server !== null && send.server.reached !== "no") ||
  (!send.local && send.reached !== "no");

export interface SentSummary {
  /** DanyWhere: every recording a DanyWhere server got, in version order.
   * A server counts as outside this computer wherever it runs: the app
   * can't tell, and it is the safer thing to say. */
  recordings: RecordingSend[];
  /** The DanyWhere servers the recordings and the requests went to, and the
   * entry as context of later dictations, each once, the recordings' first,
   * then the requests', then first use first; null for one whose name isn't
   * known. */
  servers: (string | null)[];
  /** Every AI step of every version, in version order. */
  requests: SentRequestOfStep[];
  /** DanyWhere: the requests of post-processings that gave no text and
   * got something out, or may have (`failedSendWentOut`), oldest first. */
  failed: FailedSend[];
  /** DanyWhere: the entry is from before records were kept (0.9.0): its
   * post-processing was asked for and gave nothing, and whether its
   * request went out isn't known. */
  unknownWhetherSent: boolean;
  /** By the way it went (provider and DanyWhere server), the group with
   * the oldest dictation first. */
  asContext: ContextSend[];
  /** When it last went out as context (seconds), for an entry none of
   * whose later dictations is loaded; null otherwise. */
  contextFallbackAt: number | null;
  /** Anything of the entry left this computer. */
  leftComputer: boolean;
  /** The providers outside this computer it went to, each once, first
   * use first. */
  destinations: string[];
}

export type SentEntry = Pick<
  HistoryEntry,
  "id" | "versions" | "spoken_instruction" | "window_context"
> &
  Partial<Pick<HistoryEntry, "dictation" | "post_process_requested">>;

/** DanyWhere: `request` as the line says it. */
const failedSend = (request: FailedRequest): FailedSend => {
  const provider = filled(request.provider?.id);
  return {
    provider,
    model: filled(request.provider?.model),
    local: runsOnThisComputer(provider),
    reached: request.provider?.reached ?? "no",
    throughServer: request.provider?.through_server === true,
    server: request.server
      ? {
          name: filled(request.server.name),
          reached: request.server.reached,
          withKey: request.server.with_key === true,
        }
      : null,
    fromHistory: request.from_history === true,
    atSeconds: request.at,
  };
};

/** A later entry that may have taken this one as context. */
export type ContextUser = Pick<
  HistoryEntry,
  "id" | "timestamp" | "versions" | "window_context"
>;

const filled = (text: string | null | undefined): string | null =>
  text?.trim() ? text : null;

/** The DanyWhere server the request of AI step `step` reached: the one that
 * ran it or handed it on, or the one that got it and didn't get it done
 * (`VersionStep.server.sent`); null for a step no server was to run, and
 * for one whose server never got the request. */
const serverOfRequest = (step: VersionStep): RequestServer | null => {
  const role = serverRole(step);
  if (role === null) return null;
  if (role === "provider_instead" && step.server?.sent !== true) return null;
  return {
    name: serverName(step.server),
    role,
    withKey: step.server?.with_key === true,
  };
};

/** DanyWhere (user, 2026-12-08, "84: a" and "102: a"): whether the
 * profile's API key for the request's provider went to the DanyWhere server
 * `server` with the request. It did where the server handed the request
 * on: that job carries the key (`JobModel::Forwarded`), whether the step
 * says so or is from before that was kept. And it did where the server got
 * a job to hand on and didn't get it done ("provider_instead"), which the
 * step says (`RequestServer.withKey`). A step of that kind from before the
 * key was kept doesn't say what kind of job the server got, one for a model
 * of its own or one to hand on with the key: false there, though a key may
 * have gone, and the line "Sent" says nothing of one. A model of the
 * server's own is asked without a key and its step names no provider a key
 * could be for: never there. */
export const keyWentToServer = (server: RequestServer | null): boolean =>
  server !== null &&
  server.role !== "own_model" &&
  (server.withKey || server.role === "forwarded");

const aiSteps = (entry: Pick<HistoryEntry, "versions">): VersionStep[] =>
  entry.versions.flatMap((version) =>
    version.steps.filter((step) => step.by === "ai"),
  );

/** The step of `user` that sent entry `id` as context: the one whose
 * recorded request names it, else its earliest AI step (its own
 * post-processing; History may have added more since). */
const stepThatTook = (user: ContextUser, id: number): VersionStep | null => {
  const steps = aiSteps(user);
  const named = steps.find((step) =>
    step.request?.context_entry_ids?.includes(id),
  );
  if (named) return named;
  let earliest: VersionStep | null = null;
  for (const step of steps) {
    if (
      earliest === null ||
      (step.at !== null && (earliest.at === null || step.at < earliest.at))
    ) {
      earliest = step;
    }
  }
  return earliest;
};

/** The ids an entry took as context: from its context and from its
 * recorded requests. */
const tookAsContext = (user: ContextUser): Set<number> => {
  const ids = new Set(user.window_context?.context_entry_ids ?? []);
  for (const step of aiSteps(user)) {
    for (const id of step.request?.context_entry_ids ?? []) ids.add(id);
  }
  ids.delete(user.id);
  return ids;
};

/** What of `entry` left this computer, and where to: its own requests, and
 * as context of `contextUsers`, the later entries loaded that took it. */
export const sentSummary = (
  entry: SentEntry,
  contextUsers: readonly ContextUser[],
): SentSummary => {
  const requests: SentRequestOfStep[] = [];
  const recordings: RecordingSend[] = [];
  entry.versions.forEach((version, index) => {
    for (const step of version.steps) {
      // DanyWhere: a transcription whose recording a DanyWhere server got.
      if (step.by === "transcription" && step.server?.sent === true) {
        recordings.push({
          version: index,
          server: serverName(step.server),
          atSeconds: step.at === null ? null : Math.floor(step.at / 1000),
        });
      }
      if (step.by !== "ai") continue;
      const provider = filled(step.provider);
      requests.push({
        version: index,
        step,
        provider,
        model: filled(step.model),
        local: runsOnThisComputer(provider),
        server: serverOfRequest(step),
        items: sentItems(step, entry),
        request: step.request ?? null,
        atSeconds: step.at === null ? null : Math.floor(step.at / 1000),
      });
    }
  });

  // DanyWhere: as context the entry went where the later dictation's own
  // request went, a DanyWhere server included (user, 2026-12-08, "79").
  const groups = new Map<string, ContextSend>();
  const users = [...contextUsers].sort((a, b) => a.timestamp - b.timestamp);
  for (const user of users) {
    const step = stepThatTook(user, entry.id);
    const provider = filled(step?.provider);
    const reached = step ? serverOfRequest(step) : null;
    const server: ContextServer | null =
      reached === null ? null : { name: reached.name, role: reached.role };
    const way = JSON.stringify([provider, server]);
    const group = groups.get(way) ?? {
      provider,
      local: runsOnThisComputer(provider),
      server,
      timestamps: [],
    };
    group.timestamps.push(user.timestamp);
    groups.set(way, group);
  }
  const asContext = [...groups.values()];

  // DanyWhere: the requests that gave no text, where they got something
  // out or may have.
  const failed = (entry.dictation?.failed_requests ?? [])
    .map(failedSend)
    .filter(failedSendWentOut);
  // An entry without a record (0.9.0) whose post-processing gave nothing:
  // nobody can tell whether its request went out.
  const unknownWhetherSent =
    entry.post_process_requested === true &&
    (entry.dictation ?? null) === null &&
    requests.length === 0;

  const sentAt = entry.window_context?.sent_as_context_at ?? null;
  const contextFallbackAt = asContext.length === 0 ? sentAt : null;

  const destinations: string[] = [];
  for (const provider of [
    ...requests.map((r) => (r.local ? null : r.provider)),
    ...failed.map((f) => (f.local || f.reached === "no" ? null : f.provider)),
    ...asContext.map((g) => (g.local ? null : g.provider)),
  ]) {
    if (provider !== null && !destinations.includes(provider)) {
      destinations.push(provider);
    }
  }

  const servers: (string | null)[] = [];
  for (const server of [
    ...recordings.map((recording) => recording.server),
    ...requests.flatMap((request) =>
      request.server === null ? [] : [request.server.name],
    ),
    ...failed.flatMap((send) =>
      send.server === null || send.server.reached === "no"
        ? []
        : [send.server.name],
    ),
    ...asContext.flatMap((group) =>
      group.server === null ? [] : [group.server.name],
    ),
  ]) {
    if (!servers.includes(server)) servers.push(server);
  }

  return {
    recordings,
    servers,
    requests,
    failed,
    unknownWhetherSent,
    asContext,
    contextFallbackAt,
    leftComputer:
      recordings.length > 0 ||
      requests.some((r) => !r.local || r.server !== null) ||
      failed.length > 0 ||
      asContext.some((g) => !g.local || g.server !== null) ||
      contextFallbackAt !== null,
    destinations,
  };
};

/** For every entry id, the entries of `entries` that took it as context,
 * each once (an entry may be loaded in more than one list). */
export const contextUsersOf = <E extends ContextUser>(
  entries: readonly E[],
): Map<number, E[]> => {
  const users = new Map<number, E[]>();
  const seen = new Set<number>();
  for (const user of entries) {
    if (seen.has(user.id)) continue;
    seen.add(user.id);
    for (const id of tookAsContext(user)) {
      const list = users.get(id) ?? [];
      list.push(user);
      users.set(id, list);
    }
  }
  return users;
};

/** What the post-processing line says for the version shown: post-processing
 * made it ("made"); another version is post-processed ("notThisVersion");
 * post-processing was asked for and no version came of it ("noResult");
 * or none was asked for ("none"). */
export type PostProcessState = "made" | "none" | "notThisVersion" | "noResult";

export const postProcessState = (
  entry: Pick<HistoryEntry, "versions" | "post_process_requested">,
  shown: number,
): PostProcessState => {
  const hasAi = (index: number) =>
    entry.versions[index]?.steps.some((step) => step.by === "ai") ?? false;
  if (hasAi(shown)) return "made";
  if (entry.versions.some((_, index) => hasAi(index))) return "notThisVersion";
  return entry.post_process_requested ? "noResult" : "none";
};

/** What provider `id` is called: by the settings' name for it (translated
 * for the custom provider and the model on this computer), else by its id,
 * as a provider since removed. */
export const providerLabel = (
  providers: readonly { id: string; label: string }[],
  id: string,
  t: Translate,
): string => {
  const known = providers.find((provider) => provider.id === id);
  return known ? providerName(known, t) : id;
};

/** Items as one phrase in `language`: "a, b, and c", „a, b und c“. */
export const phraseList = (language: string, items: string[]): string => {
  try {
    return new Intl.ListFormat(language, {
      type: "conjunction",
      style: "long",
    }).format(items);
  } catch {
    return items.join(", ");
  }
};

/** Whether the entry went out as context of later dictations, to any
 * provider, this computer's too: later dictations loaded took it, or it is
 * known when it last went. Deleting it then leaves its text in their stored
 * requests (user, 2026-12-06, option a), which its delete button says. */
export const wentOutAsContext = (summary: SentSummary): boolean =>
  summary.asContext.length > 0 || summary.contextFallbackAt !== null;
