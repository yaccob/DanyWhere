import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type PieceRuleView,
  type WorkflowHint,
  type WorkflowLeftOut,
  type WorkflowView,
} from "@/bindings";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { useAskedScope } from "@/hooks/useAskedScope";
import { useOsType } from "@/hooks/useOsType";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { drawView } from "@/lib/workflowDiagram/drawView";
import { workflowColours } from "@/lib/workflowDiagram/appColours";
import type { T } from "@/lib/workflowDiagram/fromView";
import { WorkflowPicture } from "./WorkflowPicture";
import { WorkflowList } from "./WorkflowList";
import { useDarkTheme } from "./useDarkTheme";
import { APP_BINDINGS, PIECE_BINDINGS } from "@/lib/appKeys";
import { useSettingsStore } from "@/stores/settingsStore";
import { useSelectionOnRequest } from "@/hooks/useSelectionOnRequest";

const keysOf = (keys: string, os: OSType, t: T) =>
  formatKeyCombination(keys, os, t);

/** One rule of the pieces as the page says it. */
const ruleLine = (
  t: T,
  kind: "text" | "context",
  rule: PieceRuleView,
): string =>
  t(`settings.workflow.pieces.${kind}`, {
    along: t(
      rule.along
        ? "settings.workflow.pieces.yes"
        : "settings.workflow.pieces.no",
    ),
    after: t(`settings.workflow.pieces.after.${rule.after}`, {
      defaultValue: rule.after,
    }),
  });

/** An entry of the lists left out, in a sentence. */
export const leftOutSentence = (
  entry: WorkflowLeftOut,
  os: OSType,
  t: T,
): string => {
  const list = (name: string) =>
    t(`settings.workflow.leftOut.lists.${name}`, { defaultValue: name });
  switch (entry.kind) {
    case "twice":
      return t("settings.workflow.leftOut.twice", {
        list: list(entry.list),
        keys: keysOf(entry.keys, os, t),
      });
    case "unreadable":
      return t("settings.workflow.leftOut.unreadable", {
        list: list(entry.list),
        keys: entry.keys,
      });
    case "overlap":
      return t("settings.workflow.leftOut.overlap", {
        first: keysOf(entry.first, os, t),
        keys: keysOf(entry.keys, os, t),
      });
    case "other":
      return t("settings.workflow.leftOut.other", { reason: entry.reason });
  }
};

/** A command from outside as it is typed (`model.rs`, `TOGGLE`,
 * `TOGGLE_POST_PROCESS`; `src-tauri/src/cli.rs`). */
const commandAsTyped = (command: string): string =>
  command === "toggle"
    ? "--toggle-transcription"
    : `--${command.split("_").join("-")}`;

/** A hint of the checks, in a sentence: a command's names the command as it
 * is typed, since the diagram doesn't draw it. */
export const hintSentence = (hint: WorkflowHint, os: OSType, t: T): string =>
  t(`settings.workflow.hints.${hint.code}`, {
    keys: hint.keys
      ? keysOf(hint.keys, os, t)
      : hint.command
        ? commandAsTyped(hint.command)
        : "",
    defaultValue: t("settings.workflow.hints.other", { code: hint.code }),
  });

/**
 * DanyWhere: the page "Workflow", for the defaults and each profile: what
 * the layer's keys do, as the diagram the user approved, made by the
 * program from the settings as they are (`get_workflow_view`). Only to
 * look at; nothing can be changed here yet.
 */
