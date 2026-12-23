import { useEffect } from "react";
import { useSettings } from "./useSettings";

/** Ctrl+Shift+D (macOS: ⌘⇧D) switches debug mode on and off, in either
 * window. */
export function useDebugShortcut(): void {
  const { settings, updateSetting } = useSettings();
  const debugMode = settings?.debug_mode ?? false;
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (
        !event.shiftKey ||
        event.key.toLowerCase() !== "d" ||
        !(event.ctrlKey || event.metaKey)
      )
        return;
      event.preventDefault();
      updateSetting("debug_mode", !debugMode);
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [debugMode, updateSetting]);
}
