// DanyWhere: under an entry's text in History, what made the version shown
// when post-processing made it (user, 2026-11-29): in one line its prompts,
// the instruction and the selected text it ran with, profile, provider and
// model; on request the texts as they were sent and the instruction. A version from before these were recorded shows what it
// kept.
import React, { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight, WandSparkles } from "lucide-react";
import { providerName } from "@/lib/displayNames";
import { localModelName } from "@/lib/postProcessSetup/localModels";
import { useLocalModelList } from "@/stores/localModelStore";
import { profileDisplayName } from "@/lib/utils/profiles";
import { describeStep } from "./versions";
import { madeWithOf, selectionPhraseKey, type MadeWithEntry } from "./madeWith";

const KEYS = "settings.history.madeWith";
const STEP = "settings.history.versions.step";

export interface MadeWithLineProps {
  entry: MadeWithEntry;
  /** The version the entry shows. */
  shown: number;
  /** The providers of the settings, for their names. */
  providers: { id: string; label: string }[];
}

/** A text as it was sent, its line breaks kept. */
const SentText: React.FC<{ text: string }> = ({ text }) => (
  <p className="whitespace-pre-wrap break-words rounded-md bg-wash px-2 py-1 text-xs text-ink-2">
    {text}
  </p>
);

export const MadeWithLine: React.FC<MadeWithLineProps> = ({
  entry,
  shown,
  providers,
}) => {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const detailsId = useId();
  const made = madeWithOf(entry, shown);
  // A model on this computer by its name (sidecar qa 2026-12-04_1255).
  const local = made?.provider === "local";
  const localModels = useLocalModelList(local);
  if (!made) return null;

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
  const provider =
    made.provider === null
      ? null
      : (() => {
          const known = providers.find((p) => p.id === made.provider);
          return known ? providerName(known, t) : made.provider;
        })();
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
    ...(provider ? [provider] : []),
    ...(made.model
      ? [local ? localModelName(localModels, made.model) : made.model]
      : []),
  ];
  const nothingKept = made.prompts.length === 0 && made.sentText === null;

  return (
    <div
      className="w-full flex flex-col gap-1 text-xs text-ink-3"
      role="group"
      aria-label={t(`${KEYS}.label`)}
    >
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
        {/* DanyWhere (V5): the wand stays with the first line of the
            text when it wraps. */}
        <span className="min-w-0">
          <WandSparkles
            width={12}
            height={12}
            aria-hidden="true"
            className="inline-block align-[-2px] me-1.5"
          />
          {parts.join(" · ")}
        </span>
        <button
          type="button"
          onClick={() => setOpen(!open)}
          aria-expanded={open}
          aria-controls={open ? detailsId : undefined}
          className="flex items-center gap-0.5 font-medium hover:text-logo-primary cursor-pointer"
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
          {open ? t(`${KEYS}.hide`) : t(`${KEYS}.show`)}
        </button>
      </div>
      {open && (
        <div id={detailsId} className="flex flex-col gap-1.5 ps-4">
          {made.prompts.map((sent, index) => (
            <div key={index} className="flex flex-col gap-0.5">
              <span className="font-medium text-ink-2">{sent.name}</span>
              <SentText text={sent.text} />
            </div>
          ))}
          {made.sentText !== null && (
            <div className="flex flex-col gap-0.5">
              <span className="font-medium text-ink-2">
                {t(`${KEYS}.sent`)}
              </span>
              <SentText text={made.sentText} />
            </div>
          )}
          {nothingKept && <p className="italic">{t(`${KEYS}.onlyName`)}</p>}
          {made.instruction && (
            <div className="flex flex-col gap-0.5">
              <span className="font-medium text-ink-2">
                {made.instruction.spoken
                  ? t("settings.history.spokenInstruction.label")
                  : t(`${KEYS}.typedInstruction`)}
              </span>
              <SentText text={made.instruction.text} />
            </div>
          )}
        </div>
      )}
    </div>
  );
};
