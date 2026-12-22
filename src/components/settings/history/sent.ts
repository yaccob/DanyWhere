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
// does that). One whose post-processing was asked for and left neither a
// step, nor a reason, nor a request of its own dictation can't tell: from
// before records were kept (0.9.0), up to 0.10.1 one whose post-processing
// failed only when it was transcribed again, or one the app made again
// after it ended while the request was out. The line says so instead of
// "nothing" (`unknownWhetherSent`), and so does History's later try that
// sent nothing: what was unknown stays unknown.
//
// Whether anything went out is one value (`SentSummary.wentOut`: yes,
// maybe, not known, no), which the line's sign and the cloud of a closed
// row both follow (`cloudTooltip`).
//
// The record keeps more than post-processings that failed
// (`FailedRequest.kind`): a recording a server got for a transcription
// whose text no version keeps (History transcribed it again and got none,
// the redo, or an app that ended before the entry was made, where it may
// have reached a server, or nobody knows), and the word lists' check,
// whose transcript went to the provider whatever came of it. A step whose
// server took the job and lost the connection before an answer
// (`StepServer.unsure`) may have reached it; so may the earlier
// dictations a request without an answer took as context
// (`maybe_sent_as_context_at`, `ContextSend.maybe`). A step History or
// the redo added (`VersionStep.added_later`) says nothing of the
// dictation's own post-processing.
import type {
  DictationRecord,
  FailedRequest,
  HistoryEntry,
  Reached,
  RequestKind,
  SentRequest,
  VersionStep,
} from "@/bindings";
import {
  providerInSentence,
  providerName,
  type Translate,
} from "@/lib/displayNames";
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
  | { kind: "textPieces"; count: number }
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
 * reworked the selected text, `selection_use`, nor for the dictation's own
 * step where nothing was dictated, an instruction alone with an empty
 * `transcription_text`; a step History added later sent the version it
 * worked on), its prompts (one by name
 * for a step from before they were recorded), the instruction spoken or
 * typed, the word lists' terms its recorded request carried as known terms
 * (user, 2026-12-08, "88"; a step without a recorded request says nothing
 * of them), the selected text, and the earlier dictations its recorded
 * request took as context. DanyWhere: the text pieces its dictation put in
 * with what was spoken go right after the dictation (`text_pieces`). */
export const sentItems = (
  step: VersionStep,
  entry: Pick<HistoryEntry, "spoken_instruction"> &
    Partial<Pick<HistoryEntry, "transcription_text">>,
): SentItem[] => {
  const items: SentItem[] = [];
  const nothingDictated =
    step.added_later !== true &&
    entry.transcription_text !== undefined &&
    entry.transcription_text.trim() === "";
  if (step.selection !== "rework" && !nothingDictated) {
    items.push({ kind: "dictation" });
  }
  const textPieces = step.text_pieces ?? 0;
  if (textPieces > 0) items.push({ kind: "textPieces", count: textPieces });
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
  /** The server took the job and the connection was lost before an
   * answer came (`StepServer.unsure`): it may have got it. */
  maybe: boolean;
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
  /** Their requests got no answer: the entry may have gone with them. */
  maybe: boolean;
  /** DanyWhere: the server took their job and the connection was lost
   * before an answer (`StepServer.unsure`), while the provider asked from
   * this computer then surely got it: the server may have got the entry,
   * as their own line says of the server. */
  serverMaybe: boolean;
}

/** DanyWhere: a recording a DanyWhere server got, for its text or for the
 * words it showed while the recording ran (`VersionStep.server.sent`). */
export interface RecordingSend {
  /** The version its transcription made, its index in the stack; null
   * for one the entry keeps apart from its versions
   * (`HistoryEntry.recording_servers`). */
  version: number | null;
  /** The server's name; null where it isn't known. */
  server: string | null;
  /** When, in seconds; null where it isn't known. */
  atSeconds: number | null;
}

/** DanyWhere: a post-processing's request that gave no text
 * (`FailedRequest`), as the line says it. */
