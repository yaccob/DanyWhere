// DanyWhere: the field open at a box of the page "Workflow" is for what it was
// opened with. The picture draws states that do the same as one, so a change
// may bring another key's box into the one that is open: what comes next is
// still for the first alone. Played on the whole page, at the factory's
// workflow with a second area whose recordings end in it; the program's side is
// `pretendCore.ts`.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { EditableExit } from "@/bindings";
import i18n from "@/test/i18n";
import type { T } from "@/lib/workflowDiagram/fromView";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { addSentKey } from "@/test/keyForm";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { circleName } from "./circleNames";
import { WorkflowSettings } from "./WorkflowSettings";
import { drawnOf, FACTORY, withArea } from "./testdata/factoryWorkflows";
import {
  editedBy,
  editingOf,
  foreseenBy,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";

setDefaultTimeout(120_000);
afterEach(cleanup);

const START = "ctrl+space";
const t = i18n.t as unknown as T;
let stored: Pretended;

const show = async (workflow: Pretended) => {
  setOsType("macos");
  stored = workflow;
  mockCommand("getWorkflowView", async () => ok(viewOf(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("foreseeWorkflowEdit", async (_scope, edit) =>
    foreseenBy(stored, edit as unknown as WorkflowEdit),
  );
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
  mockCommand("editWorkflow", (async (_scope: unknown, asked: unknown) => {
    const was = stored;
    const edit = asked as { op: string; to: Pretended };
    if (edit.op === "replace") {
      stored = edit.to;
      return ok({ told: { kind: "changed" }, undo: null });
    }
    const next = editedBy(stored, asked as WorkflowEdit);
    if (typeof next === "string") return err(next);
    stored = next;
    return ok({
      told: { kind: "changed" },
      undo: { op: "replace", to: was },
    });
  }) as never);
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};

/** The page has drawn what is stored now. */
const drawnAnew = async () => {
  await act(async () => {
    await new Promise((done) => setTimeout(done, 300));
  });
  await settle();
};
/** Opens the field at the box of the exit `id`, by a click in the picture. */
const openAt = async (id: string) => {
  const { boxes } = await drawnOf(stored, "macos");
  const { k } = boxes.find(({ exits }) => exits.includes(id))!;
  const part = screen
    .getByTestId("workflow-picture")
    .querySelector(`svg [data-box="${k}"] rect`)!;
  await act(async () => {
    const at = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(part, at);
    fireEvent.pointerUp(part, at);
  });
  await settle();
};
const field = () => within(screen.getByTestId("workflow-field"));
const choose = async (list: string | RegExp, option: string) => {
  await press(field().getAllByRole("combobox", { name: list })[0]);
  await press(
    screen
      .getAllByRole("option")
      .find(
        (one) =>
          document.getElementById(`${one.id}-label`)!.textContent === option,
      )!,
  );
  await drawnAnew();
};
/** For all of the boxes, where several lead to a release. */
const leadTo = async (circle: number) => {
  await choose(
    /eads to$/,
    circleName(circle, await drawnOf(stored, "macos"), t, "to"),
  );
  const all = screen.queryByRole("button", { name: /^For All/ });
  if (all) await press(all);
  await settle();
};
const out = (from: number, on: string, keys = START): EditableExit =>
  stored.exits.find(
    (exit) => exit.from === from && exit.on === on && exit.keys === keys,
  )!;
/** What `exit` does and where it leads, whatever its key is called. */
const does = ({ to, on, steps }: EditableExit) =>
  `${on} to ${to}: ${(steps as { do: string }[]).map((step) => step.do)}`;
/** The exits of `before` but for `own` that aren't what they were. */
const others = (before: Pretended, own: string[]) =>
  before.exits
    .filter(({ id }) => !own.includes(id))
    .flatMap((exit) => {
      const now = stored.exits.find(({ id }) => id === exit.id);
      return now && does(now) === does(exit)
        ? []
        : [`${exit.id}: ${does(exit)} => ${now ? does(now) : "gone"}`];
    });

describe("a field is for what it was opened with", () => {
  const TWO_AREAS = withArea(FACTORY.macos, START);
  /** The end of a dictation from rest, its key let go of, and where that end
   * leads in the second area: there a dictation ends by the same key. */
  const begin = async () => {
    await show(TWO_AREAS);
    const running = out(out(0, "press").to, "release").to;
    const end = out(running, "press");
    const release = out(end.to, "release");
    const area = out(out(0, "press", "f8").to, "release", "f8").to;
    return { end, release, area };
  };

  const BETWEEN: [string, () => Promise<unknown>][] = [
    ["there and back", async () => {}],
    [
      "there, back by Undo, and there and back once more",
      async () => {
        await press(screen.getAllByRole("button", { name: "Undo" })[0]);
        await drawnAnew();
        await leadTo(out(out(0, "press", "f8").to, "release", "f8").to);
      },
    ],
    [
      "there, another key, and back",
      async () => {
        await press(
          field()
            .getAllByRole("button")
            .find(
              (one) => one.textContent === "Change Key (Press and Release)",
            )!,
        );
        await pressKeys("F9");
        await drawnAnew();
      },
    ],
    [
      "there, letting go chosen as its event, and back",
      () => choose("Event", "let go"),
    ],
    [
      "there, an action more, and back",
      async () => {
        const lists = field().getAllByRole("combobox", {
          name: "Add an action",
        });
        // The half that ends the recording: only there a key can follow.
        await addSentKey(undefined, lists[0]);
        await drawnAnew();
      },
    ],
  ];
  for (const [name, between] of BETWEEN)
    for (const at of ["release", "press"] as const) {
      // That release ends nothing, and no key can follow there.
      if (at === "release" && name.includes("an action more")) continue;
      // Several boxes lead to it: its key is changed where it is pressed.
      if (at === "release" && name.includes("another key")) continue;
      test(`opened at the ${at}: ${name}`, async () => {
        const { end, release, area } = await begin();
        const own = [end.id, release.id];
        await openAt(at === "release" ? release.id : end.id);
        await leadTo(area);
        expect(others(TWO_AREAS, own)).toEqual([]);
        await between();
        expect(others(TWO_AREAS, own)).toEqual([]);
        const leadsNow = () => stored.exits.find(({ id }) => id === end.id)!.to;
        const there = leadsNow();
        await leadTo(0);
        expect(others(TWO_AREAS, own)).toEqual([]);
        const to = leadsNow();
        // The press leaves its key down, so rest isn't to be chosen there.
        if (at === "press") return expect(to).toBe(there);
        // It did lead back.
        expect(
          stored.exits.find(({ from, on }) => from === to && on === "release")!
            .to,
        ).toBe(0);
      });
    }
});
