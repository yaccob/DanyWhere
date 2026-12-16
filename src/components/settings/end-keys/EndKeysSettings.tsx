import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { type } from "@tauri-apps/plugin-os";
import { commands, type EndKey, type EndKeyInsertion } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { useAccessibility } from "@/hooks/useAccessibility";
import { useInputMethod } from "@/hooks/useInputMethod";
import { endKeyInsertionKey } from "@/lib/endKeys";
import { hasCombination } from "@/lib/startKeys";
import { useSettingsScope } from "../profiles/scope/SettingsScope";
import { SettingsGroup } from "../../ui/SettingsGroup";
// DanyWhere: the "?" to the manual's chapter on start and end shortcuts.
import { ManualHelpButton } from "../../ui/ManualHelpButton";
import { MANUAL_PAGES } from "@/lib/manual";
import { EndKeysEditor } from "./EndKeysEditor";
// DanyWhere (strand E2): the end shortcuts of the page's scope, the defaults
// or a profile, each with its chain.
import { ScopedSetting } from "../profiles/scope/ScopedSetting";
import { useKeyListSave } from "./useKeyListSave";
import { useCardDescription, useRowProblems } from "./keyRows";
import {
  instructionKeysNote,
  useScopeReadiness,
} from "../instruction-keys/InstructionKeysSettings";

interface EndKeysSettingsProps {
  /** Rows below the list, e.g. the cancel shortcut. */
  after?: React.ReactNode;
}

/**
 * DanyWhere: the end shortcuts on the shortcut settings (end_keys.rs, qa
 * 2026-11-22_2134): the list of the page's scope (the defaults or a
 * profile; outside one, the values in use). The page General puts Cancel
 * below it (`after`; user, 2026-11-24), so the card holds every way a
 * recording ends but releasing a hold shortcut, which has its own card
 * (qa 2026-11-26_1810). An end with the keys of a start or hold shortcut
 * says so: tapping those during a recording ends this way. One with an
 * instruction shortcut's keys the backend refuses (both are taken only
 * during a recording; "Schnittstelle Phase 2"). No end says whether it
 * post-processes any more. Each end is a compact row that opens to its
 * editor, and the card says one sentence with the rest behind an info
 * button (sidecar qa 2026-12-02_2350_einstellungen-struktur-vorschlaege,
 * V2). Where an end has Post-process ticked (a new installation's one end
 * since 2026-12-16) and post-processing isn't set up for the scope, the
 * card says what such an end does then, as Instruction Shortcuts does.
 */
export const EndKeysSettings: React.FC<EndKeysSettingsProps> = ({ after }) => {
  const { t } = useTranslation();
  const { settings, getSetting } = useSettings();
  const endKeys = getSetting("end_keys") ?? [];
  const readiness = useScopeReadiness();
  const notSetUp =
    endKeys.some((end) => end.post_processes) &&
    instructionKeysNote(settings, readiness) === "notSetUp";
  const startKeys = getSetting("start_keys") ?? [];
  const holdKeys = getSetting("hold_keys") ?? [];
  const isLinux = type() === "linux";
  const insertions = useEndKeyInsertions();
  const problemsOf = useRowProblems("end");
  const { description, infoButton } = useCardDescription(
    "settings.endKeys.summary",
    "settings.endKeys.description",
  );
  const { busy, save } = useKeyListSave<EndKey>(
    "end_keys",
    commands.changeEndKeysSetting,
    "settings.endKeys.errors.save",
  );

  const hintsOf = (end: EndKey): string[] => {
    const hints: string[] = [];
    if (hasCombination(startKeys, end.shortcut)) {
      hints.push(t("settings.endKeys.sameAsStart"));
    } else if (hasCombination(holdKeys, end.shortcut)) {
      hints.push(t("settings.endKeys.sameAsHold"));
    }
    // Without Accessibility: how its text gets in.
    const insertion = endKeyInsertionKey(insertions.get(end.id));
    if (insertion) {
      hints.push(
        t(insertion, {
          pasteLast: t(
            "settings.general.shortcut.bindings.paste_last_transcript.name",
          ),
        }),
      );
    }
    return hints;
  };

  return (
    <SettingsGroup
      title={t("settings.endKeys.title")}
      description={description}
      titleAction={
        <>
          {infoButton}
          <ManualHelpButton
            page={MANUAL_PAGES.startAndEndShortcuts}
            chapter={t("manual.chapters.startAndEndShortcuts")}
          />
        </>
      }
    >
      {isLinux && (
        <p className="px-4 py-2 text-xs text-ink-3">
          {t("settings.endKeys.linuxNoShortcuts")}
        </p>
      )}
      {notSetUp && (
        <p className="px-4 py-2 text-xs text-ink-3">
          {t("settings.endKeys.notSetUp")}
        </p>
      )}
      <ScopedSetting field="end_keys">
        <EndKeysEditor
          value={endKeys}
          hintsOf={hintsOf}
          problemsOf={problemsOf}
          disabled={busy}
          onChange={save}
        />
      </ScopedSetting>
      {after}
    </SettingsGroup>
  );
};

/**
 * DanyWhere: on macOS without Accessibility, how each end shortcut of the
 * page's scope gets its text in, by end shortcut id (sidecar qa
 * 2026-12-01_1125_auftrag-markierung-ohne-bedienungshilfen, question 3).
 * The backend decides it (`get_end_key_insertions`): an end with the keys of
 * a dictation shortcut released during a recording goes through the macOS
 * service. Asked again when the shortcuts, the setting "Dictation shortcut
 * also inserts" or the input source's state change; empty with
 * Accessibility.
 */
const useEndKeyInsertions = (): Map<string, EndKeyInsertion> => {
  const scope = useSettingsScope();
  const { getSetting } = useSettings();
  const { runsWithoutAccessibility } = useAccessibility();
  const { status } = useInputMethod({ enabled: runsWithoutAccessibility });
  const [insertions, setInsertions] = useState(
    () => new Map<string, EndKeyInsertion>(),
  );
  const asked = JSON.stringify([
    getSetting("end_keys"),
    getSetting("start_keys"),
    getSetting("hold_keys"),
    getSetting("dictation_key_inserts"),
    status?.added === true,
  ]);

  useEffect(() => {
    if (!runsWithoutAccessibility) {
      setInsertions(new Map());
      return;
    }
    let current = true;
    commands
      .getEndKeyInsertions(scope)
      .then((list) => {
        if (current)
          setInsertions(new Map(list.map((of) => [of.id, of.insertion])));
      })
      .catch((error) => {
        console.warn("Failed to read how the end shortcuts insert:", error);
      });
    return () => {
      current = false;
    };
  }, [runsWithoutAccessibility, scope, asked]);

  return insertions;
};
