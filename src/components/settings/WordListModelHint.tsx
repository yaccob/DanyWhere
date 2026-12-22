import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type CheckAsks,
  type WordListRecognition,
} from "../../bindings";
import { type Scope } from "../../lib/profileScope";
import { useAskedScope } from "../../hooks/useAskedScope";
import { useModelStore } from "../../stores/modelStore";
import { usePostProcessSetupStore } from "../../stores/postProcessSetupStore";
import { useSettings } from "../../hooks/useSettings";
import { getTranslatedModelName } from "../../lib/utils/modelTranslation";
import { providerName } from "../../lib/displayNames";
import { scopePage } from "../../lib/navigation";
import { postProcessingOn } from "../../lib/endKeys";
import { Button } from "../ui/Button";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { pickModel, useChosenModel, usePlace } from "./models/modelEntries";
import {
  useOpenLocation,
  useSettingsScope,
} from "./profiles/scope/SettingsScope";
import {
  checkOffered,
  postProcessingGetsWordLists,
  wordListModelLine,
} from "./wordListModelLine";

/** The catalog model the word lists offer instead of one without
 * vocabulary: it takes them while it recognizes speech. */
export const VOCABULARY_MODEL_ID = "whisper-large-v3-turbo";

/** DanyWhere: what the backend answers for the page's scope now (a
 * command taking the scope), asked again when the settings change and
 * when the place of a dictation does (a sign-in, the server reached);
 * `null` until it answered. */
const useAskedInScope = <T,>(ask: (scope: Scope) => Promise<T>): T | null => {
  const { scope, settings, placeChanged } = useAskedScope();
  const key = JSON.stringify(scope);
  const [answer, setAnswer] = useState<T | null>(null);
  useEffect(() => {
    let current = true;
    void ask(JSON.parse(key) as Scope).then((next) => {
      if (current) setAnswer(next);
    });
    return () => {
      current = false;
    };
    // `ask` is a command of the bindings, the same at every render.
  }, [key, settings, placeChanged]);
  return answer;
};

/** DanyWhere: whom the LLM check asks in the page's scope now, as a
 * dictation there would have it asked: the backend's one rule
 * (`word_list_check::whom`, the command `get_word_list_check_asks`), with
 * the server's offer and whether it transcribes the scope's model. Outside
 * a scope, for the values in use. */
const useCheckAsks = (): CheckAsks | null =>
  useAskedInScope(commands.getWordListCheckAsks);

/** DanyWhere (user, 2026-12-22): whether the recognition of a dictation in
 * the page's scope gets the word lists on the way it takes now, and
 * whether the scope has words (`word_list_recognition`, the command
 * `get_word_list_recognition`); `null` until it answered and where nothing
 * transcribes a dictation now. */
const useRecognition = (): WordListRecognition | null =>
  useAskedInScope(commands.getWordListRecognition);

/** The speech model of the page's scope (the defaults' or a profile's),
 * what the word lists do with it on the way a dictation takes now, and
 * whom the LLM check asks there. The two don't hang on the same value: a
 * model of a DanyWhere server's own post-processes with the word lists
 * without any provider (`postProcessingGetsWordLists`), while the LLM
 * check asks whom the backend's rule names (`useCheckAsks`): the scope's
 * provider, or the server that post-processes or transcribes the
 * dictation. The lists have an effect where either of them takes them. */
const useWordListModel = () => {
  const { t } = useTranslation();
  const models = useModelStore((s) => s.models);
  const chosen = useChosenModel();
  const { settings } = useSettings();
  const asks = useCheckAsks();
  const recognition = useRecognition();
  const info = models.find((m) => m.id === chosen);
  const model = info && {
    name: getTranslatedModelName(info, t),
    supports_vocabulary: info.supports_vocabulary,
  };
  const checkAsksSomebody =
    asks?.kind === "provider" || asks?.kind === "server";
  const line = wordListModelLine(
    model,
    recognition,
    postProcessingGetsWordLists(settings) || checkAsksSomebody,
  );
  return {
    line,
    asks,
    recognition,
    checkShown: checkOffered(model, recognition),
  };
};

