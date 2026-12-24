// DanyWhere: a shortcut field on a page of the defaults or of a profile
// (qa 2026-11-22_2202, "Noch nicht geprüft": "Ob die Seite eine Ablehnung
// beim Ändern einer Starttaste lesbar zeigt, ist offen"). A recorded
// combination goes to the scope; when the backend refuses it, the notice
// says why in words, once, as it does for the end shortcuts, never with the
// backend's code or a binding id. Start shortcuts are a list of their own
// since 2026-11-26 (start-keys/StartKeysSettings.test.tsx); the field is the
// other shortcuts', here Cancel on ⌃⇧V, since the shortcuts of the whole app
// are in no scope (application/ApplicationGeneralSettings.test.tsx).
import { describe, expect, test } from "bun:test";
import { act, cleanup, fireEvent, screen } from "@testing-library/react";
import { OpenManualProvider } from "@/hooks/useOpenManual";
import { MANUAL_PAGES } from "@/lib/manual";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { useNoticeStore } from "@/stores/noticeStore";
import { ShortcutInput } from "./ShortcutInput";
import { callsOf, emitEvent, err, mockCommand } from "@/test/bindings-mock";
import { binding, settingsWith } from "@/test/fixtures";
import {
  press,
  pressKeys,
  raisedNotices,
  renderPage,
  settle,
  typeKeys,
} from "@/test/render";
import { ipcCalls, mockIpc, setOsType } from "@/test/tauri-mock";
import { asWindow } from "@/test/windows";
import recordedKeys from "../../../src-tauri/src/shortcut/recorded_keys_cases.json";

const WORK = "profile_1795300000001";

const PASTE = "cancel";

/** The defaults with Cancel on ⌃⇧V, which the tests record over. */
const DEFAULTS = {
  bindings: { cancel: binding(PASTE, "ctrl+shift+v") },
};

const renderPaste = (scope: Scope = DEFAULTS_SCOPE) =>
  renderPage(<ShortcutInput shortcutId={PASTE} />, {
    settings: settingsWith({
      defaults: DEFAULTS,
      profiles: [{ id: WORK, name: "Work" }],
    }),
    scope,
  });

/** Records Ctrl+E for the paste shortcut, whose combination its field
 * shows as `shown` (macOS writes it with symbols). */
const recordCtrlE = async (shown = "⌃⇧V") => {
  await press(screen.getByText(shown));
  await pressKeys("ControlLeft", "KeyE");
};

describe("a shortcut's field in a scope", () => {
  test("stores the recorded combination in the page's scope", async () => {
    await renderPaste();
    await recordCtrlE();

    expect(callsOf("setProfileEntry")).toEqual([
      [
        DEFAULTS_SCOPE,
        "bindings",
        PASTE,
        binding(PASTE, "ctrl+shift+v", { current_binding: "ctrl+e" }),
      ],
    ]);
    expect(raisedNotices()).toEqual([]);
  });

  test("a combination another shortcut has names that shortcut, once", async () => {
    mockCommand("setProfileEntry", async () =>
      err("conflict:copy_last_transcript"),
    );
    await renderPaste();
    await recordCtrlE();

    expect(raisedNotices()).toEqual([
      "End Without Inserting already uses this shortcut",
    ]);
  });

  test("a combination a hold shortcut has names that hold shortcut", async () => {
    mockCommand("setProfileEntry", async () =>
      err("conflict:hold_key:hold_post"),
    );
    await renderPaste();
    await recordCtrlE();

    expect(raisedNotices()).toEqual([
      "Hold shortcut ⌃⇧ Space held already uses this shortcut",
    ]);
  });

  test("in a profile too", async () => {
    mockCommand("setProfileEntry", async () => err("conflict:cancel"));
    await renderPaste({ kind: "profile", id: WORK });
    await recordCtrlE();

    expect(raisedNotices()).toEqual([
      "Cancel Shortcut already uses this shortcut",
    ]);
  });

  test("on Linux, a combination after which no end would work says so", async () => {
    setOsType("linux");
    mockCommand("setProfileEntry", async () => err("end-key-cannot-end"));
    await renderPaste();
    await recordCtrlE("Ctrl+Shift+V");

    expect(raisedNotices()).toEqual([
      "On Linux a recording could no longer be ended: keep an end shortcut with a start shortcut's combination.",
    ]);
  });

  test("another refusal keeps the backend's reason as the detail", async () => {
    mockCommand("setProfileEntry", async () => err("Invalid shortcut 'e'"));
    await renderPaste();
    await recordCtrlE();

    expect(raisedNotices()).toEqual([
      "Couldn't save the change | Invalid shortcut 'e'",
    ]);
  });
});

