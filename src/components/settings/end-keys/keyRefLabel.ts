import i18n from "i18next";
import { type } from "@tauri-apps/plugin-os";
import { useSettingsStore } from "@/stores/settingsStore";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { keyRefLabel } from "@/lib/startKeys";
import type { KeyRefLabel, LayerName, Translate } from "@/lib/shortcutRefusal";
import { DEFAULT_PROFILE_ID, profileDisplayName } from "@/lib/utils/profiles";

type Values = Readonly<Record<string, unknown>>;

type Layered = Values & {
  default_values?: Values | null;
  profiles?: ReadonlyArray<{
    id?: string;
    name?: string;
    values?: Values;
  }> | null;
};

/** The settings as last loaded, with their layers. */
const loaded = (): Layered | null =>
  useSettingsStore.getState().settings as unknown as Layered | null;

/** The values of layer `layer`: the defaults' (`default`) or a profile's
 * by its id; null when there is none of that id. */
const layerValues = (settings: Layered, layer: string): Values | null =>
  layer === DEFAULT_PROFILE_ID
    ? (settings.default_values ?? null)
    : ((settings.profiles ?? []).find((profile) => profile.id === layer)
        ?.values ?? null);

/** This system, as the shortcut controls name it (`useOsType`). */
export const osType = (): OSType => {
  const os = type();
  return os === "macos" || os === "windows" || os === "linux" ? os : "unknown";
};

/**
 * DanyWhere: what a start, hold or end shortcut a refusal of the backend
 * refers to is called (`conflict:hold_key:<id>`, `start-key-cannot-end:<id>`;
 * qa 2026-11-26_1810): looked up in the settings as last loaded, in the
 * values in use, the defaults' and each profile's, since an id names the
 * same entry in every layer. Not a hook, so the scoped writes and the
 * shortcut capture can use it too.
 */
export const storeKeyRefLabel =
  (t: Translate = (key, options) => i18n.t(key, options)): KeyRefLabel =>
  (ref, layer) => {
    const settings = loaded();
    if (!settings) return null;
    const os = osType();
    // A refusal that names its layer means that layer's entry: the
    // factory's start shortcut has the same id in every layer.
    const sources = layer
      ? [layerValues(settings, layer)]
      : [
          settings,
          settings.default_values,
          ...(settings.profiles ?? []).map((profile) => profile.values),
        ];
    return keyRefLabel(
      ref,
      sources,
      (keys) => formatKeyCombination(keys, os, t),
      (shortcut) => t("settings.endKeys.held", { shortcut }),
    );
  };

/** DanyWhere: the name of the layer a refusal names (`conflict:…@<layer>`):
 * the defaults' or a profile's, as the window shows it; null for a profile
 * that isn't there. */
export const storeLayerName =
  (t: Translate = (key, options) => i18n.t(key, options)): LayerName =>
  (layer) => {
    const defaultName = t("tray.defaultSettings");
    if (layer === DEFAULT_PROFILE_ID) return defaultName;
    const profile = (loaded()?.profiles ?? []).find(
      (profile) => profile.id === layer,
    );
    return profile
      ? profileDisplayName(
          { id: layer, name: String(profile.name ?? "") },
          defaultName,
        )
      : null;
  };
