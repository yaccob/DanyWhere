import React from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import type { DictationPlace as Place } from "@/bindings";
import { useDictationPlace } from "@/hooks/useDictationPlace";
import { openLocation } from "@/stores/navigationRequestStore";
import { SERVER_PAGE } from "@/lib/navigation";

/** The line for `place`: the tray's own texts, so both say the same. */
const placeText = (place: Place, t: TFunction): string => {
  switch (place.kind) {
    case "danywhere_server":
      return t("tray.dictationOnDanywhereServer");
    case "server":
      return t("tray.serverTranscribes", { server: place.name });
    case "local":
      return t("tray.dictationLocal", { model: place.model });
    case "local_server_not_connected":
      return t("tray.serverNotConnectedLocal", { model: place.model });
    case "server_does_not_offer_no_files":
      return t("tray.serverDoesNotOfferNoFiles", { model: place.model });
    case "server_not_connected_no_files":
      return t("tray.serverNotConnectedNoFiles");
    case "signed_out_no_files":
      return t("tray.signedOutNoFiles");
    case "not_unlocked_no_files":
      return t("tray.notUnlockedNoFiles");
    case "no_server_no_files":
      return t("tray.noServerNoFiles", { model: place.model });
  }
};

/**
 * DanyWhere: where a dictation with the selected model is transcribed now,
 * the same line as the tray's (`danywhere_core::dictation_place`; user,
 * 2026-12-12, 298 b, point 3), beside the model in the footer, so it is
 * seen without looking for it. The window asks when it opens and when the
 * model it shows changes; every other change (the server's link, a
 * download, the settings) the backend tells as `DictationPlaceChanged`. A
 * click opens the page Server, as the tray's line does.
 */
const DictationPlace: React.FC = () => {
  const { t } = useTranslation();
  const place = useDictationPlace();

  if (!place) return null;
  const text = placeText(place, t);
  return (
    <button
      type="button"
      onClick={() => openLocation(SERVER_PAGE)}
      title={text}
      className="min-w-0 max-w-[22rem] cursor-pointer truncate text-ink-3 transition-colors hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
    >
      {text}
    </button>
  );
};

export default DictationPlace;
