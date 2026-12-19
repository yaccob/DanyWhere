import i18next from "i18next";
import { commands } from "@/bindings";
import { notify } from "@/stores/noticeStore";

export type ClipboardWriter = { writeText: (text: string) => Promise<void> };

/**
 * What `copy_to_clipboard` answers where it copies nothing because
 * DanyWhere starts again (an update's restart, or a package replaced on
 * disk): the copy would go down with it (`COPY_REFUSED_FOR_RESTART` in
 * `src-tauri/src/commands/text_output.rs`).
 */
export const COPY_REFUSED_FOR_RESTART = "restarting-for-update";

/**
 * What `copy_to_clipboard` answers where it copies nothing because
 * DanyWhere quits (`COPY_REFUSED_FOR_QUIT` in
 * `src-tauri/src/commands/text_output.rs`).
 */
export const COPY_REFUSED_FOR_QUIT = "quitting";

/** Why a copy was refused, by the sentence that says so. */
const REFUSALS = {
  [COPY_REFUSED_FOR_RESTART]: "errors.copyWhileRestarting",
  [COPY_REFUSED_FOR_QUIT]: "errors.copyWhileQuitting",
} as const;

type Refusal = keyof typeof REFUSALS;

/** A copy refused because DanyWhere starts again or quits. */
export class CopyRefused extends Error {
  readonly why: Refusal;
  constructor(why: Refusal) {
    super(why);
    this.why = why;
  }
}

/** A copy refused because DanyWhere starts again. */
export class CopyRefusedForRestart extends CopyRefused {
  constructor() {
    super(COPY_REFUSED_FOR_RESTART);
  }
}

const isRefusal = (error: string): error is Refusal => error in REFUSALS;

/**
 * The clipboard as DanyWhere writes it for the person (`copy_to_clipboard`):
 * once no paste of a dictation is under way, and as the clipboard that
 * stays, so a paste's restore doesn't come back over the copy.
 */
export const danyWhereClipboard: ClipboardWriter = {
  writeText: async (text) => {
    const result = await commands.copyToClipboard(text);
    if (result.status === "error") {
      if (isRefusal(result.error)) {
        throw new CopyRefused(result.error);
      }
      throw new Error(result.error);
    }
  },
};

/**
 * What came of a copy: copied, failed, or refused because DanyWhere starts
 * again or quits.
 */
export type CopyOutcome = "copied" | "failed" | "refused";

/**
 * Copies `text`. A copy refused because DanyWhere starts again or quits
 * says so itself, as a toast, so the caller says nothing more of it; a
 * copy that failed otherwise is the caller's to tell.
 */
export const copyText = async (
  text: string,
  clipboard: ClipboardWriter = danyWhereClipboard,
): Promise<CopyOutcome> => {
  try {
    await clipboard.writeText(text);
    return "copied";
  } catch (error) {
    if (error instanceof CopyRefused) {
      notify({ cause: "person", title: i18next.t(REFUSALS[error.why]) });
      return "refused";
    }
    console.error("Failed to copy to clipboard:", error);
    return "failed";
  }
};

/**
 * Copies `text` and tells a failure as a toast with the general sentence:
 * for a place that says nothing of its own when the copy fails.
 */
export const copyTextTellingFailure = async (
  text: string,
  clipboard: ClipboardWriter = danyWhereClipboard,
): Promise<CopyOutcome> => {
  const outcome = await copyText(text, clipboard);
  if (outcome === "failed") {
    notify({ cause: "person", title: i18next.t("errors.copyFailed") });
  }
  return outcome;
};

/** Whether `text` was copied ([`copyText`]). */
export const copyToClipboard = async (
  text: string,
  clipboard: ClipboardWriter = danyWhereClipboard,
): Promise<boolean> => (await copyText(text, clipboard)) === "copied";
