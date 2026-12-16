import React from "react";
import { useTranslation } from "react-i18next";
import { Alert } from "../../ui/Alert";
import { hasOldParts } from "@/lib/promptFrame";

// DanyWhere: what the editor says about everything sent around a prompt.
// Every request has one fixed form (`danywhere-core`'s `llm_request.rs`):
// an opening before the prompts, the dictation and what goes along after
// them. It depends on the dictation, so the editor names its parts rather
// than showing it; History's "Show what was sent" shows a request whole.

/** Below the instructions: what goes around them, and a warning while the
 * prompt still has `${output}` or `<transcript>` tags. */
export const PromptFrameTip: React.FC<{ prompt: string }> = ({ prompt }) => {
  const { t } = useTranslation();
  return (
    <>
      {hasOldParts(prompt) && (
        <Alert variant="warning">
          {t("settings.postProcessing.prompts.frame.legacyHint")}
        </Alert>
      )}
      <p className="text-xs text-ink-3">
        {t("settings.postProcessing.prompts.frame.tip")}
      </p>
    </>
  );
};
