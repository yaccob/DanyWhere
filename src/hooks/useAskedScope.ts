import { useEffect, useState } from "react";
import { events } from "@/bindings";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { useSettingsScope } from "@/components/settings/profiles/scope/SettingsScope";
import { useSettings } from "@/hooks/useSettings";

/**
 * DanyWhere: the scope a page asks the backend about where a dictation's
 * text goes: the page's own (the defaults' or a profile's), and outside a
 * scope the profile in use. With it what changes whenever the answer can
 * have changed: any stored setting, and the place of a dictation (the server's link, a sign-in, the application in front;
 * `DictationPlaceChanged`). The page Word Lists and the sentence below the
 * choice of the provider ask with the same, so they say the same.
 */
export const useAskedScope = (): {
  scope: Scope;
  /** For an effect's dependencies: changes with every stored change. */
  settings: unknown;
  /** For an effect's dependencies: counts `DictationPlaceChanged`. */
  placeChanged: number;
} => {
  const pageScope = useSettingsScope();
  const { settings } = useSettings();
  const activeProfile = settings?.active_profile_id;
  const scope: Scope =
    pageScope ??
    (activeProfile ? { kind: "profile", id: activeProfile } : DEFAULTS_SCOPE);
  const [placeChanged, setPlaceChanged] = useState(0);
  useEffect(() => {
    const unlisten = events.dictationPlaceChanged.listen(() =>
      setPlaceChanged((n) => n + 1),
    );
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);
  // The settings' object changes with every stored change, and only then.
  return { scope, settings, placeChanged };
};