export interface FailedSend {
  /** What it carried: a post-processing's request, the recording, or
   * the transcript for the word lists' check. */
  kind: RequestKind;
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
  (!send.local && send.provider !== null && send.reached !== "no") ||
  (!send.local && send.kind !== "recording" && send.reached !== "no");

/** DanyWhere: whether anything of the entry left this computer: surely
 * ("yes": a recording, a request that reached its server or provider, the
 * entry as context); perhaps ("maybe": a request without an answer, and
 * nothing surely); nobody can tell ("unknown": `unknownWhetherSent`, and
 * nothing that went or may have); or nothing did ("no"). */
export type WentOut = "yes" | "maybe" | "unknown" | "no";

export interface SentSummary {
  /** DanyWhere: every recording a DanyWhere server got, in version order.
   * A server counts as outside this computer wherever it runs: the app
   * can't tell, and it is the safer thing to say. */
  recordings: RecordingSend[];
  /** DanyWhere: the servers the entry keeps that may have got the
   * recording (`RecordingServer.unsure`). */
  recordingsMaybe: RecordingSend[];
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
  /** DanyWhere: the app ended before the entry was made, and nothing
   * says whether a server got its recording meanwhile. */
  recordingUnknown: boolean;
  /** DanyWhere: what the entry keeps of the servers that got its recording
   * can't be read by this version (a newer one wrote it): nobody here
   * knows (`HistoryEntry.recording_servers_unreadable`). */
  recordingServersUnreadable: boolean;
  /** By the way it went (provider and DanyWhere server), the group with
   * the oldest dictation first. */
  asContext: ContextSend[];
  /** When it last went out as context (seconds), for an entry none of
   * whose later dictations is loaded; null otherwise. */
  contextFallbackAt: number | null;
  /** DanyWhere: when it last may have gone out as context of a request
   * without an answer (seconds), where nothing went surely since and no
   * later dictation loaded says so; null otherwise. */
  contextMaybeAt: number | null;
  /** Anything of the entry left this computer, or may have:
   * `wentOut` is "yes" or "maybe". */
  leftComputer: boolean;
  /** DanyWhere: whether anything of it left this computer, the one value
   * the line and the cloud take their words from. */
  wentOut: WentOut;
  /** The providers outside this computer it surely went to, each once,
   * first use first. */
  destinations: string[];
  /** DanyWhere: the providers outside this computer a request without an
   * answer may have reached, and none it surely went to. */
  maybeDestinations: string[];
  /** DanyWhere: the servers of `servers` that may have got a request
   * without an answer, and nothing surely. */
  maybeServers: (string | null)[];
}

export type SentEntry = Pick<
  HistoryEntry,
  "id" | "versions" | "spoken_instruction" | "window_context"
> &
  Partial<
    Pick<
      HistoryEntry,
      | "dictation"
      | "transcription_text"
      | "post_process_requested"
      | "own_post_process_requested"
      | "recording_servers"
      | "recording_servers_unreadable"
    >
  >;

/** DanyWhere: `request` as the line says it. */
const failedSend = (request: FailedRequest): FailedSend => {
  const provider = filled(request.provider?.id);
  return {
    kind: request.kind ?? "post_process",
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
> &
  Partial<Pick<HistoryEntry, "dictation">>;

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
    maybe: role === "provider_instead" && step.server?.unsure === true,
    withKey: step.server?.with_key === true,
  };
};

/** DanyWhere: the way a later dictation `user` whose own post-processing
 * gave no text sent its request, the entry with it as context: from its
 * record, as far as it got out of this computer; null where it says
 * nothing, or that nothing went. */
const failedWayOf = (
  user: ContextUser,
): {
  provider: string | null;
  server: ContextServer | null;
  maybe: boolean;
  serverMaybe: boolean;
} | null => {
  const own = (user.dictation?.failed_requests ?? [])
    .filter(
      (request) =>
        (request.kind ?? "post_process") === "post_process" &&
        request.from_history !== true,
    )
    .map(failedSend)
    .filter(failedSendWentOut);
  const send = own[own.length - 1];
  if (send === undefined) return null;
  const server: ContextServer | null =
    send.server === null || send.server.reached === "no"
      ? null
      : {
          name: send.server.name,
          role:
            send.provider === null
              ? "own_model"
              : send.throughServer
                ? "forwarded"
                : "provider_instead",
        };
  const surely =
    send.server?.reached === "yes" || (!send.local && send.reached === "yes");
  return {
    provider: send.provider,
    server,
    maybe: !surely,
    serverMaybe:
      server?.role === "provider_instead" && send.server?.reached === "maybe",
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

/** DanyWhere: the AI steps `step` stands for: itself where it is one, and
 * the steps it keeps (`VersionStep.replaced`, a chain: each kept step keeps
 * what it kept in turn): the dictation's own step a redo took the place
 * of (on the redo's AI step, or on its new transcription where the redo
 * that transcribed again gave no text), a step History or the redo added
 * whose request left this computer and that a later redo replaced, a
 * post-processing that gave the version's text back and so added no
 * version, and the requests of a version deleted. Each took what it took
 * as context. */
const aiStepsOf = (step: VersionStep): VersionStep[] => {
  const kept: VersionStep[] = [];
  for (let next = step.replaced; next; next = next.replaced) kept.push(next);
  return [...kept, ...(step.by === "ai" ? [step] : [])];
};

const aiSteps = (entry: Pick<HistoryEntry, "versions">): VersionStep[] =>
  entry.versions.flatMap((version) => version.steps.flatMap(aiStepsOf));

/** DanyWhere: how far the request of AI step `step` took what went with
 * it: out of this computer surely (2), perhaps (1: a server that may
 * have got the job, the local model answering in its place), or not (0:
 * the local model alone). */
const reach = (step: VersionStep): number => {
  const provider = filled(step.provider);
  const server = serverOfRequest(step);
  const local = runsOnThisComputer(provider);
  if ((!local && provider !== null) || (server !== null && !server.maybe)) {
    return 2;
  }
  return server !== null ? 1 : 0;
};

/** The step of `user` that sent entry `id` as context: of those whose
 * recorded request names it, the one that took it furthest (the dictation's
 * own step on the local model and a redo's in its place on a provider both
 * name it: it left this computer), the first of those; else its earliest
 * AI step (its own post-processing; History may have added more since). */
const stepThatTook = (user: ContextUser, id: number): VersionStep | null => {
  const steps = aiSteps(user);
  let named: VersionStep | null = null;
  for (const step of steps) {
    if (!step.request?.context_entry_ids?.includes(id)) continue;
    if (named === null || reach(step) > reach(named)) named = step;
  }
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
      // DanyWhere: the dictation's own step a redo took the place of
      // (`VersionStep.replaced`), kept without its texts: whom its request
      // went to still holds.
      for (const made of aiStepsOf(step)) {
        const provider = filled(made.provider);
        requests.push({
          version: index,
          step: made,
          provider,
          model: filled(made.model),
          local: runsOnThisComputer(provider),
          server: serverOfRequest(made),
          items: sentItems(made, entry),
          request: made === step ? (step.request ?? null) : null,
          atSeconds: made.at === null ? null : Math.floor(made.at / 1000),
        });
      }
    }
  });

