// DanyWhere (V2 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md; user, 2026-12-06): the
// line "Sent" under every open History entry. It says what of the entry left
// this computer (`sentSummary`): the recording a DanyWhere server got (user,
// 2026-12-08); each AI step's request, to which provider
// and model, with what went along; the later dictations that took the entry
// as context, when and to whom; or nothing. A provider on this computer
// keeps it here, and the line says so. "Show what was sent" shows each
// request exactly as it went out, the fixed frame and every tag included
// (user: "genau das, was gesendet wurde"); a request from before that was
// recorded shows what is known, as the line "Post-processed with …" did
// before.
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
import { localModelName } from "@/lib/postProcessSetup/localModels";
import { useLocalModelList } from "@/stores/localModelStore";
import { instructionOf, type MadeWithEntry } from "./madeWith";
import {
  LOCAL_PROVIDER_ID,
  phraseList,
  providerLabel as labelOf,
  sentSummary,
  type ContextSend,
  type ContextUser,
  type RecordingSend,
  type SentItem,
  type SentRequestOfStep,
} from "./sent";
import { timeOnEntryDay } from "./stepLine";
import { deliveryLine } from "./dictationRecord";
import { useOsType } from "@/hooks/useOsType";

const KEYS = "settings.history.sent";
const MADE = "settings.history.madeWith";

export type SentLineEntry = MadeWithEntry &
  Pick<HistoryEntry, "id" | "timestamp" | "window_context" | "dictation">;

export interface SentLineProps {
  entry: SentLineEntry;
  /** The later entries loaded that took this one as context
   * (`contextUsersOf`). */
  contextUsers: readonly ContextUser[];
  /** The providers of the settings, for their names. */
  providers: { id: string; label: string }[];
}

/** A request as it went out, word for word: its whitespace and tags kept. */
const Verbatim: React.FC<{ label: string; text: string }> = ({
  label,
  text,
}) => (
  <div className="flex flex-col gap-0.5">
    <span className="font-medium text-ink-2">{label}</span>
    <pre
      dir="auto"
      className="max-h-64 overflow-auto whitespace-pre-wrap break-words rounded-md bg-wash px-2 py-1 font-mono text-[11px] leading-snug text-ink-2"
    >
      {text}
    </pre>
  </div>
);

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
  // A model on this computer by its name, as its menu shows it.
  const localModels = useLocalModelList(
    summary.requests.some(
      (request) =>
        request.provider === LOCAL_PROVIDER_ID && request.model !== null,
    ),
  );

  const providerLabel = (id: string): string => labelOf(providers, id, t);
  const modelLabel = (request: SentRequestOfStep): string | null =>
    request.model === null
      ? null
      : request.provider === LOCAL_PROVIDER_ID
        ? localModelName(localModels, request.model)
        : request.model;

  const itemText = (item: SentItem): string => {
    switch (item.kind) {
      case "dictation":
        return t(`${KEYS}.item.dictation`);
      case "prompts":
        return t(`${KEYS}.item.prompts`, { count: item.count });
      case "spokenInstruction":
        return t(`${KEYS}.item.spokenInstruction`);
      case "typedInstruction":
        return t(`${KEYS}.item.typedInstruction`);
      case "selection":
        return t(`${KEYS}.item.selection`);
      case "earlierDictations":
        return t(`${KEYS}.item.earlierDictations`, { count: item.count });
    }
  };

  const requestLine = (request: SentRequestOfStep): string => {
    const items = phraseList(language, request.items.map(itemText));
    const model = modelLabel(request);
    let line: string;
    if (request.local && request.provider === LOCAL_PROVIDER_ID && model) {
      line = t(`${KEYS}.toLocalModel`, { model, items });
    } else if (request.local && request.provider !== null) {
      line = t(`${KEYS}.toLocalProvider`, {
        provider: providerLabel(request.provider),
        items,
      });
    } else if (request.provider === null) {
      line = t(`${KEYS}.toUnknown`, { items });
    } else {
      const provider = providerLabel(request.provider);
      line = t(`${KEYS}.to`, {
        provider: model
          ? t(`${KEYS}.providerModel`, { provider, model })
          : provider,
        items,
      });
    }
    return summary.requests.length > 1
      ? t(`${KEYS}.forVersion`, { number: request.version + 1, sent: line })
      : line;
  };

  const contextLine = (group: ContextSend): string => {
    const times = phraseList(
      language,
      group.timestamps.map(timeOnEntryDay(entry, language)),
    );
    if (group.provider === null) {
      return t(`${KEYS}.asContextUnknown`, { times });
    }
    const provider = providerLabel(group.provider);
    return group.local
      ? t(`${KEYS}.asContextLocal`, { times, provider })
      : t(`${KEYS}.asContext`, { times, provider });
  };

  // DanyWhere: a recording a DanyWhere server got, for its text or for the
  // words it showed while the recording ran.
  const recordingLine = (recording: RecordingSend): string => {
    const items = phraseList(language, [t(`${KEYS}.item.recording`)]);
    const line =
      recording.server === null
        ? t(`${KEYS}.toServerUnnamed`, { items })
        : t(`${KEYS}.toServer`, { server: recording.server, items });
    return summary.recordings.length > 1
      ? t(`${KEYS}.forVersion`, { number: recording.version + 1, sent: line })
      : line;
  };

  const rows = [
    ...summary.recordings.map(recordingLine),
    ...summary.requests.map(requestLine),
    ...summary.asContext.map(contextLine),
    ...(summary.contextFallbackAt === null
      ? []
      : [
          t(`${KEYS}.asContextAt`, {
            date: timeOnEntryDay(entry, language)(summary.contextFallbackAt),
          }),
        ]),
  ];
  const Icon = summary.leftComputer ? CloudUpload : Laptop;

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
  const heading = (request: SentRequestOfStep): string =>
    [
      t(`${KEYS}.version`, { number: request.version + 1 }),
      ...(request.atSeconds === null
        ? []
        : [timeOnEntryDay(entry, language)(request.atSeconds)]),
      ...(request.provider === null ? [] : [providerLabel(request.provider)]),
      ...(modelLabel(request) === null ? [] : [modelLabel(request) as string]),
    ].join(" · ");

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
      {(summary.requests.length > 0 || delivered) && (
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
          {open ? t(`${MADE}.hide`) : t(`${MADE}.show`)}
        </button>
      )}
      {open && (
        <div id={detailsId} className="flex flex-col gap-3 ps-[18px]">
          {summary.requests.map((request, index) => (
            <section key={index} className="flex flex-col gap-1.5">
              <span className="font-medium text-ink-2">{heading(request)}</span>
              {request.request ? (
                <>
                  {request.request.system !== null && (
                    <Verbatim
                      label={t(`${KEYS}.system`)}
                      text={request.request.system}
                    />
                  )}
                  <Verbatim
                    label={
                      request.request.system !== null
                        ? t(`${KEYS}.user`)
                        : t(`${KEYS}.whole`)
                    }
                    text={request.request.user}
                  />
                </>
              ) : (
                known(request)
              )}
            </section>
          ))}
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
