import React, { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { commands, type RecognitionState, type Unavailable } from "@/bindings";
import { getTranslatedModelName } from "@/lib/utils/modelTranslation";
import { useModelStore } from "@/stores/modelStore";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useSettings } from "../../hooks/useSettings";

interface RecognitionThroughSharplightProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
  /** How often the row asks again while Sharplight is being prepared. */
  recheckMs?: number;
}

/** What a row of a switch that hands speech models to Sharplight is. */
export interface SharplightSwitchProps
  extends RecognitionThroughSharplightProps {
  /** The application's setting the switch writes. */
  setting: "recognition_through_sharplight" | "whisper_through_sharplight";
  /** Where the row's own texts are: `title`, `description`, `otherModel`. */
  texts: string;
  /** Why Sharplight wouldn't take the model on this switch. */
  reasonOf: (state: RecognitionState) => Unavailable | null;
  /**
   * Whether the model, which isn't this switch's, waits for another switch
   * of this kind. The row then says nothing of it: its own words for another
   * model (`otherModel`) may say what only holds without that other switch.
   */
  elsewhere?: (state: RecognitionState) => boolean;
  /**
   * The key of the sentence the row adds where Sharplight's recognition
   * hasn't run on this kind of computer yet (`tried_here`), if it has one.
   */
  untried?: string | null;
}

const TEXTS = "settings.advanced.sharplightRecognition";

/**
 * Why Sharplight doesn't take the model, as the text key of its reason. The
 * reasons are the same sentences under every such switch, so they are the
 * first row's; only a model that isn't the switch's (`other_model`) is said
 * in the row's own words.
 */
const REASON_TEXT: Record<Exclude<Unavailable, "other_model">, string> = {
  not_this_computer: `${TEXTS}.notThisComputer`,
  no_helper: `${TEXTS}.noHelper`,
  file_refused: `${TEXTS}.fileRefused`,
  not_prepared: `${TEXTS}.preparing`,
  failing: `${TEXTS}.failing`,
};

/** The reasons nothing in the app changes: the switch then can't go on. */
const NOT_HERE: Unavailable[] = ["not_this_computer", "no_helper"];

/** The texts that name the model: without its name they aren't said. */
const NAMES_MODEL = [
  "inSharplight",
  "next",
  "inWorker",
  "inServer",
  "preparing",
  "otherModel",
  "fileRefused",
];

/**
 * The line under the switch for what the backend says: which engine has the
 * model or will take it, or why Sharplight doesn't. A DanyWhere server that
 * holds the model comes before all of that: this computer then loads
 * nothing, whatever Sharplight could do here. A model that isn't the
 * switch's is said to be none of its own, also while Sharplight holds it on
 * another switch, or not at all (`silent`). Of its own models, one
 * Sharplight already holds counts, whatever it would say of the next load.
 * Switched off, only what no switch changes is said.
 */
const lineFor = (
  reason: Unavailable | null,
  holding: RecognitionState["holding"],
  enabled: boolean,
  own: string,
  silent: boolean,
): string | null => {
  if (!enabled) {
    return reason !== null &&
      reason !== "other_model" &&
      NOT_HERE.includes(reason)
      ? REASON_TEXT[reason]
      : null;
  }
  if (holding === "server") return `${TEXTS}.inServer`;
  if (reason === "other_model") return silent ? null : `${own}.otherModel`;
  if (holding === "sharplight") return `${TEXTS}.inSharplight`;
  if (reason !== null) return REASON_TEXT[reason];
  // After a run Sharplight failed, or loaded before the switch went on:
  // the worker keeps the model until it is loaded again.
  return holding === "worker" ? `${TEXTS}.inWorker` : `${TEXTS}.next`;
};

/** DanyWhere: a switch of the application's that hands speech models to the
 * engine Sharplight instead of transcribe.cpp, among the experimental
 * settings of the Debug page (`danywhere_core::recognition`). It is on as
 * DanyWhere comes where Sharplight's recognition has run, and the way back to
 * transcribe.cpp for as long as that is in the package: the row says so
 * after whatever else it says (`wayBack`), except where Sharplight can
 * never run. Whatever Sharplight can't do, transcribe.cpp does as before,
 * without a word, so the row says what holds now: which engine has the
 * model, or why Sharplight doesn't take it. No event tells that; the row
 * asks when it opens, when the switch changes, when the model's state
 * changes, and again and again while Sharplight is being prepared in the
 * background. */
