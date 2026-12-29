// DanyWhere: what one could set on the page "Workflow" with a form of its own
// for a new key and another one at a box, and as directly, with the one form
// both have (`KeyForm.tsx`), through the real page. The program's side is
// `pretendCore.ts`.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { ADD_ACTION, clearActions, doesNow } from "@/test/keyForm";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import {
  editedBy,
  editingOf,
  foreseenBy,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(120_000);
afterEach(cleanup);

type Way = [from: number, on: string, keys: string, to: number, does?: string];
const made = (ways: Way[]): Pretended => {
  const result = editedBy(NOTHING_YET, {
    op: "several",
    edits: ways.map(
      ([from, on, keys, to, does = ""]): WorkflowEdit => ({
        op: "add_exit",
        from: { circle: from },
        on,
        keys,
        to: { circle: to },
        steps: does
          .split(" ")
          .filter(Boolean)
          .map((action) => ({ do: action })),
        like: null,
      }),
    ),
  });
  if (typeof result === "string") throw new Error(result);
  return result;
};

/** F9 tapped starts a recording, tapped again ends it. */
const TAPPED = made([
  [0, "press", "f9", 1, "start_recording"],
  [1, "release", "f9", 2],
  [2, "press", "f9", 3, "stop_recording recognize history insert"],
  [3, "release", "f9", 0],
]);

let stored = NOTHING_YET;
const show = async (
  workflow: Pretended,
  values: Record<string, unknown> = {},
) => {
  cleanup();
  setOsType("macos");
  stored = workflow;
  mockCommand("getWorkflowView", async () => ok(viewOf(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
  mockCommand("foreseeWorkflowEdit", async (_scope, edit) =>
    foreseenBy(stored, edit as unknown as WorkflowEdit),
  );
  mockCommand("editWorkflow", async (_scope, edit) => {
    const was = stored;
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    if (typeof next === "string") return err(next);
    stored = next;
    return ok({
      told: { kind: "changed" as const },
      undo: { back: was } as never,
    });
  });
  await renderPage(<WorkflowSettings />, {
    settings: { ...settingsWith({}), ...values },
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};

const field = () => within(screen.getByTestId("workflow-field"));
const point = async (at: Element) => {
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const openBox = (n: number) =>
  point(
    [
      ...screen
        .getByTestId("workflow-picture")
        .querySelectorAll("svg [data-box]"),
    ]
      .filter((one) =>
        one.querySelector("text")?.textContent?.startsWith("press"),
      )
      [n].querySelector("rect")!,
  );
const labelOf = (option: Element) =>
  document.getElementById(`${option.id}-label`)!.textContent!;
const canBeChosen = () =>
  screen
    .getAllByRole("option")
    .filter((one) => one.getAttribute("aria-disabled") !== "true");
/** What a list offers that can be chosen. */
const canBe = async (list: HTMLElement) => {
  await press(list);
  const all = canBeChosen().map(labelOf);
  await press(list);
  return all;
};
const events = () => field().getByRole("combobox", { name: "Event" });
const actions = () => field().getAllByRole("combobox", { name: ADD_ACTION })[0];
/** The form for a new key in the recording, its own key up. */
const newKeyInRecording = async (settings = {}) => {
  await show(TAPPED, settings);
  await point(
    screen
      .getByTestId("workflow-picture")
      .querySelector('svg [data-state="2"] circle')!,
  );
  screen.getByTestId("workflow-add");
};
const NEVER = { default_values: { post_process_mode: "never" } };
const OFF = "Post-processing is off in the defaults. Switch it on first.";
/** "post-process" stands in the list, grey with why, and beside it the way to
 * what switches it on. */
const isGreyForIt = async () => {
  await press(actions());
  const process = screen
    .getAllByRole("option")
    .find((one) => labelOf(one) === "post-process")!;
  expect(process.getAttribute("aria-disabled")).toBe("true");
  expect(process.textContent).toContain(OFF);
  await press(actions());
  await press(field().getByRole("button", { name: "Post-Process: Never …" }));
  await settle();
  expect(
    screen
      .getAllByRole("dialog")
      .some((one) => within(one).queryByRole("button", { name: "Always" })),
  ).toBe(true);
};

describe("at the box of a tapped key", () => {
  test("a key for while it is down, its hold time among them, is one click away", async () => {
    await show(TAPPED);
    await openBox(0);
    await press(field().getByRole("button", { name: "while the key is down" }));
    await settle();
    expect(await canBe(events())).toContain("hold");
  });

  test("so it is where its press is shown alone", async () => {
    await show(TAPPED);
    await openBox(0);
    await press(events());
    await press(canBeChosen().find((one) => labelOf(one) === "press down")!);
    await settle();
    await press(
      field().getByRole("button", { name: /^while the key is down/ }),
    );
    await settle();
    expect(await canBe(events())).toContain("hold");
  });
});

describe("a new key in a recording", () => {
  const PROPOSED = "finish text recording, insert";

  test("can discard it instead of ending it, chosen in the list at once, which says what goes", async () => {
    await newKeyInRecording();
    expect(doesNow()).toBe(PROPOSED);
    await press(actions());
    const discard = canBeChosen().find((one) =>
      labelOf(one).startsWith("discard"),
    )!;
    expect(discard.textContent).toContain(
      "Replaces: “finish text recording” and “insert”",
    );
    // What can be chosen isn't grey further down too.
    const all = screen.getAllByRole("option").map(labelOf);
    expect(all.filter((one) => one.startsWith("discard")).length).toBe(1);
    await press(discard);
    expect(doesNow()).toStartWith("discard");
    expect(rawTextIn()).toEqual([]);
  });

  test("can end it with post-processing, whose prompt shows at once", async () => {
    await newKeyInRecording();
    await press(actions());
    await press(
      canBeChosen().find((one) => labelOf(one).startsWith("post-process"))!,
    );
    expect(doesNow()).toBe("finish text recording, post-process, insert");
    expect(
      field().getByRole("checkbox", { name: "with earlier dictations" }),
    ).toBeTruthy();
  });

  test("where nothing is post-processed here it is grey, with why and the way to change that", async () => {
    await newKeyInRecording(NEVER);
    await isGreyForIt();
  });
});

test("so it is at a box that is there", async () => {
  await show(TAPPED, NEVER);
  await openBox(1);
  await isGreyForIt();
});
