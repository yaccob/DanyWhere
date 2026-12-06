import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { notify } from "@/stores/noticeStore";
import { commands } from "@/bindings";
import { useShowManualPage } from "@/hooks/useOpenManual";
import { useSettings } from "@/hooks/useSettings";
import { MANUAL_PAGES } from "@/lib/manual";
import { RefusalShown } from "@/components/settings/profiles/scope/profileWriter";
import { shortcutRefusalText } from "@/lib/shortcutRefusal";
import { storeKeyRefLabel } from "@/components/settings/end-keys/keyRefLabel";
import {
  getKeyName,
  MODIFIERS,
  normalizeKey,
  type OSType,
} from "@/lib/utils/keyboard";

interface HandyKeysEvent {
  modifiers: string[];
  key: string | null;
  is_key_down: boolean;
  hotkey_string: string;
}

/**
 * DanyWhere: the toast for a refused binding. Without Accessibility "Paste
 * Last Transcript" is the "Insert Last Dictation" service's shortcut, and
 * the backend refuses what a service can't take with a code of its own
 * (`shortcutRefusalText`); a start, hold or end shortcut is named by its
 * keys or name.
 */
const bindingErrorTitle = (
  error: string,
  t: ReturnType<typeof useTranslation>["t"],
): string =>
  shortcutRefusalText(error, t, storeKeyRefLabel(t)) ??
  t("settings.general.shortcut.errors.set", { error });

/**
 * DanyWhere: whether this Escape ends a capture. `"alone"` leaves an Escape
 * with a modifier (⌃Esc) to be recorded; `true` ends on any Escape.
 */
const endsCapture = (
  escapeCancels: boolean | "alone",
  e: KeyboardEvent,
): boolean =>
  e.key === "Escape" &&
  (escapeCancels === true ||
    (escapeCancels === "alone" &&
      !e.ctrlKey &&
      !e.altKey &&
      !e.metaKey &&
      !e.shiftKey));

/**
 * Records a new binding via handy-keys events, or this window's key events
 * with all bindings suspended. `inert` records without saving;
 * `escapeCancels` makes Escape exit instead of recording (`"alone"`: only
 * an Escape without a modifier). DanyWhere:
 * `onCapture` takes the recorded combination instead of storing it as the
 * binding (an end shortcut's, end_keys.rs); a thrown error is shown.
 */
