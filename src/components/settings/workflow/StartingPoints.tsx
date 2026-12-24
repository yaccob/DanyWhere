import React from "react";
import { useTranslation } from "react-i18next";
import type { PreviousWorkflow, Template, WorkflowEditing } from "@/bindings";
import { useScopedState } from "@/hooks/useScopedDraft";
import type { Scope } from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import { Button } from "../../ui/Button";
import { usePreviousState } from "./PreviousState";
import { WorkflowTemplates } from "./WorkflowTemplates";

/**
 * DanyWhere: what "Template …" above the diagram opens: every whole
 * workflow that can take the place of the layer's, each after its question:
 * the templates, the starting picture and the state before the last change.
 * A workflow this build can't change offers only the last.
 */
export const StartingPoints: React.FC<{
  scope: Scope;
  os: OSType;
  editing: WorkflowEditing;
  /** Whether a profile follows the defaults' workflow. */
  follows: boolean;
  previous: PreviousWorkflow | null;
  /** Each true where it took the place. */
  onTemplate: (template: Template) => Promise<boolean>;
  onStartOver: () => Promise<boolean>;
  onPrevious: (previous: PreviousWorkflow) => Promise<boolean>;
  /** One took the place: there is nothing more to choose here. */
  onDone: () => void;
}> = ({
  scope,
  os,
  editing,
  follows,
  previous,
  onTemplate,
  onStartOver,
  onPrevious,
  onDone,
}) => {
  const { t } = useTranslation();
  const [asking, setAsking] = useScopedState(false);
  const done = (change: Promise<boolean>) =>
    void change.then((took) => {
      if (took) onDone();
    });
  const before = usePreviousState(scope, os, previous, (state) =>
    done(onPrevious(state)),
  );
  const isDefaults = scope.kind === "defaults";
  // In a profile the starting picture takes its own entries and its own
  // workflow away (undo can't bring them back, the previous state does), so
  // it asks unless the profile follows the defaults with nothing of its own.
  const ownEntries = editing.own_entries;
  const asksFirst = isDefaults || ownEntries > 0 || !follows;
  const back = { previous: t("settings.workflow.previous.button") };
  const askText = isDefaults
    ? t("settings.workflow.edit.startOverAsk", back)
    : ownEntries > 0
      ? t("settings.workflow.edit.startOverProfileAsk", {
          n: String(ownEntries),
          ...back,
        })
      : t("settings.workflow.edit.startOverProfileWorkflowAsk", back);
  return (
    <div className="space-y-3">
      {editing.editable && (
        <WorkflowTemplates onApply={(template) => done(onTemplate(template))} />
      )}
      <div
        className={`flex flex-wrap items-center gap-2 ${editing.editable ? "border-t border-line pt-3" : ""}`}
      >
        {editing.editable && (
          <Button
            variant="secondary"
            size="sm"
            aria-expanded={asksFirst ? asking : undefined}
            onClick={() =>
              asksFirst ? setAsking(!asking) : done(onStartOver())
            }
          >
            {t("settings.workflow.edit.startOver")}
          </Button>
        )}
        {before.button}
      </div>
      {asking && (
        <div
          className="flex flex-wrap items-center gap-2 text-sm"
          role="alertdialog"
          aria-label={askText}
        >
          <span>{askText}</span>
          <Button
            size="sm"
            onClick={() => {
              setAsking(false);
              done(onStartOver());
            }}
          >
            {isDefaults
              ? t("settings.workflow.edit.startOverYes")
              : t("settings.workflow.edit.startOverProfileYes")}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            onClick={() => setAsking(false)}
          >
            {t("settings.workflow.edit.cancel")}
          </Button>
        </div>
      )}
      {before.question}
    </div>
  );
};
