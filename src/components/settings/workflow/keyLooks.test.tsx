// DanyWhere: the form of a transition draws its key as the picture does, by
// what happens to it (user, 2027-01-01): dark once pressed, darker still once
// held, light once let go of, split where it is tapped, in the picture's own
// colours. The keys outside of it stay as they are (`Keycaps.test.tsx`).
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { mockCommand, ok } from "@/test/bindings-mock";
import { drawnTexts } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { mockIpc, setOsType } from "@/test/tauri-mock";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(120_000);
afterEach(() => {
  cleanup();
  localStorage.clear();
  delete document.documentElement.dataset.theme;
});

/** ⌃F6 or F9 tapped starts a recording, held it records until it is let go of;
 * F7 pressed ends the one and its release leads to rest. */
const WAYS: [number, string, string[], number, string?][] = [
  [0, "press", ["ctrl+f6", "f9"], 1],
  [1, "release", ["ctrl+f6", "f9"], 2, "start_recording"],
  [1, "time", ["ctrl+f6", "f9"], 3, "start_recording"],
  [3, "release", ["ctrl+f6", "f9"], 0, "stop_recording"],
  [2, "press", ["f7"], 4, "stop_recording"],
  [4, "release", ["f7"], 0],
];
const EVENTS = [
  "tap ⌃F6 or F9",
  "hold ⌃F6 or F9",
  "release ⌃F6 or F9",
  "press F7",
  "release F7",
];

const show = async () => {
  setOsType("macos");
  localStorage.setItem("danywhere.workflow.compact", "true");
  const made = editedBy(NOTHING_YET, {
    op: "several",
    edits: WAYS.flatMap(([from, on, keys, to, does]): WorkflowEdit[] => [
      {
        op: "add_exit",
        from: { circle: from },
        on,
        keys: keys[0],
        to: { circle: to },
        steps: does ? [{ do: does }] : [],
        like: null,
      },
      { op: "set_keys", keys },
    ]),
  }) as Pretended;
  mockCommand("getWorkflowView", async () => ok(viewOf(made)));
  mockCommand("getWorkflowEditing", async () => editingOf(made));
  mockCommand("checkWorkflowEdit", async () => null);
  mockCommand("appendKeyOptions", async () => ["Enter"]);
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
  await settle();
};

const field = () => screen.getByTestId("workflow-field");
const open = async (at: Element) => {
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const boxOf = (event: string) =>
  [...screen.getByTestId("workflow-svg").querySelectorAll("[data-box]")].find(
    (box) => drawnTexts(box)[0].textContent === event,
  )!;

interface Look {
  label: string;
  left: string;
  right: string;
  ink: string;
  edge: string;
  /** Whether it stands on its drop. */
  up: boolean;
}
/** The caps of an event in the picture. */
const inPicture = (event: string): Look[] => {
  const all = [...boxOf(event).children];
  const head = all.slice(
    0,
    all.findIndex((el, i) => i > 0 && el.matches("line")),
  );
  return (head.length ? head : all)
    .filter((el) => el.matches("[data-cap] + text"))
    .map((text) => {
      const cap = text.previousElementSibling!;
      const fill = cap.getAttribute("fill")!;
      // Of a split one, whose halves lie below its edge.
      const right = cap.previousElementSibling!;
      const left = right.previousElementSibling!;
      const isSplit = fill === "none";
      return {
        label: text.textContent!,
        left: isSplit ? left.getAttribute("fill")! : fill,
        right: isSplit ? right.getAttribute("fill")! : fill,
        ink: text.getAttribute("fill")!,
        edge: cap.getAttribute("stroke")!,
        up: (isSplit ? left : cap).previousElementSibling!.matches(
          "[data-drop]",
        ),
      };
    });
};
/** The caps in a part of the form, each as its style draws it. */
const inForm = (part: Element): (Look | string)[] =>
  [...part.querySelectorAll<HTMLElement>("[role=img] > span")].map((cap) => {
    const style = cap.getAttribute("style") ?? "";
    const fills = /linear-gradient\(90deg, (\S+) 50%, (\S+) 50%\)/.exec(style);
    if (!fills) return `${cap.textContent}: as everywhere`;
    return {
      label: cap.textContent!,
      left: fills[1],
      right: fills[2],
      ink: /(?:^|; ?)color: ([^;]+)/.exec(style)![1],
      edge: /border-color: ([^;]+)/.exec(style)![1],
      up: !/box-shadow: none/.test(style),
    };
  });
const KEYS = /^Key: /;
const keyRows = () => within(field()).getAllByRole("group", { name: KEYS });

const OWN = {
  light: { capUp: "#ffffee", capDown: "#6f9fd8", capEdge: "#123456" },
};
for (const [colours, theme, file] of [
  ["light", "light", null],
  ["dark", "dark", null],
  ["of the person's own", "light", OWN],
] as const)
  test(`the key in the form of a transition looks as in the picture, colours ${colours}`, async () => {
    document.documentElement.dataset.theme = theme;
    if (file) {
      mockIpc("plugin:fs|exists", () => true);
      mockIpc("plugin:fs|read_text_file", () =>
        Array.from(new TextEncoder().encode(JSON.stringify(file))),
      );
    }
    await show();
    const seen: string[] = [];
    for (const event of EVENTS) {
      const drawn = inPicture(event);
      expect(drawn.length).toBe(event.includes("F9") ? 3 : 1);
      await open(boxOf(event).querySelector("rect")!);
      expect(keyRows().flatMap(inForm)).toEqual(drawn);
      const title = field().querySelector("[data-field-title]")!;
      expect(inForm(title)).toEqual(drawn);
      const [{ left, right, up }] = drawn;
      seen.push([left, right, up].join(" "));
      if (file) expect(right === left || right === "#ffffee").toBe(true);
      // Each key still stands in a button of its own, with its edge.
      for (const row of keyRows()) {
        const change = within(row).getByRole("button", { name: /^Change Key/ });
        expect(change.querySelector("[role=img]") !== null).toBe(true);
        expect(change.className).toMatch(/(^| )border .*(^| )bg-wash /);
      }
    }
    // Tapped, held, let go of and pressed are four.
    expect(seen[4]).toBe(seen[2]);
    expect(new Set(seen).size).toBe(4);
  });

test("a new transition's key, before and after its event is chosen", async () => {
  await show();
  await open(
    screen.getByTestId("workflow-svg").querySelector("[data-state] circle")!,
  );
  await press(
    within(field()).getByRole("button", { name: "Add a Transition" }),
  );
  await press(within(field()).getByRole("button", { name: "Choose Key" }));
  await pressKeys("F8");
  await settle();
  const choose = async (event: string) => {
    await press(within(field()).getByRole("combobox", { name: "Event" }));
    await press(screen.getByRole("option", { name: event }));
    await settle();
  };
  await choose("press down");
  const [pressed] = inPicture("press F7");
  expect(keyRows().flatMap(inForm)).toEqual([{ ...pressed, label: "F8" }]);
  await choose("tap");
  const [tapped] = inPicture("tap ⌃F6 or F9");
  expect(keyRows().flatMap(inForm)).toEqual([{ ...tapped, label: "F8" }]);
});

test("the keys an action presses stay as they are", async () => {
  await show();
  await open(
    screen.getByTestId("workflow-svg").querySelector("[data-state] circle")!,
  );
  const row = within(field()).getAllByRole("listitem")[0];
  expect(inForm(row).length).toBeGreaterThan(0);
  for (const cap of inForm(row)) expect(cap).toMatch(/: as everywhere$/);
});
