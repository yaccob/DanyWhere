// DanyWhere: the templates on the page "Workflow" (the three simple
// proposals for beginners), each a whole workflow with this system's keys
// and ⌃⇧I for a spoken instruction from rest
// (`danywhere_core::workflow::templates`). A template replaces the layer's
// workflow only after the page asked; the workflow's defaults stay.
import React from "react";
import { useTranslation } from "react-i18next";
import type { Template } from "@/bindings";
import { useScopedState } from "@/hooks/useScopedDraft";
import { Button } from "../../ui/Button";

export const TEMPLATES: Template[] = [
  "one_key_as_spoken",
  "one_key_tap_post_processes",
  "separate_keys",
];

interface Props {
  /** Applies `template` once the person said yes. */
  onApply: (template: Template) => void;
}

export const WorkflowTemplates: React.FC<Props> = ({ onApply }) => {
  const { t } = useTranslation();
  const [asked, setAsked] = useScopedState<Template | null>(null);
  const nameOf = (template: Template) =>
    t(`settings.workflow.templates.names.${template}`);
  const headingId = "workflow-templates-heading";
  return (
    <div className="space-y-2">
      <div role="group" aria-labelledby={headingId} className="space-y-2">
        <p id={headingId} className="font-semibold text-sm">
          {t("settings.workflow.templates.heading")}
        </p>
        <p className="text-sm text-ink-2">
          {t("settings.workflow.templates.intro", {
            onRequest: t(
              "settings.postProcessing.mode.options.withInstructionKey",
            ),
          })}
        </p>
        <div className="flex flex-col items-start gap-1">
          {TEMPLATES.map((template) => (
            <Button
              key={template}
              variant="secondary"
              size="sm"
              className="text-start"
              aria-pressed={asked === template}
              onClick={() => setAsked(template)}
            >
              {nameOf(template)}
            </Button>
          ))}
        </div>
      </div>
      {asked && (
        <div
          className="flex flex-wrap items-center gap-2 text-sm"
          role="alertdialog"
          aria-label={t("settings.workflow.templates.ask", {
            name: nameOf(asked),
          })}
        >
          <span>
            {t("settings.workflow.templates.ask", { name: nameOf(asked) })}
          </span>
          <Button
            size="sm"
            onClick={() => {
              setAsked(null);
              onApply(asked);
            }}
          >
            {t("settings.workflow.templates.yes")}
          </Button>
          <Button variant="secondary" size="sm" onClick={() => setAsked(null)}>
            {t("settings.workflow.edit.cancel")}
          </Button>
        </div>
      )}
    </div>
  );
};
