/**
 * DanyWhere: what the step "Check names" says in the field of a box: whom
 * it asks and, where the text leaves this computer, that it does although
 * the end doesn't post-process, or that nobody is asked, since the speech
 * model takes the word lists itself (`src/lib/checkNames.ts`).
 */
import { modelOf } from "@/lib/modelChoice";
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type CheckAsks } from "@/bindings";
import { useAskedScope } from "@/hooks/useAskedScope";
import { checkNamesWords, type CheckNamesWords } from "@/lib/checkNames";
import type { Scope } from "@/lib/profileScope";
import { getTranslatedModelName } from "@/lib/utils/modelTranslation";
import { useModelStore } from "@/stores/modelStore";
import { useSettingsStore } from "@/stores/settingsStore";

/** Whom "Check names" asks, and where the text leaves this computer
 * although the end doesn't post-process, a hint in yellow; or why it
 * checks nothing. */
export const CheckNamesLines: React.FC<{ words: CheckNamesWords }> = ({
  words,
}) => {
  const { t } = useTranslation();
  if (words.kind === "not")
    return (
      <p className="pl-3 text-ink-2" data-testid="check-names-not">
        {t("settings.workflow.checkNames.notChecking", {
          reason: words.reason,
        })}
      </p>
    );
  return (
    <>
      <p className="pl-3" data-testid="check-names-who">
        {t("settings.workflow.checkNames.goesTo", { who: words.who })}
      </p>
      {words.leaves && (
        <p
          className="pl-3 text-warning"
          role="note"
          data-testid="check-names-sends-text"
        >
          {t("settings.workflow.checkNames.sendsText", { who: words.who })}
        </p>
      )}
    </>
  );
};

/** Whom the check of the names asks in `scope`, or that it asks nobody
 * since the speech model takes the word lists itself: the exit's own model
 * `ownModel`, else the scope's `scopeModel`. Asked again whenever the
 * settings or the place of a dictation change; `null` until the backend
 * answered both. */
export const useCheckNamesWords = (
  scope: Scope,
  ownModel: string | null,
  scopeModel: string,
): CheckNamesWords | null => {
  const { t } = useTranslation();
  const settings = useSettingsStore((s) => s.settings);
  const models = useModelStore((s) => s.models);
  const { placeChanged } = useAskedScope();
  const key = JSON.stringify(scope);
  const [answer, setAnswer] = useState<{
    asks: CheckAsks;
    takesLists: boolean;
  } | null>(null);
  useEffect(() => {
    let current = true;
    const asked = JSON.parse(key) as Scope;
    void Promise.all([
      commands.getWordListCheckAsks(asked),
      commands.getModelTakesWordLists(asked, ownModel),
    ]).then(([asks, takesLists]) => {
      if (current) setAnswer({ asks, takesLists });
    });
    return () => {
      current = false;
    };
  }, [key, ownModel, settings, placeChanged]);
  const id = modelOf(ownModel ?? scopeModel);
  const model = models.find((m) => m.id === id);
  return checkNamesWords(
    answer?.asks ?? null,
    settings?.post_process_providers ?? [],
    t,
    answer?.takesLists ? (model ? getTranslatedModelName(model, t) : id) : null,
  );
};
