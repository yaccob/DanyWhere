import React from "react";
import { useTranslation } from "react-i18next";
import type { PostProcessMode } from "@/bindings";
import { serverModelInUse } from "@/lib/postProcessSetup/serverModel";
import { useSettings } from "../../hooks/useSettings";
import { useSettingRowOverride } from "./profiles/scope/SettingsScope";

/** The choices in their order, by the key of their label and sentence. */
const MODES: ReadonlyArray<[PostProcessMode, string]> = [
  ["never", "never"],
  ["with_instruction_key", "withInstructionKey"],
  ["always", "always"],
];

/**
 * DanyWhere: when a dictation is post-processed, per profile (qa
 * 2026-11-26_1841, decision: variant b; 2026-11-26_1810, "Schnittstelle
 * Phase 2"), where Handy's switch "Post Processing" was. Never: nothing
 * goes to a provider and instruction shortcuts aren't taken. With
 * Instruction Shortcut (out of the box): only a dictation in which one was
 * pressed. Always: every dictation; an instruction shortcut adds an
 * instruction. A mode not known shows as Never, which is what the backend
 * treats it as.
 *
 * Since sidecar qa 2026-12-02_2350 (V4) it is the section "When" at the
 * top of the Post Process page: three buttons instead of a drop-down, with
 * one sentence on the chosen one; the section's title carries the whole
 * description. A deviating profile's row under the defaults shows the
 * profile's name and its buttons, as `SettingContainer` does. While a
 * model of a DanyWhere server's own post-processes (`serverModelInUse`),
 * the sentence says that the server does it (`mode.serverHints`).
 */
export const PostProcessModeSetting: React.FC = React.memo(() => {
  const { t } = useTranslation();
  const { settings, getSetting, updateSetting, isUpdating } = useSettings();
  const override = useSettingRowOverride();
  // DanyWhere (user, 2026-12-08, "93: a"): while a model of a DanyWhere
  // server's own post-processes, the sentence names the server where it
  // names the provider otherwise.
  const hints = serverModelInUse(settings) === null ? "hints" : "serverHints";
  const stored = getSetting("post_process_mode");
  const mode: PostProcessMode = MODES.some(([value]) => value === stored)
    ? (stored as PostProcessMode)
    : "never";
  const busy = isUpdating("post_process_mode");
  const hintKey = MODES.find(([value]) => value === mode)?.[1] ?? "never";

  const buttons = (
    <div
      role="group"
      aria-label={t("settings.postProcessing.mode.title")}
      className="inline-flex flex-wrap gap-0.5 rounded-lg border border-line bg-wash p-0.5"
    >
      {MODES.map(([value, key]) => {
        const chosen = value === mode;
        return (
          <button
            key={value}
            type="button"
            aria-pressed={chosen}
            disabled={busy}
            onClick={() => {
              if (!chosen) void updateSetting("post_process_mode", value);
            }}
            className={`rounded-md px-3 py-1 text-sm transition-colors cursor-pointer disabled:cursor-not-allowed focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary ${
              chosen
                ? "bg-background-ui font-medium text-on-accent shadow-sm"
                : "text-ink-2 hover:bg-background hover:text-text"
            }`}
          >
            {t(`settings.postProcessing.mode.options.${key}`)}
          </button>
        );
      })}
    </div>
  );

  if (override) {
    return (
      <div className="flex flex-wrap items-center justify-between gap-2 min-h-10 py-1">
        <div className="min-w-0 text-sm">{override.title}</div>
        {buttons}
      </div>
    );
  }
  return (
    <div className="space-y-2 px-4 py-3">
      {buttons}
      <p className="m-0 text-xs text-pretty text-ink-3">
        {t(`settings.postProcessing.mode.${hints}.${hintKey}`)}
      </p>
    </div>
  );
});
