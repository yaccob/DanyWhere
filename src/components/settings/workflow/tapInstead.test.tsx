// DanyWhere: a transition on “press down” that is there becomes a tap (user,
// 2027-01-01), in the detailed and in the compact diagram alike, as a new tap is
// stored: the press keeps its entry of the file, does nothing and leads to a new
// state, and the release there does what the press did and leads where it led.
// What the page hands over and what the file holds then, the core's own test
// reads from the same table (`workflow/page/tests/tap_instead.rs`).
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import cases from "../../../../src-tauri/crates/danywhere-core/src/workflow/page/tests/tap_instead_cases.json";
import type { EditableExit } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { drawnTexts } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { pretended, type Stored } from "./testdata/factoryWorkflows";
import {
  editedBy,
  editingOf,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(120_000);
afterEach(async () => {
  cleanup();
  localStorage.clear();
  await switchTestLanguage("en");
});

type Exit = Stored["exits"][number];
const ENDS = "stop_recording recognize history insert append_typed";
const way = (
  id: string,
  from: number,
  on: string,
  keys: string,
  to: number,
  does = "",
): Exit => ({
  id,
  from,
  on,
  keys,
  to,
  steps: does
    .split(" ")
    .filter(Boolean)
    .map((action) => ({ do: action })),
});
/** `exit` on those keys too, any of which does it. */
const orOn = (exit: Exit, more_keys: string[]) => ({ ...exit, more_keys });
/** F9 tapped starts a recording that runs on in state 2. */
const STARTS = [
  way("w1", 0, "press", "f9", 1, "start_recording"),
  way("w2", 1, "release", "f9", 2),
];

let stored: Pretended;
let edits = 0;
const show = async (workflow: Pretended, compact = false) => {
  cleanup();
  setOsType("macos");
  stored = workflow;
  localStorage.setItem("danywhere.workflow.compact", String(compact));
  mockCommand("getWorkflowView", async () => ok(viewOf(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async () => null);
  mockCommand("editWorkflow", async (_scope, edit) => {
    const was = stored;
    const next =
      (edit as { back?: Pretended }).back ??
      editedBy(stored, edit as unknown as WorkflowEdit);
    if (typeof next === "string") return err(next);
    stored = next;
    return ok({
      told: { kind: "changed" as const },
      undo: { back: was } as never,
    });
  });
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
  await settle();
  edits = callsOf("editWorkflow").length;
};
const drawn = () =>
  [...screen.getByTestId("workflow-svg").querySelectorAll("[data-box]")].map(
    (at) => ({
      at,
      event: (drawnTexts(at)[0]?.textContent ?? "").replace(/\s+/g, " ").trim(),
    }),
  );
const open = async (event: string) => {
  const box = drawn().find((one) => one.event === event);
  if (!box) throw new Error(`no ${event} in ${drawn().map((b) => b.event)}`);
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(box.at.querySelector("rect")!, where);
    fireEvent.pointerUp(box.at.querySelector("rect")!, where);
  });
  await settle();
};
const field = () => within(screen.getByTestId("workflow-field"));
const title = () =>
  screen.getByTestId("workflow-field").getAttribute("aria-label");
const list = (name = "Event") => field().getByRole("combobox", { name });
/** What the list of events offers: each with its description, or why not. */
const offered = async (name?: string) => {
  await press(list(name));
  const all = screen.getAllByRole("option").map((one) => ({
    on: document.getElementById(`${one.id}-label`)!.textContent,
    grey: one.getAttribute("aria-disabled") === "true",
    says: document.getElementById(`${one.id}-description`)!.textContent,
  }));
  await press(list(name));
  return all;
};
const eventNamed = async (on: string) =>
  (await offered()).find((one) => one.on === on)!;
const chooseTap = async () => {
  await press(list());
  await press(screen.getByRole("option", { name: "tap" }));
  await settle();
};
/** What the file holds of each of `exits`. */
const inFile = (exits: readonly (Exit | EditableExit)[]) =>
  exits.map((exit) => ({
    id: exit.id,
    from: exit.from,
    on: exit.on,
    keys: [exit.keys, ...((exit as EditableExit).more_keys ?? [])],
    to: exit.to,
    steps: exit.steps ?? [],
    pieces: exit.pieces ?? null,
  }));
const made = () => callsOf("editWorkflow").slice(edits);

const PRESS: Record<number, string> = { 1: "↩", 2: "↩ or Space" };

describe.each([false, true])("with the compact view %p", (compact) => {
  test.each(cases)("$name: a press becomes a tap", async (one) => {
    await show(pretended({ exits: one.before as Exit[] }), compact);
    const was = stored;
    const its = was.exits.find(({ id }) => id === one.open)!;
    const keys = PRESS[1 + (its.more_keys?.length ?? 0)];
    await open(`press ${keys}`);
    const tap = await eventNamed("tap");
    expect(tap.grey).toBe(false);
    expect(tap.says).toContain("The actions happen as it goes up.");
    await chooseTap();
    expect(made().map(([, edit]) => edit as unknown)).toEqual([one.edit]);
    expect(inFile(stored.exits)).toEqual(inFile(one.after as Exit[]));
    expect(viewOf(stored).not_running).toEqual([]);
    // The form goes on at the press, which the compact diagram shows as the tap.
    expect(title()).toContain(`“${compact ? "tap" : "press"} ${keys}” in`);
    expect(list().textContent).toBe(compact ? "tap" : "press down");
    const events = drawn().map(({ event }) => event);
    expect(events.includes(`release ${keys}`)).toBe(!compact);
    expect(screen.getByTestId("box-runs").textContent).toContain("Runs.");
    // One step back, and the file is the one of before.
    await press(field().getByRole("button", { name: "Undo" }));
    await settle();
    expect(stored === was).toBe(true);
    expect(title()).toContain(`“press ${keys}” in`);
    expect(rawTextIn()).toEqual([]);
  });

  test("where what letting go does is drawn already it stays grey and says so", async () => {
    await show(
      pretended({
        exits: [
          ...STARTS,
          way("w3", 2, "press", "return", 3, "discard_recording"),
          way("w4", 3, "release", "return", 0),
        ],
      }),
      compact,
    );
    await open("press ↩");
    expect(await eventNamed("tap")).toEqual({
      on: "tap",
      grey: true,
      says: "Behind this transition there is already one for letting go of the key. Change that one if something else is to happen as the key goes up.",
    });
    expect(made()).toEqual([]);
  });

  test("holding a key that is up is grey because it is up, whatever is recorded", async () => {
    await show(pretended({ exits: cases[0].before as Exit[] }), compact);
    await open("press ↩");
    expect(await eventNamed("hold")).toEqual({
      on: "hold",
      grey: true,
      says: "The key isn't pressed here. It has to be pressed first.",
    });
  });

  // A press puts one of them down, so each is down on some ways there only.
  const BOTH = ["f9", "f12"];
  test.each([
    ["each of its keys leads there", BOTH, BOTH, "F9 or F12"],
    ["only its first key leads there", ["f9"], BOTH, "F9 or F12"],
    ["only its second key leads there", ["f12"], BOTH, "F9 or F12"],
    ["another key leads there too", BOTH, ["f12"], "F12"],
  ])(
    "at a release tap is grey, since the key is down: %s",
    async (_name, [down, ...more], [up, ...others], keys) => {
      const exits = [
        orOn(way("w1", 0, "press", down, 1, "start_recording"), more),
        orOn(way("w2", 1, "release", up, 0, ENDS), others),
      ];
      await show(pretended({ exits }), compact);
      await open(`release ${keys}`);
      const all = await offered();
      const says = `${keys} is already down here.`;
      expect(all.slice(0, 2)).toEqual([
        { on: "tap", grey: true, says },
        { on: "press down", grey: true, says },
      ]);
      expect(all.slice(2).map(({ on, grey }) => [on, grey])).toEqual([
        ["hold", false],
        ["let go", false],
      ]);
      expect(rawTextIn()).toEqual([]);
    },
  );

  test("at a press tap stays to be chosen where its key is down on some ways only", async () => {
    await show(
      pretended({
        exits: [
          orOn(way("w1", 0, "press", "f9", 1, "start_recording"), ["f12"]),
          way("w2", 1, "press", "f12", 2, "discard_recording"),
        ],
      }),
      compact,
    );
    await open("press F12");
    expect((await eventNamed("tap")).grey).toBe(false);
  });
});

test("at the release and at the hold of a key that is down, tap stays grey, since the key is down", async () => {
  await show(
    pretended({
      exits: [
        ...STARTS,
        way("w3", 2, "press", "return", 3),
        way("w4", 3, "time", "return", 4, ENDS),
        way("w5", 4, "release", "return", 0),
      ],
    }),
  );
  for (const event of ["hold ↩", "release ↩"]) {
    await open(event);
    expect([event, await eventNamed("tap")]).toEqual([
      event,
      { on: "tap", grey: true, says: "↩ is already down here." },
    ]);
  }
});

test("the name of its end goes with the actions to the release", async () => {
  const workflow = pretended({ exits: cases[0].before as Exit[] });
  const entry = { list: "end_keys" as const, id: "my_end" };
  await show({
    ...workflow,
    exits: workflow.exits.map((exit) =>
      exit.id === "w3" ? { ...exit, entry } : exit,
    ),
  });
  await open("press ↩");
  await chooseTap();
  expect(stored.exits.map(({ id, entry }) => [id, entry])).toEqual([
    ["w1", null],
    ["w2", null],
    ["w3", null],
    ["w4", entry],
  ]);
});

test("one that stands for several entries gets one release for all of them", async () => {
  // Two entries of the file that do the same are drawn as one transition.
  await show(
    pretended({
      exits: [
        ...STARTS,
        way("w3", 2, "press", "return", 0, ENDS),
        way("w4", 2, "press", "return", 0, ENDS),
      ],
    }),
  );
  await open("press ↩");
  await chooseTap();
  expect(inFile(stored.exits)).toEqual(
    inFile([
      ...STARTS,
      way("w3", 2, "press", "return", 3),
      way("w4", 2, "press", "return", 3),
      way("w5", 3, "release", "return", 0, ENDS),
    ]),
  );
});

test("a press that leads to rest says how it can stay one", async () => {
  await switchTestLanguage("de");
  await show(pretended({ exits: cases[1].before as Exit[] }));
  const view = viewOf(stored);
  mockCommand("getWorkflowView", async () =>
    ok({
      ...view,
      not_running: [
        {
          id: "w3",
          state: 2,
          down: [],
          phase: "text" as const,
          lacks: ["return", "space"].map((key) => ({
            kind: "down-at-rest" as const,
            keys: [key],
            exit: "w3",
          })),
        },
      ],
    }),
  );
  cleanup();
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
  await settle();
  await open("↩ oder Leertaste drücken");
  expect(screen.getByTestId("box-runs").textContent).toContain(
    "In der Ruhe wäre ↩ oder Leertaste noch gedrückt. Lass den Übergang zu einem neuen Zustand führen; von dort führt „↩ oder Leertaste loslassen“ in die Ruhe.",
  );
  expect((await offered("Ereignis")).map(({ says }) => says)).toEqual([
    "Drücken und gleich wieder loslassen. Die Aktionen geschehen beim Loslassen. Ohne „Kompakte Darstellung“ sind das zwei Übergänge: drücken und loslassen.",
    "Nur das Drücken, wenn beim Festhalten und beim Loslassen Verschiedenes geschehen soll.",
    "Die Taste ist hier nicht gedrückt. Sie muss zuerst gedrückt werden.",
    "Die Taste ist hier nicht gedrückt. Sie muss zuerst gedrückt werden.",
  ]);
  expect(rawTextIn()).toEqual([]);
});