/** DanyWhere: under the word lists' heading, whether the recognition of a
 * dictation in the page's scope gets the word lists on the way it takes
 * now (user, 2026-12-22): it uses them; or, where the scope has words, it
 * doesn't get them and leaves them to post-processing as known terms and
 * the LLM check, or without anybody for that leaves them without effect,
 * or nothing says whether it gets them. Where it doesn't, the way to a
 * model that does and, without a provider, to setting one up (sidecar
 * qa/2026-11-24_0130_wortlisten-llm-pruefung.md, point 7). */
export const WordListModelHint: React.FC = () => {
  const { t } = useTranslation();
  const { line, recognition } = useWordListModel();
  if (!line) return null;
  const warns = line.state === "postProcessing" || line.state === "noEffect";
  return (
    <>
      <p className="text-xs text-ink-3 mt-1">
        {t(line.key, { model: line.model })}
      </p>
      {warns && (
        <WordListModelActions
          offerSetUp={line.state === "noEffect"}
          // A DanyWhere server hands no model the word lists, Whisper
          // neither: switching to it there would change nothing.
          offerSwitch={recognition?.by !== "danywhere_server"}
        />
      )}
    </>
  );
};

/** "Set Up Post-Processing" (without a provider) and the switch to the
 * model that takes the word lists, when the app offers it. */
const WordListModelActions: React.FC<{
  offerSetUp: boolean;
  offerSwitch: boolean;
}> = ({ offerSetUp, offerSwitch }) => {
  const { t } = useTranslation();
  const scope = useSettingsScope();
  const openLocation = useOpenLocation();
  const { getSetting, updateSetting } = useSettings();
  const vocabularyModel = useModelStore((s) =>
    s.models.find((m) => m.id === VOCABULARY_MODEL_ID),
  );
  const place = usePlace(VOCABULARY_MODEL_ID);
  const percentage = useModelStore(
    (s) => s.downloadProgress[VOCABULARY_MODEL_ID]?.percentage ?? 0,
  );

  const showSetUp = offerSetUp && scope !== null && openLocation !== null;
  const showSwitch =
    offerSwitch && vocabularyModel?.supports_vocabulary === true;
  if (!showSetUp && !showSwitch) return null;

  // Post Process shows only while the scope may post-process, so setting
  // it up leaves "never" there first, for the mode out of the box.
  const setUp = async () => {
    if (!scope || !openLocation) return;
    if (
      !postProcessingOn({ post_process_mode: getSetting("post_process_mode") })
    ) {
      await updateSetting("post_process_mode", "with_instruction_key");
    }
    // DanyWhere: the defaults' page opens on the setup's questions, also
    // when it was put off with "Later" (qa 2026-11-26_2250, 4.5). A
    // profile's page has no setup, so they aren't left open for the
    // defaults' (D, N15).
    if (scope.kind === "defaults") {
      usePostProcessSetupStore.getState().openQuestions();
    }
    openLocation(scopePage(scope, "postprocessing"));
  };

  const switchLabel = (): string => {
    switch (place) {
      case "downloading":
        return t("modelSelector.downloading", {
          percentage: Math.round(percentage),
        });
      case "checking":
        return t("modelSelector.verifyingGeneric");
      case "loading":
        return t("modelSelector.loadingGeneric");
      default:
        return t("settings.advanced.wordLists.switchModel", {
          model: vocabularyModel
            ? getTranslatedModelName(vocabularyModel, t)
            : "",
        });
    }
  };
  const busy =
    place === "downloading" || place === "checking" || place === "loading";

  return (
    <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-2">
      {showSetUp && (
        <Button variant="secondary" size="sm" onClick={() => void setUp()}>
          {t("settings.advanced.wordLists.setUpPostProcessing")}
        </Button>
      )}
      {showSwitch && (
        <span className="inline-flex flex-wrap items-center gap-x-2 gap-y-1">
          <Button
            variant="secondary"
            size="sm"
            disabled={busy}
            onClick={() => pickModel(VOCABULARY_MODEL_ID, scope)}
          >
            {switchLabel()}
          </Button>
          <span className="text-xs text-ink-3">
            {t("settings.advanced.wordLists.switchModelNote")}
          </span>
        </span>
      )}
    </div>
  );
};

