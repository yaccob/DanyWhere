// DanyWhere: on the page "Workflow" a key that stands for itself is drawn as
// keycaps (user, 2026-12-31), in the picture, in the forms, in the lists and in
// "Find"; what a screen reader says, what one types to find it and whole
// sentences have its name.
import {
  afterEach,
  beforeEach,
  expect,
  setDefaultTimeout,
  test,
} from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { mockCommand, ok } from "@/test/bindings-mock";
import { drawnTexts, saidText } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { openPanel } from "@/test/workflowPanels";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import { SentKey } from "./SentKey";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(120_000);
afterEach(cleanup);

/** ⌥ Space starts; ⇧↩ ends, pressing itself and ⌘↩ after the text. */
const WAYS: [number, string, string, number, object[]][] = [
  [0, "press", "option+space", 1, [{ do: "start_recording" }]],
  [1, "release", "option+space", 2, []],
  [
    2,
    "press",
    "shift+return",
    0,
    [
      { do: "stop_recording" },
      { do: "insert" },
      { do: "send_key", key: "pressed" },
      { do: "send_key", key: "command+Enter" },
    ],
  ],
];

beforeEach(async () => {
  setOsType("macos");
  const made = editedBy(NOTHING_YET, {
    op: "several",
    edits: WAYS.map(
      ([from, on, keys, to, steps]): WorkflowEdit => ({
        op: "add_exit",
        from: { circle: from },
        on,
        keys,
        to: { circle: to },
        steps: steps as never,
        like: null,
      }),
    ),
  }) as Pretended;
  mockCommand("getWorkflowView", async () => ok(viewOf(made)));
  mockCommand("getWorkflowEditing", async () => editingOf(made));
  mockCommand("checkWorkflowEdit", async () => ok([]));
  mockCommand("appendKeyOptions", async () => ["Enter", "Tab", "Escape"]);
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
  await settle();
});

/** What `at` says, a key drawn as caps as [name]. */
const said = (at: Element): string =>
  saidText(at, (name) => `[${name}]`)
    .replace(/\s+/g, " ")
    .trim();
const field = () => screen.getByTestId("workflow-field");
const open = async (part: string) => {
  const at = screen.getByTestId("workflow-picture").querySelector(part)!;
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const end = () =>
  [...screen.getByTestId("workflow-svg").querySelectorAll("[data-box]")].find(
    (box) => drawnTexts(box)[0].textContent === "press ⇧↩",
  )!;
const openEnd = () =>
  open(`svg [data-box="${end().getAttribute("data-box")}"] rect`);

test("the picture draws every key as caps", () => {
  const svg = screen.getByTestId("workflow-svg");
  const caps = [...end().querySelectorAll("[data-cap] + text")].map(
    (text) => text.textContent,
  );
  // The event's, those of the pressed key and those of ⌘↩.
  expect(caps).toEqual(["⇧", "↩", "⇧", "↩", "⌘", "↩"]);
  expect(svg.textContent).not.toMatch(/⇧↩|⌥ Space|⌘Enter/);
});

test("the form at a box: its title, its key, its actions and the keys to choose from", async () => {
  await openEnd();
  expect(field().getAttribute("aria-label")).toBe("“press ⇧↩” in state 2");
  expect(said(field().querySelector("[data-field-title] p")!)).toBe(
    "“press [⇧↩]” in state 2",
  );
  expect(said(within(field()).getByRole("group", { name: "Key: ⇧↩" }))).toBe(
    "[⇧↩]",
  );
  const [, , pressed, sent] = within(
    within(field()).getByTestId("box-steps"),
  ).getAllByRole("listitem");
  const line = (row: Element) => said(row.querySelector("button")!);
  expect(line(pressed)).toBe("• append the pressed key: [⇧↩]");
  expect(line(sent)).toBe("• press a key: [⌘↩]");
  // A sentence keeps the name.
  within(sent).getByRole("button", { name: "Remove “press a key: ⌘↩”" });

  await press(sent.querySelector("button")!);
  const list = within(sent).getByRole("combobox");
  expect(said(list)).toBe("[⌘↩]");
  await press(list);
  expect(screen.getAllByRole("option").map(said)).toEqual([
    "the pressed key [⇧↩]",
    "[↩]",
    "[⇥]",
    "[esc]",
    "[⌘↩]",
  ]);
  // Letters typed still find a key by its name.
  await act(async () => void fireEvent.keyDown(list, { key: "e" }));
  const active = document.getElementById(
    list.getAttribute("aria-activedescendant")!,
  )!;
  expect(said(active)).toBe("[↩]");
  expect(rawTextIn()).toEqual([]);
});

test("the form at a state: each key's row", async () => {
  await open('svg [data-state="0"] circle');
  const row = within(field()).getByRole("listitem", { name: "press ⌥ Space" });
  expect(said(row.querySelector("button")!)).toBe("press [⌥ Space]");
});

test("the list below the picture and “Find”", async () => {
  const rows = [
    ...screen.getByTestId("workflow-list").querySelectorAll("tbody tr"),
  ].map((row) => [...row.querySelectorAll("td")].slice(0, 2).map(said));
  expect(rows).toEqual([
    ["press [⌥ Space]", "start text recording"],
    ["release [⌥ Space]", "nothing"],
    [
      "press [⇧↩]",
      "finish text recording, insert, append the pressed key: [⇧↩], press a key: [⌘↩]",
    ],
  ]);

  const panel = await openPanel("find");
  const found = () => panel.getAllByRole("option").map(said).join("\n");
  expect(found()).toContain("press [⇧↩]");
  expect(found()).toContain(
    "append the pressed key: [⇧↩], press a key: [⌘↩]",
  );
  await act(async () => {
    fireEvent.change(panel.getByRole("combobox"), {
      target: { value: "press shift+enter" },
    });
  });
  expect(panel.getAllByRole("option")).toHaveLength(1);
});

test("the keys pressed so far, while a new one is recorded", async () => {
  await openEnd();
  await press(within(field()).getByRole("button", { name: /^Change Key/ }));
  await act(async () => {
    fireEvent.keyDown(window, { key: "Shift", code: "ShiftLeft" });
  });
  await settle();
  within(field()).getByRole("img", { name: "⇧" });
});

test("the pressed key among those to press, where the transition has none of its own", async () => {
  cleanup();
  await renderPage(
    <SentKey
      stored="pressed"
      own={null}
      os="macos"
      chosen={false}
      onChange={() => {}}
    />,
  );
  await settle();
  const list = screen.getByRole("combobox");
  expect(said(list).trim()).toBe("the pressed key");
});