export const WorkflowSettings: React.FC = () => {
  const { t } = useTranslation();
  const os = useOsType();
  const dark = useDarkTheme();
  const { scope, settings } = useAskedScope();
  const scopeKey = JSON.stringify(scope);
  const [view, setView] = useState<WorkflowView | null | undefined>(undefined);
  const [drawn, setDrawn] = useState<Drawn | null>(null);
  const [failed, setFailed] = useState(false);
  const [viewFailed, setViewFailed] = useState(false);
  // The shortcuts of the whole app (`danywhere_core::app_keys`) do the same
  // in every circle and end nothing: they stand beside the picture, never
  // in it, each with its keys and name as Application settings name it.
  const bindings = useSettingsStore((state) => state.settings?.bindings);
  const readsSelection = useSelectionOnRequest() !== false;
  const appKeys = APP_BINDINGS.flatMap((id) => {
    const keys = bindings?.[id]?.current_binding?.trim();
    if (!keys) return [];
    const name = t(`settings.general.shortcut.bindings.${id}.name`);
    const line = `${keysOf(keys, os, t)}: ${name}`;
    return [
      !readsSelection && PIECE_BINDINGS.includes(id)
        ? `${line} (${t("settings.general.shortcut.notOnThisSystem")})`
        : line,
    ];
  });

  useEffect(() => {
    let current = true;
    void commands
      .getWorkflowView(JSON.parse(scopeKey))
      .then((answer) => {
        if (!current) return;
        // A view the program couldn't work out is no profile that is gone.
        if (answer.status === "ok") {
          setViewFailed(false);
          setView(answer.data);
        } else {
          setViewFailed(true);
          setView(undefined);
          setDrawn(null);
        }
      })
      .catch(() => {
        if (!current) return;
        setViewFailed(true);
        setView(undefined);
        setDrawn(null);
      });
    return () => {
      current = false;
    };
  }, [scopeKey, settings]);

  useEffect(() => {
    if (!view) return;
    let current = true;
    // The colours as workflow-colors.json in the data folder says them
    // now, read again for each picture (`appColours.ts`).
    workflowColours()
      .then((colours) => {
        if (colours.problems.length)
          console.warn(`workflow-colors.json: ${colours.problems.join("; ")}`);
        return drawView(view, os, t, dark ? colours.dark : colours.light);
      })
      .then((picture) => {
        if (current) {
          setDrawn(picture);
          setFailed(false);
        }
      })
      .catch(() => {
        if (current) setFailed(true);
      });
    return () => {
      current = false;
    };
  }, [view, os, t, dark]);

  const notes: string[] = [];
  if (view) {
    if (view.keys_unheard)
      notes.push(t(`settings.workflow.unheard.${view.keys_unheard}`));
    else if (view.unregistered.length)
      notes.push(t("settings.workflow.unregistered"));
    for (const entry of view.left_out)
      notes.push(leftOutSentence(entry, os, t));
    for (const hint of view.hints) notes.push(hintSentence(hint, os, t));
  }

  return (
    <div className="max-w-5xl w-full mx-auto space-y-6">
      <SettingsGroup
        title={t("settings.workflow.title")}
        description={t("settings.workflow.description")}
      >
        <div className="px-4 py-3 space-y-3">
          {view === null && (
            <p className="text-sm text-ink-2">{t("settings.workflow.none")}</p>
          )}
          {view?.follows_defaults && (
            <p className="text-sm text-ink-2" data-testid="workflow-follows">
              {t("settings.workflow.follows")}
            </p>
          )}
          {view && (
            <div className="text-sm text-ink-2" data-testid="workflow-pieces">
              <p>{t("settings.workflow.pieces.heading")}</p>
              <ul className="list-disc ps-5">
                <li>{ruleLine(t, "text", view.pieces.text)}</li>
                <li>{ruleLine(t, "context", view.pieces.context)}</li>
              </ul>
            </div>
          )}
          {viewFailed && (
            <p className="text-sm text-error">
              {t("settings.workflow.viewFailed")}
            </p>
          )}
          {failed && (
            <p className="text-sm text-error">
              {t("settings.workflow.failed")}
            </p>
          )}
          {view && !drawn && !failed && (
            <p className="text-sm text-ink-3">
              {t("settings.workflow.drawing.busy")}
            </p>
          )}
          {view && drawn && (
            <WorkflowPicture
              svg={drawn.svg}
              width={drawn.width}
              height={drawn.height}
              label={t("settings.workflow.picture.label")}
            />
          )}
          {view && (
            <ul
              className="text-sm text-ink-2 space-y-1"
              data-testid="workflow-notes"
            >
              {notes.map((note, i) => (
                <li key={i}>{note}</li>
              ))}
              <li>{t("settings.workflow.commands")}</li>
            </ul>
          )}
          {view && appKeys.length > 0 && (
            <div className="text-sm text-ink-2" data-testid="workflow-app-keys">
              <p>{t("settings.general.appShortcuts")}</p>
              <ul className="list-disc ps-5">
                {appKeys.map((line) => (
                  <li key={line}>{line}</li>
                ))}
              </ul>
            </div>
          )}
          {drawn && <WorkflowList drawn={drawn} />}
        </div>
      </SettingsGroup>
    </div>
  );
};
