// DanyWhere: under an entry's text in History, the post-processing of the
// version shown (user, 2026-11-29): when post-processing made it, one line
// with its prompts, the instruction and the selected text it ran with, and
// its profile. Since V1 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md the line is always
// there: a version post-processing didn't make says so, and so does a
// dictation whose post-processing was asked for and gave nothing. The
// provider, the model and what was sent are the line "Sent"'s
// (`SentLine`). What a DanyWhere server had to do with the post-processing
// stands here (user, 2026-12-08, "63: a").
import React from "react";
import { useTranslation } from "react-i18next";
import { Ban, CircleAlert, WandSparkles } from "lucide-react";
import { profileDisplayName } from "@/lib/utils/profiles";
import { placedStep } from "./computePlace";
import { describeStep } from "./versions";
import type { HistoryEntry } from "@/bindings";
import { madeWithOf, selectionPhraseKey, type MadeWithEntry } from "./madeWith";
import { postProcessState } from "./sent";
import { endedWith, noResultLine } from "./dictationRecord";
import { useOsType } from "@/hooks/useOsType";

const KEYS = "settings.history.madeWith";
const STEP = "settings.history.versions.step";

/** What the line reads of an entry: what made its versions, and whether
 * post-processing was asked for. */
export type MadeWithLineEntry = MadeWithEntry &
  Pick<HistoryEntry, "post_process_requested" | "dictation">;

export interface MadeWithLineProps {
  entry: MadeWithLineEntry;
  /** The version the entry shows. */
  shown: number;
}

const ICON = {
  width: 12,
  height: 12,
  "aria-hidden": true,
  className: "inline-block align-[-2px] me-1.5",
} as const;

export const MadeWithLine: React.FC<MadeWithLineProps> = ({ entry, shown }) => {
  const { t } = useTranslation();
  const osType = useOsType();
  const state = postProcessState(entry, shown);
  const made = state === "made" ? madeWithOf(entry, shown) : null;
  // DanyWhere (V6): what the dictation's record adds, when it has one.
  const record = entry.dictation ?? null;
  const ended = record?.end ? [endedWith(t, record.end, osType)] : [];

  if (!made) {
    const head =
      state === "noResult"
        ? noResultLine(t, record)
        : t(
            `${KEYS}.${state === "notThisVersion" ? "notThisVersion" : "none"}`,
          );
    // The profile and the end of the dictation, which say why it wasn't
    // post-processed.
    const profile = record?.profile
      ? [
          t(`${KEYS}.profile`, {
            profile: profileDisplayName(
              record.profile,
              t("tray.defaultSettings"),
            ),
          }),
        ]
      : [];
    return (
      <p className="w-full text-xs text-ink-3">
        {state === "noResult" ? <CircleAlert {...ICON} /> : <Ban {...ICON} />}
        {[head, ...profile, ...ended].join(" · ")}
      </p>
    );
  }

  const { key, prompt } = describeStep(made.step);
  const head = t(`${STEP}.${key}`, { prompt });
  const withInstruction =
    made.instruction === null
      ? head
      : made.instruction.spoken
        ? t(`${STEP}.withSpokenInstruction`, { step: head })
        : t(`${KEYS}.withTypedInstruction`, { step: head });
  const selectionKey = selectionPhraseKey(made.selection);
  const withSelection = selectionKey
    ? t(selectionKey, { step: withInstruction })
    : withInstruction;
  // DanyWhere (user, 2026-12-08, "63: a"): what a DanyWhere server had to
  // do with it, in the words of the version's step (`stepLine`): "… on the
  // server …", "… through the server …", or why the profile's provider did
  // it instead. A step no server was to run reads as before.
  const withServer = placedStep(t, withSelection, made.step);
  const parts = [
    withServer,
    ...(made.profile
      ? [
          t(`${KEYS}.profile`, {
            profile: profileDisplayName(
              made.profile,
              t("tray.defaultSettings"),
            ),
          }),
        ]
      : []),
    ...ended,
  ];

  return (
    <p
      className="w-full text-xs text-ink-3"
      role="group"
      aria-label={t(`${KEYS}.label`)}
    >
      {/* DanyWhere (V5): the wand stays with the first line of the text
          when it wraps. */}
      <WandSparkles {...ICON} />
      {parts.join(" · ")}
    </p>
  );
};