// Without Accessibility (the Tauri backend) the field records this window's
// own key events, one at a time, with the page rendering after each
// (qa 2026-11-23_1747, point 2).
describe("recording key by key, as without Accessibility", () => {
  test("a shortcut's field in a scope takes every key", async () => {
    await renderPage(<ShortcutInput shortcutId={PASTE} />, {
      settings: settingsWith({
        defaults: DEFAULTS,
        app: { keyboard_implementation: "tauri" },
      }),
      scope: DEFAULTS_SCOPE,
    });
    await press(screen.getByText("⌃⇧V"));
    await typeKeys("ControlLeft", "AltLeft", "KeyY");

    expect(callsOf("setProfileEntry")).toEqual([
      [
        DEFAULTS_SCOPE,
        "bindings",
        PASTE,
        binding(PASTE, "ctrl+shift+v", {
          current_binding: "ctrl+option+y",
        }),
      ],
    ]);
  });
});

// While DanyWhere reads the keyboard directly (handy_keys), macOS Secure
// Input makes the backend refuse to record (no key events would arrive). The
// notice's How to fix shows DanyWhere's own manual chapter, never another
// project's documentation.
describe("recording while macOS Secure Input blocks the keys", () => {
  test("the notice's How to fix shows the manual's Secure Input chapter", async () => {
    mockCommand("startHandyKeysRecording", async () =>
      err({
        kind: "secure_input" as const,
        message: "secure-input-active",
        cause: "person" as const,
      }),
    );
    const shown: (string | undefined)[] = [];
    await renderPage(
      <OpenManualProvider value={(page) => shown.push(page)}>
        <ShortcutInput shortcutId={PASTE} />
      </OpenManualProvider>,
      {
        settings: settingsWith({
          defaults: DEFAULTS,
          app: { keyboard_implementation: "handy_keys" },
        }),
        scope: DEFAULTS_SCOPE,
      },
    );
    await press(screen.getByText("⌃⇧V"));

    expect(raisedNotices()).toEqual([
      "Can't record shortcuts right now — macOS Secure Input is blocking key events. Resolve the Secure Input warning first.",
    ]);
    const [notice] = useNoticeStore.getState().local;
    expect(notice.action?.label).toBe("How to fix");
    await act(async () => notice.action?.onClick());

    expect(shown).toEqual([MANUAL_PAGES.secureInput]);
    expect(
      ipcCalls().filter((call) => call.cmd === "plugin:opener|open_url"),
    ).toEqual([]);
  });
});

// A field that can't listen says why, and offers "Report a Problem" only
// where the backend's kind of failure names it the app's: the keyboard the
// system keeps from DanyWhere (Accessibility, Input Monitoring, /dev/input)
// and a thread that didn't answer in time (trying again helps) are the
// person's.
describe("a field that can't listen", () => {
  const faults = () =>
    useNoticeStore.getState().local.map(({ fault }) => fault ?? "person");

  const renderWith = (implementation: "handy_keys" | "tauri") =>
    renderPage(<ShortcutInput shortcutId={PASTE} />, {
      settings: settingsWith({
        defaults: DEFAULTS,
        app: { keyboard_implementation: implementation },
      }),
      scope: DEFAULTS_SCOPE,
    });

  test("reading the keyboard without the system's permission is the person's", async () => {
    mockCommand("startHandyKeysRecording", async () =>
      err({
        kind: "no_keyboard_access" as const,
        message: "Accessibility not granted",
        cause: "person" as const,
      }),
    );
    await renderWith("handy_keys");
    await press(screen.getByText("⌃⇧V"));
    expect(faults()).toEqual(["person"]);
    expect(raisedNotices()).toEqual([
      "Failed to set shortcut: Accessibility not granted",
    ]);
  });

  test("the library failing otherwise is the app's", async () => {
    mockCommand("startHandyKeysRecording", async () =>
      err({
        kind: "other" as const,
        message: "no event tap",
        cause: "app" as const,
      }),
    );
    await renderWith("handy_keys");
    await press(screen.getByText("⌃⇧V"));
    expect(faults()).toEqual(["KeyFieldNotListening"]);
  });

  test("shortcuts that didn't go off in time are the person's", async () => {
    mockCommand("suspendAllBindings", async () =>
      err({
        kind: "not_in_time" as const,
        message: "The shortcuts didn't answer within 5 s",
        cause: "person" as const,
      }),
    );
    await renderWith("tauri");
    await press(screen.getByText("⌃⇧V"));
    expect(faults()).toEqual(["person"]);
  });
});