  // DanyWhere: the servers the entry keeps that got its recording, apart
  // from its versions (`recording_servers`): a version deleted, the same
  // text transcribed again or a stack started anew took the step that
  // said so. A server a step still names is said there, with its version;
  // one that may have got it only says so.
  const recordingServers = new Set(recordings.map((r) => r.server));
  const recordingsMaybe: RecordingSend[] = [];
  for (const kept of entry.recording_servers ?? []) {
    const server = filled(kept.name);
    if (recordingServers.has(server)) continue;
    recordingServers.add(server);
    const send: RecordingSend = {
      version: null,
      server,
      atSeconds:
        kept.at === null || kept.at === undefined
          ? null
          : Math.floor(kept.at / 1000),
    };
    (kept.unsure === true ? recordingsMaybe : recordings).push(send);
  }

  // DanyWhere: as context the entry went where the later dictation's own
  // request went, a DanyWhere server included (user, 2026-12-08, "79").
  const groups = new Map<string, ContextSend>();
  const users = [...contextUsers].sort((a, b) => a.timestamp - b.timestamp);
  for (const user of users) {
    const step = stepThatTook(user, entry.id);
    // DanyWhere: a later dictation whose post-processing gave no text sent
    // the entry the way its record says, surely or maybe.
    const failedWay = step === null ? failedWayOf(user) : null;
    const provider = failedWay ? failedWay.provider : filled(step?.provider);
    const reached = step ? serverOfRequest(step) : null;
    const server: ContextServer | null = failedWay
      ? failedWay.server
      : reached === null
        ? null
        : { name: reached.name, role: reached.role };
    const local = runsOnThisComputer(provider);
    const maybe = failedWay
      ? failedWay.maybe
      : reached?.maybe === true && (local || provider === null);
    // DanyWhere: what the later dictation's own line says of the server.
    const serverMaybe = failedWay
      ? failedWay.serverMaybe
      : reached?.maybe === true;
    const way = JSON.stringify([provider, server, maybe, serverMaybe]);
    const group = groups.get(way) ?? {
      provider,
      local,
      server,
      timestamps: [],
      maybe,
      serverMaybe,
    };
    group.timestamps.push(user.timestamp);
    groups.set(way, group);
  }
  const asContext = [...groups.values()];

