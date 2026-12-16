import { commands } from "@/bindings";

export type ClipboardWriter = { writeText: (text: string) => Promise<void> };

/**
 * The clipboard as DanyWhere writes it for the person (`copy_to_clipboard`):
 * once no paste of a dictation is under way, and as the clipboard that
 * stays, so a paste's restore doesn't come back over the copy.
 */
export const danyWhereClipboard: ClipboardWriter = {
  writeText: async (text) => {
    const result = await commands.copyToClipboard(text);
    if (result.status === "error") {
      throw new Error(result.error);
    }
  },
};

export const copyToClipboard = async (
  text: string,
  clipboard: ClipboardWriter = danyWhereClipboard,
): Promise<boolean> => {
  try {
    await clipboard.writeText(text);
    return true;
  } catch (error) {
    console.error("Failed to copy to clipboard:", error);
    return false;
  }
};
