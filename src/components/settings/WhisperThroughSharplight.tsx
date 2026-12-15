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
 * switch of its own: on an M1 Pro, Sharplight takes a little longer with
 * Whisper than transcribe.cpp, which someone may want to take back without
 * giving up the other models. On as DanyWhere comes where Sharplight's
 * recognition has run (`danywhere_core::recognition::on_from_the_factory`). */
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