  // DanyWhere: the requests that gave no text, where they got something
  // out or may have.
  const kept = (entry.dictation?.failed_requests ?? []).map(failedSend);
  const failed = kept.filter(failedSendWentOut);
  // Post-processing asked for by the dictation itself (not by History's
  // wand, a transcription again or the redo, `ownPostProcessAsked`), no
  // step of the dictation's own (History's later ones don't say what
  // became of it), and nothing kept of the dictation's own request (a
  // reason, or a request History didn't send): nobody can tell whether it
  // went out.
  const unknownWhetherSent =
    ownPostProcessAsked(entry) &&
    !requests.some((request) => request.step.added_later !== true) &&
    !ownRequestKept(entry.dictation ?? null);
  // A recording whose way nobody knows: one an app that ended left.
  const recordingUnknown = kept.some(
    (send) => send.kind === "recording" && send.server === null,
  );

  const recordingServersUnreadable =
    entry.recording_servers_unreadable === true;

  const sentAt = entry.window_context?.sent_as_context_at ?? null;
  const contextFallbackAt = asContext.length === 0 ? sentAt : null;
  const maybeAt = entry.window_context?.maybe_sent_as_context_at ?? null;
  const contextMaybeAt =
    asContext.length === 0 &&
    maybeAt !== null &&
    (sentAt === null || maybeAt > sentAt)
      ? maybeAt
      : null;

  const once = <T>(items: T[]): T[] =>
    items.filter((item, index) => items.indexOf(item) === index);
  const providerOf = (send: FailedSend, reached: Reached): string[] =>
    !send.local && send.reached === reached && send.provider !== null
      ? [send.provider]
      : [];
  const serverOf = (send: FailedSend, reached: Reached): (string | null)[] =>
    send.server !== null && send.server.reached === reached
      ? [send.server.name]
      : [];

  const sureContext = asContext.filter((g) => !g.maybe);
  const maybeContext = asContext.filter((g) => g.maybe);
  const destinations = once(
    [
      ...requests.map((r) => (r.local ? null : r.provider)),
      ...failed.flatMap((send) => providerOf(send, "yes")),
      ...sureContext.map((g) => (g.local ? null : g.provider)),
    ].filter((provider): provider is string => provider !== null),
  );
  const maybeDestinations = once([
    ...failed.flatMap((send) => providerOf(send, "maybe")),
    ...maybeContext.flatMap((g) =>
      g.local || g.provider === null ? [] : [g.provider],
    ),
  ]).filter((provider) => !destinations.includes(provider));

  const servers = once([
    ...recordings.map((recording) => recording.server),
    ...requests.flatMap((request) =>
      request.server === null || request.server.maybe
        ? []
        : [request.server.name],
    ),
    ...failed.flatMap((send) => serverOf(send, "yes")),
    ...sureContext.flatMap((group) =>
      group.server === null || group.serverMaybe ? [] : [group.server.name],
    ),
  ]);
  const maybeServers = once([
    ...recordingsMaybe.map((recording) => recording.server),
    ...requests.flatMap((request) =>
      request.server?.maybe === true ? [request.server.name] : [],
    ),
    ...failed.flatMap((send) => serverOf(send, "maybe")),
    ...asContext.flatMap((group) =>
      group.server !== null && (group.maybe || group.serverMaybe)
        ? [group.server.name]
        : [],
    ),
  ]).filter((server) => !servers.includes(server));