// A shortcut's field (Cancel on General, the whole app's in Application
// settings › General) works without a mouse (review
// 2026-12-05, finding 31): a button that Tab reaches, Enter or Space starts,
// a screen reader names with the shortcut and its keys, and Escape ends
// without changing the combination.
describe("the field without a mouse", () => {
  const IDLE = "Change Cancel Shortcut, now ⌃⇧V";
  const CAPTURING = "Cancel Shortcut: press the new keys. Esc keeps ⌃⇧V.";

  const renderWith = (keyboard: "tauri" | "handy_keys") =>
    renderPage(<ShortcutInput shortcutId={PASTE} />, {
      settings: settingsWith({
        defaults: DEFAULTS,
        app: { keyboard_implementation: keyboard },
      }),
      scope: DEFAULTS_SCOPE,
    });

  /** A key event as DanyWhere's own keyboard reading reports it while it
   * records (handy_keys.rs, `HandyKeysEvent`). */
  const backendKey = async (
    key: string | null,
    isKeyDown: boolean,
    hotkey: string,
    modifiers: string[] = [],
  ) => {
    await act(async () => {
      emitEvent("handyKeysEvent", {
        modifiers,
        key,
        is_key_down: isKeyDown,
        hotkey_string: hotkey,
      });
    });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
  };

  test("is a button Tab stops at, named by the shortcut and its keys", async () => {
    await renderWith("tauri");
    const field = screen.getByRole("button", { name: IDLE });

    expect(field.tagName).toBe("BUTTON");
    expect(field.getAttribute("type")).toBe("button");
    // Stated, so that WebKit's Tab reaches it even while macOS keyboard
    // navigation is off (there Tab skips buttons without a tabindex).
    expect(field.getAttribute("tabindex")).toBe("0");
  });

  test("starting it names what to do and that Escape keeps the keys", async () => {
    await renderWith("tauri");
    await press(screen.getByRole("button", { name: IDLE }));

    expect(screen.getByRole("button", { name: CAPTURING })).toBeTruthy();
  });

  test("Escape alone ends the capture and keeps the combination", async () => {
    await renderWith("tauri");
    await press(screen.getByText("⌃⇧V"));
    await pressKeys("Escape");

    expect(callsOf("setProfileEntry").length).toBe(0);
    expect(callsOf("resumeAllBindings").length).toBe(1);
    expect(screen.getAllByText("⌃⇧V").length).toBe(1);
  });

  // DanyWhere reading the keyboard hears every key of the system, whichever
  // window it is for.
  test("a capture left for DanyWhere's other window, or closed away, records nothing more", async () => {
    for (const [other, visible, recorded] of [
      ["main", true, 0],
      [null, false, 0],
      // Another application in front, as at a system dialog: it goes on.
      [null, true, 1],
    ] as const) {
      cleanup();
      const stored = callsOf("setProfileEntry").length;
      const stopped = callsOf("stopHandyKeysRecording").length;
      asWindow("settings");
      mockIpc("plugin:window|get_all_windows", () => ["main", "settings"]);
      mockIpc(
        "plugin:window|is_focused",
        (args) => (args as { label: string }).label === other,
      );
      mockIpc("plugin:window|is_visible", () => visible);
      await renderWith("handy_keys");
      await press(screen.getByText("⌃⇧V"));
      await act(async () => {
        window.dispatchEvent(new Event("blur"));
      });
      await settle();
      await backendKey("e", true, "ctrl+e", ["ctrl"]);
      await backendKey("e", false, "ctrl+e", ["ctrl"]);

      expect(callsOf("setProfileEntry").length - stored).toBe(recorded);
      expect(callsOf("stopHandyKeysRecording").length - stopped).toBe(1);
    }
  });

  test("with DanyWhere reading the keyboard, Escape ends it too", async () => {
    await renderWith("handy_keys");
    await press(screen.getByText("⌃⇧V"));
    await backendKey("escape", true, "escape");
    await act(async () => {
      fireEvent.keyDown(window, { code: "Escape", key: "Escape" });
    });
    await settle();
    await backendKey("escape", false, "escape");

    expect(callsOf("setProfileEntry").length).toBe(0);
    expect(callsOf("stopHandyKeysRecording").length).toBe(1);
  });

  test("an Escape DanyWhere reports before the window sees it ends it too", async () => {
    // Its own keyboard reading may report both edges of the key before the
    // window gets the key down; Escape alone must not become the
    // combination then.
    await renderWith("handy_keys");
    await press(screen.getByText("⌃⇧V"));
    await backendKey("escape", true, "escape");
    await backendKey("escape", false, "escape");
    await act(async () => {
      fireEvent.keyDown(window, { code: "Escape", key: "Escape" });
    });
    await settle();

    expect(callsOf("setProfileEntry").length).toBe(0);
    expect(callsOf("stopHandyKeysRecording").length).toBe(1);
    expect(screen.getByRole("button", { name: IDLE })).toBeTruthy();
  });

  test("an Escape with a modifier is still recorded, as before", async () => {
    await renderWith("tauri");
    await press(screen.getByText("⌃⇧V"));
    await act(async () => {
      fireEvent.keyDown(window, { code: "ControlLeft", key: "Control" });
      fireEvent.keyDown(window, {
        code: "Escape",
        key: "Escape",
        ctrlKey: true,
      });
      fireEvent.keyUp(window, { code: "Escape", key: "Escape", ctrlKey: true });
      fireEvent.keyUp(window, { code: "ControlLeft", key: "Control" });
    });
    await settle();

    expect(callsOf("setProfileEntry").map((call) => call[3])).toEqual([
      binding(PASTE, "ctrl+shift+v", { current_binding: "ctrl+esc" }),
    ]);
  });

  // With the system's shortcuts the window records the keys: ⌦ (Entf) and
  // the keypad's keys are stored by the names the core reads, never as
  // another key ("delete" is Backspace to handy-keys).
  for (const [code, key, stored, shown] of [
    ["Backspace", "Backspace", "backspace", "⌃⌫"],
    ["Delete", "Delete", "forwarddelete", "⌃⌦"],
    ["Numpad1", "1", "keypad1", "⌃ Keypad 1"],
    ["NumpadAdd", "+", "keypadplus", "⌃ Keypad +"],
    ["NumpadEnter", "Enter", "keypadenter", "⌃⌤"],
  ] as const) {
    test(`${code} is stored as ${stored} and shown so`, async () => {
      await renderWith("tauri");
      await press(screen.getByText("⌃⇧V"));
      await act(async () => {
        fireEvent.keyDown(window, { code: "ControlLeft", key: "Control" });
        fireEvent.keyDown(window, { code, key, ctrlKey: true });
      });
      expect(screen.queryAllByText(shown).length).toBe(1);
      await act(async () => {
        // The key's other name once Shift or Num Lock changed meanwhile.
        fireEvent.keyUp(window, { code, key: "End", ctrlKey: true });
        fireEvent.keyUp(window, { code: "ControlLeft", key: "Control" });
      });
      await settle();
      expect(callsOf("setProfileEntry").map((call) => call[3])).toEqual([
        binding(PASTE, "ctrl+shift+v", { current_binding: `ctrl+${stored}` }),
      ]);
    });
  }

  // DanyWhere's own keyboard reading, by the very events the backend sends
  // for each sequence (a test in handy_keys.rs holds it to the same table):
  // the field once took ⌃Esc for the Escape that ends it, since the backend
  // named no modifier held on one side only. The window hears the key as
  // well, before the backend's event or after it.
  for (const windowFirst of [true, false]) {
    for (const { name, edges, stored } of recordedKeys) {
      const order = windowFirst ? "the window first" : "the backend first";
      test(`${name}, ${order}: ${stored ?? "nothing stored"}`, async () => {
        await renderWith("handy_keys");
        await press(screen.getByText("⌃⇧V"));
        for (const { held, key, down, event } of edges) {
          const inWindow = async () => {
            if (key !== "escape") return;
            await act(async () => {
              const init = {
                code: "Escape",
                key: "Escape",
                ctrlKey: held.includes("ctrl"),
                shiftKey: held.includes("shift"),
              };
              if (down) fireEvent.keyDown(window, init);
              else fireEvent.keyUp(window, init);
            });
          };
          if (windowFirst) await inWindow();
          await backendKey(
            event.key,
            event.is_key_down,
            event.hotkey_string,
            event.modifiers,
          );
          if (!windowFirst) await inWindow();
        }
        await settle();

        expect(callsOf("setProfileEntry").map((call) => call[3])).toEqual(
          stored === null
            ? []
            : [binding(PASTE, "ctrl+shift+v", { current_binding: stored })],
        );
        expect(callsOf("stopHandyKeysRecording").length).toBe(1);
      });
    }
  }

  test("Tab is recorded as a key, as before", async () => {
    await renderWith("tauri");
    await press(screen.getByText("⌃⇧V"));
    await pressKeys("ControlLeft", "Tab");

    expect(callsOf("setProfileEntry").map((call) => call[3])).toEqual([
      binding(PASTE, "ctrl+shift+v", { current_binding: "ctrl+tab" }),
    ]);
  });

  test("the release of the Enter that started it records nothing", async () => {
    // Enter clicks a button when it goes down; DanyWhere's keyboard reading
    // starts on that click and then sees only the key's release.
    await renderWith("handy_keys");
    await press(screen.getByText("⌃⇧V"));
    await backendKey("enter", false, "enter");

    expect(callsOf("setProfileEntry").length).toBe(0);
    expect(callsOf("stopHandyKeysRecording").length).toBe(0);
    // Still recording: the next combination is taken.
    await backendKey("e", true, "ctrl+e", ["ctrl"]);
    await backendKey("e", false, "ctrl+e", ["ctrl"]);
    expect(callsOf("setProfileEntry").map((call) => call[3])).toEqual([
      binding(PASTE, "ctrl+shift+v", { current_binding: "ctrl+e" }),
    ]);
  });

  test("a key pressed on it while recording doesn't press it again", async () => {
    await renderWith("handy_keys");
    await press(screen.getByText("⌃⇧V"));
    const field = screen.getByRole("button", { name: CAPTURING });

    // Space and Enter would click a focused button: the combination ⌃Space
    // must not start a new capture once it's stored.
    expect(fireEvent.keyDown(field, { code: "Space", key: " " })).toBe(false);
    expect(fireEvent.keyDown(field, { code: "Enter", key: "Enter" })).toBe(
      false,
    );
  });

  // In Dev (2026-12-05, twice) Escape ended the capture, but the keyboard
  // focus then stood on "Defaults" in the sidebar. The page alone keeps it
  // (WebKit and a native WKWebView, qa 2026-12-06_0720, section C); the
  // field takes it back once its capture ends, whatever moved it meanwhile.
  for (const keyboard of ["tauri", "handy_keys"] as const) {
    test(`after Escape the focus is back on the field (${keyboard})`, async () => {
      await renderWith(keyboard);
      const field = screen.getByRole("button", { name: IDLE });
      const elsewhere = document.createElement("button");
      document.body.append(elsewhere);
      act(() => field.focus());
      await press(field);
      act(() => elsewhere.focus());
      await act(async () => {
        fireEvent.keyDown(window, { code: "Escape", key: "Escape" });
        fireEvent.keyUp(window, { code: "Escape", key: "Escape" });
      });
      await settle();

      expect(screen.getByRole("button", { name: IDLE }) === field).toBe(true);
      // A boolean: a failing comparison of elements formats the whole DOM.
      expect(document.activeElement === field).toBe(true);
      elsewhere.remove();
    });
  }

  test("a capture a click started leaves the focus where it is", async () => {
    // WebKit gives a clicked button no focus; the field takes it only back.
    await renderWith("tauri");
    const field = screen.getByRole("button", { name: IDLE });
    const elsewhere = document.createElement("button");
    document.body.append(elsewhere);
    act(() => elsewhere.focus());
    await press(field);
    await pressKeys("Escape");

    expect(document.activeElement === elsewhere).toBe(true);
    elsewhere.remove();
  });

  test("the field keeps the focus once the keys are recorded", async () => {
    await renderWith("tauri");
    const field = screen.getByRole("button", { name: IDLE });
    act(() => field.focus());
    await press(field);
    await pressKeys("ControlLeft", "KeyE");

    expect(callsOf("setProfileEntry").length).toBe(1);
    // A boolean: a failing comparison of elements formats the whole DOM.
    expect(document.activeElement === field).toBe(true);
  });
});
