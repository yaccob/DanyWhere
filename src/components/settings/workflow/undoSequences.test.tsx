// DanyWhere: random sequences of changes, "Undo", "Redo", another page,
// another profile and changes from elsewhere, through the page's own hook,
// store and buttons, against a second description of each workflow: the states
// it went through one after the other, and where in them it is. The picture is
// left out, so that many steps take little time; `undoKept.test.tsx` has it.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import { act, cleanup, screen } from "@testing-library/react";
import { useState } from "react";
import type { AppSettings, JsonValue } from "@/bindings";
import { DEFAULTS_SCOPE, placeOfScope, type Scope } from "@/lib/profileScope";
import { useSettingsStore } from "@/stores/settingsStore";
import { err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import {
  press,
  renderPage,
  setBackendSettings,
  settle,
  withValue,
} from "@/test/render";
import { useWorkflowChanges } from "./useWorkflowChanges";
import { WorkflowBar } from "./WorkflowBar";
import type { WorkflowEdit } from "./workflowEdits";

setDefaultTimeout(60_000);
afterEach(cleanup);

const LAYERS: Scope[] = [
  DEFAULTS_SCOPE,
  { kind: "profile", id: "profile_1795300000001" },
  { kind: "profile", id: "profile_1795300000002" },
];
const nothing = () => {};
let forgotten = 0;
const picture = {
  behind: () => false,
  begin: nothing,
  renamedAs: nothing,
  refuse: nothing,
  unmark: nothing,
  readAgain: nothing,
  toRest: nothing,
  /** How often what is begun in the fields shown was forgotten. */
  forgetBegun: () => void (forgotten += 1),
};

let changes: ReturnType<typeof useWorkflowChanges>;
const Page = ({ scope }: { scope: Scope }) => {
  changes = useWorkflowChanges({
    scopeKey: JSON.stringify(scope),
    os: "linux",
    picture,
    boxesOf: () => ({ boxes: 0, keys: null, isStart: false }),
    close: nothing,
    nameAlong: () => ({ circles: [], exits: [] }) as never,
    elsewhere: false,
    inWords: () => "",
    hasPrevious: false,
    opening: 0,
  });
  return (
    <WorkflowBar
      os="linux"
      undoable={changes.undoable}
      undoEnded={changes.undoEnded}
      hasPrevious={false}
      onUndo={() => void changes.undo()}
      redoable={changes.redoable}
      redoEnded={changes.redoEnded}
      onRedo={() => void changes.redo()}
      panels={[]}
      onOpen={nothing}
    />
  );
};
let goTo: (to: Scope | null) => void = nothing;
const Window = () => {
  const [at, go] = useState<Scope | null>(DEFAULTS_SCOPE);
  goTo = go;
  return at && <Page scope={at} />;
};

/** The program: a workflow is only its number here. */
let stored: Record<string, number>;
let settings: AppSettings;
const put = (scope: Scope, next: number) => {
  stored[placeOfScope(scope)] = next;
  settings = withValue(settings, scope, "workflow", { n: next });
  setBackendSettings(settings);
};
interface Turn {
  layer: Scope;
  left: number;
  back: number;
}
/** Puts `back` in the place of `left`; what turns that round again. */
const turned = ({ layer, left, back }: Turn): Turn | null => {
  if (stored[placeOfScope(layer)] !== left) return null;
  put(layer, back);
  return { layer, left: back, back: left };
};
const wouldGo = ({ layer, left }: Turn) =>
  stored[placeOfScope(layer)] === left ? null : "changed-since";
const tell = () => useSettingsStore.getState().refreshSettings();
let fresh = 0;

const start = async () => {
  fresh = 0;
  stored = {};
  settings = settingsWith({
    profiles: LAYERS.flatMap((scope) =>
      scope.kind === "profile" ? [{ id: scope.id, name: scope.id }] : [],
    ),
  });
  for (const scope of LAYERS) put(scope, 0);
  mockCommand("checkWorkflowEdit", async (_scope, edit) =>
    "left" in (edit as object) ? wouldGo(edit as unknown as Turn) : null,
  );
  mockCommand("checkWorkflowUndo", async (undo) =>
    wouldGo(undo as unknown as Turn),
  );
  mockCommand("editWorkflow", async (scope, edit) => {
    const turn: Turn | null =
      "left" in (edit as object)
        ? turned(edit as unknown as Turn)
        : turned({
            layer: scope,
            left: stored[placeOfScope(scope)],
            back: ++fresh,
          });
    if (!turn) return err("changed-since");
    setTimeout(() => void tell(), 0);
    return ok({
      told: { kind: "changed" as const },
      undo: turn as unknown as JsonValue,
    });
  });
  mockCommand("applyWorkflowTemplate", async (scope) =>
    ok(
      turned({
        layer: scope,
        left: stored[placeOfScope(scope)],
        back: ++fresh,
      }) as unknown as JsonValue,
    ),
  );
  mockCommand("undoWorkflowTemplate", async (undo) => {
    const turn = turned(undo as unknown as Turn);
    return turn ? ok(turn as unknown as JsonValue) : err("changed-since");
  });
  await renderPage(<Window />, { settings, scope: DEFAULTS_SCOPE });
};

/** A workflow by the second description. */
interface Known {
  states: number[];
  at: number;
}
const button = (name: "Undo" | "Redo") => screen.getByRole("button", { name });
const works = (name: "Undo" | "Redo") =>
  button(name).getAttribute("aria-disabled") !== "true";

for (const seed of [796, 27_12, 20_261_229])
  test(`random steps go through the states a list of them goes through (${seed})`, async () => {
    let random = seed;
    const below = (n: number) => {
      random = (Math.imul(random, 1_103_515_245) + 12_345) & 0x7fff_ffff;
      return (random >> 8) % n;
    };
    await start();
    const known = LAYERS.map((): Known => ({ states: [0], at: 0 }));
    let shown: number | null = 0;
    const counts: Record<string, number> = {};
    for (let step = 0; step < 250; step++) {
      const what = [
        "edit",
        "edit",
        "template",
        "undo",
        "undo",
        "undo",
        "redo",
        "redo",
        "page",
        "profile",
        below(3) === 0 ? "elsewhere" : "undo",
      ][below(11)];
      if (what === "elsewhere") {
        const layer = below(LAYERS.length);
        put(LAYERS[layer], ++fresh);
        await act(tell);
        known[layer] = { states: [fresh], at: 0 };
      } else if (what === "page" || shown === null) {
        shown = shown === null ? below(LAYERS.length) : null;
        await act(async () => goTo(shown === null ? null : LAYERS[shown]));
      } else if (what === "profile") {
        shown = below(LAYERS.length);
        await act(async () => goTo(LAYERS[shown!]));
      } else {
        const its = known[shown];
        if (what === "edit" || what === "template") {
          await act(async () => {
            await (what === "edit"
              ? changes.onPanelEdit({} as WorkflowEdit)
              : changes.applyTemplate("factory" as never));
          });
          its.states = [...its.states.slice(0, its.at + 1), fresh];
          its.at += 1;
        } else {
          const by = what === "undo" ? -1 : 1;
          if (its.states[its.at + by] !== undefined) its.at += by;
          await press(button(what === "undo" ? "Undo" : "Redo"));
        }
      }
      await settle();
      counts[what] = (counts[what] ?? 0) + 1;
      const said = `step ${step}, ${what}`;
      expect([said, ...Object.values(stored)]).toEqual([
        said,
        ...known.map(({ states, at }) => states[at]),
      ]);
      if (shown === null) continue;
      const { states, at } = known[shown];
      expect([said, works("Undo"), works("Redo")]).toEqual([
        said,
        at > 0,
        at < states.length - 1,
      ]);
    }
    expect(Object.keys(counts).length).toBe(7);
  });

test("an Undo of one workflow that is over once another is shown leaves what is begun in that one", async () => {
  await start();
  await act(async () => {
    await changes.applyTemplate("factory" as never);
  });
  let answer = () => {};
  const waits = new Promise<void>((done) => {
    answer = done;
  });
  mockCommand("undoWorkflowTemplate", async (undo) => {
    await waits;
    return ok(turned(undo as unknown as Turn) as unknown as JsonValue);
  });
  await press(button("Undo"));
  await act(async () => goTo(LAYERS[1]));
  forgotten = 0;
  await act(async () => answer());
  await settle();
  expect(stored[placeOfScope(DEFAULTS_SCOPE)]).toBe(0);
  expect(forgotten).toBe(0);
  await act(async () => goTo(DEFAULTS_SCOPE));
  expect(works("Redo")).toBe(true);
});
