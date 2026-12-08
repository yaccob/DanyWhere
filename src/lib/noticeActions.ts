// DanyWhere: the next step a notice offers as a button. A failed
// post-processing has its own steps (`FailureAction`, with what they do in
// lib/postProcessSetup/actions.ts); any other notice may open a page of the
// settings window, as "Server Didn't Transcribe" opens the page Server.
import type { Translate } from "./displayNames";
import type { NavLocation } from "./navigation";
import type { FailureAction } from "./postProcessFailure";
import {
  failureActionLabel,
  runFailureAction,
} from "./postProcessSetup/actions";
import { openLocation } from "@/stores/navigationRequestStore";

/** Opens a page of the settings window; `label` is the button's text key. */
export interface OpenPageAction {
  kind: "open_page";
  label: string;
  location: NavLocation;
}

export type NoticeAction = FailureAction | OpenPageAction;

/** The button's label of a notice's next step. */
export const noticeActionLabel = (
  t: Translate,
  action: NoticeAction,
): string =>
  action.kind === "open_page" ? t(action.label) : failureActionLabel(t, action);

/** Does what the button of a notice's next step says. */
export const runNoticeAction = (action: NoticeAction): void => {
  if (action.kind === "open_page") {
    openLocation(action.location);
    return;
  }
  runFailureAction(action);
};
