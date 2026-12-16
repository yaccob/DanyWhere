import React from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import type { DictationPlace as Place, LineRecipient } from "@/bindings";
import { useDictationLine } from "@/hooks/useDictationPlace";
import { openLocation } from "@/stores/navigationRequestStore";
import { SERVER_PAGE } from "@/lib/navigation";
import { reasonLabel } from "@/lib/serverNeeded";

/** How the line names one who gets the text. */
const recipientText = (recipient: LineRecipient, t: TFunction): string => {
  switch (recipient.kind) {
    case "named":
      return recipient.name;
    case "danywhere_service":
      return t("tray.danywhereServerName");
    case "via_danywhere_service":
      return t("tray.viaServer", {
        provider: recipient.provider,
        server: t("tray.danywhereServerName"),
      });
    case "via_server":
      return t("tray.viaServer", {
        provider: recipient.provider,
        server: recipient.server,
      });
    case "on_request":
      return t("tray.onRequest", { to: recipientText(recipient.to, t) });
  }
};

/** The line for `place` and whom the text goes to (`textTo`): the tray's
 * own texts and rule (`src-tauri/src/tray/place_line.rs`), so both say the
 * same. It says "local" only where nothing goes out. */
export const lineText = (
  place: Place,
  textTo: LineRecipient[],
  t: TFunction,
): string => {
  if (textTo.length === 0) return placeText(place, t);
  const to = textTo.map((recipient) => recipientText(recipient, t)).join(", ");
  switch (place.kind) {
    case "local":
      return t("tray.speechHereTextTo", { model: place.model, to });
    case "local_server_down":
      return t("tray.localServerDownTextTo", {
        reason: reasonLabel(t, place.reason),
        model: place.model,
        to,
      });
    default:
      return t("tray.lineTextTo", { line: placeText(place, t), to });
  }
};

/** The line for `place` where the text stays here. */
const placeText = (place: Place, t: TFunction): string => {
  switch (place.kind) {
    case "danywhere_server":
      return t("tray.dictationOnDanywhereServer");
    case "server":
      return t("tray.serverTranscribes", { server: place.name });
    case "local":
      return t("tray.dictationLocal", { model: place.model });
    case "local_server_down":
      return t("tray.localServerDown", {
        reason: reasonLabel(t, place.reason),
        model: place.model,
      });
    case "server_does_not_offer_no_files":
      return t("tray.serverDoesNotOfferNoFiles", { model: place.model });
    case "waits_in_history":
      return t("tray.waitsInHistory", {
        reason: reasonLabel(t, place.reason),
      });
    case "no_server_no_files":
      return t("tray.noServerNoFiles", { model: place.model });
  }
};

/**
 * DanyWhere: where a dictation with the selected model is transcribed now,
 * the same line as the tray's (`danywhere_core::dictation_place`; user,
 * 2026-12-12, 298 b, point 3), beside the model in the footer, so it is
 * seen without looking for it; with whom its text goes to
 * (`danywhere_core::words_go`), so it never says "local" while text goes
 * out. The window asks when it opens and when the
 * model it shows changes; every other change (the server's link, a
 * download, the settings) the backend tells as `DictationPlaceChanged`. A
 * click opens the page Server, as the tray's line does.
 */
const DictationPlace: React.FC = () => {
  const { t } = useTranslation();
  const { place, textTo } = useDictationLine();

  if (!place) return null;
  const text = lineText(place, textTo, t);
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
