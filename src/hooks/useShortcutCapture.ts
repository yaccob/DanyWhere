import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { notify } from "@/stores/noticeStore";
import { commands, events, type KeyChoiceProblem } from "@/bindings";
import { useShowManualPage } from "@/hooks/useOpenManual";
import { useScopePlace } from "@/hooks/useScopedDraft";
import { useSettings } from "@/hooks/useSettings";
import { MANUAL_PAGES } from "@/lib/manual";
import { leftForOwnWindow } from "@/lib/thisWindow";
import { RefusalShown } from "@/components/settings/profiles/scope/profileWriter";
import { keyChoiceText } from "@/lib/keyChoice";
import {
  beginKeyCapture,
  captureInstead,
  inCaptureTurn,
} from "@/lib/keyCapture";
import { shortcutRefusalText } from "@/lib/shortcutRefusal";
import {
  storeKeyRefLabel,
  storeLayerName,
} from "@/components/settings/end-keys/keyRefLabel";
import { brokeOff, causeOf } from "@/lib/shortcutsFailure";
import { MODIFIERS, recordedKeyName, type OSType } from "@/lib/utils/keyboard";
import {
  askPressedKeyNames,
  pressedKey,
  type PressedKeyNames,
} from "@/lib/utils/pressedKey";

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
  os: string,
): string =>
  shortcutRefusalText(error, t, storeKeyRefLabel(t), os, storeLayerName(t)) ??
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

/** Keys that end in a press of one of a mouse's three main buttons. */
const CLICK = /(^|\+)mouse(left|right|middle)$/;

/**
 * Records a new binding via handy-keys events, or this window's key events
 * with all bindings suspended. `inert` records without saving;
 * `escapeCancels` makes Escape exit instead of recording (`"alone"`: only
 * an Escape without a modifier). DanyWhere:
 * `onCapture` takes the recorded combination instead of storing it as the
 * binding (an end shortcut's, end_keys.rs); a thrown error is shown.
 *
 * DanyWhere: keys that can't work on this computer (`key_choice`: Fn on
 * Windows, no Ctrl, Alt or Win where that isn't registered, keys another
 * program has) are neither stored nor handed on: the capture goes on, and
 * `refusal` says why until other keys are pressed. One check for every
 * field, in the setup and in the settings.
 *
 * DanyWhere: `lookUp` records keys only to find what is on them, through
 * `onCapture`: they are kept nowhere, so keys that can't work here do as
 * well, and any window that comes to the front ends it, with the keys
 * pressed so far if there are any, since those may be what brought it there.
 */
