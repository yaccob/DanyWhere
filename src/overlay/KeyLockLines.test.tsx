// DanyWhere: another app holds the keys while a recording runs (user,
// 2026-12-15, questions 388 to 391, sidecar note
// qa/2026-12-15_1350_auftrag-gesperrte-tasten-deutlich-sagen.md): the
// overlay says which keys don't get through, how to end the recording all
// the same and what lets go of the keys, under its row, in both looks.
import { describe, expect, test } from "bun:test";
import { act, render, screen } from "@testing-library/react";
import React from "react";
import RecordingOverlay from "./RecordingOverlay";
import type { KeyLock, KeyLockHint } from "@/bindings";
import { callsOf, emitEvent } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, settle } from "@/test/render";
import { rawTextIn } from "@/test/visible";
import { expectSame } from "@/test/same";

const CHROME: KeyLock = {
  holder: "Google Chrome",
  remedy: "text_field",
  ends: ["return", "shift+return"],
  holds: [],
  instructions: [],
  others: [],
  end_with: "ctrl+space",
};

const show = async (state: string) => {
  await act(async () => {
    emitEvent("showOverlay", state);
  });
  await settle();
};

const hint = async (next: KeyLockHint | null) => {
  await act(async () => {
    emitEvent("keyLockHintChanged", { hint: next });
  });
  await settle();
};

const recording = async (state = "recording") => {
  render(<RecordingOverlay />);
  await settle();
  await show(state);
};

/** The lines under the row, or none. */
const lines = (): string[] =>
  [...document.querySelectorAll(".slock-line")].map(
    (line) => line.textContent ?? "",
  );
const insert = () => screen.queryByRole("button", { name: "Insert" });

describe("the overlay while another app holds the keys", () => {
  test("says which end shortcuts are blocked and how to end", async () => {
    await recording();
    expect(lines()).toEqual([]);
    expectSame(insert(), null);

    await hint({ kind: "ends", ...CHROME });

    expect(lines()).toEqual([
      "Blocked: ↩, ⇧↩. End with ⌃ Space.",
      "Probably blocked by Google Chrome: click a text field there.",
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  test("its button ends the recording and only inserts", async () => {
    await recording();
    await hint({ kind: "ends", ...CHROME });
    await press(insert()!);
    expect(callsOf("endRecordingInsertingOnly")).toHaveLength(1);
  });

  test("offers no start shortcut where none gets through", async () => {
    await recording();
    await hint({ kind: "ends", ...CHROME, end_with: null });
    expect(lines()[0]).toBe("Blocked: ↩, ⇧↩.");
    expect(insert()).not.toBeNull();
  });

  test("says which hold shortcuts don't work, without the button", async () => {
    await recording();
    await hint({
      kind: "for_a_moment",
      ...CHROME,
      ends: [],
      holds: ["space", "shift+space"],
    });
    expect(lines()).toEqual([
      "Holding doesn't work right now with: Space, ⇧ Space",
      "Probably blocked by Google Chrome: click a text field there.",
    ]);
    expectSame(insert(), null);
  });

  test("names the instruction shortcuts, alone, with holds and with ends", async () => {
    await recording();
    const said = async (next: KeyLockHint) => {
      await hint(next);
      expect(rawTextIn()).toEqual([]);
      return lines()[0];
    };
    const stopped = { ...CHROME, instructions: ["j", "fn+tab"] };
    expect(await said({ kind: "for_a_moment", ...stopped, ends: [] })).toBe(
      "Blocked: J, fn ⇥.",
    );
    expect(
      await said({
        kind: "for_a_moment",
        ...stopped,
        ends: [],
        holds: ["space"],
      }),
    ).toBe("Blocked: J, fn ⇥. Holding doesn't work right now with: Space");
    expect(await said({ kind: "ends", ...stopped })).toBe(
      "Blocked: ↩, ⇧↩, J, fn ⇥. End with ⌃ Space.",
    );
  });

  test("names the step that helps with each app", async () => {
    await recording();
    const step = async (lock: Partial<KeyLock>) => {
      await hint({ kind: "ends", ...CHROME, ...lock });
      return lines()[1];
    };
    expect(await step({ holder: "Terminal", remedy: "terminal_menu" })).toBe(
      "In the Terminal menu, turn off Secure Keyboard Entry.",
    );
    expect(await step({ holder: "iTerm2", remedy: "iterm_menu" })).toBe(
      "In the iTerm2 menu, turn off Secure Keyboard Entry.",
    );
    expect(
      await step({ holder: "1Password", remedy: "password_manager" }),
    ).toBe("Unlock 1Password or close its window.");
    expect(await step({ holder: null, remedy: "lock_screen" })).toBe(
      "Lock the screen (⌃⌘Q) and unlock it with your password.",
    );
  });

  test("says that a window run as administrator takes the keys", async () => {
    await recording();
    await hint({ kind: "elevated" });
    expect(lines()).toEqual([
      "The window in front runs as administrator.",
      "Your keys don't reach DanyWhere there. Click another window.",
    ]);
    expect(insert()).not.toBeNull();
  });

  test("stands under the row in the Live look too", async () => {
    await recording("streaming");
    await hint({ kind: "ends", ...CHROME });
    expect(document.querySelector(".scard.locked .slock")).not.toBeNull();
    expect(lines()).toHaveLength(2);
  });

  test("leaves the row with the waiting keys as it is", async () => {
    await recording();
    await act(async () => {
      emitEvent("waitingKeysChanged", { keys: 12 });
    });
    await hint({ kind: "ends", ...CHROME });
    expect(document.querySelector(".sbase .skeys")!.textContent).toBe("12");
    expect(lines()).toHaveLength(2);
  });

  test("goes when the keys come free, and with the recording", async () => {
    await recording();
    await hint({ kind: "ends", ...CHROME });
    await hint(null);
    expect(lines()).toEqual([]);

    await hint({ kind: "ends", ...CHROME });
    await show("transcribing");
    expect(lines()).toEqual([]);
    expectSame(insert(), null);
  });

  test("stays for a recording that follows at once", async () => {
    // The backend sends changes only, and nothing changed between the two.
    await recording();
    await hint({ kind: "ends", ...CHROME });
    await show("transcribing");
    await show("recording");
    expect(lines()).toHaveLength(2);
  });

  test("says it in the app's language", async () => {
    await switchTestLanguage("de");
    await recording();
    await hint({ kind: "ends", ...CHROME });
    expect(lines()).toEqual([
      "Gesperrt: ↩, ⇧↩. Beende mit ⌃ Leertaste.",
      "Vermutlich sperrt Google Chrome: Klick dort in ein Textfeld.",
    ]);
    expect(screen.queryByRole("button", { name: "Einfügen" })).not.toBeNull();
  });
});
