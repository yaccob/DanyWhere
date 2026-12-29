// DanyWhere: under an entry's text in History, the post-processing of the
// version shown (user, 2026-11-29): when post-processing made it, one line
// with its prompts, the instruction and the selected text it ran with, and
// its profile. Since V1 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md the line is always
// there: a version post-processing didn't make says so, and so does a
// dictation whose post-processing was asked for and gave nothing. The
// provider, the model and what was sent are the line "Sent"'s
// (`SentLine`). What a DanyWhere server had to do with the post-processing
// stands here (user, 2026-12-08, "63: a"). The profile is named as it is
// called today, with its name of then in brackets where that was another,
// or as deleted; a click on it chooses it in History's choice "Profile",
// only where it is the profile the dictation ended in, the one History's
// choice goes by: a version post-processed later in another profile names
// that one as text, since choosing it would hide the entry itself.
import React from "react";
import { useTranslation } from "react-i18next";
import { Ban, CircleAlert, WandSparkles } from "lucide-react";
import { placedStep } from "./computePlace";
import { describeStep } from "./versions";
import type { HistoryEntry, StepProfile } from "@/bindings";
import { useSettingsStore } from "@/stores/settingsStore";
import { profileNameNow } from "./profileChoice";
import { useProfileWords } from "./useProfileChoice";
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
  /** Chooses the profile named in History's choice "Profile"; without it
   * the name is no button. */
  onShowProfile?: (profile: StepProfile) => void;
}

const ICON = {
  width: 12,
  height: 12,
  "aria-hidden": true,
  className: "inline-block align-[-2px] me-1.5",
} as const;

/** `parts` with " · " between them. */
const joined = (parts: React.ReactNode[]): React.ReactNode =>
  parts.map((part, index) => (
    <React.Fragment key={index}>
      {index > 0 && " · "}
      {part}
    </React.Fragment>
  ));

export const MadeWithLine: React.FC<MadeWithLineProps> = ({
  entry,
  shown,
  onShowProfile,
}) => {
  const { t } = useTranslation();
  const words = useProfileWords();
  const today = useSettingsStore((state) => state.settings?.profiles ?? null);
  // DanyWhere: the profile, as it is called today; a button that chooses
  // it where the entry stands under it (`chooses`).
  const profilePart = (
    profile: StepProfile,
    chooses: boolean,
  ): React.ReactNode => {
    const text = t(`${KEYS}.profile`, {
      profile: profileNameNow(profile, today, words),
    });
    if (!onShowProfile || !chooses) return text;
    return (
      <button
        type="button"
        onClick={() => onShowProfile(profile)}
        title={t("settings.history.showProfileEntries")}
        className="text-start hover:text-logo-primary cursor-pointer"
      >
        {text}
      </button>
    );
  };
  const osType = useOsType();
  const state = postProcessState(entry, shown);
  const made = state === "made" ? madeWithOf(entry, shown) : null;
  // DanyWhere (V6): what the dictation's record adds, when it has one.
  const record = entry.dictation ?? null;
  const end = record?.end ? endedWith(t, record.end, osType) : null;
  const ended = end === null ? [] : [end];

  if (!made) {
    const head =
      state === "noResult"
        ? noResultLine(t, record)
        : t(
            `${KEYS}.${state === "notThisVersion" ? "notThisVersion" : "none"}`,
          );
    // The profile and the end of the dictation, which say why it wasn't
    // post-processed.
    const profile = record?.profile ? [profilePart(record.profile, true)] : [];
    return (
      <p className="w-full text-xs text-ink-3">
        {state === "noResult" ? <CircleAlert {...ICON} /> : <Ban {...ICON} />}
        {joined([head, ...profile, ...ended])}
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
      ? [profilePart(made.profile, made.profile.id === record?.profile?.id)]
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
      {joined(parts)}
    </p>
  );
};
