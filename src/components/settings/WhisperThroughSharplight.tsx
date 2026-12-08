import React from "react";
import type { RecognitionState } from "@/bindings";
import { SharplightSwitch } from "./RecognitionThroughSharplight";

interface WhisperThroughSharplightProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
  /** How often the row asks again while Sharplight is being prepared. */
  recheckMs?: number;
}

const TEXTS = "settings.advanced.sharplightWhisper";

const whisperReason = (state: RecognitionState) => state.whisper_unavailable;

/** DanyWhere: the switch `whisper_through_sharplight`, the application's,
 * among the experimental settings of the Debug page, right after
 * "Transcribe with Sharplight". With it Sharplight turns a recording into
 * text for the two Whisper models of the app's list too, with the word lists
 * as the model's prompt (`danywhere_core::recognition::WHISPER_MODELS`). A
 * switch of its own: measured on an M1 Pro, Sharplight takes a little longer
 * with Whisper than transcribe.cpp, which someone may want to take back
 * without giving up the other models. On Windows and Linux nobody has tried
 * it yet; there it is off as DanyWhere comes, and the row says so to who
 * switches it on. */
export const WhisperThroughSharplight: React.FC<WhisperThroughSharplightProps> =
  React.memo((props) => (
    <SharplightSwitch
      setting="whisper_through_sharplight"
      texts={TEXTS}
      reasonOf={whisperReason}
      untried={`${TEXTS}.untried`}
      {...props}
    />
  ));
