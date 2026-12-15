// DanyWhere: the next step a notice offers as a button. A failed
// post-processing has its own steps (`FailureAction`, with what they do in
// lib/postProcessSetup/actions.ts); any other notice may open a page of the
// settings window, as "Server Didn't Transcribe" opens the page Server, or
// a page in the browser, as "Version for Another Processor" opens the right
// package's download.
import type { Translate } from "./displayNames";
import type { NavLocation } from "./navigation";
import type { FailureAction } from "./postProcessFailure";
import {
  failureActionLabel,
  runFailureAction,
} from "./postProcessSetup/actions";
import { openUrl } from "@tauri-apps/plugin-opener";
import { openLocation } from "@/stores/navigationRequestStore";

/** Opens a page of the settings window; `label` is the button's text key. */
export interface OpenPageAction {
  kind: "open_page";
  label: string;
  location: NavLocation;
}

/** Opens `url` in the browser; `label` is the button's text key. */
export interface OpenUrlAction {
  kind: "open_url";
  label: string;
  url: string;
}

export type NoticeAction = FailureAction | OpenPageAction | OpenUrlAction;

/** The button's label of a notice's next step. */
export const noticeActionLabel = (
  t: Translate,
  action: NoticeAction,
): string =>
  action.kind === "open_page" || action.kind === "open_url"
    ? t(action.label)
    : failureActionLabel(t, action);

/** Does what the button of a notice's next step says. */
export const runNoticeAction = (action: NoticeAction): void => {
  if (action.kind === "open_page") {
    openLocation(action.location);
    return;
  }
  if (action.kind === "open_url") {
    void openUrl(action.url);
    return;
  }
  runFailureAction(action);
};
