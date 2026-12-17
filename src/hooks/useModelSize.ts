import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { formatModelSize } from "@/lib/utils/format";

/** Writes a model's or a download's size in the app's language, and an
 * unknown one as such. */
export const useModelSize = (): ((
  sizeMb: number | null | undefined,
) => string) => {
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  return useCallback(
    (sizeMb) =>
      formatModelSize(sizeMb, language) ?? t("modelSelector.unknownSize"),
    [language, t],
  );
};
