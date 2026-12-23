// DanyWhere: names the app shows for values whose stored form is English,
// and where Handy's reset buttons show (qa 2026-11-22_1632, the user's
// decisions on points 4 and 6). The stored values stay as they are; only
// what is shown is translated.
import type { Scope } from "./profileScope";

/** Translates a key, with options (i18next's `t`). */
export type Translate = (
  key: string,
  options?: Record<string, unknown>,
) => string;

/** Whether Handy's reset buttons show. They set a setting to its factory
 * value: right under the defaults and in the app's own settings, but in a
 * profile "back to the defaults" is the state line's Reset, and a second
 * button to the factory value next to it would only confuse. */
export const showsFactoryReset = (scope: Scope | null): boolean =>
  scope?.kind !== "profile";

/** The names the backend gives the system's default device in the device
 * lists (`commands/audio.rs`), and a profile's stored form of it. */
const DEFAULT_DEVICE_NAMES = new Set(["Default", "default"]);

/** Whether a stored audio-device setting means the system's default device
 * (nothing stored, or the string "Default" / "default"). */
export const isDefaultDevice = (value: unknown): boolean =>
  value === null ||
  value === undefined ||
  value === "" ||
  (typeof value === "string" && DEFAULT_DEVICE_NAMES.has(value));

/** Whether `value` of device setting `field` means "the microphone used
 * otherwise": nothing stored for the closed lid's microphone (macOS), whose
 * system default is stored as "Default". In every other device setting
 * nothing stored is the system's default itself. */
export const isUsualMicrophone = (field: string, value: unknown): boolean =>
  field === "clamshell_microphone" && (value === null || value === undefined);

/** What a device list shows for a device: the system's default device by a
 * translated name, every other device by its own. */
export const deviceLabel = (name: string, t: Translate): string =>
  DEFAULT_DEVICE_NAMES.has(name) ? t("settings.sound.systemDefault") : name;

/** The providers whose labels come from the backend's defaults in English:
 * Handy's custom provider, and DanyWhere's own model on this computer. */
const TRANSLATED_PROVIDERS = new Map([
  ["custom", "settings.postProcessing.api.provider.custom"],
  ["local", "settings.postProcessing.api.provider.local"],
]);

/** What a provider is called: the custom provider and the model on this
 * computer by a translated name, the others by their stored label (brand
 * names). */
export const providerName = (
  provider: { id: string; label: string },
  t: Translate,
): string => {
  const key = TRANSLATED_PROVIDERS.get(provider.id);
  return key ? t(key) : provider.label;
};

/** A post-processing provider's name as it stands in a sentence: in the
 * quotation marks of the language, so that "Sent to Custom" doesn't read as
 * a broken sentence (user, 2026-12-22, "613: a"). Only for a text whose
 * placeholder isn't always a provider (a server, a host or DanyWhere's
 * server stand there too) or carries more than the name; a text whose
 * placeholder is always one carries the marks itself
 * (`src/i18n/providerQuotes.test.ts`). A name that stands alone, in a list
 * or a heading of its own, stays as it is. The tray's line takes the same
 * text (`tray.providerInSentence`, `src-tauri/src/tray/place_line.rs`). */
export const providerInSentence = (name: string, t: Translate): string =>
  t("tray.providerInSentence", { provider: name });
