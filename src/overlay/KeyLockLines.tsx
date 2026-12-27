// DanyWhere: what a recording's overlay says under its row while another app
// holds the keys (`danywhere_core::key_lock`; user, 2026-12-15, questions 388
// to 391): first what is certain and how to end the recording, then what
// probably lets go of the keys. And what it says, in the same place, while no
// key ends the recording where its workflow is.
import React from "react";
import { TriangleAlert } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { KeyLock, KeyLockHint } from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import { combinationNamer, keyLockStep } from "@/lib/keyLock";

type Translate = ReturnType<typeof useTranslation>["t"];

/** The first line: which end, instruction and hold shortcuts don't get
 * through, and what ends. */
const blocked = (
  kind: "ends" | "for_a_moment",
  lock: KeyLock,
  t: Translate,
  nameOf: (combination: string) => string,
): string => {
  const keysOf = (combinations: string[]) =>
    combinations.map(nameOf).join(", ");
  if (kind === "for_a_moment")
    return [
      ...(lock.instructions.length > 0
        ? [t("overlay.keyLock.endsOnly", { keys: keysOf(lock.instructions) })]
        : []),
      ...(lock.holds.length > 0
        ? [t("overlay.keyLock.holds", { keys: keysOf(lock.holds) })]
        : []),
    ].join(" ");
  const keys = keysOf([...lock.ends, ...lock.instructions]);
  return lock.end_with
    ? t("overlay.keyLock.ends", { keys, start: nameOf(lock.end_with) })
    : t("overlay.keyLock.endsOnly", { keys });
};

export const KeyLockLines: React.FC<{ hint: KeyLockHint }> = ({ hint }) => {
  const { t, i18n } = useTranslation();
  const osType = useOsType();
  const [first, second] =
    hint.kind === "elevated"
      ? [t("overlay.keyLock.elevated"), t("overlay.keyLock.elevatedStep")]
      : [
          blocked(
            hint.kind,
            hint,
            t,
            combinationNamer(osType, t, i18n.language),
          ),
          keyLockStep(hint, t),
        ];
  return (
    <div className="slock" role="status">
      <TriangleAlert className="slock-glyph" aria-hidden="true" />
      <div>
        <p className="slock-line slock-what">{first}</p>
        <p className="slock-line">{second}</p>
      </div>
    </div>
  );
};

/** What the overlay says while no key ends the recording with its text where
 * it is (`danywhere_core::offered_recording`), above the button that does. */
export const NoEndLine: React.FC = () => {
  const { t } = useTranslation();
  return (
    <div className="slock" role="status">
      <TriangleAlert className="slock-glyph" aria-hidden="true" />
      <p className="slock-line slock-what">
        {t("overlay.noEnd", { insert: t("overlay.keyLock.insert") })}
      </p>
    </div>
  );
};

/** The button that ends the recording and only inserts its text, where no
 * shortcut is sure to. */
export const InsertButton: React.FC<{ onInsert: () => void }> = ({
  onInsert,
}) => {
  const { t } = useTranslation();
  return (
    <button className="sinsert" onClick={onInsert}>
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path
          d="M3.5 8.5l3 3 6-7"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.8"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </svg>
      {t("overlay.keyLock.insert")}
    </button>
  );
};
