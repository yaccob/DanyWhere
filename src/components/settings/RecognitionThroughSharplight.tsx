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

const TEXTS = "settings.advanced.sharplightRecognition";

/** Why Sharplight doesn't take the model, as the text key of its reason. */
const REASON_TEXT: Record<Unavailable, string> = {
  not_this_computer: `${TEXTS}.notThisComputer`,
  no_helper: `${TEXTS}.noHelper`,
  other_model: `${TEXTS}.otherModel`,
  not_prepared: `${TEXTS}.preparing`,
  failing: `${TEXTS}.failing`,
};

/** The reasons nothing in the app changes: the switch then can't go on. */
const NOT_HERE: Unavailable[] = ["not_this_computer", "no_helper"];

/** The texts that name the model: without its name they aren't said. */
const NAMES_MODEL = new Set([
  `${TEXTS}.inSharplight`,
  `${TEXTS}.next`,
  `${TEXTS}.inWorker`,
  `${TEXTS}.inServer`,
  `${TEXTS}.otherModel`,
  `${TEXTS}.preparing`,
]);

/**
 * The line under the switch for what the backend says: which engine has the
 * model or will take it, or why Sharplight doesn't. A DanyWhere server that
 * holds the model comes before all of that: this computer then loads
 * nothing, whatever Sharplight could do here. A model Sharplight already
 * holds counts, whatever it would say of the next load. Switched off, only
 * what no switch changes is said.
 */
const lineFor = (state: RecognitionState, enabled: boolean): string | null => {
  const { unavailable, holding } = state;
  if (!enabled) {
    return unavailable !== null && NOT_HERE.includes(unavailable)
      ? REASON_TEXT[unavailable]
      : null;
  }
  if (holding === "server") return `${TEXTS}.inServer`;
  if (holding === "sharplight") return `${TEXTS}.inSharplight`;
  if (unavailable !== null) return REASON_TEXT[unavailable];
  // After a run Sharplight failed, or loaded before the switch went on:
  // the worker keeps the model until it is loaded again.
  return holding === "worker" ? `${TEXTS}.inWorker` : `${TEXTS}.next`;
};

/** DanyWhere: the switch `recognition_through_sharplight`, the
 * application's, among the experimental settings of the Debug page. With it
 * the engine Sharplight turns a recording into text instead of
 * transcribe.cpp, for the speech models the backend's table names on this
 * kind of computer (`danywhere_core::recognition`). Whatever Sharplight
 * can't do, transcribe.cpp does as before, without a word, so the row says
 * what holds now: which engine has the model, or why Sharplight doesn't
 * take it. No event tells that; the row asks when it opens, when the switch
 * changes, when the model's state changes, and again and again while
 * Sharplight is being prepared in the background. */
export const RecognitionThroughSharplight: React.FC<RecognitionThroughSharplightProps> =
  React.memo(
    ({ descriptionMode = "tooltip", grouped = false, recheckMs = 2000 }) => {
      const { t } = useTranslation();
      const { getSetting, updateSetting, isUpdating } = useSettings();
      const enabled = getSetting("recognition_through_sharplight") ?? false;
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
            if (now.unavailable === "not_prepared" && enabled) {
              again = setTimeout(
                () => setAsked((count) => count + 1),
                recheckMs,
              );
            }
          })
          .catch(() => {
            // Without an answer the row shows its description.
          });
        return () => {
          current = false;
          clearTimeout(again);
        };
      }, [enabled, asked, recheckMs]);

      const reason = state?.unavailable ?? null;
      const said = state ? lineFor(state, enabled) : null;
      // A model the app doesn't list has no name to say.
      const line =
        said !== null && NAMES_MODEL.has(said) && !model ? null : said;

      return (
        <ToggleSwitch
          checked={enabled}
          onChange={(next) =>
            updateSetting("recognition_through_sharplight", next)
          }
          isUpdating={isUpdating("recognition_through_sharplight")}
          // A switch that is on can always be turned off.
          disabled={reason !== null && NOT_HERE.includes(reason) && !enabled}
          label={t(`${TEXTS}.title`)}
          description={
            line
              ? t(line, {
                  model: model ? getTranslatedModelName(model, t) : "",
                })
              : t(`${TEXTS}.description`)
          }
          // What holds now is said in the row: a tooltip would hide it.
          descriptionMode={line ? "inline" : descriptionMode}
          grouped={grouped}
        />
      );
    },
  );
