import React, { useCallback, useContext, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, CircleAlert, Info, TriangleAlert } from "lucide-react";
import { useSettings } from "@/hooks/useSettings";
import { useOsType } from "@/hooks/useOsType";
import { useTakenElsewhere } from "@/hooks/useKeyChoiceProblem";
import { keyProblems, type KeyLists } from "@/lib/keyProblems";
import type { KeyKind } from "@/lib/startKeys";
import { InfoTooltip } from "../../ui/InfoTooltip";
import { InfoAbout } from "../../ui/infoAbout";
import {
  useDescribeKeyProblems,
  type ShownProblem,
} from "./describeEndKeyError";

/**
 * DanyWhere: the pieces of the compact rows of the start, hold, instruction
 * and end shortcuts on General (sidecar qa
 * 2026-12-02_2350_einstellungen-struktur-vorschlaege, V2): one row per
 * shortcut with its name, combination, what follows, and its mark whether
 * it sends context (user, 2026-12-06; whether it is post-processed says
 * the first step of what follows since 2026-12-11), in columns that line
 * up across the four cards; its hints behind an info icon, its problems
 * right under it.
 */

/** The columns of a row's summary: the name with what follows under it,
 * the combination, the mark "Context". Fixed where
 * the cards must line up. In the window's default width (720 px) four
 * columns left a name about 80 px and cut most names, so what follows went
 * under the name; the two marks share a column for the same reason, just
 * wide enough for "Nachbearbeiten" (a longer word is cut). */
export const KEY_ROW_COLUMNS =
  "grid grid-cols-[minmax(0,1fr)_6.5rem_7.25rem] items-center gap-x-3";

/** A mark in a row's last column: a check and one or two words, such as
 * "Context"; `title` says what it means. It shows only where what it marks
 * counts. A long word is cut; the title of the whole mark still explains
 * it. */
export const RowMark: React.FC<{
  /** What it marks, for tests and styles. */
  name: string;
  label: string;
  title: string;
}> = ({ name, label, title }) => (
  <span
    data-mark={name}
    className="flex min-w-0 items-center gap-1"
    title={title}
  >
    <Check className="size-3.5 shrink-0 text-logo-primary" aria-hidden="true" />
    <span className="truncate">{label}</span>
  </span>
);

/** The row's frame: the summary, then the slots for the info icon, the
 * chevron and, rightmost in every card, the delete button (sidecar qa
 * 2026-12-06_0545, question 3); a start shortcut leaves the first two
 * empty. */
export const KEY_ROW_FRAME = "flex min-h-11 items-center gap-1 px-4 py-1.5";

/** A slot at the row's end, as wide in every card. */
export const KEY_ROW_SLOT = "grid w-6 shrink-0 place-items-center";

/** A row's delete button, in its last slot. */
export const KEY_ROW_DELETE =
  "p-1 rounded-md text-ink-3 hover:text-text hover:bg-logo-primary/10 disabled:opacity-40 disabled:cursor-not-allowed";

/** A combination as the rows show it: the look of the shortcut button,
 * smaller, not a control. */
export const KeyCap: React.FC<{ keys: string }> = ({ keys }) => (
  <span
    className="max-w-full justify-self-start truncate rounded-md border border-line-strong bg-wash px-1.5 py-0.5 text-xs font-semibold whitespace-nowrap"
    title={keys}
  >
    {keys}
  </span>
);

/** The problems of an entry, under its row, collapsed or open: red for one
 * that keeps it from working, amber for one that is stored but not taken. */
export const ProblemLines: React.FC<{ problems: ShownProblem[] }> = ({
  problems,
}) => {
  if (problems.length === 0) return null;
  return (
    <ul className="flex flex-col gap-0.5 px-4 pb-2">
      {problems.map((problem) => {
        const Icon = problem.level === "error" ? CircleAlert : TriangleAlert;
        return (
          <li
            key={problem.text}
            data-problem={problem.level}
            className={`flex items-start gap-1.5 text-xs ${
              problem.level === "error" ? "text-error" : "text-warning"
            }`}
          >
            <Icon className="mt-px size-3.5 shrink-0" aria-hidden="true" />
            <span>{problem.text}</span>
          </li>
        );
      })}
    </ul>
  );
};

