// DanyWhere: while a field records a key every shortcut is off, and whatever
// ends it gives them back: nobody may be left without the dictation's key,
// and no shortcut may be on while a field listens, or the key recorded
// starts a dictation. Sequences at random run against that rule, with a
// backend that takes commands beside each other and answers when it likes.
import { beforeEach, expect, setDefaultTimeout, test } from "bun:test";
import { act, cleanup, fireEvent, screen } from "@testing-library/react";
import React, { useRef } from "react";
import { useShortcutCapture } from "@/hooks/useShortcutCapture";
import { usePressAway } from "@/hooks/usePressAway";
import { keyCaptureRuns } from "@/lib/keyCapture";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { renderPage, settle } from "@/test/render";
import { mockIpc } from "@/test/tauri-mock";
import { asWindow } from "@/test/windows";
import en from "@/i18n/locales/en/translation.json";

setDefaultTimeout(60_000);

type Library = "tauri" | "handy_keys";

const Field: React.FC<{ name: string; lookUp: boolean }> = ({
  name,
  lookUp,
}) => {
  const box = useRef<HTMLDivElement>(null);
  const { capturing, refusal, start, cancel } = useShortcutCapture(
    name,
    "linux",
    {
      escapeCancels: true,
      lookUp,
      onCapture: (keys) => void taken.push(keys),
    },
  );
  usePressAway(capturing, box, cancel);
  return (
    <div ref={box} data-testid={name} data-listens={capturing || undefined}>
      <button onClick={() => void start()}>{`start ${name}`}</button>
      <p>{refusal}</p>
    </div>
  );
};

let taken: string[] = [];
/** The backend: whether the shortcuts are off, and a key recording runs. */
let backend = { off: false, records: false };
/** What it hasn't worked off yet; each is done as it is taken. */
let waiting: (() => void)[] = [];

const later = <T,>(work: () => T): Promise<T> => {
  return new Promise((resolve) => waiting.push(() => resolve(work())));
};

/** Plays the backend; `prompt`ly it answers at once. */
const play = (prompt: boolean) => {
  const run = prompt ? async <T,>(work: () => T): Promise<T> => work() : later;
  mockCommand("suspendAllBindings", () =>
    run(() => {
      backend.off = true;
      return ok(null);
    }),
  );
  mockCommand("resumeAllBindings", () =>
    run(() => {
      backend.off = false;
      return ok(null);
    }),
  );
  mockCommand("startHandyKeysRecording", (async () => {
    // Off, then the recording: another command may come between.
    await run(() => (backend.off = true));
    return run(() => {
      if (backend.records) {
        backend.off = false;
        return {
          status: "error",
          error: { kind: "other", cause: "app", message: "Already recording" },
        };
      }
      backend.records = true;
      return ok(null);
    });
  }) as never);
  mockCommand("stopHandyKeysRecording", (async () => {
    await run(() => (backend.records = false));
    return run(() => {
      backend.off = false;
      return ok(null);
    });
  }) as never);
};

beforeEach(() => {
  taken = [];
  waiting = [];
  backend = { off: false, records: false };
  asWindow("settings");
  mockIpc("plugin:window|get_all_windows", () => ["main", "settings"]);
  mockIpc("plugin:window|is_focused", () => false);
  mockIpc("plugin:window|is_visible", () => true);
});

let put: (fields: string[]) => void = () => {};
const Page: React.FC = () => {
  const [fields, setFields] = React.useState(["find", "change"]);
  put = setFields;
  return (
    <>
      <p data-testid="beside" />
      {fields.map((name) => (
        <Field key={name} name={name} lookUp={name === "find"} />
      ))}
    </>
  );
};

const show = async (library: Library, prompt = true) => {
  cleanup();
  play(prompt);
  const settings = settingsWith({});
  (settings as unknown as Record<string, unknown>).keyboard_implementation =
    library;
  await renderPage(<Page />, { settings });
};

const listening = () =>
  [...document.querySelectorAll<HTMLElement>("[data-listens]")].map(
    (one) => one.dataset.testid,
  );
const click = (name: string, button = 0) =>
  act(async () => {
    const on = screen.queryByText(`start ${name}`);
    if (!on) return;
    fireEvent.pointerDown(on, { button });
    fireEvent.click(on);
  });
const blur = () =>
  act(async () => {
    window.dispatchEvent(new Event("blur"));
  });
const reported = (hotkey: string, is_key_down: boolean, key: string) =>
  act(async () => {
    emitEvent("handyKeysEvent", {
      modifiers: [],
      key,
      is_key_down,
      hotkey_string: hotkey,
    });
  });

/** Numbers at random that are the same in every run (mulberry32). */
const random = (seed: number) => () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let n = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  n = (n + Math.imul(n ^ (n >>> 7), 61 | n)) ^ n;
  return ((n ^ (n >>> 14)) >>> 0) / 4294967296;
};

