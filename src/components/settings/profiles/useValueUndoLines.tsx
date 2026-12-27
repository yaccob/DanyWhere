// DanyWhere: the notices after a profile's own values were reset or a default
// replaced (`../SettingsUndoNotices.tsx`).
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type JsonValue, type TakenItem } from "@/bindings";
import { useProfiles } from "@/hooks/useProfiles";
import { pageLabelKey } from "@/lib/navigation";
import { ownRunIn } from "@/lib/bidi";
import { useRemovedWordsStore } from "@/stores/removedWordsStore";
import { useSettingsStore } from "@/stores/settingsStore";
import {
  useValueUndoStore,
  waitsFor,
  waitsForWords,
  type TakenWhat,
  type ValueNotice,
} from "@/stores/valueUndoStore";
import { HiddenNotice } from "../history/UndoNotice";
import { missingIn } from "../wordRemoval";
import type { UndoLine } from "../undoLine";
import { kindOf } from "./scope/fieldKinds";
import { settingOf } from "./scope/settingOf";
import { useValueLabels } from "./scope/useValueLabels";
import { takeBackValues } from "./scope/valueUndo";

const TEXTS = "settings.profileView.undo";

/** Which notices would bring something back now, by their ids: the backend
 * says so (`taken_back.rs`), asked again after each change of the settings. A
 * new one does. */
const useOffered = (notices: readonly ValueNotice[]): ReadonlySet<number> => {
  const settings = useSettingsStore((state) => state.settings);
  const [gone, setGone] = useState<ReadonlySet<number>>(new Set());
  useEffect(() => {
    if (notices.length === 0) return;
    let current = true;
    commands
      .canTakeBackProfileValues(notices.map(({ taken }) => taken))
      .then((can) => {
        const none = notices.filter((_, index) => can[index] === false);
        if (current) setGone(new Set(none.map(({ id }) => id)));
      })
      .catch((error) =>
        console.error("Failed to ask what can be taken back:", error),
      );
    return () => {
      current = false;
    };
  }, [notices, settings]);
  return new Set(notices.map(({ id }) => id).filter((id) => !gone.has(id)));
};

/** The keyboard goes on from the setting whose value is back, or, where many
 * are, from the button that resets them, if it is on the page: the button that
 * brought them back is gone. */
const focusSetting = ({ kind, profileId, fields, entry }: TakenWhat) => {
  if (document.activeElement !== document.body) return;
  if (kind === "page" || kind === "profile") {
    document
      .querySelector<HTMLElement>(
        `[data-resets-all="${CSS.escape(profileId)}"]`,
      )
      ?.focus();
    return;
  }
  const place = settingOf(profileId, fields, entry);
  Array.from(document.querySelectorAll<HTMLElement>("[data-setting-of]"))
    .find((setting) => setting.dataset.settingOf === place)
    ?.querySelector<HTMLElement>("button, input, select, textarea")
    ?.focus();
};

/** The values to find the name of the entry `item` in: an own one's, which
 * the settings don't have any more. */
const valuesWith = ({
  field,
  entry,
  before,
}: TakenItem): Record<string, unknown> => {
  if (before.kind !== "value" || entry === null) return {};
  const value: JsonValue = before.value;
  return {
    [field]: kindOf(field).kind === "map" ? { [entry]: value } : [value],
  };
};

/** Those that can be taken back now, and the others, whose time goes on;
 * `offered`: those that would bring something back, also one that waits for
 * another. */
export const useValueUndoLines = (): {
  lines: UndoLine[];
  offered: readonly ValueNotice[];
  waiting: React.ReactNode;
} => {
  const { t } = useTranslation();
  const { profiles, displayName } = useProfiles();
  const { fieldLabel, ownValueLabel } = useValueLabels();
  const notices = useValueUndoStore((state) => state.notices);
  const hide = useValueUndoStore((state) => state.hide);
  const offered = useOffered(notices);
  const settings = useSettingsStore((state) => state.settings);
  const words = useRemovedWordsStore((state) => state.notices).filter(
    ({ removed }) => missingIn(settings, removed).length > 0,
  );

  // Once the page shows it again.
  const [back, setBack] = useState<TakenWhat | null>(null);
  useEffect(() => {
    if (back) focusSetting(back);
  }, [back]);

  const waits = (notice: ValueNotice, index: number): boolean =>
    notice.undoing ||
    !offered.has(notice.id) ||
    waitsForWords(notice, words) ||
    notices
      .slice(index + 1)
      .some((later) => offered.has(later.id) && waitsFor(notice, later));

  /** The setting's name, of several values those that were the profile's
   * own. */
  const settingOfNotice = ({ what, taken }: ValueNotice): string => {
    const { profileId, fields, entry } = what;
    const own = taken
      .flatMap(({ items }) => items)
      .filter(
        ({ scope, before, field }) =>
          scope.kind === "profile" &&
          scope.id === profileId &&
          before.kind !== "nothing" &&
          fields.includes(field),
      );
    if (entry !== undefined) {
      const item = own.find((one) => one.entry === entry);
      return ownValueLabel(
        { field: fields[0], entry, off: item?.before.kind === "off" },
        item ? valuesWith(item) : {},
      );
    }
    const named = fields.filter((name) =>
      own.some(({ field }) => field === name),
    );
    const shown = named.length > 0 ? named : fields.slice(0, 1);
    return shown.map(fieldLabel).join(", ");
  };

  const textOf = (notice: ValueNotice): string => {
    const { kind, profileId, page } = notice.what;
    const profile = profiles.find(({ id }) => id === profileId);
    const key = `${TEXTS}.${kind}`;
    return t(key, {
      ...(kind === "value" || kind === "default"
        ? { setting: ownRunIn(t(key), settingOfNotice(notice)) }
        : {}),
      ...(page ? { page: t(pageLabelKey(page)) } : {}),
      profile: ownRunIn(t(key), profile ? displayName(profile) : ""),
    });
  };

  return {
    // One on its way still stands until its answer is here.
    offered: notices.filter(({ id, undoing }) => undoing || offered.has(id)),
    lines: notices
      .filter((notice, index) => !waits(notice, index))
      .map((notice) => ({
        key: `value ${notice.id}`,
        text: textOf(notice),
        expiresAt: notice.expiresAt,
        onUndo: () =>
          void takeBackValues(notice).then(
            (done) => done && setBack(notice.what),
          ),
        onOver: () => hide(notice.id),
      })),
    // One on its way is over when its answer says so.
    waiting: notices
      .filter((notice, index) => !notice.undoing && waits(notice, index))
      .map((notice) => (
        <HiddenNotice
          key={notice.id}
          expiresAt={notice.expiresAt}
          onOver={() => hide(notice.id)}
        />
      )),
  };
};
