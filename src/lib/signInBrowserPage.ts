// DanyWhere: what the browser shows on the tab of a sign-in try that is
// over (a newer try replaced it, it signed the person in, or it ended), in
// the app's language and its direction. The sign-in to a Sharplight server
// and the sign-ins for post-processing send the same.
import type { TFunction } from "i18next";
import type { CallbackPage } from "@/bindings";
import { getLanguageDirection } from "@/lib/utils/rtl";

export type OldTabTexts = Omit<CallbackPage, "success" | "failure">;

/** The texts for a tab of a try that is over, in `language`. */
export const oldTabTexts = (t: TFunction, language: string): OldTabTexts => ({
  replaced: t("signInBrowser.replaced"),
  signed_in: t("signInBrowser.signedIn"),
  ended: t("signInBrowser.ended"),
  language,
  rtl: getLanguageDirection(language) === "rtl",
});
