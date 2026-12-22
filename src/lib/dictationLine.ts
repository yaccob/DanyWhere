import type { TFunction } from "i18next";
import type { DictationPlace, LineRecipient } from "@/bindings";
import { providerInSentence } from "@/lib/displayNames";
import { reasonLabel } from "@/lib/serverNeeded";

/*
 * DanyWhere: the one line about a dictation as it would start now, as the
 * tray's menu, the main window's footer and the card at the top of the
 * page Models say it: where its speech is transcribed
 * (`danywhere_core::dictation_place`) and whom its text goes to
 * (`danywhere_core::words_go`). One function for all of them, so that
 * they never say it apart.
 */

/** How the line names one who gets the text: a provider in the
 * language's quotation marks (`tray.providerInSentence`, and
 * `tray.viaServer` carries them itself), anybody else by the name alone. */
export const recipientText = (
  recipient: LineRecipient,
  t: TFunction,
): string => {
  switch (recipient.kind) {
    case "provider":
      return providerInSentence(recipient.name, t);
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
  place: DictationPlace,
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
const placeText = (place: DictationPlace, t: TFunction): string => {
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
    case "no_server_does_not_run_here":
      return t("tray.noServerDoesNotRunHere", { model: place.model });
  }
};