export const SharplightSwitch: React.FC<SharplightSwitchProps> = React.memo(
  ({
    setting,
    texts,
    reasonOf,
    elsewhere,
    untried = null,
    descriptionMode = "tooltip",
    grouped = false,
    recheckMs = 2000,
  }) => {
    const { t } = useTranslation();
    const { getSetting, updateSetting, isUpdating } = useSettings();
    const enabled = getSetting(setting) ?? false;
    const [state, setState] = useState<RecognitionState | null>(null);
    const [asked, setAsked] = useState(0);
    const model = useModelStore((s) =>
      s.models.find((listed) => listed.id === state?.model_id),
    );

    // A model loaded, let go or failed to load: the answer may be another.
    useEffect(() => {
      const unlisten = listen("model-state-changed", () =>
        setAsked((count) => count + 1),
      );
      return () => {
        void unlisten.then((stop) => stop());
      };
    }, []);

    useEffect(() => {
      let current = true;
      let again: ReturnType<typeof setTimeout> | undefined;
      commands
        .getRecognitionState()
        .then((now) => {
          if (!current) return;
          setState(now);
          // The preparation runs in the background once the switch is on:
          // ask until it is done.
          if (reasonOf(now) === "not_prepared" && enabled) {
            again = setTimeout(() => setAsked((count) => count + 1), recheckMs);
          }
        })
        .catch(() => {
          // Without an answer the row shows its description.
        });
      return () => {
        current = false;
        clearTimeout(again);
      };
    }, [enabled, asked, recheckMs, reasonOf]);

    const reason = state ? reasonOf(state) : null;
    const silent = state !== null && (elsewhere?.(state) ?? false);
    const said = state
      ? lineFor(reason, state.holding, enabled, texts, silent)
      : null;
    // A model the app doesn't list has no name to say.
    const namesModel =
      said !== null && NAMES_MODEL.some((key) => said.endsWith(`.${key}`));
    const line = namesModel && !model ? null : said;
    const name = model ? getTranslatedModelName(model, t) : "";
    // Where Sharplight can never run there is nothing to go back from.
    const never = reason !== null && NOT_HERE.includes(reason);
    // Who has it on where nobody has tried it yet is the first to try: said
    // of a model of the switch's own that this computer runs or will run.
    const firstToTry =
      untried !== null &&
      line !== null &&
      !never &&
      reason !== "other_model" &&
      state !== null &&
      state.holding !== "server" &&
      !state.tried_here;
    const sentences = [
      line ? t(line, { model: name }) : t(`${texts}.description`),
      ...(never ? [] : [t(`${TEXTS}.wayBack`)]),
      ...(firstToTry ? [t(untried)] : []),
    ];

    return (
      <ToggleSwitch
        checked={enabled}
        onChange={(next) => updateSetting(setting, next)}
        isUpdating={isUpdating(setting)}
        // A switch that is on can always be turned off.
        disabled={never && !enabled}
        label={t(`${texts}.title`)}
        description={sentences.join(" ")}
        // What holds now is said in the row: a tooltip would hide it.
        descriptionMode={line ? "inline" : descriptionMode}
        grouped={grouped}
      />
    );
  },
);

const measuredReason = (state: RecognitionState) => state.unavailable;

// A Whisper model waits for "Whisper with Sharplight": that row speaks of it.
const waitsForWhisper = (state: RecognitionState) =>
  state.whisper_unavailable !== "other_model";

/** DanyWhere: the switch `recognition_through_sharplight`: Sharplight turns
 * a recording into text for the speech models the backend's table names on
 * this kind of computer, those it was measured to be at least as good
 * with. */
export const RecognitionThroughSharplight: React.FC<RecognitionThroughSharplightProps> =
  React.memo((props) => (
    <SharplightSwitch
      setting="recognition_through_sharplight"
      texts={TEXTS}
      reasonOf={measuredReason}
      elsewhere={waitsForWhisper}
      {...props}
    />
  ));
