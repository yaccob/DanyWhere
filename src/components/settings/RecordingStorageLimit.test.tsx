// DanyWhere: a smaller "Storage for Recordings" asks before it deletes. The
// backend counts and deletes (`recordings_limit.rs`); these tests hold the
// setting to asking first, to storing nothing without the yes, and to never
// deleting more than the question said.
import { describe, expect, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import React from "react";
import type { RecordingStorageLimit } from "@/bindings";
import { RecordingStorageLimitSetting } from "./RecordingStorageLimit";
import { undoClearing } from "./history/undoClearing";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import {
  press,
  raisedNotices,
  renderPage,
  setBackendSettings,
  settle,
} from "@/test/render";
import { settingsWith } from "@/test/fixtures";
import { rawTextIn, visibleText } from "@/test/visible";

const NAME = "Storage for Recordings";
/** Noon in UTC, so the day is the same in most of the world. */
const OLDEST = Date.UTC(2026, 2, 3, 12) / 1000;
const TWELVE = { recordings: 12, oldest: OLDEST };
const NOTHING = { recordings: 0, oldest: null };

const settingsAt = (limit: RecordingStorageLimit) =>
  settingsWith({ app: { recording_storage_limit: limit } });

const show = async (limit: RecordingStorageLimit = "gb_5") => {
  mockCommand("updateRecordingStorageLimit", async (next) => {
    setBackendSettings(settingsAt(next));
    return ok(null);
  });
  await renderPage(<RecordingStorageLimitSetting />, {
    settings: settingsAt(limit),
  });
};

const field = () => screen.getByRole("combobox", { name: NAME });
const choose = async (name: string) => {
  await press(field());
  await press(screen.getByRole("option", { name }));
};
const dialog = () => screen.queryByRole("dialog");
const inDialog = (name: string) =>
  within(screen.getByRole("dialog")).getByRole("button", { name });
const stored = () => callsOf("updateRecordingStorageLimit");
const YES = "Delete 12 recordings and change";

/** Nothing stored, no question, and the field shows `limit`. */
const unchanged = (limit: string) => {
  expect(stored()).toEqual([]);
  expect(dialog() === null).toBe(true);
  expect(visibleText(field())).toBe(limit);
};

/** Answers of `countRecordingsOverLimit` that a test gives when it wants. */
const heldCounts = () => {
  const answers: ((value: typeof TWELVE | typeof NOTHING) => Promise<void>)[] =
    [];
  mockCommand(
    "countRecordingsOverLimit",
    () =>
      new Promise((resolve) => {
        answers.push(async (value) => {
          await act(async () => resolve(ok(value)));
          await settle();
        });
      }),
  );
  return answers;
};

describe("a smaller storage for recordings", () => {
  test("asks with the number and the oldest date, and stores nothing yet", async () => {
    mockCommand("countRecordingsOverLimit", async () => ok(TWELVE));
    await show();
    await choose("500 MB");
    expect(callsOf("countRecordingsOverLimit")).toEqual([["mb_500"]]);
    expect(dialog() !== null).toBe(true);
    const text = visibleText(dialog()!);
    expect(text).toContain("This deletes 12 recordings now.");
    expect(text).toContain("The oldest is from March 3, 2026.");
    expect(text).toContain("The texts stay in History.");
    expect(text).toContain("This can't be undone.");
    expect(stored()).toEqual([]);
    expect(visibleText(field())).toBe("5 GB");
    expect(rawTextIn()).toEqual([]);
  });

  test("the yes stores it", async () => {
    mockCommand("countRecordingsOverLimit", async () => ok(TWELVE));
    await show();
    await choose("500 MB");
    await press(inDialog(YES));
    expect(stored()).toEqual([["mb_500"]]);
    expect(dialog() === null).toBe(true);
    expect(visibleText(field())).toBe("500 MB");
  });

  test("Cancel, Esc and Close change nothing", async () => {
    mockCommand("countRecordingsOverLimit", async () => ok(TWELVE));
    await show();
    const ways = [
      () => press(inDialog("Cancel")),
      () => press(inDialog("Close")),
      async () => {
        fireEvent.keyDown(document, { key: "Escape" });
        await settle();
      },
    ];
    for (const leave of ways) {
      await choose("500 MB");
      expect(dialog() !== null).toBe(true);
      await leave();
      unchanged("5 GB");
    }
  });

  test("one recording is named as one", async () => {
    mockCommand("countRecordingsOverLimit", async () =>
      ok({ recordings: 1, oldest: OLDEST }),
    );
    await show();
    await choose("100 MB");
    expect(visibleText()).toContain("This deletes 1 recording now.");
  });

  test("one that everything fits in is stored without a question", async () => {
    mockCommand("countRecordingsOverLimit", async () => ok(NOTHING));
    await show();
    await choose("1 GB");
    expect(callsOf("countRecordingsOverLimit")).toEqual([["gb_1"]]);
    expect(stored()).toEqual([["gb_1"]]);
    expect(dialog() === null).toBe(true);
  });

  test("a larger one that everything fits in is stored without a question", async () => {
    mockCommand("countRecordingsOverLimit", async () => ok(NOTHING));
    await show("mb_500");
    await choose("5 GB");
    expect(dialog() === null).toBe(true);
    expect(stored()).toEqual([["gb_5"]]);
  });

  // More than the limit can be there: "Undo" brought entries back, a star
  // was taken off, or the settings file lost the limit.
  test("a larger one asks as well where recordings would go", async () => {
    mockCommand("countRecordingsOverLimit", async () => ok(TWELVE));
    await show("mb_500");
    await choose("1 GB");
    expect(callsOf("countRecordingsOverLimit")).toEqual([["gb_1"]]);
    expect(stored()).toEqual([]);
    await press(inDialog("Cancel"));
    unchanged("500 MB");
    await choose("1 GB");
    await press(inDialog(YES));
    expect(stored()).toEqual([["gb_1"]]);
  });

  test("the one in use, chosen again, asks as well", async () => {
    mockCommand("countRecordingsOverLimit", async () => ok(TWELVE));
    await show("mb_500");
    await choose("500 MB");
    expect(dialog() !== null).toBe(true);
    expect(stored()).toEqual([]);
  });

  test("Unlimited is stored at once, without counting", async () => {
    mockCommand("countRecordingsOverLimit", async () => err("no database"));
    await show("mb_500");
    await choose("Unlimited");
    expect(callsOf("countRecordingsOverLimit")).toEqual([]);
    expect(stored()).toEqual([["unlimited"]]);
  });

  test("after the yes it shows what the recordings take then", async () => {
    let bytes = 3_000_000_000;
    mockCommand("countRecordingsOverLimit", async () => ok(TWELVE));
    mockCommand("getRecordingStorageUsage", async () =>
      ok({ total_bytes: bytes, protected_bytes: 0 }),
    );
    await show();
    expect(visibleText()).toContain("Recordings take 3 GB");
    let deleted = () => {};
    mockCommand(
      "updateRecordingStorageLimit",
      (next) =>
        new Promise((resolve) => {
          deleted = () => {
            bytes = 400_000_000;
            setBackendSettings(settingsAt(next));
            resolve(ok(null));
          };
        }),
    );
    await choose("500 MB");
    await press(inDialog(YES));
    await act(async () => deleted());
    await settle();
    expect(visibleText()).toContain("Recordings take 400 MB");
  });

  test("of two chosen quickly only the second counts", async () => {
    const answers = heldCounts();
    await show();
    await choose("100 MB");
    await choose("500 MB");
    expect(answers).toHaveLength(2);
    // The second's answer first, then the first's, which is over.
    await answers[1](TWELVE);
    await answers[0]({ recordings: 99, oldest: OLDEST });
    expect(visibleText()).toContain("This deletes 12 recordings now.");
    await press(inDialog(YES));
    await answers[2](TWELVE);
    expect(stored()).toEqual([["mb_500"]]);
  });

  test("a larger one chosen while a smaller is counted wins", async () => {
    const answers = heldCounts();
    await show("gb_1");
    await choose("100 MB");
    await choose("5 GB");
    await answers[0](TWELVE);
    expect(dialog() === null).toBe(true);
    await answers[1](NOTHING);
    expect(stored()).toEqual([["gb_5"]]);
  });

  test("where counting fails nothing changes and it says so", async () => {
    for (const failing of [
      async () => err("no database"),
      async () => {
        throw new Error("no backend");
      },
    ]) {
      mockCommand("countRecordingsOverLimit", failing);
      await show();
      await choose("500 MB");
      unchanged("5 GB");
      expect(visibleText()).toContain("That didn't work. Please try again.");
      // The next choice begins anew.
      mockCommand("countRecordingsOverLimit", async () => ok(TWELVE));
      await choose("500 MB");
      expect(visibleText()).not.toContain("That didn't work.");
      await press(inDialog("Cancel"));
      cleanup();
    }
  });

  test("where storing fails the old one shows again and a notice says so", async () => {
    mockCommand("countRecordingsOverLimit", async () => ok(TWELVE));
    await show();
    mockCommand("updateRecordingStorageLimit", async () => err("disk full"));
    await choose("500 MB");
    await press(inDialog(YES));
    expect(visibleText(field())).toBe("5 GB");
    expect(raisedNotices()).toHaveLength(1);
  });
});

describe("what changed between the question and the yes", () => {
  test("more would go: it asks again with the new number", async () => {
    let now = TWELVE;
    mockCommand("countRecordingsOverLimit", async () => ok(now));
    await show();
    await choose("500 MB");
    // A dictation was added meanwhile.
    now = { recordings: 13, oldest: OLDEST };
    await press(inDialog(YES));
    expect(stored()).toEqual([]);
    expect(visibleText()).toContain("This deletes 13 recordings now.");
    await press(inDialog("Delete 13 recordings and change"));
    expect(stored()).toEqual([["mb_500"]]);
  });

  test("nothing would go any more: it is stored", async () => {
    let now: typeof TWELVE | typeof NOTHING = TWELVE;
    mockCommand("countRecordingsOverLimit", async () => ok(now));
    await show();
    await choose("500 MB");
    now = NOTHING;
    await press(inDialog(YES));
    expect(stored()).toEqual([["mb_500"]]);
  });

  test("counting again fails: nothing is stored and the question says so", async () => {
    mockCommand("countRecordingsOverLimit", async () => ok(TWELVE));
    await show();
    await choose("500 MB");
    mockCommand("countRecordingsOverLimit", async () => err("no database"));
    await press(inDialog(YES));
    expect(stored()).toEqual([]);
    expect(visibleText(dialog()!)).toContain("That didn't work.");
  });

  test("Cancel after the yes, while it counts again, still stops it", async () => {
    const answers = heldCounts();
    await show();
    await choose("500 MB");
    await answers[0](TWELVE);
    await press(inDialog(YES));
    await press(inDialog("Cancel"));
    await answers[1](TWELVE);
    unchanged("5 GB");
  });

  test("an Undo under way is over before it counts", async () => {
    mockCommand("countRecordingsOverLimit", async () => ok(TWELVE));
    let undone = () => {};
    mockCommand(
      "undoHistoryClear",
      () =>
        new Promise((resolve) => {
          undone = () => resolve(ok(1));
        }),
    );
    await show();
    void undoClearing(7);
    await choose("500 MB");
    expect(callsOf("countRecordingsOverLimit")).toEqual([]);
    await act(async () => undone());
    await settle();
    expect(callsOf("countRecordingsOverLimit")).toEqual([["mb_500"]]);
  });
});

// A backend with recordings of 100 MB each, in any order of choices, answers,
// new dictations and "Undo": a choice deletes only what a question named and
// a yes confirmed.
test("in any sequence nothing goes that no yes named", async () => {
  const options = ["100 MB", "500 MB", "1 GB", "5 GB"];
  const room: Record<RecordingStorageLimit, number> = {
    mb_100: 1,
    mb_500: 5,
    gb_1: 10,
    gb_5: 50,
    unlimited: Infinity,
  };
  let deleted = 0;
  const wrong: string[] = [];
  for (let seed = 1; seed <= 6; seed++) {
    let random = seed * 7919;
    const below = (end: number) => {
      random = (random * 48271) % 2147483647;
      return random % end;
    };
    let made = Array.from({ length: 12 }, (_, n) => OLDEST + n * 86400);
    const over = (limit: RecordingStorageLimit) =>
      made.slice(0, Math.max(0, made.length - room[limit]));
    /** What the yes just pressed was told; none was pressed: nothing. */
    let agreed = 0;
    mockCommand("countRecordingsOverLimit", async (limit) => {
      const going = over(limit);
      return ok({ recordings: going.length, oldest: going[0] ?? null });
    });
    await show("gb_5");
    mockCommand("updateRecordingStorageLimit", async (limit) => {
      const going = over(limit);
      if (going.length !== agreed)
        wrong.push(`seed ${seed}: ${going.length} go, ${agreed} agreed`);
      deleted += going.length;
      made = made.slice(going.length);
      setBackendSettings(settingsAt(limit));
      return ok(null);
    });
    for (let step = 0; step < 14; step++) {
      agreed = 0;
      if (below(3) === 0) made = [...made, OLDEST + (100 + step) * 86400];
      if (below(4) === 0) made = [OLDEST - 86400 * (step + 1), ...made];
      await choose(options[below(4)]);
      while (dialog() !== null) {
        if (below(4) === 0) made = [...made, OLDEST + (200 + step) * 86400];
        const told = visibleText(dialog()!).match(/deletes ([0-9]+) recording/);
        const yes = below(3) > 0;
        agreed = yes ? Number(told?.[1]) : 0;
        const some = `${agreed} recording${agreed === 1 ? "" : "s"}`;
        await press(inDialog(yes ? `Delete ${some} and change` : "Cancel"));
      }
    }
    cleanup();
  }
  expect(wrong).toEqual([]);
  expect(deleted).toBeGreaterThan(20);
});

test("the question in German names one and several recordings", async () => {
  await switchTestLanguage("de");
  try {
    let count = TWELVE;
    mockCommand("countRecordingsOverLimit", async () => ok(count));
    await renderPage(<RecordingStorageLimitSetting />, {
      settings: settingsAt("gb_5"),
    });
    const ask = async () => {
      await press(
        screen.getByRole("combobox", { name: "Speicherplatz für Aufnahmen" }),
      );
      await press(screen.getByRole("option", { name: "500 MB" }));
      return visibleText(screen.getByRole("dialog"));
    };
    const several = await ask();
    expect(several).toContain("Damit löschst du jetzt 12 Aufnahmen.");
    expect(several).toContain("Die älteste ist vom 3. März 2026.");
    expect(several).toContain("Die Texte bleiben im Verlauf.");
    expect(several).toContain("Das lässt sich nicht rückgängig machen.");
    expect(rawTextIn()).toEqual([]);
    await press(inDialog("Abbrechen"));
    count = { recordings: 1, oldest: OLDEST };
    const one = await ask();
    expect(one).toContain("Damit löschst du jetzt 1 Aufnahme.");
    expect(one).toContain("1 Aufnahme löschen und ändern");
  } finally {
    await switchTestLanguage("en");
  }
});
