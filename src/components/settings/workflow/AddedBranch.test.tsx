// DanyWhere: a box added on the page "Workflow" is seen once it is drawn:
// it, and as far as there is room the state it leads to and what the
// program's answer has at that state, here a box back
// (`testdata/states.json`), lie in the frame beside the field, which stays
// where it is on the screen, the rest recedes until the next press, and the size
// the person chose stays. And while a target is chosen in the picture nothing recedes,
// wherever the pointer is.
import { afterEach, expect, setDefaultTimeout, spyOn, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { appColoursFile } from "@/lib/workflowDiagram/appColours";
import { mockCommand, ok } from "@/test/bindings-mock";
import { drawnTexts } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import { withSizes } from "@/test/layout";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { useSettingsStore } from "@/stores/settingsStore";
import states from "./testdata/states.json";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(60_000);
afterEach(cleanup);

const STATES = states as unknown as {
  view: WorkflowView;
  editing: WorkflowEditing;
}[];
const CARD = { width: 340, height: 330 };

/** When the program says that the settings changed, as it does after each
 * stored change: before its answer to the change, which comes once the page
 * has drawn the new picture or while it draws it, or so many ms after it. */
type Told = "drawn" | "being drawn" | "before" | number;
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

const show = async (
  frameSize: { width: number; height: number },
  told?: Told,
) => {
  setOsType("macos");
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: frameSize.width,
      clientHeight: frameSize.height,
      width: frameSize.width,
    },
    ".absolute:has(> [data-testid='workflow-field'])": {
      offsetWidth: CARD.width,
      offsetHeight: CARD.height,
    },
  });
  let now = 0;
  const readsAgain = () => {
    const { settings } = useSettingsStore.getState();
    useSettingsStore.setState({ settings: structuredClone(settings) });
  };
  /** Lets go of the picture that is held back while it is being drawn. */
  let letGo: (() => void) | null = null;
  let isRead = false;
  mockCommand("getWorkflowView", async () => {
    const { view } = STATES[now];
    if (letGo) {
      // Read once more after the answer: the picture before comes first.
      letGo();
      await wait(200);
    } else if (told !== undefined) await wait(40);
    isRead = view === STATES[1].view;
    return ok(view);
  });
  mockCommand("getWorkflowEditing", async () => STATES[now].editing);
  mockCommand("editWorkflow", async () => {
    now = 1;
    if (told === "before") {
      readsAgain();
      await wait(20);
    } else if (told === "drawn") {
      readsAgain();
      while (!picture().textContent!.includes("English")) await wait(5);
    } else if (told === "being drawn") {
      const colours = spyOn(appColoursFile, "exists");
      await new Promise<void>((begun) => {
        colours.mockImplementation(async () => {
          if (isRead) {
            begun();
            await new Promise<void>((resolve) => (letGo = resolve));
          }
          return false;
        });
        readsAgain();
      });
      colours.mockRestore();
    } else if (told !== undefined) setTimeout(readsAgain, told);
    return ok({ told: { kind: "changed" as const }, undo: null as never });
  });
  await renderPage(<WorkflowSettings />, { settings: settingsWith({}) });
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
};

const frame = () => screen.getByTestId("workflow-picture");
const inner = () => frame().firstElementChild as HTMLElement;
const field = () => screen.queryByTestId("workflow-field");
const picture = () => screen.getByTestId("workflow-svg").querySelector("svg")!;
const px = (text: string) => parseFloat(text) || 0;
const scale = () =>
  px(inner().style.width) /
  Number(picture().getAttribute("viewBox")!.split(" ")[2]);

interface Lies {
  x: number;
  y: number;
  width: number;
  height: number;
}
/** Where a box or circle of the picture lies in the frame. */
const lies = (part: Element): Lies => {
  const shape = part.querySelector("rect, circle")!;
  const n = (name: string) => Number(shape.getAttribute(name));
  const r = n("r");
  const [x, y, width, height] = r
    ? [n("cx") - r, n("cy") - r, 2 * r, 2 * r]
    : [n("x"), n("y"), n("width"), n("height")];
  return {
    x: px(inner().style.paddingLeft) - frame().scrollLeft + x * scale(),
    y: px(inner().style.paddingTop) - frame().scrollTop + y * scale(),
    width: width * scale(),
    height: height * scale(),
  };
};
const fieldLies = (): Lies => {
  const { left, top } = field()!.parentElement!.style;
  return { x: px(left) - 1, y: px(top) - 1, ...CARD };
};
const meet = (a: Lies, b: Lies) =>
  a.x < b.x + b.width &&
  b.x < a.x + a.width &&
  a.y < b.y + b.height &&
  b.y < a.y + a.height;

const click = async (part: Element) => {
  const at = { button: 0, clientX: 10, clientY: 10 };
  await act(async () => {
    fireEvent.pointerDown(part, at);
    fireEvent.pointerUp(part, at);
  });
  await settle();
};
const rest = () => picture().querySelector('[data-state="0"] circle')!;

