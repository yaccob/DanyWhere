// DanyWhere (V2 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md; user, 2026-12-06): the
// line "Sent" under every open History entry. It says what of the entry left
// this computer (`sentSummary`): the recording a DanyWhere server got (user,
// 2026-12-08); each AI step's request, to which provider
// and model, with what went along; the later dictations that took the entry
// as context, when and to whom; or nothing. A provider on this computer
// keeps it here, and the line says so. A request that reached a DanyWhere
// server (user, 2026-12-08, "63: a") stands as sent to it: to the server
// alone where a model of its own post-processed, to the server and through
// it to the provider it asked, or to the server and then, in a row of its
// own, to the provider this computer asked. "Show what was sent" shows each
// request exactly as it went out, the fixed frame and every tag included
// (user: "genau das, was gesendet wurde"); a request from before that was
// recorded shows what is known, as the line "Post-processed with …" did
// before.
//
// Three things more since the user's "79" (2026-12-08). Under what went to
// a server that got a job to hand on, a row says that the profile's API key
// went to the server with it: where the server handed the job on (his
// "84: a"), and where it didn't get it done, which a step says since his
// "102: a"; an entry from before stays without the row there. An entry
// that went out as context of a later dictation names the DanyWhere server
// that dictation's request reached, as the rows of the requests do. And
// where the server got a request and didn't get it done, a note over the
// request shown says that the server got the same contents first and that
// only this request was kept (his "85: a").
//
// Since his "88" (2026-12-08) the line names the known terms a request
// carried, and a request shown is listed in its parts, which fold, with a
// switch for the one field per message it showed before
// (`SentRequestView`).
//
// A post-processing that gave no text names whom its request was for, from
// the entry's record (`SentSummary.failed`): sent there, or, where no
// answer came, that it may have reached them, with the server it went
// through and the key a job to hand on carried. An entry from before
// records were kept whose post-processing gave nothing says that nobody
// can tell (`SentSummary.unknownWhetherSent`), never "nothing".
//
// Since his "C 15: a" (2026-12-08) the button under the line is named by
// what it shows: "Show the text" where it has only the text as it left
// DanyWhere to show and none of that text was sent, "Show what was sent"
// as before everywhere else (`showsOnlyUnsentText`).
//
// A row whose request got no answer says that it isn't certain
// (`notCertain`): a job a server took before the connection was lost, the
// entry as context of such a request. The record's other requests have
// rows of their own: a recording a server got for a text no version keeps,
// and the word lists' check. A recording an app that ended left, without
// a word on a server, says that nobody knows (`recordingUnknown`).
import React, { useId, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  ChevronDown,
  ChevronRight,
  CloudUpload,
  Laptop,
  TextCursorInput,
} from "lucide-react";
import type { HistoryEntry } from "@/bindings";
import { ownRunIn } from "@/lib/bidi";
import { providerInSentence } from "@/lib/displayNames";
import { localModelName } from "@/lib/postProcessSetup/localModels";
import { useLocalModelList } from "@/stores/localModelStore";
import { instructionOf, type MadeWithEntry } from "./madeWith";
import {
  keyWentToServer,
  LOCAL_PROVIDER_ID,
  phraseList,
  providerLabel as labelOf,
  sentSummary,
  type ContextSend,
  type ContextUser,
  type FailedSend,
  type RecordingSend,
  type SentItem,
  type SentRequestOfStep,
} from "./sent";
import { timeOnEntryDay } from "./stepLine";
import { deliveryLine } from "./dictationRecord";
import { SentRequestView } from "./SentRequestView";
import { FailedStepSection } from "./FailedStepView";
import { useOsType } from "@/hooks/useOsType";

const KEYS = "settings.history.sent";
const MADE = "settings.history.madeWith";

export type SentLineEntry = MadeWithEntry &
  Pick<HistoryEntry, "id" | "timestamp" | "window_context" | "dictation"> &
  Partial<
    Pick<
      HistoryEntry,
      | "post_process_requested"
      | "own_post_process_requested"
      | "recording_servers"
      | "recording_servers_unreadable"
    >
  >;

export interface SentLineProps {
  entry: SentLineEntry;
  /** The later entries loaded that took this one as context
   * (`contextUsersOf`). */
  contextUsers: readonly ContextUser[];
  /** The providers of the settings, for their names. */
  providers: { id: string; label: string }[];
}

