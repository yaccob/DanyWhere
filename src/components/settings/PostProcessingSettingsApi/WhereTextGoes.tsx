import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type Recipient, type TextTo } from "@/bindings";
import {
  inARow,
  nameCheckSentence,
  providerSentence,
} from "@/lib/whereTextGoes";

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
 * the tray's line; nothing shows before it came. Where the check of the
 * word lists' names goes through a server instead, a second sentence names
 * it (`get_name_check_server`).
 */
export const WhereTextGoes: React.FC<WhereTextGoesProps> = ({
  providerId,
  revision,
}) => {
  const { t, i18n } = useTranslation();
  const [answer, setAnswer] = useState<{
    recipient: Recipient | null;
    nameCheck: TextTo | null;
  }>();

  useEffect(() => {
    let current = true;
    setAnswer(undefined);
    Promise.resolve()
      .then(() =>
        Promise.all([
          commands.getPostProcessRecipient(providerId),
          commands.getNameCheckServer(),
        ]),
      )
      .then(([recipient, nameCheck]) => {
        if (current) {
          setAnswer({
            recipient: recipient ?? null,
            nameCheck: nameCheck ?? null,
          });
        }
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [providerId, revision]);

  if (!answer) return null;
  return (
    <p className="text-xs text-pretty text-ink-3" data-where-text-goes>
      {inARow(
        [
          providerSentence(answer.recipient, t, i18n.language),
          nameCheckSentence(answer.nameCheck, t, i18n.language),
        ].filter((sentence): sentence is string => sentence !== null),
      )}
    </p>
  );
};