interface WordListLlmCheckProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

/** DanyWhere: the switch `word_list_llm_check`, shown while the scope's
 * speech model takes no vocabulary: a word that resembles a word list
 * entry in a dictation without post-processing goes to the LLM, which
 * confirms or rejects the entry. Its note says whom the backend's rule
 * asks (`useCheckAsks`): the scope's provider, or the language model of the
 * server that post-processes or transcribes the dictation; or why nobody:
 * post-processing "never", Apple Intelligence, a server too old for the
 * check beside a provider the person keeps out, nothing set up. */
export const WordListLlmCheck: React.FC<WordListLlmCheckProps> = React.memo(
  ({ descriptionMode = "inline", grouped = false }) => {
    const { t } = useTranslation();
    const { getSetting, updateSetting, isUpdating, settings } = useSettings();
    const { checkShown, asks } = useWordListModel();
    if (!checkShown) return null;
    const enabled = getSetting("word_list_llm_check") ?? false;
    const ready = asks?.kind === "provider" || asks?.kind === "server";
    const provider = (id: string) => {
      const known = settings?.post_process_providers?.find((p) => p.id === id);
      return providerName(known ?? { id, label: id }, t);
    };

    const description = (() => {
      switch (asks?.kind) {
        case "provider":
          return t("settings.advanced.wordLists.llmCheckDescription", {
            provider: provider(asks.provider_id),
          });
        case "server":
          // A server that hands the dictation on (a DanyWhere server; the
          // service hands nothing on): it and the provider behind it, with
          // the key that goes along.
          if (asks.provider_id) {
            return t(
              "settings.advanced.wordLists.llmCheckDescriptionServerForward",
              { server: asks.name, provider: provider(asks.provider_id) },
            );
          }
          return asks.own_service
            ? t("settings.advanced.wordLists.llmCheckDescriptionOwnServer")
            : t("settings.advanced.wordLists.llmCheckDescriptionServer", {
                server: asks.name,
              });
        case "unsupported":
          return t("settings.advanced.wordLists.llmCheckNotWith", {
            provider: provider(asks.provider_id),
          });
        case "server_cant_check":
          // An older server, while the person keeps the text where the
          // server can't: why nobody checks, and the two ways out.
          return t("settings.advanced.wordLists.llmCheckServerTooOld", {
            server: asks.name,
            page: t("sidebar.server"),
            fallback: t(
              "settings.advanced.serverPostProcessing.fallback.label",
            ),
            choice: t(
              "settings.advanced.serverPostProcessing.fallback.profileProvider",
            ),
            provider: provider(asks.provider_id),
          });
        case "never":
          return t("settings.advanced.wordLists.llmCheckNever", {
            mode: t("settings.postProcessing.mode.options.never"),
          });
        default:
          return t("settings.advanced.wordLists.llmCheckNeedsModel");
      }
    })();

    return (
      <ToggleSwitch
        checked={enabled}
        onChange={(next) => updateSetting("word_list_llm_check", next)}
        isUpdating={isUpdating("word_list_llm_check")}
        // A switch that is on can always be turned off.
        disabled={!ready && !enabled}
        label={t("settings.advanced.wordLists.llmCheckTitle")}
        description={description}
        descriptionMode={descriptionMode}
        grouped={grouped}
      />
    );
  },
);
