import React, { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type PostProcessMode } from "@/bindings";
import { serverModelInUse } from "@/lib/postProcessSetup/serverModel";
import { useSettings } from "../../hooks/useSettings";
import {
  useSettingRowOverride,
  useSettingsScope,
} from "./profiles/scope/SettingsScope";
import { ScopedSetting } from "./profiles/scope/ScopedSetting";
import { InfoTooltip, SettingsGroup } from "@/components/ui";

/** The choices in their order, by the key of their label and sentence. */
const MODES: ReadonlyArray<[PostProcessMode, string]> = [
  ["never", "never"],
  ["with_instruction_key", "withInstructionKey"],
  ["always", "always"],
];

/** The choice of the page's defaults or profile, with the key of its label;
 * one not known counts as Never, which is what the backend treats it as. */
export const usePostProcessMode = (): {
  mode: PostProcessMode;
  name: string;
} => {
  const { getSetting } = useSettings();
  const stored = getSetting("post_process_mode");
  const [mode, name] = MODES.find(([value]) => value === stored) ?? MODES[0];
  return { mode, name };
};

/** The choices the page's workflow can't take, since the person changed it:
 * they are made in its boxes. */
const useNotFitting = (): PostProcessMode[] => {
  const scope = useSettingsScope();
  const { settings } = useSettings();
  const [modes, setModes] = useState<PostProcessMode[]>([]);
  const scopeKey = scope && JSON.stringify(scope);
  useEffect(() => {
    if (scopeKey === null) return;
    let shown = true;
    // A choice made all the same is turned down with the same sentence.
    void commands
      .getPostProcessModesNotFitting(JSON.parse(scopeKey))
      .then((answer) => {
        if (shown) setModes(answer.status === "ok" ? answer.data : []);
      })
      .catch(() => {});
    return () => {
      shown = false;
    };
  }, [scopeKey, settings]);
  return modes;
};

/**
 * DanyWhere: when a dictation is post-processed, per profile (qa
 * 2026-11-26_1841, decision: variant b; 2026-11-26_1810, "Schnittstelle
 * Phase 2"), where Handy's switch "Post Processing" was. Never: nothing
 * goes to a provider and instruction shortcuts aren't taken. With
 * Instruction Shortcut (out of the box): only a dictation in which one was
 * pressed. Always: every dictation but one whose end in the workflow has no
 * such step; an instruction shortcut adds an instruction. A mode not known shows as Never, which is what the backend
 * treats it as.
 *
 * Since sidecar qa 2026-12-02_2350 (V4) it is the section "When" at the
 * top of the Post Process page: three buttons instead of a drop-down, with
 * one sentence on the chosen one; the section's title carries the whole
 * description. A deviating profile's row under the defaults shows the
 * profile's name and its buttons, as `SettingContainer` does. While a
 * model of a DanyWhere server's own post-processes (`serverModelInUse`),
 * the sentence says that the server does it (`mode.serverHints`).
 * A choice that a workflow the person changed can't take isn't offered, and a
 * sentence says where it is made instead (`useNotFitting`).
 */
export const PostProcessModeSetting: React.FC = React.memo(() => {
  const { t, i18n } = useTranslation();
  const { settings, updateSetting, isUpdating } = useSettings();
  const override = useSettingRowOverride();
  // DanyWhere (user, 2026-12-08, "93: a"): while a model of a DanyWhere
  // server's own post-processes, the sentence names the server where it
  // names the provider otherwise.
  const hints = serverModelInUse(settings) === null ? "hints" : "serverHints";
  const { mode, name: hintKey } = usePostProcessMode();
  const busy = isUpdating("post_process_mode");
  const notFitting = useNotFitting();
  const staysId = useId();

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
            aria-describedby={
              !chosen && notFitting.includes(value) ? staysId : undefined
            }
            disabled={busy || (!chosen && notFitting.includes(value))}
            onClick={() => {
              if (!chosen) void updateSetting("post_process_mode", value);
            }}
            className={`rounded-md px-3 py-1 text-sm transition-colors cursor-pointer disabled:cursor-not-allowed disabled:opacity-60 focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary ${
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

  const others = MODES.filter(
    ([value]) => value !== mode && notFitting.includes(value),
  );
  // "Never" takes no spoken instruction; for any other the boxes say it.
  const named = others.filter(([value]) => value !== "never");
  const stays = others.length > 0 && (
    <p id={staysId} className="m-0 text-xs text-pretty text-ink-3">
      {[
        ...(others.length > named.length
          ? [t("settings.workflow.stays.never")]
          : []),
        ...(named.length > 0
          ? [
              t("settings.workflow.stays.modes", {
                modes: new Intl.ListFormat(i18n.language, {
                  type: "conjunction",
                }).format(
                  named.map(([, key]) =>
                    t(`settings.postProcessing.mode.options.${key}`),
                  ),
                ),
              }),
            ]
          : []),
      ].join(" ")}
    </p>
  );

  if (override) {
    return (
      <div className="py-1">
        <div className="flex flex-wrap items-center justify-between gap-2 min-h-8">
          <div className="min-w-0 text-sm">{override.title}</div>
          {buttons}
        </div>
        {stays}
      </div>
    );
  }
  return (
    <div className="space-y-2 px-4 py-3">
      {buttons}
      <p className="m-0 text-xs text-pretty text-ink-3">
        {t(`settings.postProcessing.mode.${hints}.${hintKey}`)}
      </p>
      {stays}
    </div>
  );
});

/**
 * DanyWhere: the section "When" with the mode, in what a button above the
 * diagram on the page Workflow opens (`WorkflowBar`), since
 * the page Post Process gave the workflow's settings up: the workflow's
 * ends read it as the lists do (an end or an instruction with
 * "post-process", every dictation, or none). Its title's info names what
 * each choice does, the server where a model of a server's own
 * post-processes.
 */
export const PostProcessWhen: React.FC = () => {
  const { t } = useTranslation();
  const { settings } = useSettings();
  const info =
    serverModelInUse(settings) === null
      ? t("settings.postProcessing.mode.description")
      : t("settings.postProcessing.mode.serverDescription");
  return (
    <SettingsGroup
      title={t("settings.postProcessing.sections.when")}
      titleAction={<InfoTooltip text={info} />}
    >
      <ScopedSetting field="post_process_mode">
        <PostProcessModeSetting />
      </ScopedSetting>
    </SettingsGroup>
  );
};
