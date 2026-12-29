// DanyWhere (V6 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md; user, 2026-12-06):
// what a dictation's History entry keeps of its making and delivery
// (`DictationRecord`), as the lines under the entry say it: the end it
// ended with, why its post-processing gave nothing, and where its text
// went. An entry from before has no record, and nothing here says anything
// for it.
import type { TFunction } from "i18next";
import type {
  DictationRecord,
  PasteMethod,
  RecordedDelivery,
  RecordedEnd,
} from "@/bindings";
import { postProcessFailureReason } from "@/lib/postProcessFailure";
import {
  clipboardPasteKeys,
  formatKeyCombination,
  formatWindowKeys,
  type OSType,
} from "@/lib/utils/keyboard";

const KEYS = "settings.history.inserted";
const MADE = "settings.history.madeWith";

/** "Ended with ⌃ Space", or with the end's own name and its keys; `null`
 * for an end kept without either: no key ended it, or none is known. */
export const endedWith = (
  t: TFunction,
  end: RecordedEnd,
  osType: OSType,
): string | null => {
  const keys = formatKeyCombination(end.shortcut, osType, t);
  const name = end.name.trim();
  if (name === "" && keys === "") return null;
  return name === ""
    ? t(`${MADE}.endedWith`, { keys })
    : t(`${MADE}.endedWithNamed`, { name, keys });
};

/** "Post-processing requested, without a result", with the reason the
 * record keeps when this app knows it. */
export const noResultLine = (
  t: TFunction,
  record: DictationRecord | null | undefined,
): string => {
  const reason = postProcessFailureReason(
    t as never,
    record?.post_process_failure,
  );
  return reason === null
    ? t(`${MADE}.noResult`)
    : t(`${MADE}.noResultBecause`, { reason });
};

/** A paste method as the setting names it ("Clipboard (⌘V)", "Direct"). */
const pasteMethodLabel = (
  t: TFunction,
  method: PasteMethod | null | undefined,
  osType: OSType,
): string => {
  const options = "settings.advanced.pasteMethod.options";
  switch (method) {
    case "direct":
      return t(`${options}.direct`);
    case "ctrl_shift_v":
      return t(`${options}.clipboardCtrlShiftV`);
    case "shift_insert":
      return t(`${options}.clipboardShiftInsert`);
    case "external_script":
      return t(`${options}.externalScript`);
    case "none":
      return t(`${options}.none`);
    default:
      return t(`${options}.clipboard`, {
        keys: formatWindowKeys(clipboardPasteKeys(osType), osType, t),
      });
  }
};

/** Where a dictation's text went, as one sentence. */
export const deliveryLine = (
  t: TFunction,
  delivered: RecordedDelivery,
  osType: OSType,
): string => {
  const app =
    (delivered.app_name ?? "").trim() !== ""
      ? (delivered.app_name as string)
      : t(`${KEYS}.appInFront`);
  switch (delivered.way) {
    case "input_method":
      return t(`${KEYS}.inputMethod`, { app });
    case "pasted":
      return t(`${KEYS}.pasted`, {
        app,
        method: pasteMethodLabel(t, delivered.paste_method, osType),
      });
    case "service":
      return t(`${KEYS}.service`, { app });
    case "clipboard":
    case "selection_kept":
      return t(`${KEYS}.clipboard`);
    case "kept":
      return t(`${KEYS}.kept`);
    case "copied":
      return t(`${KEYS}.copied`);
    case "blocked":
    case "failed":
      return t(`${KEYS}.failed`, { app });
  }
};