  const surely =
    recordings.length > 0 ||
    requests.some((r) => !r.local || (r.server !== null && !r.server.maybe)) ||
    failed.some(
      (send) =>
        send.server?.reached === "yes" ||
        (!send.local && send.reached === "yes"),
    ) ||
    sureContext.some(
      (g) => !g.local || (g.server !== null && !g.serverMaybe),
    ) ||
    contextFallbackAt !== null;
  const perhaps =
    recordingsMaybe.length > 0 ||
    failed.length > 0 ||
    requests.some((r) => r.server?.maybe === true) ||
    maybeContext.some((g) => !g.local || g.server !== null) ||
    asContext.some((g) => g.serverMaybe) ||
    contextMaybeAt !== null;
  const wentOut: WentOut = surely
    ? "yes"
    : perhaps
      ? "maybe"
      : unknownWhetherSent || recordingUnknown || recordingServersUnreadable
        ? "unknown"
        : "no";

  return {
    recordings,
    recordingsMaybe,
    servers: [...servers, ...maybeServers],
    requests,
    failed,
    unknownWhetherSent,
    recordingUnknown,
    recordingServersUnreadable,
    asContext,
    contextFallbackAt,
    contextMaybeAt,
    leftComputer: wentOut === "yes" || wentOut === "maybe",
    wentOut,
    destinations,
    maybeDestinations,
    maybeServers,
  };
};

/** DanyWhere: whether the dictation, or the file's transcription, itself
 * asked for post-processing: what the entry kept of it before History's
 * wand, a transcription again or the redo changed the mark
 * (`own_post_process_requested`), else the mark, all there is to go by for
 * an entry nothing changed since, or one changed before that was kept. */
const ownPostProcessAsked = (entry: SentEntry): boolean =>
  (entry.own_post_process_requested ?? entry.post_process_requested) === true;

/** DanyWhere: whether `record` keeps what became of its dictation's own
 * post-processing: a reason it failed, or a request of the dictation's
 * (History's own tries say nothing of it). */
const ownRequestKept = (record: DictationRecord | null): boolean =>
  record !== null &&
  ((record.post_process_failure ?? null) !== null ||
    (record.failed_requests ?? []).some(
      (request) =>
        request.from_history !== true &&
        (request.kind ?? "post_process") === "post_process",
    ));

/** DanyWhere: the tooltip of the cloud in a closed row: one line for each
 * server and for the providers, surely or perhaps, in `wentOut`'s words;
 * null where nothing went out ("no"). `label` names a provider by its id;
 * the line puts it in quotation marks. */
export const cloudTooltip = (
  summary: SentSummary,
  t: Translate,
  label: (id: string) => string,
  language: string,
): string | null => {
  const KEYS = "settings.history.sent";
  const serverLine = (server: string | null, maybe: boolean): string => {
    const key = maybe ? "mayHaveLeftToServer" : "leftToServer";
    return server === null
      ? t(`${KEYS}.${key}Unnamed`)
      : t(`${KEYS}.${key}`, { server });
  };
  const providersLine = (ids: string[], maybe: boolean): string[] =>
    ids.length === 0
      ? []
      : [
          t(`${KEYS}.${maybe ? "mayHaveLeftTo" : "leftTo"}`, {
            providers: phraseList(
              language,
              ids.map((id) => providerInSentence(label(id), t)),
            ),
          }),
        ];
  const surely = summary.servers.filter(
    (server) => !summary.maybeServers.includes(server),
  );
  const lines = [
    ...surely.map((server) => serverLine(server, false)),
    ...summary.maybeServers.map((server) => serverLine(server, true)),
    ...providersLine(summary.destinations, false),
    ...providersLine(summary.maybeDestinations, true),
  ];
  switch (summary.wentOut) {
    case "no":
      return null;
    case "unknown":
      return t(`${KEYS}.unknownWhetherLeft`);
    case "maybe":
      return lines.length > 0 ? lines.join("\n") : t(`${KEYS}.mayHaveLeft`);
    case "yes":
      return lines.length > 0 ? lines.join("\n") : t(`${KEYS}.left`);
  }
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
  summary.asContext.length > 0 ||
  summary.contextFallbackAt !== null ||
  summary.contextMaybeAt !== null;