for (const library of ["tauri", "handy_keys"] as const) {
  test(`whatever happens in whatever order, the shortcuts are off exactly while a field listens (${library})`, async () => {
    const wrong: string[] = [];
    let began = 0;
    for (let seed = 1; seed <= 60; seed++) {
      const next = random(seed);
      await show(library, false);
      const done: string[] = [];
      const answer = (which: number) =>
        act(async () => {
          waiting.splice(which, 1)[0]?.();
        });
      const steps: Record<string, () => Promise<unknown>> = {
        find: () => click("find"),
        change: () => click("change"),
        escape: () =>
          act(async () => {
            fireEvent.keyDown(document.body, { key: "Escape", code: "Escape" });
          }),
        beside: () =>
          act(async () => {
            fireEvent.pointerDown(screen.getByTestId("beside"));
          }),
        blur,
        key: async () => {
          if (library === "handy_keys") {
            await reported("f7", true, "f7");
            await reported("f7", false, "f7");
          } else
            await act(async () => {
              fireEvent.keyDown(window, { key: "F7", code: "F7" });
              fireEvent.keyUp(window, { key: "F7", code: "F7" });
            });
        },
        down: () =>
          library === "handy_keys"
            ? reported("f8", true, "f8")
            : act(async () => {
                fireEvent.keyDown(window, { key: "F8", code: "F8" });
              }),
        away: () => act(async () => put(next() < 0.5 ? ["change"] : ["find"])),
        back: () => act(async () => put(["find", "change"])),
      };
      const names = Object.keys(steps);
      const check = (when: string) => {
        if (listening().length > 0) began += 1;
        if (listening().length > 0 && !backend.off)
          wrong.push(`${seed}: on while it listens after ${when}`);
      };
      for (let i = 0; i < 25; i++) {
        if (waiting.length && next() < 0.55) {
          done.push("answer");
          await answer(Math.floor(next() * waiting.length));
        } else {
          const name = names[Math.floor(next() * names.length)];
          done.push(name);
          await steps[name]();
        }
        check(done.join(" "));
      }
      while (waiting.length) await answer(0);
      check(`${done.join(" ")}, all answered`);
      if (listening().length === 0 && backend.off)
        wrong.push(`${seed}: off for good after ${done.join(" ")}`);
      // And from wherever it stands, the page's end is the end.
      cleanup();
      await settle();
      while (waiting.length) await answer(0);
      if (backend.off || backend.records || keyCaptureRuns())
        wrong.push(`${seed}: off after the page's end, ${done.join(" ")}`);
    }
    expect(wrong).toEqual([]);
    expect(began).toBeGreaterThan(100);
    expect(callsOf("changeBinding").length).toBe(0);
  });

  test(`a field left for another window of DanyWhere before it listens doesn't begin (${library})`, async () => {
    await show(library, false);
    await click("change");
    mockIpc(
      "plugin:window|is_focused",
      (args) => (args as { label: string }).label === "main",
    );
    await blur();
    for (let i = 0; i < 4; i++) {
      await act(async () => waiting.splice(0).forEach((answer) => answer()));
      await settle();
    }
    expect([listening(), backend.off]).toEqual([[], false]);
  });

  test(`what breaks off as the shortcuts go off gives them back (${library})`, async () => {
    await show(library);
    const breaks = async () => {
      backend.off = true;
      throw new Error("broke off");
    };
    mockCommand("suspendAllBindings", breaks as never);
    mockCommand("startHandyKeysRecording", breaks as never);
    await click("find");
    await settle();
    expect([listening(), backend.off]).toEqual([[], false]);
  });
}

test("a recording that can't be stopped, its keyboard library switched meanwhile, gives the shortcuts back all the same", async () => {
  await show("handy_keys");
  mockCommand("stopHandyKeysRecording", (async () => ({
    status: "error",
    error: "handy-keys is not the active keyboard implementation",
  })) as never);
  await click("find");
  expect([listening(), backend.off]).toEqual([["find"], true]);
  await act(async () => {
    fireEvent.pointerDown(screen.getByTestId("beside"));
  });
  expect([listening(), backend.off]).toEqual([[], false]);
});

test("a click into another window is no key looked for, a mouse's other buttons are", async () => {
  await show("handy_keys");
  for (const main of ["mouseleft", "ctrl+mouseright", "mousemiddle"]) {
    await click("find");
    await reported(main, true, main.split("+").pop()!);
    await blur();
    expect([listening(), backend.off, taken]).toEqual([[], false, []]);
  }
  // Pressed with the pointer anywhere on the page.
  await click("find");
  await reported("mousex1", true, "mousex1");
  await act(async () => {
    fireEvent.pointerDown(screen.getByTestId("beside"), { button: 3 });
  });
  await reported("mousex1", false, "mousex1");
  expect([listening(), backend.off, taken]).toEqual([[], false, ["mousex1"]]);
});

