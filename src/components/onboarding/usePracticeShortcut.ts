import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { useKeyChoiceProblem } from "@/hooks/useKeyChoiceProblem";
import { keyChoiceText } from "@/lib/keyChoice";
import { commands } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { useShortcutCapture } from "@/hooks/useShortcutCapture";
import type { OSType } from "@/lib/utils/keyboard";
import { practiceShortcut } from "@/lib/startKeys";

/**
 * DanyWhere: the keys Demo and Try it practise with (qa 2026-11-26_1810):
 * tapping with the first start shortcut, holding with the first hold
 * shortcut, which out of the box are the same keys (⌃ Space). Changing
 * them there changes the first start shortcut and the hold and end
 * shortcut on the same keys in one change (`changePracticeKeysSetting`),
 * so that the new keys start and end a recording, tapped or held. Keys
 * another shortcut has are refused as the settings refuse them, and so are
 * keys that can't work on this computer, which `problem` names at once,
 * as it names what can't work about the keys practised now. `preview`
 * records without storing.
 */
export const usePracticeShortcut = (
  os: OSType,
  { onDone, preview }: { onDone?: () => void; preview: boolean },
) => {
  const { getSetting, refreshSettings } = useSettings();
  const starts = getSetting("start_keys");
  const holds = getSetting("hold_keys");
  const shortcut = practiceShortcut(starts, holds);
  const captureId = starts?.[0]
    ? `start_key:${starts[0].id}`
    : `hold_key:${holds?.[0]?.id ?? ""}`;

  const change = useCallback(
    async (keys: string) => {
      try {
        const result = await commands.changePracticeKeysSetting(keys);
        if (result.status === "error") throw new Error(result.error);
      } finally {
        await refreshSettings();
      }
    },
    [refreshSettings],
  );

  const capture = useShortcutCapture(captureId, os, {
    onDone,
    inert: preview,
    escapeCancels: true,
    onCapture: preview ? undefined : change,
  });

  // DanyWhere: what can't work about the keys practised now, said before
  // they are pressed (keys another program has, say), and about keys just
  // pressed, which aren't taken (`key_choice`).
  const { t } = useTranslation();
  const stored = useKeyChoiceProblem(
    captureId,
    shortcut ?? undefined,
    !preview && !capture.capturing,
  );
  const problem =
    capture.refusal ?? (stored ? keyChoiceText(stored, t, os) : null);

  return { shortcut, capture, problem, captureId };
};
