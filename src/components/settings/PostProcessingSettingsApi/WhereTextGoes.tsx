import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type Recipient } from "@/bindings";
import { providerSentence } from "@/lib/whereTextGoes";

interface WhereTextGoesProps {
  /** The provider chosen. */
  providerId: string;
  /** Changes whenever whom the provider reaches may have changed (the
   * address of "Custom"), so the sentence is asked again. */
  revision?: string;
}

/**
 * DanyWhere: one sentence below the choice of the provider, on the page
 * Post Process and in the setup: where post-processing with it sends a
 * dictation, with the country of the company where it can be said ("Your
 * dictations go to OpenAI, United States, for post-processing."), or that
 * it stays on this computer. Whom it names is the backend's answer
 * (`danywhere_core::words_go::provider_recipient`), the same that decides
 * the tray's line; nothing shows before it came.
 */
export const WhereTextGoes: React.FC<WhereTextGoesProps> = ({
  providerId,
  revision,
}) => {
  const { t, i18n } = useTranslation();
  const [answer, setAnswer] = useState<{ recipient: Recipient | null }>();

  useEffect(() => {
    let current = true;
    setAnswer(undefined);
    Promise.resolve()
      .then(() => commands.getPostProcessRecipient(providerId))
      .then((recipient) => {
        if (current) setAnswer({ recipient: recipient ?? null });
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [providerId, revision]);

  if (!answer) return null;
  return (
    <p className="text-xs text-pretty text-ink-3" data-where-text-goes>
      {providerSentence(answer.recipient, t, i18n.language)}
    </p>
  );
};
