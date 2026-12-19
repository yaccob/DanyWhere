import { useEffect, useState } from "react";

/** Whether the window shows dark: the theme chosen in the app
 * (`data-theme` on the root, `applyTheme`), else the system's. */
const isDark = (): boolean => {
  const chosen = document.documentElement.dataset.theme;
  if (chosen === "dark") return true;
  if (chosen === "light") return false;
  return window.matchMedia?.("(prefers-color-scheme: dark)").matches ?? false;
};

/** DanyWhere: whether the window shows dark, kept current. */
export const useDarkTheme = (): boolean => {
  const [dark, setDark] = useState(isDark);
  useEffect(() => {
    const update = () => setDark(isDark());
    const observer = new MutationObserver(update);
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
    const media = window.matchMedia?.("(prefers-color-scheme: dark)");
    media?.addEventListener?.("change", update);
    return () => {
      observer.disconnect();
      media?.removeEventListener?.("change", update);
    };
  }, []);
  return dark;
};