/** The info icon of a row with hints; the hints in its tooltip. A press on
 * it explains and doesn't open the row. */
export const HintIcon: React.FC<{
  hints: string[];
  /** The id of the row's name, which the button's name says. */
  about?: string;
}> = ({ hints, about }) => {
  if (hints.length === 0) return null;
  return (
    // The row opens on a click anywhere else; the icon only explains.
    <span className="grid" onClick={(event) => event.stopPropagation()}>
      <InfoTooltip
        about={about}
        text={hints.map((hint) => (
          <span key={hint} className="block not-first:mt-1">
            {hint}
          </span>
        ))}
      />
    </span>
  );
};

/** A function giving each entry of the `kind` list its problems in words,
 * checked against the four lists of the page's scope (`keyProblems`). */
export const useRowProblems = (kind: KeyKind) => {
  const { getSetting } = useSettings();
  const os = useOsType();
  const describe = useDescribeKeyProblems();
  const lists: KeyLists = {
    start: getSetting("start_keys") ?? [],
    hold: getSetting("hold_keys") ?? [],
    instruction: getSetting("instruction_keys") ?? [],
    end: getSetting("end_keys") ?? [],
  };
  const implementation = getSetting("keyboard_implementation");
  // DanyWhere: keys the system's shortcuts refuse, where they listen
  // (Linux, macOS without Accessibility): another program has them, which
  // only Linux says, or they can't be registered here.
  const ownList = kind === "start" || kind === "hold";
  const taken = useTakenElsewhere(
    kind === "start" ? "start_key" : "hold_key",
    ownList ? lists[kind] : [],
    ownList && implementation === "tauri" && os !== "windows",
  );
  return (entry: { id: string; shortcut: string }): ShownProblem[] =>
    describe([
      ...keyProblems(kind, entry, lists, os, implementation),
      ...(taken.has(entry.id)
        ? [
            {
              code:
                taken.get(entry.id) === "cannot_be_registered"
                  ? `key-cannot-be-registered:${entry.id}`
                  : `key-taken-elsewhere:${entry.id}`,
              level: "warning" as const,
            },
          ]
        : []),
    ]);
};

/** The info button of `useCardDescription`. Beside a `SettingsGroup`'s
 * title it is named after that title and controls the description, which
 * it describes itself with. */
const CardInfoButton: React.FC<{ open: boolean; onToggle: () => void }> = ({
  open,
  onToggle,
}) => {
  const { t } = useTranslation();
  const id = useId();
  const { titleId, descriptionId } = useContext(InfoAbout);
  const label = t("common.moreInformation");
  return (
    <button
      id={id}
      type="button"
      aria-label={label}
      aria-labelledby={titleId ? `${id} ${titleId}` : undefined}
      aria-expanded={open}
      aria-controls={descriptionId}
      aria-describedby={descriptionId}
      title={label}
      onClick={onToggle}
      className={`grid size-[18px] shrink-0 cursor-pointer place-items-center rounded-full transition-colors hover:bg-wash hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary ${
        open ? "text-logo-primary" : "text-ink-3"
      }`}
    >
      <Info className="size-[14px]" aria-hidden="true" />
    </button>
  );
};

/**
 * A card's description as one sentence (`summaryKey`), with an info button
 * for the card's title that shows the whole description (`fullKey`) in its
 * place and hides it again (V2). The button sits before the manual's "?",
 * where a card has one.
 */
export const useCardDescription = (summaryKey: string, fullKey: string) => {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const toggle = useCallback(() => setOpen((was) => !was), []);
  return {
    description: t(open ? fullKey : summaryKey),
    infoButton: <CardInfoButton open={open} onToggle={toggle} />,
  };
};
