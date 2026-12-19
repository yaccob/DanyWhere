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

/** A copy refused because DanyWhere starts again. */
export class CopyRefusedForRestart extends Error {
  constructor() {
    super(COPY_REFUSED_FOR_RESTART);
  }
}

/**
 * The clipboard as DanyWhere writes it for the person (`copy_to_clipboard`):
 * once no paste of a dictation is under way, and as the clipboard that
 * stays, so a paste's restore doesn't come back over the copy.
 */
export const danyWhereClipboard: ClipboardWriter = {
  writeText: async (text) => {
    const result = await commands.copyToClipboard(text);
    if (result.status === "error") {
      if (result.error === COPY_REFUSED_FOR_RESTART) {
        throw new CopyRefusedForRestart();
      }
      throw new Error(result.error);
    }
  },
};

/** What came of a copy. */
export type CopyOutcome = "copied" | "failed" | "restarting";

/**
 * Copies `text`. A copy refused because DanyWhere starts again says so
 * itself, as a toast, so the caller says nothing more of it; a copy that
 * failed otherwise is the caller's to tell.
 */
export const copyText = async (
  text: string,
  clipboard: ClipboardWriter = danyWhereClipboard,
): Promise<CopyOutcome> => {
  try {
    await clipboard.writeText(text);
    return "copied";
  } catch (error) {
    if (error instanceof CopyRefusedForRestart) {
      notify({
        cause: "person",
        title: i18next.t("errors.copyWhileRestarting"),
      });
      return "restarting";
    }
    console.error("Failed to copy to clipboard:", error);
    return "failed";
  }
};

/** Whether `text` was copied ([`copyText`]). */
export const copyToClipboard = async (
  text: string,
  clipboard: ClipboardWriter = danyWhereClipboard,
): Promise<boolean> => (await copyText(text, clipboard)) === "copied";
