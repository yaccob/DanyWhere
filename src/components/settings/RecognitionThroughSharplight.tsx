import React from "react";

interface RecognitionThroughSharplightProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
  /** How often the row asks again while Sharplight is being prepared. */
  recheckMs?: number;
}

/** DanyWhere: the switch `recognition_through_sharplight` (not built yet). */
export const RecognitionThroughSharplight: React.FC<
  RecognitionThroughSharplightProps
> = () => null;
