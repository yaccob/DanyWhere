// DanyWhere: removed pieces come back with "Undo" for ten seconds, on every
// page of the settings window, whoever removed them (`usePieceUndoLines.ts`).
// What comes back and where it goes is the backend's
// (`context_collection/undo.rs`, tested there); here: what the window asks
// it for, and where and how long it offers it.
import { describe, expect, test } from "bun:test";
import { act, screen, waitFor, within } from "@testing-library/react";
import type { CollectedContext, ListedPiece, RemovedPieces } from "@/bindings";
import SettingsWindow from "@/SettingsWindow";
import type { NavLocation } from "@/lib/navigation";
import { openLocation } from "@/stores/navigationRequestStore";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";
import { asWindow } from "@/test/windows";

const PIECES: NavLocation = { kind: "defaults", page: "postprocessing" };

const piece = (id: string, text: string): ListedPiece => ({
  id,
  text,
  app_name: "Mail",
  window_title: null,
  taken_at_ms: 1_797_000_000_000,
  chars: text.length,
  role: "context",
  disabled: false,
});

const collection = (context: ListedPiece[]): CollectedContext => ({
  text: [],
  context,
  tallies: {
    text: { pieces: 0, chars: 0 },
    context: { pieces: context.length, chars: 1 },
  },
  unreadable: null,
});

const NONE = { pieces: 0, chars: 0 };
const changed = () =>
  act(async () =>
    emitEvent("collectedContextChanged", { text: NONE, context: NONE }),
  );

/** The settings window at `location` and a backend that removes pieces and
 * holds them. */
const start = async (location: NavLocation = PIECES) => {
  let there = [
    piece("a", "Dear Ingrid,\nthe figures"),
    piece("b", "Lunch"),
    piece("c", "Oats"),
  ];
  const all = [...there];
  let held: (RemovedPieces & { ids: string[] })[] = [];
  const take = (ids: string[], left_ms = 10_000) => {
    held.push({
      removal: callsOf("getRemovedPieces").length + 100,
      ids,
      pieces: ids.length,
      text: there.find(({ id }) => id === ids[0])!.text,
      app_name: "Mail",
      left_ms,
    });
    there = there.filter(({ id }) => !ids.includes(id));
  };
  mockCommand("getCollectedContext", async () => collection(there));
  mockCommand("getRemovedPieces", async () => held);
  mockCommand("removeCollectedPiece", async (id) => {
    take([id]);
    emitEvent("collectedContextChanged", { text: NONE, context: NONE });
    return ok(collection(there));
  });
  mockCommand("removeAllCollectedContext", async () => {
    take(there.map(({ id }) => id));
    emitEvent("collectedContextChanged", { text: NONE, context: NONE });
    return ok(collection(there));
  });
  mockCommand("bringBackPieces", async (removal) => {
    const back = held.find((one) => one.removal === removal);
    if (!back) return ok(false);
    held = held.filter((one) => one !== back);
    there = all.filter(
      ({ id }) =>
        back.ids.includes(id) || there.some((still) => still.id === id),
    );
    emitEvent("collectedContextChanged", { text: NONE, context: NONE });
    return ok(true);
  });
  asWindow("settings");
  await renderPage(<SettingsWindow />, {
    settings: settingsWith({ app: { onboarding_completed: true } }),
  });
  await act(async () => openLocation(location));
  await settle();
  return {
    /** The tray or a shortcut removes `ids`. */
    elsewhere: async (ids: string[], left_ms?: number) => {
      take(ids, left_ms);
      await changed();
      await settle();
    },
    /** Its time is over in the backend. */
    forget: async () => {
      held = [];
      await changed();
      await settle();
    },
  };
};

const undoOf = (name: string) => {
  const notice = screen
    .queryAllByRole("status")
    .find((status) => status.textContent?.includes(name));
  return notice ? within(notice).queryByRole("button", { name: "Undo" }) : null;
};
const listed = () =>
  Array.from(document.querySelectorAll<HTMLElement>("[data-piece]")).map(
    (row) => row.dataset.piece,
  );
