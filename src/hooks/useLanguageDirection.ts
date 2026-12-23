import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { getLanguageDirection, initializeRTL } from "@/lib/utils/rtl";

/** The direction the window's language is written in, which the document
 * follows. */
export function useLanguageDirection(): "ltr" | "rtl" {
  const { i18n } = useTranslation();
  useEffect(() => {
    initializeRTL(i18n.language);
  }, [i18n.language]);
  return getLanguageDirection(i18n.language);
}
