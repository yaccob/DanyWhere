import React from "react";
import { useTranslation } from "react-i18next";
import { useDictationLine } from "@/hooks/useDictationPlace";
import { openLocation } from "@/stores/navigationRequestStore";
import { SERVER_PAGE } from "@/lib/navigation";
import { lineText, recipientText } from "@/lib/dictationLine";
import { asSentence, inARow } from "@/lib/whereTextGoes";

/**
 * DanyWhere: where a dictation with the selected model is transcribed now,
 * the same line as the tray's (`danywhere_core::dictation_place`; user,
 * 2026-12-12, 298 b, point 3), beside the model in the footer, so it is
 * seen without looking for it; with whom its text goes to
 * (`danywhere_core::words_go`), so it never says "local" while text goes
 * out; the provider of the way back, which gets the text only where the
 * server can't, only in the sentence one sees when pointing at it. The
 * line answers for a dictation into this window, with the profile in use
 * (`app_profiles::SeenFrom::OwnWindow`); the tray's for the application
 * before. The window asks when it opens and when the
 * model it shows changes; every other change (the server's link, a
 * download, the settings) the backend tells as `DictationPlaceChanged`. A
 * click opens the page Server, as the tray's line does.
 */
const DictationPlace: React.FC = () => {
  const { t } = useTranslation();
  const { place, textTo, textFallback } = useDictationLine();

  if (!place) return null;
  const text = lineText(place, textTo, t);
  // The way back is no recipient of the line: the provider gets the text
  // only where the server can't, which pointing at the line adds.
  const pointing = textFallback
    ? inARow([
        asSentence(text),
        t("tray.ifItCantTextTo", { to: recipientText(textFallback, t) }),
      ])
    : text;
  return (
    <button
      type="button"
      onClick={() => openLocation(SERVER_PAGE)}
      title={pointing}
      // 7 rem in any window but one narrowed by larger text, and the room
      // that is left (`Footer`).
      data-keeps-width=""
      className="max-w-max shrink-0 grow basis-28 max-[639px]:shrink cursor-pointer truncate text-ink-3 transition-colors hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
    >
      {text}
    </button>
  );
};

export default DictationPlace;
