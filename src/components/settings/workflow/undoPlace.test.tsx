// DanyWhere: a transition deleted from a large workflow and brought back lies
// in the window where it lay before, whatever the diagram did meanwhile: the
// form that goes on at its state brings that in sight, and the diagram without
// it is drawn otherwise. Only where that form would cover it the diagram moves
// on beside the form, which stays. The program's side is `pretendCore.ts`.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { JsonValue } from "@/bindings";
import { err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { withSizes } from "@/test/layout";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { useSettingsStore } from "@/stores/settingsStore";
import { openPanel } from "@/test/workflowPanels";
import { EDGE, GAP } from "./placeField";
import { LARGE } from "./testdata/largeWorkflow";
import {
  editedBy,
  editingOf,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit, WorkflowTarget } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(120_000);
afterEach(() => {
  cleanup();
  localStorage.clear();
});

/** `LARGE` with a transition for `w` that is reached through the one for `q`
 * alone, from a state with the lower number: the picture lists it first. */
const CHAIN = ((): Pretended => {
  const add = (from: WorkflowTarget, keys: string, to: WorkflowTarget) => ({
    op: "add_exit" as const,
    ...{ from, on: "press", keys, to, steps: [], like: null },
  });
  const [first, second] = [{ new: 1 }, { new: 2 }];
  const edits = [
    add(first, "w", { circle: 0 }),
    add({ circle: 0 }, "f10", second),
    add(second, "q", first),
  ];
  const made = editedBy(LARGE, { op: "several", edits });
  if (typeof made === "string") throw new Error(made);
  return made;
})();

const FRAME = { width: 1000, height: 600 };
const CARD = { width: 340, height: 330 };

let stored = LARGE;
/** The window hears of a change before its answer, as from the program, and
 * draws it meanwhile. */
let toldFirst = false;
const readsAgain = async () => {
  const { settings } = useSettingsStore.getState();
  useSettingsStore.setState({ settings: structuredClone(settings) });
  const now = screen.getByTestId("workflow-svg").innerHTML;
  while (screen.getByTestId("workflow-svg").innerHTML === now)
    await new Promise((resolve) => setTimeout(resolve, 5));
};
const frameHas = ({ width, height }: typeof FRAME) =>
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: width,
      clientHeight: height,
      width: width,
    },
    ".absolute:has(> [data-testid='workflow-field'])": {
      offsetWidth: CARD.width,
      offsetHeight: CARD.height,
    },
  });
