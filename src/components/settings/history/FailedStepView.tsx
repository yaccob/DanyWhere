// DanyWhere: an entry's last post-processing that gave no text
// (`FailedStep`, the record's `failed_step`), beside the steps that worked
// and in their words. Under "How this version was made" a line, marked as
// failed, says what it ran with, why it failed and how long it took
// (`FailedStepLine`); under "Show what was sent" its section shows the
// request in the parts that fold, or, for a job a server got, the job's
// values, from which the server builds the request (`FailedStepSection`).
// The user's decisions (2026-12-16): only the last failure, also after a
// later success; of the provider's answer the text, cut and without keys,
// and for 401 and 403 nothing but the status, which the reason names. The
// answer is folded, as the request's parts are, with the sentence that it
// wasn't inserted: an error's text, or what came back and couldn't be used
// without losing text, from a provider, a Sharplight server's chat model or
// a DanyWhere server's model alike.
import React from "react";
import { useTranslation } from "react-i18next";
import { CircleX } from "lucide-react";
import type { FailedStep, HistoryEntry, SentJob } from "@/bindings";
import { postProcessFailureReason } from "@/lib/postProcessFailure";
import { profileDisplayName } from "@/lib/utils/profiles";
import { describeStep } from "./versions";
import { timeOnEntryDay } from "./stepLine";
import { SectionRow, SentRequestView } from "./SentRequestView";

const KEYS = "settings.history.failedStep";
const STEP = "settings.history.versions.step";
const MADE = "settings.history.madeWith";
const SECTIONS = "settings.history.sent.sections";

/** How long it took, in seconds with one decimal (two below a tenth, so a
 * failure that came at once doesn't read as no time at all); `null` where
 * not known. */
export const tookSeconds = (step: FailedStep): string | null => {
  const took = step.step.took_ms;
  if (took === null || took === undefined) return null;
  return took < 100
    ? (Math.max(1, Math.round(took / 10)) / 100).toString()
    : (Math.round(took / 100) / 10).toString();
};

/** The failure's reason in the words of a notice. A model of a server's own
 * has no provider (`PostProcessFailure::on_server`), whose name the
 * sentence needs: the server's name stands in for it, else the model's. */
const reasonOf = (
  t: Parameters<typeof postProcessFailureReason>[0],
  step: FailedStep,
) => {
  let failure = step.failure;
  try {
    const fields = JSON.parse(step.failure) as Record<string, unknown>;
    const standIn = step.step.server?.name ?? step.step.model ?? null;
    if (
      fields.provider === undefined &&
      fields.providerId === undefined &&
      standIn
    ) {
      failure = JSON.stringify({ ...fields, provider: standIn });
    }
  } catch {
    // A raw error: shown as it is.
  }
  return postProcessFailureReason(t, failure);
};

const ICON = {
  width: 12,
  height: 12,
  "aria-hidden": true,
  className: "inline-block align-[-2px] me-1.5",
} as const;

/** The line under "How this version was made". */
export const FailedStepLine: React.FC<{ step: FailedStep }> = ({ step }) => {
  const { t } = useTranslation();
  const { key, prompt } = describeStep(step.step);
  const made = t(`${STEP}.${key}`, { prompt });
  const instruction = step.step.instruction?.trim()
    ? step.step.spoken_instruction
      ? t(`${STEP}.withSpokenInstruction`, { step: made })
      : t(`${MADE}.withTypedInstruction`, { step: made })
    : made;
  // The reason as one part of the line, without its sentence's end.
  const reason = reasonOf(t as never, step)?.replace(/[.。।]$/u, "");
  const seconds = tookSeconds(step);
  const parts = [
    t(`${KEYS}.line`, { step: instruction }),
    ...(reason ? [reason] : []),
    ...(step.step.profile
      ? [
          t(`${MADE}.profile`, {
            profile: profileDisplayName(
              step.step.profile,
              t("tray.defaultSettings"),
            ),
          }),
        ]
      : []),
    ...(seconds === null ? [] : [t(`${KEYS}.after`, { seconds })]),
  ];
  return (
    <p
      className="w-full text-xs text-error"
      role="group"
      aria-label={t(`${KEYS}.label`)}
    >
      <CircleX {...ICON} />
      {parts.join(" · ")}
    </p>
  );
};