const removeOf = (id: string) =>
  document.querySelector<HTMLElement>(`[data-piece="${id}"] [data-remove]`)!;

describe("a removed piece", () => {
  test("has an Undo that names it and brings it back to its place", async () => {
    await start();
    await press(removeOf("a"));
    expect(listed()).toEqual(["b", "c"]);
    expect(visibleText()).toContain(
      "Piece “Dear Ingrid, the figures” removed.",
    );
    expect(rawTextIn()).toEqual([]);
    await press(undoOf("Dear Ingrid")!);
    expect(listed()).toEqual(["a", "b", "c"]);
    expectSame(undoOf("Dear Ingrid"), null);
    // The keyboard goes on from the pieces.
    expectSame(
      document.activeElement,
      document.querySelector("[data-collected-context]"),
    );
  });

  test("has its own Undo beside another one's", async () => {
    await start();
    await press(removeOf("a"));
    await press(removeOf("b"));
    await press(undoOf("Dear Ingrid")!);
    expect(listed()).toEqual(["a", "c"]);
    await press(undoOf("Lunch")!);
    expect(listed()).toEqual(["a", "b", "c"]);
  });

  test("all of them removed after the question come back at once", async () => {
    await start();
    await press(screen.getByRole("button", { name: "Remove All" }));
    await press(screen.getByRole("button", { name: "Remove All" }));
    expect(listed()).toEqual([]);
    expect(visibleText()).toContain("3 pieces removed.");
    await press(undoOf("3 pieces removed.")!);
    expect(listed()).toEqual(["a", "b", "c"]);
  });

  for (const where of [
    { kind: "about" },
    { kind: "defaults", page: "models" },
  ] as NavLocation[])
    test(`by the tray or a shortcut is offered on ${JSON.stringify(where)}`, async () => {
      const backend = await start(where);
      await backend.elsewhere(["b", "c"]);
      await press(undoOf("2 pieces removed.")!);
      expect(callsOf("bringBackPieces")).toHaveLength(1);
      expectSame(undoOf("2 pieces removed."), null);
    });

  test("before the window opened is offered for the time it has left", async () => {
    const backend = await start({ kind: "about" });
    await backend.elsewhere(["b"], 80);
    expect(undoOf("Lunch") !== null).toBe(true);
    await waitFor(() => expect(undoOf("Lunch") === null).toBe(true));
    expect(callsOf("bringBackPieces")).toEqual([]);
  });

  test("keeps its countdown when another change is told", async () => {
    const backend = await start({ kind: "about" });
    await backend.elsewhere(["b"]);
    const bar = () => document.querySelector("[data-testid=undo-countdown]");
    const before = bar();
    await changed();
    await settle();
    expectSame(bar(), before);
    await backend.forget();
    expectSame(undoOf("Lunch"), null);
  });

  test("that couldn't be written can be tried again", async () => {
    await start();
    await press(removeOf("b"));
    const works = "bringBackPieces";
    mockCommand(works, async () => err("the disk is full"));
    await press(undoOf("Lunch")!);
    expect(raisedNotices()).toHaveLength(1);
    expect(listed()).toEqual(["a", "c"]);
    expect(undoOf("Lunch") !== null).toBe(true);
    await press(undoOf("Lunch")!);
    expect(callsOf(works)).toHaveLength(2);
    expect(callsOf(works)[1]).toEqual(callsOf(works)[0]);
  });

  test("whose time is over says so", async () => {
    await start();
    await press(removeOf("b"));
    mockCommand("bringBackPieces", async () => ok(false));
    mockCommand("getRemovedPieces", async () => []);
    await press(undoOf("Lunch")!);
    expect(raisedNotices()).toHaveLength(1);
    expectSame(undoOf("Lunch"), null);
  });

  test("is named in the interface's language", async () => {
    const backend = await start({ kind: "about" });
    await switchTestLanguage("de");
    await backend.elsewhere(["b"]);
    await backend.elsewhere(["a", "c"]);
    expect(visibleText()).toContain("Baustein „Lunch“ entfernt.");
    expect(visibleText()).toContain("2 Bausteine entfernt.");
    expect(rawTextIn()).toEqual([]);
  });
});
