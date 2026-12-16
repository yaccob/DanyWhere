import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type PostProcessGoes, type TextTo } from "@/bindings";
import { useAskedScope } from "@/hooks/useAskedScope";
import {
  inARow,
  nameCheckSentence,
  postProcessSentence,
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
 * Post Process and in the setup: who really gets a dictation's text for
 * post-processing with what is set now, in the page's scope (a profile's
 * page asks with that profile's values, outside one the profile in use):
 * the provider chosen, with the country of its company where it can be
 * said ("Your dictations go to OpenAI, United States, for
 * post-processing."), that it stays on this computer, or the server that
 * does it instead, with the provider of the way back where that is on
 * (`danywhere_core::words_go::post_process_goes`, the rule the tray's line
 * follows). Nothing shows before the answer came. Where the check of the
 * word lists' names goes through a server instead, a second sentence names
 * it (`get_name_check_server`, asked in the same scope as the page Word
 * Lists asks). Both are asked again whenever the answer can have changed:
 * the provider, the scope, any setting, the server's link.
 */
export const WhereTextGoes: React.FC<WhereTextGoesProps> = ({
  providerId,
  revision,
}) => {
  const { t, i18n } = useTranslation();
  const { scope, settings, placeChanged } = useAskedScope();
  const scopeKey = JSON.stringify(scope);
  // With the provider it answers for: another provider shows nothing
  // until its own answer came.
  const [answer, setAnswer] = useState<{
    providerId: string;
    goes: PostProcessGoes;
    nameCheck: TextTo | null;
  }>();

  useEffect(() => {
    let current = true;
    const scope = JSON.parse(scopeKey);
    Promise.resolve()
      .then(() =>
        Promise.all([
          commands.getPostProcessGoes(scope, providerId),
          commands.getNameCheckServer(scope),
        ]),
      )
      .then(([goes, nameCheck]) => {
        if (current) {
          setAnswer({ providerId, goes, nameCheck: nameCheck ?? null });
        }
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [providerId, revision, scopeKey, settings, placeChanged]);

  // Nothing before the answer came, or where none came (a run without the
  // backend).
  if (!answer?.goes || answer.providerId !== providerId) return null;
  return (
    <p className="text-xs text-pretty text-ink-3" data-where-text-goes>
      {inARow(
        [
          postProcessSentence(answer.goes, t, i18n.language),
          nameCheckSentence(answer.nameCheck, t, i18n.language),
        ].filter((sentence): sentence is string => sentence !== null),
      )}
    </p>
  );
};