const show = async (compact: boolean, workflow = LARGE) => {
  setOsType("macos");
  stored = workflow;
  toldFirst = false;
  localStorage.setItem("danywhere.workflow.compact", String(compact));
  frameHas(FRAME);
  mockCommand("getWorkflowView", async () => ok(viewOf(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("editWorkflow", async (_scope, edit) => {
    const back = stored;
    const undone = (edit as unknown as { back?: Pretended }).back;
    const next = undone ?? editedBy(stored, edit as unknown as WorkflowEdit);
    if (typeof next === "string") return err(next);
    stored = next;
    if (toldFirst) await readsAgain();
    return ok({
      told: { kind: "changed" as const },
      undo: { back } as unknown as JsonValue,
    });
  });
  mockCommand("getPreviousWorkflow", async () =>
    ok({
      id: "5f1c",
      at_ms: 0,
      changes: {
        keys: [],
        commands: false,
        hold_ms: null,
        defaults: false,
        mode: null,
        follows_again: false,
        names: [],
        otherwise: true,
      },
      missing: [],
      blocked: null,
    }),
  );
  mockCommand("restorePreviousWorkflow", async () => {
    stored = LARGE;
    return ok({} as JsonValue);
  });
  await renderPage(<WorkflowSettings />, { settings: settingsWith({}) });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
  // As large as one reads it.
  while (scale() < 0.9) await press(larger());
};

const larger = () => screen.getByRole("button", { name: "Larger" });
const frame = () => screen.getByTestId("workflow-picture");
const inner = () => frame().firstElementChild as HTMLElement;
const field = () => screen.queryByTestId("workflow-field");
const picture = () => screen.getByTestId("workflow-svg").querySelector("svg")!;
const boxes = () => [...picture().querySelectorAll("[data-box]")];
const px = (text: string) => parseFloat(text) || 0;
const scale = () =>
  px(inner().style.width) /
  Number(picture().getAttribute("viewBox")!.split(" ")[2]);

/** Where the box with the number `k` lies in the frame. */
const lies = (k: number) => {
  const shape = boxes()[k].querySelector("rect")!;
  const n = (name: string) => Number(shape.getAttribute(name)) * scale();
  return {
    left: px(inner().style.paddingLeft) - frame().scrollLeft + n("x"),
    top: px(inner().style.paddingTop) - frame().scrollTop + n("y"),
    width: n("width"),
    height: n("height"),
  };
};
type Lies = ReturnType<typeof lies>;
const apart = (a: Lies, b: Lies) => Math.hypot(a.left - b.left, a.top - b.top);
const isInSight = ({ left, top, width, height }: Lies) =>
  left > -1 &&
  top > -1 &&
  left + width < FRAME.width + 1 &&
  top + height < FRAME.height + 1;

const scroll = (left: number, top: number) =>
  act(async () => {
    frame().scrollLeft += left;
    frame().scrollTop += top;
    fireEvent.scroll(frame());
  });
const key = async (pressed: string, more = {}) => {
  await act(async () => {
    fireEvent.keyDown(document.activeElement ?? document.body, {
      key: pressed,
      ...more,
    });
  });
  await settle();
};
const click = async (part: Element) => {
  const at = { button: 0, clientX: 10, clientY: 10 };
  await act(async () => {
    fireEvent.pointerDown(part, at);
    fireEvent.pointerUp(part, at);
  });
  await settle();
};
/** Where the form lies in the frame. */
const formLies = (): Lies => {
  const { style } = field()!.closest<HTMLElement>(".absolute")!;
  return {
    left: px(style.left) - 1,
    top: px(style.top) - 1,
    width: CARD.width,
    height: Math.min(CARD.height, px(style.maxHeight) || Infinity),
  };
};
const isCovered = (a: Lies, by: Lies) =>
  a.left < by.left + by.width &&
  by.left < a.left + a.width &&
  a.top < by.top + by.height &&
  by.top < a.top + a.height;
/** Puts the form there by its title. */
const drag = async (left: number, top: number) => {
  const title = field()!.querySelector("[data-field-title]")!;
  const now = formLies();
  const to = { clientX: left - now.left, clientY: top - now.top };
  await act(async () => {
    fireEvent.pointerDown(title, { button: 0, clientX: 0, clientY: 0 });
    fireEvent.pointerMove(title, to);
    fireEvent.pointerUp(title, to);
  });
  await settle();
};
/** Has the box at `left`, `top` of the frame and opens its form. */
const open = async (k: number, left: number, top: number) => {
  const now = lies(k);
  await scroll(now.left - left, now.top - top);
  await click(boxes()[k].querySelector("rect")!);
};
const drawn = async (isDrawn: () => boolean) => {
  await waitFor(() => expect(isDrawn()).toBe(true), { timeout: 30_000 });
  await settle();
};
const all = (compact: boolean) => (compact ? 72 : 144);
const deletes = async () => {
  const before = boxes().length;
  await press(
    within(field()!).getByRole("button", { name: /^Delete Transition/ }),
  );
  await drawn(() => boxes().length < before);
};
const undoes = async (left: number) => {
  await press(screen.getAllByRole("button", { name: /^Undo/ })[0]);
  await drawn(() => boxes().length === left);
};

for (const compact of [true, false])
  describe(`in the ${compact ? "compact" : "full"} diagram`, () => {
    const PLACES: [k: number, left: number, top: number][] = [
      [1, 337, 153],
      [7, 559, 121],
      [Math.floor(all(compact) / 4), 480, 440],
      [Math.floor(all(compact) / 2), 300, 120],
      [all(compact) - 11, 420, 150],
    ];
    for (const closed of [false, true])
      test(`it lies where it lay, the form ${closed ? "closed" : "open"} at its state meanwhile`, async () => {
        await show(compact);
        expect(boxes().length).toBe(all(compact));
        const wrong: string[] = [];
        for (const [k, left, top] of PLACES) {
          await open(k, left, top);
          const [before, size] = [lies(k), scale()];
          await deletes();
          if (closed) await key("Escape");
          const at = field()?.getAttribute("aria-label");
          await undoes(all(compact));
          const by = apart(before, lies(k));
          if (by > 1) wrong.push(`${k} moved by ${by.toFixed(0)}`);
          expect(scale()).toBeCloseTo(size, 6);
          expect(field()?.getAttribute("aria-label")).toBe(at);
          if (!closed) await key("Escape");
        }
        expect(wrong).toEqual([]);
      });

    test("under the form put over its place meanwhile, the diagram moves as little as has it beside the form, which stays", async () => {
      await show(compact);
      for (const [k, left, top] of PLACES) {
        await open(k, left, top);
        const before = lies(k);
        await deletes();
        await drag(before.left - 60, before.top - 60);
        const [at, form] = [field()!.getAttribute("aria-label"), formLies()];
        expect(isCovered(before, form)).toBe(true);
        await undoes(all(compact));
        const [now, then] = [lies(k), formLies()];
        expect(field()!.getAttribute("aria-label")).toBe(at);
        expect([then.left, then.top]).toEqual([form.left, form.top]);
        expect(isCovered(now, then)).toBe(false);
        expect(isInSight(now)).toBe(true);
        // Straight out from under it, and no further than beside it.
        const [dx, dy] = [now.left - before.left, now.top - before.top];
        expect(Math.min(Math.abs(dx), Math.abs(dy))).toBeLessThan(10);
        const gap = Math.max(
          form.left - now.left - now.width,
          now.left - then.left - then.width,
          form.top - now.top - now.height,
          now.top - then.top - then.height,
        );
        expect(Math.abs(gap - GAP)).toBeLessThan(2);
        await key("Escape");
      }
    });

    test("in a frame without room for it beside the form, the form stays all the same", async () => {
      await show(compact);
      await open(7, 559, 121);
      const before = lies(7);
      await deletes();
      frameHas({ width: 480, height: 260 });
      await drag(70, 10);
      const form = formLies();
      await undoes(all(compact));
      const now = formLies();
      expect([now.left, now.top]).toEqual([form.left, form.top]);
      expect(before.width).toBeGreaterThan(480 - 340 - 70 - GAP - EDGE);
    });

    test("two taken back one after the other lie where each one lay", async () => {
      await show(compact);
      const [first, second] = [30, 8];
      await open(first, 480, 440);
      const one = lies(first);
      await deletes();
      const left = boxes().length;
      await open(second, 300, 120);
      const other = lies(second);
      await deletes();
      await undoes(left);
      expect(apart(other, lies(second))).toBeLessThan(1);
      await undoes(all(compact));
      expect(apart(one, lies(first))).toBeLessThan(1);
    });

    test("with one that went with it worked at since, it lies where it lay", async () => {
      await show(compact, CHAIN);
      const total = boxes().length;
      const of = (cap: string) =>
        boxes().findIndex((box) =>
          [...box.querySelectorAll("text")].some((t) => t.textContent === cap),
        );
      const [through, behind] = [of("Q"), of("W")];
      // Worked at before, the one deleted below first of all.
      for (const k of [through, behind]) {
        await open(k, 480, 200);
        await deletes();
        await undoes(total);
        await key("Escape");
      }
      await open(through, 300, 120);
      const before = lies(through);
      await deletes();
      expect(boxes().length).toBe(total - 2);
      await undoes(total);
      expect(apart(before, lies(through))).toBeLessThan(1);
    });

    test("scrolled away and made larger meanwhile, it is in sight", async () => {
      await show(compact);
      for (const [k, left, top] of [
        [1, 337, 153],
        [20, 900, 540],
      ]) {
        await open(k, left, top);
        await deletes();
        await key("Escape");
        await press(larger());
        await press(larger());
        await scroll(-300, 1500);
        const size = scale();
        await undoes(all(compact));
        expect(isInSight(lies(k))).toBe(true);
        expect(scale()).toBeCloseTo(size, 6);
      }
    });

    test("a state from before brought back shows it where it lay", async () => {
      await show(compact);
      await open(1, 337, 153);
      const before = lies(1);
      await deletes();
      await openPanel("template");
      await press(screen.getByRole("button", { name: "Previous State" }));
      await press(screen.getByRole("button", { name: "Bring Back" }));
      await drawn(() => boxes().length === all(compact));
      expect(apart(before, lies(1))).toBeLessThan(1);
    });

    test("a new one that got the number of one deleted before stays with its state", async () => {
      await show(compact);
      await open(1, 337, 153);
      await deletes();
      await key("Escape");
      const state = () =>
        [...picture().querySelectorAll("[data-state]")].find((one) =>
          /\b58\b/.test(one.textContent!),
        )!;
      const at = () => {
        const circle = state().querySelector("circle")!;
        const n = (name: string) => Number(circle.getAttribute(name)) * scale();
        return {
          left: px(inner().style.paddingLeft) - frame().scrollLeft + n("cx"),
          top: px(inner().style.paddingTop) - frame().scrollTop + n("cy"),
        };
      };
      await scroll(at().left - 200, at().top - 200);
      await click(state());
      await press(
        within(field()!).getByRole("button", { name: "Add a Transition" }),
      );
      await press(
        within(field()!).getAllByRole("button", { name: "Choose Key" })[0],
      );
      await pressKeys("F12");
      for (const [list, option] of [
        ["Event", /^press/],
        ["Leads to", /^rest/],
      ] as const) {
        await press(within(field()!).getByRole("combobox", { name: list }));
        await press(screen.getByRole("option", { name: option }));
      }
      toldFirst = true;
      const before = at();
      const count = boxes().length;
      await press(within(field()!).getByRole("button", { name: "Add" }));
      await drawn(() => boxes().length > count);
      expect(
        Math.hypot(at().left - before.left, at().top - before.top),
      ).toBeLessThan(200);
      expect(
        LARGE.exits.some(
          ({ id }) => id === stored.exits[stored.exits.length - 1].id,
        ),
      ).toBe(true);
    });

    test("deleted and taken back by keys alone, it lies where it lay", async () => {
      await show(compact);
      await open(30, 480, 200);
      await key("Escape");
      await act(async () => frame().focus());
      await key("Shift");
      const before = lies(30);
      await key("Backspace");
      await drawn(() => boxes().length < all(compact));
      await key("z", { metaKey: true });
      await drawn(() => boxes().length === all(compact));
      expect(apart(before, lies(30))).toBeLessThan(1);
    });
  });
