// DanyWhere: while a field records a combination, what is pressed reaches
// nothing else in the window: no shortcut of the application or a page, and
// no button that has the focus. One test per key, for both keyboard
// libraries; each presses it once more afterwards, when it works again.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import { act, cleanup, fireEvent, screen } from "@testing-library/react";
import React, { useEffect } from "react";
import type { AppSettings } from "@/bindings";
import { useDebugShortcut } from "@/hooks/useDebugShortcut";
import { useShortcutCapture } from "@/hooks/useShortcutCapture";
import { useWindowKeys } from "@/hooks/useWindowKeys";
import {
  callsOf,
  emitEvent,
  mockCommand,
  ok,
  type CommandName,
} from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";

setDefaultTimeout(60_000);
afterEach(cleanup);

type OSType = Parameters<typeof setOsType>[0];

let heard: string[] = [];
let pressedBeside = 0;

const Page: React.FC<{ os: OSType }> = ({ os }) => {
  useWindowKeys(true);
  useDebugShortcut();
  const { start } = useShortcutCapture("field", os, {
    escapeCancels: true,
    onCapture: () => {},
  });
  // As the pages listen for ⌘Z, the search in the editor, Escape.
  useEffect(() => {
    const note = (event: KeyboardEvent) => void heard.push(event.key);
    window.addEventListener("keydown", note);
    document.addEventListener("keyup", note);
    return () => {
      window.removeEventListener("keydown", note);
      document.removeEventListener("keyup", note);
    };
  }, []);
  return (
    <>
      <button onClick={() => void start()}>{`record`}</button>
      <button
        onClick={() => {
          pressedBeside += 1;
        }}
        onKeyDown={() => heard.push("beside")}
      >
        {`beside`}
      </button>
    </>
  );
};

const show = async (os: OSType, library: "tauri" | "handy_keys") => {
  setOsType(os);
  heard = [];
  mockCommand("suspendAllBindings", async () => ok(null));
  mockCommand("startHandyKeysRecording", async () => ok(null));
  await renderPage(<Page os={os} />, {
    settings: settingsWith({
      keyboard_implementation: library,
    } as Partial<AppSettings>),
  });
  await act(async () => fireEvent.click(screen.getByText("record")));
  await settle();
  screen.getByText("beside").focus();
};
const LISTENED: CommandName[] = [
  "openPage",
  "quitApp",
  "zoomWindow",
  "changeDebugModeSetting",
];
const made = () => LISTENED.flatMap((name) => callsOf(name)).length;

type Keys = Partial<KeyboardEventInit> & { key: string; code: string };
/** Down and up on what has the focus; whether the page may do what the key
 * does by itself. */
const strike = async (keys: Keys): Promise<boolean> => {
  const at = screen.getByText("beside");
  let free = true;
  await act(async () => {
    free = fireEvent.keyDown(at, { ...keys, cancelable: true });
    free = fireEvent.keyUp(at, { ...keys, cancelable: true }) && free;
  });
  await settle();
  return free;
};

const CTRL = { ctrlKey: true };
const CMD = { metaKey: true };
const SHORTCUTS: [string, OSType, Keys][] = [
  ["the settings", "linux", { ...CTRL, key: ",", code: "Comma" }],
  ["History", "linux", { ...CTRL, key: "1", code: "Digit1" }],
  ["the manual", "linux", { ...CTRL, key: "2", code: "Digit2" }],
  ["the editor", "linux", { ...CTRL, key: "3", code: "Digit3" }],
  ["the search", "linux", { ...CTRL, key: "f", code: "KeyF" }],
  ["Quit", "linux", { ...CTRL, key: "q", code: "KeyQ" }],
  ["a larger window", "linux", { ...CTRL, key: "+", code: "Equal" }],
  ["a smaller window", "linux", { ...CTRL, key: "-", code: "Minus" }],
  ["the window's own size", "linux", { ...CTRL, key: "0", code: "Digit0" }],
  ["debug mode", "linux", { ...CTRL, shiftKey: true, key: "D", code: "KeyD" }],
  [
    "debug mode on macOS, with ⌘",
    "macos",
    { ...CMD, shiftKey: true, key: "d", code: "KeyD" },
  ],
  [
    "debug mode on macOS, with ⌃",
    "macos",
    { ...CTRL, shiftKey: true, key: "D", code: "KeyD" },
  ],
];
/** Those that only the pages' own listeners take. */
const OF_PAGES: [string, OSType, Keys][] = [
  ["undo", "macos", { ...CMD, key: "z", code: "KeyZ" }],
  ["the next place found", "windows", { key: "F3", code: "F3" }],
  ["Enter on a button", "macos", { key: "Enter", code: "Enter" }],
  ["the space bar on a button", "macos", { key: " ", code: "Space" }],
  ["Tab to the next field", "macos", { key: "Tab", code: "Tab" }],
  ["an arrow key", "linux", { key: "ArrowDown", code: "ArrowDown" }],
];

for (const library of ["tauri", "handy_keys"] as const) {
  for (const [name, os, keys] of SHORTCUTS)
    test(`a field that records keeps what opens or changes ${name} (${library})`, async () => {
      await show(os, library);
      const before = made();
      expect(await strike(keys)).toBe(false);
      expect([made() - before, heard]).toEqual([0, []]);
      // Escape ends the recording, if the keys didn't; then it works.
      if (library === "handy_keys")
        await strike({ key: "Escape", code: "Escape" });
      heard = [];
      await strike(keys);
      expect(made() - before).toBe(1);
    });
  for (const [name, os, keys] of OF_PAGES)
    test(`a field that records keeps ${name} (${library})`, async () => {
      await show(os, library);
      expect(await strike(keys)).toBe(false);
      expect(heard).toEqual([]);
      if (library === "handy_keys")
        await strike({ key: "Escape", code: "Escape" });
      heard = [];
      expect(await strike(keys)).toBe(true);
      expect(heard.length).toBe(3);
    });
}

test("the Escape that ends a recording closes nothing else", async () => {
  await show("macos", "handy_keys");
  expect(await strike({ key: "Escape", code: "Escape" })).toBe(false);
  expect(heard).toEqual([]);
});

test("a key reported as up before the window hears it presses no button that has the focus by then", async () => {
  await show("macos", "handy_keys");
  const at = screen.getByText("beside");
  const space = { key: " ", code: "Space", cancelable: true };
  const report = (is_key_down: boolean) =>
    emitEvent("handyKeysEvent", {
      hotkey_string: "space",
      is_key_down,
      key: "space",
      modifiers: [],
    } as never);
  await act(async () => {
    fireEvent.keyDown(at, space);
    report(true);
  });
  await act(async () => report(false));
  await settle();
  let free = true;
  await act(async () => {
    free = fireEvent.keyDown(at, { ...space, repeat: true });
    free = fireEvent.keyUp(at, space) || free;
  });
  expect([free, heard, pressedBeside]).toEqual([false, [], 0]);
  // The next press is the button's again.
  expect(await strike({ key: " ", code: "Space" })).toBe(true);
});