test("the Enter that began it, still held down, is no key pressed", async () => {
  await show("tauri");
  await click("find");
  await act(async () => {
    fireEvent.keyDown(window, { key: "Enter", code: "Enter", repeat: true });
    fireEvent.keyUp(window, { key: "Enter", code: "Enter" });
  });
  expect([listening(), taken]).toEqual([["find"], []]);
  await act(async () => {
    fireEvent.keyDown(window, { key: "F7", code: "F7" });
    fireEvent.keyDown(window, { key: "F7", code: "F7", repeat: true });
    fireEvent.keyUp(window, { key: "F7", code: "F7" });
  });
  expect([listening(), taken]).toEqual([[], ["f7"]]);
});

// The keys as a German keyboard sends them; the names are the X server's
// (`key_combo/pressed_keys_cases.json`).
const press = (key: string, code: string, keyCode = 0) =>
  act(async () => {
    const event = { key, code, keyCode, ctrlKey: true };
    fireEvent.keyDown(window, {
      key: "Control",
      code: "ControlLeft",
      keyCode: 17,
    });
    fireEvent.keyDown(window, event);
    fireEvent.keyUp(window, event);
    fireEvent.keyUp(window, {
      key: "Control",
      code: "ControlLeft",
      keyCode: 17,
    });
  });
const GERMAN: Record<string, string[]> = {
  KeyY: ["z"],
  KeyZ: ["y"],
  Slash: ["-"],
  Semicolon: [],
};
const ENGLISH: Record<string, string[]> = {
  KeyY: ["y"],
  KeyZ: ["z"],
  Slash: ["/"],
  Semicolon: [";"],
};
const german = () => mockCommand("getPressedKeyNames", () => GERMAN);

test("the system's shortcuts get the key pressed on a German keyboard, not the one an English one has there", async () => {
  await show("tauri");
  german();
  for (const [key, code] of [
    ["z", "KeyY"],
    ["y", "KeyZ"],
    ["-", "Slash"],
  ]) {
    await click("change");
    await press(key, code);
  }
  expect(taken).toEqual(["ctrl+z", "ctrl+y", "ctrl+-"]);
});

test("a key the system's shortcuts can't take is refused at the field, which goes on listening", async () => {
  await show("tauri");
  german();
  await click("change");
  await press("ö", "Semicolon");
  expect([listening(), taken]).toEqual([["change"], []]);
  expect(
    screen.queryByText(en.settings.startKeys.notTaken.cannotRegister) === null,
  ).toBe(false);
  await press("z", "KeyY");
  expect([listening(), backend.off, taken]).toEqual([[], false, ["ctrl+z"]]);
});

test("a keyboard that can't be asked records as before, and gives the shortcuts back", async () => {
  await show("tauri");
  mockCommand("getPressedKeyNames", (() =>
    Promise.reject(new Error("no answer"))) as never);
  await click("change");
  await press("z", "KeyY");
  expect([listening(), backend.off, taken]).toEqual([[], false, ["ctrl+y"]]);
});

// A keyboard plugged in beside the first one has a layout of its own under
// X11, and the server's list is that of the one typed on last.
test("a layout that changes while the field listens counts for the keys pressed then", async () => {
  await show("tauri");
  let now = ENGLISH;
  mockCommand("getPressedKeyNames", () => now);
  await click("change");
  now = GERMAN;
  await press("z", "KeyY");
  expect([listening(), taken]).toEqual([[], ["ctrl+z"]]);

  now = ENGLISH;
  await click("change");
  now = GERMAN;
  await press("ö", "Semicolon");
  expect([listening(), taken]).toEqual([["change"], ["ctrl+z"]]);
  // Refused by the layout before, there on the one now.
  now = ENGLISH;
  await press(";", "Semicolon");
  expect([listening(), taken]).toEqual([[], ["ctrl+z", "ctrl+;"]]);
  expect(backend.off).toBe(false);
});

test("Escape leaves a field that refused a key, and nothing is stored", async () => {
  await show("tauri");
  german();
  await click("change");
  await press("ö", "Semicolon");
  await press("ü", "Semicolon");
  expect(listening()).toEqual(["change"]);
  await act(async () => {
    fireEvent.keyDown(window, { key: "Escape", code: "Escape" });
    fireEvent.keyUp(window, { key: "Escape", code: "Escape" });
  });
  expect([listening(), backend.off, taken]).toEqual([[], false, []]);
});

test("a keyboard that no longer answers keeps the names it gave as the field began", async () => {
  await show("tauri");
  german();
  await click("change");
  mockCommand("getPressedKeyNames", (() =>
    Promise.reject(new Error("no answer"))) as never);
  await press("z", "KeyY");
  expect(taken).toEqual(["ctrl+z"]);
});
