// DanyWhere: what the group "Pieces" says of the collection
// (`CollectedContextSettings.tsx`): the beginning of a piece on one line,
// when it was taken, the numbers in the language's own way, and which
// sentence a question or a file that couldn't be used gets.
import { useTranslation } from "react-i18next";
import type { Unreadable } from "@/bindings";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import type { OSType } from "@/lib/utils/keyboard";
import { useSettingsStore } from "@/stores/settingsStore";
import { useOsType } from "@/hooks/useOsType";

/** The binding of "Add Selected Text" (`danywhere_core::context_keys`). */
export const ADD_SELECTED_TEXT_BINDING = "add_collected_context";

/** The sentence of an empty collection: it names "Add Selected Text"'s
 * combination as it is set (`keys`, as the system writes it), or says that
 * it has none. */
export const emptySentence = (
  stored: string | undefined,
  osType: OSType,
  t: ReturnType<typeof useTranslation>["t"],
): string =>
  stored?.trim()
    ? t("settings.collectedContext.emptyWithKeys", {
        keys: formatKeyCombination(stored, osType, t),
      })
    : t("settings.collectedContext.emptyWithoutKeys");

/** The sentence of an empty collection, with the app's shortcut: one of the
 * whole app's (`danywhere_core::app_keys`), read past the page's scope. */
export const useEmptySentence = (): string => {
  const { t } = useTranslation();
  const osType = useOsType();
  const stored = useSettingsStore(
    (state) =>
      state.settings?.bindings?.[ADD_SELECTED_TEXT_BINDING]?.current_binding,
  );
  return emptySentence(stored, osType, t);
};

/** How much of a text the row's line takes: more than any row shows, far
 * less than a text may hold (200,000 characters and more). */
const BEGINNING_CHARS = 300;

/** The beginning of `text` on one line: its first characters, every run of
 * white space (line breaks, tabs) one space. */
export const beginningOf = (text: string): string =>
  text.slice(0, BEGINNING_CHARS).replace(/\s+/g, " ").trim();

/** When a piece was taken, as the language writes a date and a time. */
export const takenAtLabel = (ms: number, locale: string): string => {
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) return "";
  try {
    return new Intl.DateTimeFormat(locale, {
      dateStyle: "medium",
      timeStyle: "short",
    }).format(date);
  } catch {
    return date.toISOString();
  }
};

/** The question of Remove All: the pieces that go, or, without pieces,
 * the file that couldn't be read. */
export const questionKeyOf = (pieces: number): string =>
  pieces > 0
    ? "settings.collectedContext.removeAllQuestion"
    : "settings.collectedContext.removeFileQuestion";

/** The sentence for a file that couldn't be used. */
export const unreadableKeyOf = (unreadable: Unreadable): string =>
  unreadable === "set_aside"
    ? "settings.collectedContext.setAside"
    : "settings.collectedContext.blocked";

/** "3 pieces" and "1,234 characters" in the page's language: the plural by
 * the number, the number as the language writes it. */
export const useCounts = () => {
  const { t, i18n } = useTranslation();
  const format = (count: number) =>
    new Intl.NumberFormat(i18n.language).format(count);
  return {
    number: format,
    pieces: (count: number) =>
      t("settings.collectedContext.pieces", { count, n: format(count) }),
    chars: (count: number) =>
      t("settings.collectedContext.characters", { count, n: format(count) }),
  };
};
