/** DanyWhere: the key test of Try it as a hook (`keyTest.ts`): the window's
 * own key events, what it learns of the recording, the two times, and the
 * backend's reason (`get_key_test_reason`, `danywhere_core::key_test`). */
import { useEffect, useReducer, useRef, useState } from "react";
import { commands, events, type KeyTestReason } from "@/bindings";
import {
  getKeyName,
  isComposingKeyEvent,
  normalizeKey,
  type OSType,
} from "@/lib/utils/keyboard";
import {
  askPressedKeyNames,
  pressedKey,
  type PressedKeyNames,
} from "@/lib/utils/pressedKey";
import { useSettings } from "@/hooks/useSettings";
import {
  ANSWER_MS,
  initialKeyTest,
  isWholePress,
  keyTestStep,
  keyTestTimers,
  keyTestView,
  NOTHING_MS,
  shortcutKeysIn,
} from "./keyTest";

export const useKeyTest = ({
  os,
  shortcut,
  bindingId,
  waits,
  preview,
}: {
  os: OSType;
  /** The keys practised; null before the settings are there. */
  shortcut: string | null;
  bindingId: string;
  /** Nothing is waited for: new keys are being recorded, both ways are
   * done, or the server lets nobody in yet. */
  waits: boolean;
  preview: boolean;
}) => {
  const [state, dispatch] = useReducer(keyTestStep, initialKeyTest);
  const [reason, setReason] = useState<KeyTestReason | null>(null);

  // Everything anew when the step opens and when the keys change.
  useEffect(() => {
    dispatch({ type: "begin" });
  }, [shortcut]);

  useEffect(() => {
    dispatch({ type: waits ? "pause" : "resume" });
  }, [waits, shortcut]);

  // The backend's reason for these keys; asked again after each press the
  // window saw that DanyWhere didn't hear (Secure Input comes and goes).
  const askedFor = useRef<string | null>(null);
  useEffect(() => {
    const keys = `${bindingId}=${shortcut ?? ""}`;
    if (askedFor.current !== keys) setReason(null);
    askedFor.current = keys;
    if (preview || !shortcut?.trim()) return;
    let current = true;
    commands
      .getKeyTestReason(bindingId, shortcut)
      .then((found) => current && setReason(found ?? null))
      .catch((error) => console.error("Couldn't ask why keys fail:", error));
    return () => {
      current = false;
    };
  }, [bindingId, shortcut, preview, state.unheard]);

  // What the window learns of the recording.
  useEffect(() => {
    const off = events.recordingStateEvent.listen(({ payload }) => {
      const at = Date.now();
      if (payload.phase === "started") dispatch({ type: "started", at });
      else if (payload.phase === "start_failed")
        dispatch({ type: "startFailed" });
      else if (payload.phase === "locked") dispatch({ type: "locked", at });
      else dispatch({ type: "ended", at });
    });
    return () => {
      off.then((stop) => stop());
    };
  }, []);

  // The window's own keys: only those of the shortcut are kept, nothing is
  // held back from the note, and nothing goes to the log.
  const { getSetting } = useSettings();
  const bySystem = getSetting("keyboard_implementation") === "tauri";
  // With the system's shortcuts the keys are named as the field that
  // recorded them names them; by their places until the names are there.
  const keyNames = useRef<PressedKeyNames>({});
  useEffect(() => {
    if (!bySystem || !shortcut || waits) return;
    let current = true;
    void askPressedKeyNames(os).then((names) => {
      if (current) keyNames.current = names;
    });
    return () => {
      current = false;
    };
  }, [bySystem, shortcut, waits, os]);
  const down = useRef<string[]>([]);
  useEffect(() => {
    if (!shortcut || waits) return;
    down.current = [];
    const name = (event: KeyboardEvent) => {
      if (!bySystem) return normalizeKey(getKeyName(event, os));
      const key = pressedKey(event, os, keyNames.current);
      // Never a shortcut's key, though it may say the same letter.
      return key.refused ? event.code : key.name;
    };
    const onDown = (event: KeyboardEvent) => {
      if (event.repeat || isComposingKeyEvent(event)) return;
      const key = name(event);
      if (!down.current.includes(key)) down.current = [...down.current, key];
      dispatch({
        type: "windowKeys",
        keys: shortcutKeysIn(down.current, shortcut),
        whole: isWholePress(down.current, shortcut),
      });
    };
    const onUp = (event: KeyboardEvent) => {
      const key = name(event);
      down.current = down.current.filter((held) => held !== key);
    };
    // The window lost the keys' releases: start afresh.
    const onBlur = () => {
      down.current = [];
    };
    window.addEventListener("keydown", onDown, true);
    window.addEventListener("keyup", onUp, true);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onDown, true);
      window.removeEventListener("keyup", onUp, true);
      window.removeEventListener("blur", onBlur);
    };
  }, [shortcut, waits, os, bySystem]);

  // A whole press waits for DanyWhere's answer.
  useEffect(() => {
    if (state.asking === null) return;
    const press = state.asking;
    return keyTestTimers.after(ANSWER_MS, () =>
      dispatch({ type: "noAnswer", press }),
    );
  }, [state.asking]);

  // Nothing for NOTHING_MS.
  useEffect(() => {
    if (state.quiet === null) return;
    const round = state.quiet;
    return keyTestTimers.after(NOTHING_MS, () =>
      dispatch({ type: "quietOver", round }),
    );
  }, [state.quiet]);

  return { view: keyTestView(state), heard: state.heard, reason };
};