/** A text as it was kept, its line breaks kept. */
const KeptText: React.FC<{ label: string; text: string }> = ({
  label,
  text,
}) => (
  <div className="flex flex-col gap-0.5">
    <span className="font-medium text-ink-2">{label}</span>
    <p className="whitespace-pre-wrap break-words rounded-md bg-wash px-2 py-1 text-ink-2">
      {text}
    </p>
  </div>
);

export const SentLine: React.FC<SentLineProps> = ({
  entry,
  contextUsers,
  providers,
}) => {
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  const [open, setOpen] = useState(false);
  const detailsId = useId();
  const osType = useOsType();
  // DanyWhere (V6, question 2 (a)): where the text went, word for word.
  const delivered = entry.dictation?.delivered ?? null;
  const summary = useMemo(
    () => sentSummary(entry, contextUsers),
    [entry, contextUsers],
  );
  // DanyWhere: a model of the app's catalog goes by its name, as its menu
  // shows it: the one on this computer, and a model of a DanyWhere server's
  // own, which the server names by an id (the rule of the settings' row
  // "Post-Processing on the Server": the app has a name for those it could
  // run itself; any other goes by the server's id).
  const namedByCatalog = (request: SentRequestOfStep): boolean =>
    request.provider === LOCAL_PROVIDER_ID ||
    request.server?.role === "own_model";
  const failedByCatalog = (() => {
    const step = entry.dictation?.failed_step?.step;
    return (
      step?.model != null &&
      (step.provider === LOCAL_PROVIDER_ID ||
        (step.provider == null && step.server != null))
    );
  })();
  const localModels = useLocalModelList(
    summary.requests.some(
      (request) => namedByCatalog(request) && request.model !== null,
    ) || failedByCatalog,
  );

  const providerLabel = (id: string): string => labelOf(providers, id, t);
  /** A provider's name as this line's sentences say it: in the language's
   * quotation marks (user, 2026-12-22, "613: a"); the headings of "Show what
   * was sent" name it alone, as `providerLabel`. */
  const providerInLine = (id: string): string =>
    providerInSentence(providerLabel(id), t);
  /** `name` as it goes into a sentence of this line that lists no items: a
   * run of its own where the language is written from right to left
   * (`ownRunIn`, told by a text of the language). */
  const ownRun = (name: string): string => ownRunIn(t(`${KEYS}.label`), name);
  const modelLabel = (request: SentRequestOfStep): string | null =>
    request.model === null
      ? null
      : namedByCatalog(request)
        ? localModelName(localModels, request.model)
        : request.model;

  const itemText = (item: SentItem): string => {
    switch (item.kind) {
      case "dictation":
        return t(`${KEYS}.item.dictation`);
      case "textPieces":
        return t(`${KEYS}.item.textPieces`, { count: item.count });
      case "prompts":
        return t(`${KEYS}.item.prompts`, { count: item.count });
      case "spokenInstruction":
        return t(`${KEYS}.item.spokenInstruction`);
      case "typedInstruction":
        return t(`${KEYS}.item.typedInstruction`);
      case "knownTerms":
        return t(`${KEYS}.item.knownTerms`, { count: item.count });
      case "selection":
        return t(`${KEYS}.item.selection`);
      case "earlierDictations":
        return t(`${KEYS}.item.earlierDictations`, { count: item.count });
    }
  };

  /** A provider outside this computer with its model, as a row names it. */
  const providerWithModel = (id: string, model: string | null): string => {
    const provider = providerInLine(id);
    return model ? t(`${KEYS}.providerModel`, { provider, model }) : provider;
  };

  /** What went to the DanyWhere server `name`, as a row says it. `label`
   * is what the row calls the server: its name, with a model of its own
   * where one post-processed. In a sentence written from right to left it
   * is a run of its own, as the server's name in a step's sentence. */
  const toServer = (
    name: string | null,
    label: string | null,
    items: string,
  ): string =>
    name === null || label === null
      ? t(`${KEYS}.toServerUnnamed`, { items })
      : t(`${KEYS}.toServer`, { server: ownRunIn(items, label), items });

  /** The request as it went to its provider from this computer. */
  const toProvider = (
    request: SentRequestOfStep,
    items: string,
    model: string | null,
  ): string => {
    if (request.local && request.provider === LOCAL_PROVIDER_ID && model) {
      return t(`${KEYS}.toLocalModel`, { model, items });
    }
    if (request.local && request.provider !== null) {
      return t(`${KEYS}.toLocalProvider`, {
        provider: providerInLine(request.provider),
        items,
      });
    }
    if (request.provider === null) return t(`${KEYS}.toUnknown`, { items });
    return t(`${KEYS}.to`, {
      provider: providerWithModel(request.provider, model),
      items,
    });
  };

  // DanyWhere: one row per place the request went to from this computer.
  // A request a DanyWhere server got names the server first: alone where a
  // model of its own post-processed (no provider got anything), with the
  // provider it handed the request on to, or before the row of the provider
  // this computer asked when the server didn't get it done.
  const requestLines = (request: SentRequestOfStep): string[] => {
    const items = phraseList(language, request.items.map(itemText));
    const model = modelLabel(request);
    const server = request.server;
    // DanyWhere (user, 2026-12-08, "84: a" and "102: a"): the profile's API
    // key for the provider went to the server with a job to hand on,
    // whether the server handed it on or didn't get it done
    // (`keyWentToServer`). A row of its own says so, directly under the row
    // of what went to the server: the key went to the server, not to the
    // provider this computer asked then.
    const keyRow =
      keyWentToServer(server) && request.provider !== null
        ? [
            t(`${KEYS}.${server?.maybe ? "keyMaybeToServer" : "keyToServer"}`, {
              provider: ownRunIn(items, providerInLine(request.provider)),
            }),
          ]
        : [];
    // The server took the job and no answer came before the connection was
    // lost: it may have got it.
    const serverRow = (line: string): string =>
      server?.maybe ? t(`${KEYS}.notCertain`, { sent: line }) : line;
    let lines: string[];
    if (server?.role === "own_model") {
      const label =
        server.name !== null && model
          ? t(`${KEYS}.providerModel`, { provider: server.name, model })
          : server.name;
      lines = [toServer(server.name, label, items)];
    } else if (server?.role === "forwarded" && request.provider !== null) {
      const provider = ownRunIn(
        items,
        providerWithModel(request.provider, model),
      );
      lines = [
        server.name === null
          ? t(`${KEYS}.viaServerUnnamed`, { provider, items })
          : t(`${KEYS}.viaServer`, {
              server: ownRunIn(items, server.name),
              provider,
              items,
            }),
        ...keyRow,
      ];
    } else {
      lines = [
        ...(server
          ? [serverRow(toServer(server.name, server.name, items)), ...keyRow]
          : []),
        toProvider(request, items, model),
      ];
    }
    return summary.requests.length > 1
      ? lines.map((line) =>
          t(`${KEYS}.forVersion`, { number: request.version + 1, sent: line }),
        )
      : lines;
  };

  // DanyWhere (user, 2026-12-08, "79"): as context of later dictations the
  // entry went where their requests went, so its rows name a DanyWhere
  // server as the rows of the requests do: the server alone where a model
  // of its own post-processed, the server and through it the provider, or
  // the server and then, in a row of its own, the provider this computer
  // asked.
  const contextLines = (group: ContextSend): string[] => {
    const times = phraseList(
      language,
      group.timestamps.map(timeOnEntryDay(entry, language)),
    );
    const server = group.server;
    const asContextToServer = (name: string | null): string =>
      name === null
        ? t(`${KEYS}.asContextToServerUnnamed`, { times })
        : t(`${KEYS}.asContextToServer`, { times, server: ownRun(name) });
    const asContextToProvider = (): string => {
      if (group.provider === null) {
        return t(`${KEYS}.asContextUnknown`, { times });
      }
      const provider = providerInLine(group.provider);
      return group.local
        ? t(`${KEYS}.asContextLocal`, { times, provider })
        : t(`${KEYS}.asContext`, { times, provider });
    };
    const lines = (): string[] => {
      if (server?.role === "own_model") {
        return [asContextToServer(server.name)];
      }
      if (server?.role === "forwarded" && group.provider !== null) {
        const provider = ownRun(providerInLine(group.provider));
        return [
          server.name === null
            ? t(`${KEYS}.asContextViaServerUnnamed`, { times, provider })
            : t(`${KEYS}.asContextViaServer`, {
                times,
                server: ownRun(server.name),
                provider,
              }),
        ];
      }
      // DanyWhere: the server may have got the job, as the later
      // dictation's own row says (`ContextSend.serverMaybe`).
      const serverLine = (name: string | null): string =>
        group.serverMaybe && !group.maybe
          ? t(`${KEYS}.notCertain`, { sent: asContextToServer(name) })
          : asContextToServer(name);
      return [
        ...(server ? [serverLine(server.name)] : []),
        asContextToProvider(),
      ];
    };
    // Their requests got no answer: the entry may have gone with them.
    return group.maybe
      ? lines().map((line) => t(`${KEYS}.notCertain`, { sent: line }))
      : lines();
  };

  // DanyWhere: a post-processing that gave no text: a row for the server
  // it went to and one for the provider, each saying whether it got there
  // or may have; a row for the key a job to hand on carried; History's own
  // named as such. Nothing that stayed on this computer (a provider here,
  // a try without a connection) has a row.
  const failedLines = (send: FailedSend): string[] => {
    const lines: string[] = [];
    const wordCheck = send.kind === "word_check";
    // The word lists' check carried the transcript alone; a recording, the
    // recording; a post-processing, the dictation and what went with it.
    const items = phraseList(language, [
      t(
        `${KEYS}.item.${wordCheck ? "dictation" : send.kind === "recording" ? "recording" : "dictationAndMore"}`,
      ),
    ]);
    const server = send.server;
    if (server !== null && server.reached !== "no" && wordCheck) {
      // The check is kept whatever came of it: the server got the
      // transcript, by the words a post-processing over a server uses
      // for its server.
      const line =
        server.name === null
          ? t(`${KEYS}.wordCheckToServerUnnamed`, { items })
          : t(`${KEYS}.wordCheckToServer`, {
              server: ownRunIn(items, server.name),
              items,
            });
      lines.push(
        server.reached === "maybe"
          ? t(`${KEYS}.notCertain`, { sent: line })
          : line,
      );
    } else if (server !== null && server.reached !== "no") {
      const maybe = server.reached === "maybe";
      lines.push(
        server.name === null
          ? t(
              `${KEYS}.${maybe ? "failedMaybeToServerUnnamed" : "failedToServerUnnamed"}`,
              { items },
            )
          : t(`${KEYS}.${maybe ? "failedMaybeToServer" : "failedToServer"}`, {
              server: ownRunIn(items, server.name),
              items,
            }),
      );
    }
    const provider =
      send.provider === null
        ? null
        : ownRun(providerWithModel(send.provider, send.model));
    if (send.throughServer && provider !== null && send.reached !== "no") {
      lines.push(
        t(
          `${KEYS}.${send.reached === "maybe" ? "failedMaybePassedOn" : "failedPassedOn"}`,
          { provider },
        ),
      );
    }
    if (
      server !== null &&
      server.withKey &&
      server.reached !== "no" &&
      send.provider !== null
    ) {
      const name = ownRun(providerInLine(send.provider));
      lines.push(
        server.reached === "maybe"
          ? t(`${KEYS}.keyMaybeToServer`, { provider: name })
          : t(`${KEYS}.keyToServer`, { provider: name }),
      );
    }
    if (
      wordCheck &&
      !send.throughServer &&
      !send.local &&
      send.reached !== "no"
    ) {
      // The word lists' check: the transcript went to the provider,
      // whatever came of it.
      const line =
        send.provider === null
          ? t(`${KEYS}.wordCheckToUnknown`, { items })
          : t(`${KEYS}.wordCheckTo`, {
              provider: ownRunIn(
                items,
                providerWithModel(send.provider, send.model),
              ),
              items,
            });
      lines.push(
        send.reached === "maybe"
          ? t(`${KEYS}.notCertain`, { sent: line })
          : line,
      );
    } else if (!send.throughServer && !send.local && send.reached !== "no") {
      const maybe = send.reached === "maybe";
      lines.push(
        send.provider === null
          ? t(`${KEYS}.${maybe ? "failedMaybeToUnknown" : "failedToUnknown"}`, {
              items,
            })
          : t(`${KEYS}.${maybe ? "failedMaybeTo" : "failedTo"}`, {
              provider: ownRunIn(
                items,
                providerWithModel(send.provider, send.model),
              ),
              items,
            }),
      );
    }
    return send.fromHistory
      ? lines.map((line) => t(`${KEYS}.fromHistory`, { sent: line }))
      : lines;
  };

  // DanyWhere: a recording a DanyWhere server got, for its text or for the
  // words it showed while the recording ran.
  const recordingLine = (recording: RecordingSend): string => {
    const items = phraseList(language, [t(`${KEYS}.item.recording`)]);
    const line =
      recording.server === null
        ? t(`${KEYS}.toServerUnnamed`, { items })
        : t(`${KEYS}.toServer`, { server: recording.server, items });
    // One the entry keeps apart from its versions has no version
    // (`HistoryEntry.recording_servers`).
    return summary.recordings.length > 1 && recording.version !== null
      ? t(`${KEYS}.forVersion`, { number: recording.version + 1, sent: line })
      : line;
  };

  const rows = [
    ...summary.recordings.map(recordingLine),
    ...summary.recordingsMaybe.map((recording) =>
      t(`${KEYS}.notCertain`, { sent: recordingLine(recording) }),
    ),
    ...summary.requests.flatMap(requestLines),
    ...summary.failed.flatMap(failedLines),
    ...(summary.unknownWhetherSent ? [t(`${KEYS}.unknownWhetherSent`)] : []),
    ...(summary.recordingUnknown ? [t(`${KEYS}.recordingUnknown`)] : []),
    ...(summary.recordingServersUnreadable
      ? [t(`${KEYS}.recordingServersUnreadable`)]
      : []),
    ...summary.asContext.flatMap(contextLines),
    ...(summary.contextFallbackAt === null
      ? []
      : [
          t(`${KEYS}.asContextAt`, {
            date: timeOnEntryDay(entry, language)(summary.contextFallbackAt),
          }),
        ]),
    ...(summary.contextMaybeAt === null
      ? []
      : [
          t(`${KEYS}.notCertain`, {
            sent: t(`${KEYS}.asContextAt`, {
              date: timeOnEntryDay(entry, language)(summary.contextMaybeAt),
            }),
          }),
        ]),
  ];
  const Icon = summary.wentOut === "no" ? Laptop : CloudUpload;
  // DanyWhere: the last post-processing that gave no text, with what it
  // sent or was to send (`FailedStepSection`).
  const failedStep = entry.dictation?.failed_step ?? null;
  const failedStepShown =
    failedStep !== null &&
    (failedStep.step.request != null || failedStep.job != null);

  // DanyWhere (user, 2026-12-08, "C 15: a", and his "c" on how far it
  // reaches): the one place that says what the button under the line is
  // named by. With a request it shows what was sent. Without one it has
  // only the text as it left DanyWhere to show; where that very text went
  // out, as context of a later dictation, the text is still what was sent.
  // Otherwise none of it was sent: the line says "nothing", or only the
  // recording went to a DanyWhere server. There "Show what was sent" would
  // promise what the line doesn't hold, and the button is named by the
  // text.
  const showsOnlyUnsentText =
    summary.requests.length === 0 &&
    !(failedStepShown && failedStep?.reached !== "no") &&
    summary.asContext.length === 0 &&
    summary.contextFallbackAt === null &&
    summary.contextMaybeAt === null;
  const toggleLabel = showsOnlyUnsentText
    ? open
      ? t(`${MADE}.hideText`)
      : t(`${MADE}.showText`)
    : open
      ? t(`${MADE}.hide`)
      : t(`${MADE}.show`);

  /** What is known of a request from before it was recorded: its prompts
   * with their texts, Handy's column, the instruction. */
  const known = (request: SentRequestOfStep) => {
    const step = request.step;
    const prompts = step.prompts ?? [];
    const version = entry.versions[request.version];
    const legacy =
      prompts.length === 0 &&
      (entry.post_process_prompt ?? "").trim() !== "" &&
      entry.post_processed_text?.trim() === version?.text.trim();
    const sentText = legacy ? (entry.post_process_prompt ?? null) : null;
    const instruction = instructionOf(step, entry);
    const onlyName =
      prompts.length === 0 &&
      sentText === null &&
      (step.prompt_name ?? "").trim() !== "";
    return (
      <>
        <p className="italic">{t(`${KEYS}.notRecorded`)}</p>
        {prompts.map((prompt, index) => (
          <KeptText key={index} label={prompt.name} text={prompt.text} />
        ))}
        {sentText !== null && (
          <KeptText label={t(`${MADE}.sent`)} text={sentText} />
        )}
        {onlyName && <p className="italic">{t(`${MADE}.onlyName`)}</p>}
        {instruction && (
          <KeptText
            label={
              instruction.spoken
                ? t("settings.history.spokenInstruction.label")
                : t(`${MADE}.typedInstruction`)
            }
            text={instruction.text}
          />
        )}
      </>
    );
  };

  // Its time on the entry's day, else its date, as the lines above.
  // DanyWhere: the request a DanyWhere server ran or handed on names the
  // server by its name, before the provider it asked. One the server
  // didn't get done is the request this computer sent to the provider.
  const heading = (request: SentRequestOfStep): string => {
    const ranBy =
      request.server && request.server.role !== "provider_instead"
        ? request.server.name
        : null;
    return [
      t(`${KEYS}.version`, { number: request.version + 1 }),
      ...(request.atSeconds === null
        ? []
        : [timeOnEntryDay(entry, language)(request.atSeconds)]),
      ...(ranBy === null ? [] : [ranBy]),
      ...(request.provider === null ? [] : [providerLabel(request.provider)]),
      ...(modelLabel(request) === null ? [] : [modelLabel(request) as string]),
    ].join(" · ");
  };

  // DanyWhere (user, 2026-12-08, "85: a"): where a DanyWhere server got the
  // request and didn't get it done, the server's job isn't kept, only the
  // request this computer then sent to the provider. A note over that
  // request says so; what is stored shows as it is. Only where the request
  // reached the server (`RequestServer` of "provider_instead"). A step the
  // app writes that way always names the provider that post-processed
  // then, and the note names it.
  const serverFirstNote = (request: SentRequestOfStep) => {
    const server = request.server;
    if (server?.role !== "provider_instead" || request.provider === null) {
      return null;
    }
    const provider = ownRun(providerInLine(request.provider));
    return (
      <p className="italic">
        {server.name === null
          ? t(`${KEYS}.serverFirstUnnamed`, { provider })
          : t(`${KEYS}.serverFirst`, {
              server: ownRun(server.name),
              provider,
            })}
      </p>
    );
  };

  return (
    <div
      className="w-full flex flex-col gap-1 text-xs text-ink-3"
      role="group"
      aria-label={t(`${KEYS}.label`)}
    >
      <div className="flex items-start gap-1.5">
        <Icon
          width={12}
          height={12}
          aria-hidden="true"
          className="shrink-0 mt-0.5"
        />
        {rows.length === 0 ? (
          <p>{t(`${KEYS}.nothing`)}</p>
        ) : (
          <ul className="flex flex-col gap-0.5">
            {rows.map((row, index) => (
              <li key={index}>{row}</li>
            ))}
          </ul>
        )}
      </div>
      {delivered && (
        <p className="flex items-start gap-1.5">
          <TextCursorInput
            width={12}
            height={12}
            aria-hidden="true"
            className="shrink-0 mt-0.5"
          />
          {deliveryLine(t, delivered, osType)}
        </p>
      )}
      {(summary.requests.length > 0 || delivered || failedStepShown) && (
        <button
          type="button"
          onClick={() => setOpen(!open)}
          aria-expanded={open}
          aria-controls={open ? detailsId : undefined}
          className="flex items-center gap-0.5 self-start ps-[18px] font-medium hover:text-logo-primary cursor-pointer"
        >
          {open ? (
            <ChevronDown width={12} height={12} aria-hidden="true" />
          ) : (
            <ChevronRight
              width={12}
              height={12}
              aria-hidden="true"
              className="rtl:rotate-180"
            />
          )}
          {toggleLabel}
        </button>
      )}
      {open && (
        <div id={detailsId} className="flex flex-col gap-3 ps-[18px]">
          {summary.requests.map((request, index) => (
            <section key={index} className="flex flex-col gap-1.5">
              <span className="font-medium text-ink-2">{heading(request)}</span>
              {serverFirstNote(request)}
              {request.request ? (
                <SentRequestView
                  request={request.request}
                  step={request.step}
                />
              ) : (
                known(request)
              )}
            </section>
          ))}
          {failedStep !== null && failedStepShown && (
            <FailedStepSection
              entry={entry}
              step={failedStep}
              providerLabel={providerLabel}
              modelLabel={(provider, model) =>
                model === null
                  ? null
                  : provider === LOCAL_PROVIDER_ID ||
                      (provider === null && failedStep.step.server != null)
                    ? localModelName(localModels, model)
                    : model
              }
            />
          )}
          {delivered && (
            <section className="flex flex-col gap-1.5">
              <span className="font-medium text-ink-2">
                {[
                  deliveryLine(t, delivered, osType),
                  timeOnEntryDay(entry, language)(delivered.at),
                ].join(" · ")}
              </span>
              <KeptText
                label={t("settings.history.inserted.text")}
                text={delivered.text}
              />
            </section>
          )}
        </div>
      )}
    </div>
  );
};