/** The values of a job a server got, in the parts a request shows. */
const JobView: React.FC<{ job: SentJob; step: FailedStep }> = ({
  job,
  step,
}) => {
  const { t } = useTranslation();
  const characters = (parts: readonly string[]) =>
    t(`${SECTIONS}.characters`, {
      count: parts.reduce((sum, part) => sum + part.length, 0),
    });
  const prompts = step.step.prompts ?? [];
  const rows: { name: string; parts: string[] }[] = [
    {
      name: t(`${SECTIONS}.instructions`),
      parts: prompts.map((prompt) => prompt.text),
    },
    {
      name: t(`${SECTIONS}.spokenInstruction`),
      parts: step.step.instruction?.trim() ? [step.step.instruction] : [],
    },
    { name: t(`${SECTIONS}.knownTerms`), parts: job.known_terms ?? [] },
    { name: t(`${SECTIONS}.context`), parts: job.earlier ?? [] },
    { name: t(`${SECTIONS}.dictation`), parts: [job.text] },
  ].filter((row) => row.parts.length > 0);
  return (
    <>
      <p className="italic">{t(`${KEYS}.job`)}</p>
      <ul className="flex flex-col gap-1">
        {rows.map((row, index) => (
          <SectionRow
            key={index}
            name={row.name}
            detail={characters(row.parts)}
            parts={row.parts}
          />
        ))}
      </ul>
    </>
  );
};

/** Its section under "Show what was sent". */
export const FailedStepSection: React.FC<{
  entry: Pick<HistoryEntry, "timestamp">;
  step: FailedStep;
  /** The provider's name by its id. */
  providerLabel: (id: string) => string;
  /** The model's name as the line "Sent" names it. */
  modelLabel: (provider: string | null, model: string | null) => string | null;
}> = ({ entry, step, providerLabel, modelLabel }) => {
  const { t, i18n } = useTranslation();
  const seconds = tookSeconds(step);
  const provider = step.step.provider ?? null;
  const model = modelLabel(provider, step.step.model ?? null);
  const server = step.step.server?.name ?? null;
  const heading = [
    t(`${KEYS}.heading`),
    ...(step.step.at === null || step.step.at === undefined
      ? []
      : [
          timeOnEntryDay(entry, i18n.language)(Math.floor(step.step.at / 1000)),
        ]),
    ...(server === null ? [] : [server]),
    ...(provider === null ? [] : [providerLabel(provider)]),
    ...(model === null ? [] : [model]),
    ...(seconds === null ? [] : [t(`${KEYS}.after`, { seconds })]),
  ].join(" · ");
  const reason = reasonOf(t as never, step);
  return (
    <section className="flex flex-col gap-1.5" aria-label={t(`${KEYS}.label`)}>
      <span className="font-medium text-error">{heading}</span>
      {reason !== null && <p>{reason}</p>}
      {step.answer && (
        <>
          <ul>
            <SectionRow
              name={t(`${KEYS}.cameBack`)}
              detail={t(`${SECTIONS}.characters`, {
                count: [...step.answer].length,
              })}
              parts={[step.answer]}
            />
          </ul>
          <p>{t(`${KEYS}.notInserted`)}</p>
        </>
      )}
      {step.reached === "no" && (
        <p className="italic">{t(`${KEYS}.nothingSent`)}</p>
      )}
      {step.reached === "maybe" && (
        <p className="italic">{t(`${KEYS}.maybeSent`)}</p>
      )}
      {step.job ? (
        <JobView job={step.job} step={step} />
      ) : (
        step.step.request && (
          <SentRequestView request={step.step.request} step={step.step} />
        )
      )}
    </section>
  );
};