export const useShortcutCapture = (
  bindingId: string,
  osType: OSType,
  {
    onDone,
    inert = false,
    escapeCancels = false,
    onCapture,
    lookUp = false,
  }: {
    onDone?: () => void;
    inert?: boolean;
    escapeCancels?: boolean | "alone";
    onCapture?: (binding: string) => Promise<void> | void;
    lookUp?: boolean;
  } = {},
) => {
  const { t } = useTranslation();
  const { getSetting, updateBinding } = useSettings();
  const showManualPage = useShowManualPage();
  const handyKeys =
    !inert && getSetting("keyboard_implementation") === "handy_keys";
  const [capturing, setCapturing] = useState(false);
  const [partial, setPartial] = useState("");
  // DanyWhere: why the keys pressed last can't work here, and a new round
  // of listening after them.
  const [refusal, setRefusal] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  // DanyWhere: which names take the keys of this keyboard, asked anew for
  // each capture and as its keys go up, since the layout may have changed.
  const keyNames = useRef<PressedKeyNames>({});
  const onDoneRef = useRef(onDone);
  onDoneRef.current = onDone;

  // What the capture holds in the backend, released on end or unmount.
  const held = useRef<"handyKeys" | "bindings" | null>(null);
  const giveBack = useCallback(async () => {
    const was = held.current;
    held.current = null;
    if (was === "handyKeys") {
      const stopped = await commands
        .stopHandyKeysRecording()
        .catch((error) => ({ status: "error" as const, error }));
      if (stopped?.status !== "error") return;
      // It refuses where the keyboard library was switched meanwhile; the
      // shortcuts come back whatever came of the recording.
      console.error("Couldn't stop recording keys:", stopped.error);
    }
    if (was) await commands.resumeAllBindings().catch(console.error);
  }, []);
  const release = useCallback(
    async () => (held.current ? inCaptureTurn(giveBack) : undefined),
    [giveBack],
  );
  /** A capture asked for whose answer isn't here yet, whether nobody waits
   * for it any more (what it then got is given back at once), and whether
   * the window lost the focus meanwhile. */
  const asking = useRef<{ over: boolean; blurred: boolean } | null>(null);
  useEffect(
    () => () => {
      if (asking.current) asking.current.over = true;
      release();
    },
    [release],
  );

  const finish = useCallback(async () => {
    setCapturing(false);
    setPartial("");
    setRefusal(null);
    await release();
    onDoneRef.current?.();
  }, [release]);

  // What a commit stores with, as of the last render. Every key re-renders
  // the page (`setPartial`), and in a scope `updateBinding` and an end's
  // `onCapture` are new functions each time; were they dependencies of
  // `commit`, the key effects below would restart mid-capture and forget
  // the keys held so far (without Accessibility each event has one key).
  const latest = useRef({
    bindingId,
    inert,
    onCapture,
    t,
    updateBinding,
    osType,
    lookUp,
  });
  latest.current = {
    bindingId,
    inert,
    onCapture,
    t,
    updateBinding,
    osType,
    lookUp,
  };

  // DanyWhere: the profile whose page is around: keys pressed for one are
  // stored in no other, so the page's turn to another one ends a capture.
  const place = useScopePlace();
  const placeNow = useRef(place);
  placeNow.current = place;

  /** Says why the keys can't work, and listens on. */
  const refuse = useCallback((problem: KeyChoiceProblem) => {
    const now = latest.current;
    setPartial("");
    setRefusal(keyChoiceText(problem, now.t, now.osType));
    setRound((n) => n + 1);
  }, []);

  const commit = useCallback(
    async (binding: string) => {
      const now = latest.current;
      const pressedFor = placeNow.current;
      if (!now.inert && !now.lookUp) {
        const problem = await commands
          .checkKeyChoice(now.bindingId, binding)
          .catch((error) => {
            console.error("Couldn't check the keys:", error);
            return null;
          });
        if (placeNow.current !== pressedFor) return;
        if (problem) {
          refuse(problem);
          return;
        }
      }
      try {
        if (now.onCapture) await now.onCapture(binding);
        else if (!now.inert) await now.updateBinding(now.bindingId, binding);
      } catch (error) {
        console.error("Failed to change binding:", error);
        // A scoped write's notice already said why.
        if (!(error instanceof RefusalShown)) {
          notify({
            cause: "person",
            title: bindingErrorTitle(String(error), now.t, now.osType),
          });
        }
      }
      await finish();
    },
    [finish, refuse],
  );

  /** Resolves to whether capture began. */
  const start = useCallback(async () => {
    if (held.current || asking.current) return false;
    const asked = { over: false, blurred: false };
    asking.current = asked;
    const askedFor = placeNow.current;
    const over = () => asked.over || placeNow.current !== askedFor;
    /** Has the shortcuts off, or says why not. */
    const ask = async (): Promise<boolean> => {
      // Nobody waits any more for what waited for its turn.
      if (over()) return false;
      if (!handyKeys) keyNames.current = await askPressedKeyNames(osType);
      if (over()) return false;
      if (handyKeys) {
        // Refused while macOS Secure Input is on (no key events would
        // arrive); the backend also shows the warning banner the notice
        // points at.
        const result = await commands
          .startHandyKeysRecording(bindingId)
          .catch((error) => {
            // It broke off somewhere: what it got is given back.
            held.current = "handyKeys";
            return { status: "error" as const, error: brokeOff(error) };
          });
        if (result.status === "error") {
          await giveBack();
          if (result.error.kind === "secure_input") {
            notify({
              cause: "person",
              title: t("secureInput.recorderBlocked"),
              action: {
                label: t("secureInput.learnMore"),
                onClick: () => showManualPage(MANUAL_PAGES.secureInput),
              },
            });
          } else {
            notify({
              cause: causeOf(result.error),
              title: t("settings.general.shortcut.errors.set", {
                error: result.error.message,
              }),
            });
          }
          return false;
        }
        held.current = "handyKeys";
      } else if (!inert) {
        // The backend asked for the shortcuts back where they didn't go off
        // in time: a field that listened then could start a dictation.
        const suspended = await commands.suspendAllBindings().catch((error) => {
          held.current = "bindings";
          return { status: "error" as const, error: brokeOff(error) };
        });
        if (suspended.status === "error") {
          await giveBack();
          notify({
            cause: causeOf(suspended.error),
            title: t("settings.general.shortcut.errors.set", {
              error: suspended.error.message,
            }),
          });
          return false;
        }
        held.current = "bindings";
      }
      // Left for another window of DanyWhere before it listened, the field
      // hears of no blur any more that would end it.
      const left =
        asked.blurred && (await leftForOwnWindow().catch(() => false));
      if (!left && !over()) return true;
      await giveBack();
      return false;
    };
    // Two fields listening at once would share one key, and the end of the
    // one give the shortcuts back to the other.
    if (!inert)
      captureInstead(() => {
        asked.over = true;
        if (held.current && asking.current !== asked) void finish();
      });
    const began = await (inert ? ask() : inCaptureTurn(ask));
    asking.current = null;
    if (!began) return false;
    setPartial("");
    setRefusal(null);
    setCapturing(true);
    return true;
  }, [
    bindingId,
    finish,
    giveBack,
    handyKeys,
    inert,
    osType,
    showManualPage,
    t,
  ]);

  const cancel = useCallback(() => {
    if (capturing) finish();
  }, [capturing, finish]);

  const begunFor = useRef(place);
  useEffect(() => {
    if (begunFor.current === place) return;
    begunFor.current = place;
    cancel();
  }, [place, cancel]);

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

  // DanyWhere: a click in the app's other window ends a capture as one
  // beside the field does, and so does closing this window: the backend
  // reports what is typed there as well. Another app in front ends none,
  // since the keys pressed may be what brought it there.
  useEffect(() => {
    if (!capturing) return;
    if (lookUp) return;
    let over = false;
    const onBlur = () =>
      leftForOwnWindow()
        .then((left) => {
          if (left && !over) finish();
        })
        .catch((error) =>
          console.error("Couldn't see which window is in front:", error),
        );
    window.addEventListener("blur", onBlur);
    return () => {
      over = true;
      window.removeEventListener("blur", onBlur);
    };
  }, [capturing, finish, lookUp]);
  const pressedSoFar = useRef(partial);
  pressedSoFar.current = partial;
  useEffect(() => {
    const onBlur = () => {
      if (asking.current) {
        asking.current.blurred = true;
        if (lookUp) asking.current.over = true;
      }
      if (!lookUp || !held.current) return;
      const keys = pressedSoFar.current;
      // The click that brought the other window is no key looked for.
      void (keys && !CLICK.test(keys) ? commit(keys) : finish());
    };
    window.addEventListener("blur", onBlur);
    return () => window.removeEventListener("blur", onBlur);
  }, [lookUp, commit, finish]);

  // DanyWhere: every key is the field's while it records: the window's own
  // keys rest, and what a key does by itself doesn't happen. On macOS the
  // menu bar gets a key only where the page left it, so ⌘Q recorded here
  // doesn't end DanyWhere.
  useEffect(() => {
    if (!capturing) return;
    const over = beginKeyCapture();
    const take = (e: KeyboardEvent) => e.preventDefault();
    window.addEventListener("keydown", take, true);
    return () => {
      window.removeEventListener("keydown", take, true);
      over();
    };
  }, [capturing]);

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
    const pending = events.handyKeysEvent.listen((event) => {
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
        setRefusal(null);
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
  }, [capturing, handyKeys, commit, escapeCancels, finish, round]);

  // Tauri shortcuts: this window's own key events.
  useEffect(() => {
    if (!capturing || handyKeys) return;
    // DanyWhere: by the key itself, since its name may be another once it
    // goes up (a keypad key on Windows whose Shift went up before it).
    const pressed = new Set<string>();
    const idOf = (e: KeyboardEvent) => e.code || recordedKeyName(e, osType);
    const downs: KeyboardEvent[] = [];
    let over = false;
    const named = (events: KeyboardEvent[]) => {
      const keys = events.map((e) => pressedKey(e, osType, keyNames.current));
      return {
        names: [...new Set(keys.map((key) => key.name))],
        // One of them is a key the system's shortcuts have no name for.
        refused: keys.some((key) => key.refused),
      };
    };
    const onDown = (e: KeyboardEvent) => {
      if (endsCapture(escapeCancels, e)) return;
      e.preventDefault();
      const id = idOf(e);
      // The Enter that began the capture, still held down.
      if (e.repeat && !pressed.has(id)) return;
      pressed.add(id);
      if (!e.repeat) downs.push(e);
      setPartial(named(downs).names.join("+"));
      setRefusal(null);
    };
    const onUp = async (e: KeyboardEvent) => {
      e.preventDefault();
      pressed.delete(idOf(e));
      if (pressed.size || !downs.length) return;
      const events = [...downs];
      // By the layout these keys were pressed with: a second keyboard may
      // have one of its own, and X11 lists that of the one used last.
      const now = await askPressedKeyNames(osType);
      if (over) return;
      if (Object.keys(now).length) keyNames.current = now;
      const { names, refused } = named(events);
      if (refused && !latest.current.inert && !latest.current.lookUp) {
        refuse("cannot_be_registered");
        return;
      }
      const sorted = names.sort(
        (a, b) => +!MODIFIERS.includes(a) - +!MODIFIERS.includes(b),
      );
      commit(sorted.join("+"));
    };
    window.addEventListener("keydown", onDown);
    window.addEventListener("keyup", onUp);
    return () => {
      over = true;
      window.removeEventListener("keydown", onDown);
      window.removeEventListener("keyup", onUp);
    };
  }, [capturing, handyKeys, commit, refuse, escapeCancels, osType, round]);

  return { capturing, partial, refusal, start, cancel };
};