/** ⌃F9 tapped at rest into a new state, added in the field. */
const addState = async () => {
  await click(rest());
  await press(
    within(field()!).getByRole("button", { name: "Add a Transition" }),
  );
  // Opened, the circle may make the picture smaller already.
  const size = scale();
  await press(
    within(field()!).getAllByRole("button", { name: "Choose Key" })[0],
  );
  await pressKeys("ControlLeft", "F9");
  for (const [list, option] of [
    ["Event", /^tap/],
    ["Leads to", /^a new state/],
  ] as const) {
    await press(within(field()!).getByRole("combobox", { name: list }));
    await press(screen.getByRole("option", { name: option }));
  }
  const add = within(field()!).getByRole("button", { name: "Add" });
  const lay = fieldLies();
  await press(add);
  // The picture may come before the answer; the field opens with that.
  await waitFor(
    () =>
      expect(
        picture().textContent!.includes("English") &&
          !!field()?.getAttribute("aria-label")?.includes("“press ⌃F9”"),
      ).toBe(true),
    { timeout: 20_000 },
  );
  await settle();
  return { size, lay };
};
/** The box ⌃F9 leads through, the box back, and the state between them: what
 * was added, and no release of the key, which nobody drew. */
const branch = () => {
  const boxes = [...picture().querySelectorAll("[data-box]")].filter((one) =>
    drawnTexts(one)[0].textContent.includes("⌃F9"),
  );
  const state = [...picture().querySelectorAll("[data-state]")].find((one) =>
    one.textContent!.includes("English"),
  )!;
  return [...boxes, state];
};

for (const [name, size, larger, told] of [
  ["as it fits", { width: 1000, height: 500 }, 0, undefined],
  ["made large", { width: 1000, height: 500 }, 6, undefined],
  ["in a narrow window", { width: 620, height: 640 }, 6, undefined],
  ["told before the answer", { width: 1000, height: 500 }, 6, "before"],
  ["drawn before the answer", { width: 1000, height: 500 }, 6, "drawn"],
  [
    "being drawn as the answer comes",
    { width: 1000, height: 500 },
    6,
    "being drawn",
  ],
  ["told after it", { width: 1000, height: 500 }, 6, 100],
  ["told with the answer", { width: 1000, height: 500 }, 6, 0],
] as const)
  test(`a box added is in sight beside the field, which stays where it is, ${larger ? "" : "with its state and what leads on from that, "}the picture ${name}`, async () => {
    await show(size, told);
    for (let i = 0; i < larger; i++)
      await press(screen.getByRole("button", { name: "Larger" }));
    const { size: before, lay } = await addState();
    expect(scale().toFixed(5)).toBe(before.toFixed(5));
    expect(fieldLies()).toEqual(lay);
    const added = branch();
    expect(added.length).toBe(3);
    expect(field() === null).toBe(false);
    // It waited for its box, which is there: it takes presses again.
    expect(field()!.querySelector("[inert]") === null).toBe(true);
    const card = fieldLies();
    // Made large, it keeps its size, and the box itself comes first.
    const asked = larger ? added.slice(0, 1) : added;
    const seen = asked.map((part) => {
      const at = lies(part);
      return {
        what: part.textContent!.trim(),
        inFrame:
          at.x >= 0 &&
          at.y >= 0 &&
          at.x + at.width <= size.width &&
          at.y + at.height <= size.height,
        covered: meet(card, at),
      };
    });
    expect(seen).toEqual(
      asked.map((part) => ({
        what: part.textContent!.trim(),
        inFrame: true,
        covered: false,
      })),
    );
  });

test("what was added stays as it is while the rest recedes, until the next press, without a frame of its own", async () => {
  await show({ width: 1000, height: 500 });
  await addState();
  const boxes = [...picture().querySelectorAll("[data-box]")];
  const stay = boxes.filter((box) => !box.hasAttribute("data-aside"));
  expect(stay.map((box) => box.textContent)).toEqual(
    boxes.filter((box) => branch().includes(box)).map((box) => box.textContent),
  );
  expect(boxes.length > stay.length).toBe(true);
  const dashed = [...inner().querySelectorAll("[stroke-dasharray]")];
  expect(dashed.every((one) => picture().contains(one))).toBe(true);
  expect(screen.queryByTestId("workflow-added") === null).toBe(true);
  // The next form begins in a picture that is whole again.
  await click(rest());
  await act(async () => {
    fireEvent.keyDown(document.body, { key: "Escape" });
  });
  expect(picture().querySelectorAll("[data-aside]").length).toBe(0);
});

test("while a target is chosen nothing recedes, whatever the pointer or the keyboard is on", async () => {
  await show({ width: 1000, height: 500 });
  const aside = () => picture().querySelectorAll("[data-aside]").length;
  const boxes = () => [...picture().querySelectorAll("[data-box]")];
  const over = async (part: Element) => {
    const at = lies(part);
    await act(async () => {
      fireEvent.pointerMove(frame(), {
        clientX: at.x + at.width / 2,
        clientY: at.y + at.height / 2,
      });
    });
  };
  // Before it, other parts do.
  let receded = 0;
  for (const box of boxes()) {
    await over(box);
    receded += Number(aside() > 0);
  }
  expect(receded).toBeGreaterThan(5);
  await click(boxes()[0].querySelector("rect")!);
  await press(
    within(field()!).getByRole("button", { name: "Choose in the Picture" }),
  );
  const wrong: string[] = [];
  const circles = [...picture().querySelectorAll("[data-state]")];
  for (const part of [...boxes(), ...circles]) {
    await over(part);
    if (aside()) wrong.push(`${part.textContent}: ${aside()}`);
  }
  await act(async () => {
    fireEvent.pointerLeave(frame());
    frame().focus();
  });
  for (const key of ["ArrowRight", "ArrowDown", "ArrowRight"]) {
    await act(async () => {
      fireEvent.keyDown(frame(), { key });
    });
    if (aside()) wrong.push(`${key}: ${aside()}`);
  }
  expect(wrong).toEqual([]);
});
