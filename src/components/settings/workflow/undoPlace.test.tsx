// DanyWhere: a transition deleted from a large workflow and brought back lies
// in the window where it lay before, whatever the diagram did meanwhile: the
// form that goes on at its state brings that in sight, and the diagram without
// it is drawn otherwise. The program's side is `pretendCore.ts`.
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
});

const FRAME = { width: 1000, height: 600 };
const CARD = { width: 340, height: 330 };

/** F1 to F9 tapped lead from rest to a state each; there A, B and C lead on to
 * one from which X leads back, and Y leads back at once: 144 transitions. */
const LARGE = ((): Pretended => {
  const edits: WorkflowEdit[] = [];
  let last = 0;
  const add = (from: number, on: string, keys: string, to: number) =>
    edits.push({
      op: "add_exit",
      from: { circle: from },
      on,
      keys,
      to: { circle: to },
      steps: [],
      like: null,
    });
  const tap = (from: number, key: string, back = false) => {
    const down = ++last;
    const to = back ? 0 : ++last;
    add(from, "press", key, down);
    add(down, "release", key, to);
    return to;
  };
  for (let n = 1; n <= 9; n++) {
    const state = tap(0, `f${n}`);
    for (const key of ["a", "b", "c"]) tap(tap(state, key), "x", true);
    tap(state, "y", true);
  }
  const made = editedBy(NOTHING_YET, { op: "several", edits });
  if (typeof made === "string") throw new Error(made);
  return made;
})();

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
const show = async (compact: boolean) => {
  setOsType("macos");
  stored = LARGE;
  toldFirst = false;
  localStorage.setItem("danywhere.workflow.compact", String(compact));
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: FRAME.width,
      clientHeight: FRAME.height,
      width: FRAME.width,
    },
    ".absolute:has(> [data-testid='workflow-field'])": {
      offsetWidth: CARD.width,
      offsetHeight: CARD.height,
    },
  });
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
