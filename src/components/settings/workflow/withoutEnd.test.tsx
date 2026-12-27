// DanyWhere: a circle in which no key ends the recording with its text
// (`workflow::without_end`): the picture marks it by a shape, and the page
// says it, and what still ends the recording, everywhere one reads of the
// circle: above the diagram, in the sentence a screen reader hears, in its
// field and in the list.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { settingsWith } from "@/test/fixtures";
import { mockCommand, ok } from "@/test/bindings-mock";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { WorkflowSettings } from "./WorkflowSettings";
import states from "./testdata/states.json";

setDefaultTimeout(60_000);
afterEach(cleanup);

const FIRST = (
  states as unknown as { view: WorkflowView; editing: WorkflowEditing }[]
)[0];
const HERE =
  "No key leads from here to the recording's text. “Insert” in the overlay and in the tray menu ends the recording and inserts the text without a language model.";
const NOTE =
  "In the circles marked with a warning triangle, no key ends the recording with its text. “Insert” in the overlay and in the tray menu does.";

/** The page with `commands` ending the recording at the first circle one
 * records in, where no key does; without them every circle has its end. */
const show = async (commands: string[] | null, editable = true) => {
  setOsType("linux");
  const view = structuredClone(FIRST.view);
  const editing = { ...FIRST.editing, editable };
  view.without_end = commands === null ? [] : [{ state: 1, commands }];
  mockCommand("getWorkflowView", async () => ok(view));
  mockCommand("getWorkflowEditing", async () => editing);
  await renderPage(<WorkflowSettings />, { settings: settingsWith({}) });
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
  await settle();
};
const marks = () => [
  ...screen
    .getByTestId("workflow-marks")
    .querySelectorAll("[data-without-end]"),
];
const page = () => document.body.textContent ?? "";
const key = async (name: string) => {
  await act(async () => {
    fireEvent.keyDown(document.activeElement!, { key: name });
  });
  await settle();
};

test("a workflow whose keys end every recording has no mark and no word of it", async () => {
  await show(null);
  expect(marks()).toHaveLength(0);
  expect(page()).not.toContain("warning triangle");
  expect(page()).not.toContain("No key leads from here");
});

test("the one circle is marked, by a shape, and said above the diagram", async () => {
  await show([]);
  expect(marks()).toHaveLength(1);
  // A triangle with its exclamation mark, not a colour alone.
  expect(marks()[0].querySelectorAll("path")).toHaveLength(2);
  const notes = screen.getByTestId("workflow-notes");
  const button = within(notes).queryByRole("button");
  if (button) await press(button);
  expect(screen.getByTestId("workflow-notes").textContent).toContain(NOTE);
  expect(rawTextIn()).toEqual([]);
});

test("also where nothing can be changed", async () => {
  await show([], false);
  expect(marks()).toHaveLength(1);
});

for (const [commands, says] of [
  [[], HERE],
  [
    ["toggle", "toggle_post_process"],
    `${HERE} From outside, this ends it too: --toggle-transcription, --toggle-post-process.`,
  ],
] as const)
  test(`the sentence, the field and the list say it, ${commands.length} commands named`, async () => {
    await show([...commands]);
    const marked = marks()[0].getAttribute("data-without-end");
    // The list, for a screen reader: once for the circle.
    await press(screen.getByText("As a List"));
    const list = screen.getByTestId("workflow-list");
    expect(list.textContent!.split(HERE)).toHaveLength(2);
    expect(list.textContent).toContain(says);
    // The keyboard in the picture, and the field Enter opens there.
    await act(async () => screen.getByTestId("workflow-picture").focus());
    await key("Home");
    expect(screen.getByTestId("workflow-stand").textContent).not.toContain(
      HERE,
    );
    const circle = () =>
      screen
        .getByTestId("workflow-marks")
        .querySelector("[data-stands]") as SVGElement | null;
    let steps = 0;
    while (
      !screen.getByTestId("workflow-stand").textContent!.includes(HERE) &&
      steps++ < 60
    )
      await key("ArrowDown");
    expect(screen.getByTestId("workflow-stand").textContent).toContain(says);
    expect(circle() !== null && marked !== null).toBe(true);
    await key("Enter");
    expect(screen.getByTestId("workflow-without-end").textContent!.trim()).toBe(
      says,
    );
    expect(rawTextIn()).toEqual([]);
  });
