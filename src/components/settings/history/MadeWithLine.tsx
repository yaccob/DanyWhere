// DanyWhere: under an entry's text in History, the post-processing of the
// version shown (user, 2026-11-29): when post-processing made it, one line
// with its prompts, the instruction and the selected text it ran with, and
// its profile. Since V1 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md the line is always
// there: a version post-processing didn't make says so, and so does a
// dictation whose post-processing was asked for and gave nothing. The
// provider, the model and what was sent are the line "Sent"'s
// (`SentLine`).
import React from "react";
import { useTranslation } from "react-i18next";
import { Ban, CircleAlert, WandSparkles } from "lucide-react";
import { profileDisplayName } from "@/lib/utils/profiles";
import { describeStep } from "./versions";
import type { HistoryEntry } from "@/bindings";
import { madeWithOf, selectionPhraseKey, type MadeWithEntry } from "./madeWith";
import { postProcessState } from "./sent";

const KEYS = "settings.history.madeWith";
const STEP = "settings.history.versions.step";

/** What the line reads of an entry: what made its versions, and whether
 * post-processing was asked for. */
export type MadeWithLineEntry = MadeWithEntry &
  Pick<HistoryEntry, "post_process_requested">;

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
  const state = postProcessState(entry, shown);
  const made = state === "made" ? madeWithOf(entry, shown) : null;

  if (!made) {
    const key =
      state === "noResult"
        ? "noResult"
        : state === "notThisVersion"
          ? "notThisVersion"
          : "none";
    return (
      <p className="w-full text-xs text-ink-3">
        {state === "noResult" ? <CircleAlert {...ICON} /> : <Ban {...ICON} />}
        {t(`${KEYS}.${key}`)}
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
  const parts = [
    withSelection,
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