export const useShortcutCapture = (
  bindingId: string,
  osType: OSType,
  {
    onDone,
    inert = false,
    escapeCancels = false,
    onCapture,
  }: {
    onDone?: () => void;
    inert?: boolean;
    escapeCancels?: boolean | "alone";
    onCapture?: (binding: string) => Promise<void> | void;
  } = {},
) => {
  const { t } = useTranslation();
  const { getSetting, updateBinding } = useSettings();
  const showManualPage = useShowManualPage();
  const handyKeys =
    !inert && getSetting("keyboard_implementation") === "handy_keys";
  const [capturing, setCapturing] = useState(false);
  const [partial, setPartial] = useState("");
  const onDoneRef = useRef(onDone);
  onDoneRef.current = onDone;

  // What the capture holds in the backend, released on end or unmount.
  const held = useRef<"handyKeys" | "bindings" | null>(null);
  const release = useCallback(async () => {
    const was = held.current;
    held.current = null;
    if (was === "handyKeys")
      await commands.stopHandyKeysRecording().catch(console.error);
    else if (was === "bindings")
      await commands.resumeAllBindings().catch(console.error);
  }, []);
  useEffect(
    () => () => {
      release();
    },
    [release],
  );

  const finish = useCallback(async () => {
    setCapturing(false);
    setPartial("");
    await release();
    onDoneRef.current?.();
  }, [release]);

  // What a commit stores with, as of the last render. Every key re-renders
  // the page (`setPartial`), and in a scope `updateBinding` and an end's
  // `onCapture` are new functions each time; were they dependencies of
  // `commit`, the key effects below would restart mid-capture and forget
  // the keys held so far (without Accessibility each event has one key).
  const latest = useRef({ bindingId, inert, onCapture, t, updateBinding });
  latest.current = { bindingId, inert, onCapture, t, updateBinding };

  const commit = useCallback(
    async (binding: string) => {
      const now = latest.current;
      try {
        if (now.onCapture) await now.onCapture(binding);
        else if (!now.inert) await now.updateBinding(now.bindingId, binding);
      } catch (error) {
        console.error("Failed to change binding:", error);
        // A scoped write's notice already said why.
        if (!(error instanceof RefusalShown)) {
          notify({ title: bindingErrorTitle(String(error), now.t) });
        }
      }
      await finish();
    },
    [finish],
  );

  /** Resolves to whether capture began. */
  const start = useCallback(async () => {
    if (held.current) return false;
    if (handyKeys) {
      // Refused while macOS Secure Input is on (no key events would arrive);
      // the backend also shows the warning banner the notice points at.
      const result = await commands
        .startHandyKeysRecording(bindingId)
        .catch((error) => ({ status: "error" as const, error: String(error) }));
      if (result.status === "error") {
        if (String(result.error).includes("secure-input-active")) {
          notify({
            title: t("secureInput.recorderBlocked"),
            action: {
              label: t("secureInput.learnMore"),
              onClick: () => showManualPage(MANUAL_PAGES.secureInput),
            },
          });
        } else {
          notify({
            title: t("settings.general.shortcut.errors.set", {
              error: result.error,
            }),
          });
        }
        return false;
      }
      held.current = "handyKeys";
    } else if (!inert) {
      await commands.suspendAllBindings().catch(console.error);
      held.current = "bindings";
    }
    setPartial("");
    setCapturing(true);
    return true;
  }, [bindingId, handyKeys, inert, showManualPage, t]);

  const cancel = useCallback(() => {
    if (capturing) finish();
  }, [capturing, finish]);

  useEffect(() => {
    if (!capturing || !escapeCancels) return;
    const onKey = (e: KeyboardEvent) => {
      if (!endsCapture(escapeCancels, e)) return;
      e.preventDefault();
      e.stopPropagation();
      finish();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [capturing, escapeCancels, finish]);

  // handy-keys: the backend reports keys while recording.
  useEffect(() => {
    if (!capturing || !handyKeys) return;
    let keyed = "";
    let modifierOnly = "";
    let stopped = false;
    // DanyWhere: the keys that went down during this capture. Enter clicks
    // a focused field when it goes down, so the capture it starts sees only
    // its release, which must not become the combination.
    const down = new Set<string>();
    const pending = listen<HandyKeysEvent>("handy-keys-event", (event) => {
      if (stopped) return;
      const { hotkey_string, is_key_down, key, modifiers } = event.payload;
      // DanyWhere: an Escape that ends the capture, reported before the
      // window's own key down, as it may be: never the combination.
      if (
        is_key_down &&
        key === "escape" &&
        (escapeCancels === true ||
          (escapeCancels === "alone" && modifiers.length === 0))
      ) {
        stopped = true;
        finish();
        return;
      }
      if (is_key_down && key) down.add(key);
      if (is_key_down && hotkey_string) {
        if (key) keyed = hotkey_string;
        else modifierOnly = hotkey_string;
        setPartial(hotkey_string);
      } else if (!is_key_down && key && !down.has(key)) {
        // A release of a key pressed before the capture began.
        return;
      } else if (!is_key_down && key) {
        // Commit the keyed combo, never bare modifiers (that overwrote bindings).
        const binding = keyed || hotkey_string;
        if (binding) {
          stopped = true;
          commit(binding);
        }
      } else if (!is_key_down && !key && !modifiers.length && !keyed) {
        if (modifierOnly) {
          stopped = true;
          commit(modifierOnly);
        }
      }
    });
    return () => {
      stopped = true;
      pending.then((unlisten) => unlisten());
    };
  }, [capturing, handyKeys, commit, escapeCancels, finish]);

  // Tauri shortcuts: this window's own key events.
  useEffect(() => {
    if (!capturing || handyKeys) return;
    const pressed = new Set<string>();
    const recorded: string[] = [];
    const onDown = (e: KeyboardEvent) => {
      if (endsCapture(escapeCancels, e)) return;
      e.preventDefault();
      const key = normalizeKey(getKeyName(e, osType));
      pressed.add(key);
      if (!recorded.includes(key)) recorded.push(key);
      setPartial(recorded.join("+"));
    };
    const onUp = (e: KeyboardEvent) => {
      e.preventDefault();
      pressed.delete(normalizeKey(getKeyName(e, osType)));
      if (pressed.size || !recorded.length) return;
      const sorted = [...recorded].sort(
        (a, b) => +!MODIFIERS.includes(a) - +!MODIFIERS.includes(b),
      );
      commit(sorted.join("+"));
    };
    window.addEventListener("keydown", onDown);
    window.addEventListener("keyup", onUp);
    return () => {
      window.removeEventListener("keydown", onDown);
      window.removeEventListener("keyup", onUp);
    };
  }, [capturing, handyKeys, commit, escapeCancels, osType]);

  return { capturing, partial, start, cancel };
};
