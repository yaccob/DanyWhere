// DanyWhere: HistoryTextBox's height when editing starts from a fresh mount
// (switching to another entry and back, or opening a draft after a window
// resize) and when the box's width changes while editing.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { act, cleanup, fireEvent, screen } from "@testing-library/react";
import React from "react";
import { renderPage } from "@/test/render";
import { HistoryTextBox } from "./HistoryTextBox";
import { boxMetrics, clampBoxHeight, maxBoxHeight } from "./historyBox";

const observers = new Set<() => void>();

class FollowingObserver {
  private readonly notify: () => void;
  constructor(callback: ResizeObserverCallback) {
    this.notify = () => callback([], this as unknown as ResizeObserver);
  }
  observe() {
    observers.add(this.notify);
  }
  unobserve() {}
  disconnect() {
    observers.delete(this.notify);
  }
}

const realObserver = globalThis.ResizeObserver;
const realScrollHeight = Object.getOwnPropertyDescriptor(
  HTMLElement.prototype,
  "scrollHeight",
);
const realOffsetHeight = Object.getOwnPropertyDescriptor(
  HTMLElement.prototype,
  "offsetHeight",
);
const realClientHeight = Object.getOwnPropertyDescriptor(
  HTMLElement.prototype,
  "clientHeight",
);
const realClientWidth = Object.getOwnPropertyDescriptor(
  HTMLElement.prototype,
  "clientWidth",
);
const realGetBoundingClientRect = HTMLElement.prototype.getBoundingClientRect;

const BORDER_PX = 2;
let contentScrollHeight = 52;
let boxClientWidth = 500;

/** Simulates a browser textarea: `scrollHeight` is at least `clientHeight`
 * (so a tall inline `height` masks a shorter text unless collapsed first). */
const inlineHeightOf = (element: HTMLElement): number => {
  const parsed = Number.parseFloat(element.style.height);
  return Number.isFinite(parsed) ? parsed : 0;
};

const resizeBoxTo = async (width: number, nextScrollHeight: number) => {
  boxClientWidth = width;
  contentScrollHeight = nextScrollHeight;
  await act(async () => {
    for (const notify of [...observers]) notify();
  });
};

beforeEach(() => {
  contentScrollHeight = 52;
  boxClientWidth = 500;
  globalThis.ResizeObserver =
    FollowingObserver as unknown as typeof ResizeObserver;
  Object.defineProperty(HTMLElement.prototype, "clientWidth", {
    configurable: true,
    get() {
      return boxClientWidth;
    },
  });
  Object.defineProperty(HTMLElement.prototype, "offsetHeight", {
    configurable: true,
    get() {
      const h = inlineHeightOf(this as HTMLElement);
      return h > 0 ? h : contentScrollHeight + BORDER_PX;
    },
  });
  Object.defineProperty(HTMLElement.prototype, "clientHeight", {
    configurable: true,
    get() {
      const h = inlineHeightOf(this as HTMLElement);
      return h > 0 ? Math.max(0, h - BORDER_PX) : contentScrollHeight;
    },
  });
  Object.defineProperty(HTMLElement.prototype, "scrollHeight", {
    configurable: true,
    get() {
      const el = this as HTMLElement;
      const client = el.clientHeight;
      return Math.max(contentScrollHeight, client);
    },
  });
  HTMLElement.prototype.getBoundingClientRect = function () {
    const height = this.offsetHeight;
    return {
      x: 0,
      y: 0,
      top: 0,
      left: 0,
      bottom: height,
      right: boxClientWidth,
      width: boxClientWidth,
      height,
      toJSON: () => ({}),
    };
  };
});

afterEach(() => {
  cleanup();
  observers.clear();
  globalThis.ResizeObserver = realObserver;
  HTMLElement.prototype.getBoundingClientRect = realGetBoundingClientRect;
  for (const [name, desc] of [
    ["scrollHeight", realScrollHeight],
    ["offsetHeight", realOffsetHeight],
    ["clientHeight", realClientHeight],
    ["clientWidth", realClientWidth],
  ] as const) {
    if (desc) Object.defineProperty(HTMLElement.prototype, name, desc);
  }
});

describe("HistoryTextBox edit height", () => {
  test("mounting already editing fits a two-line draft instead of taking the maximum", async () => {
    contentScrollHeight = 52; // 2 lines + 12px padding (+ 2px border = 54px)
    await renderPage(
      <HistoryTextBox
        text="line one\nline two"
        highlights={[]}
        newest={true}
        beside={true}
        editing={true}
        draft="line one\nline two"
        editLabel="Correct the text"
      />,
    );
    const area = screen.getByRole("textbox", { name: "Correct the text" });
    expect(area.style.height).toBe("54px");
  });

  test("mounting already editing caps a long draft at its kind's maximum", async () => {
    contentScrollHeight = 400; // ~20 lines
    await renderPage(
      <HistoryTextBox
        text="long text"
        highlights={[]}
        newest={false}
        beside={true}
        editing={true}
        draft="long text"
        editLabel="Correct the text"
      />,
    );
    const area = screen.getByRole("textbox", { name: "Correct the text" });
    const metrics = boxMetrics(getComputedStyle(area));
    const expectedMax = clampBoxHeight(
      maxBoxHeight("other", null, metrics, true),
      metrics,
    );
    expect(area.style.height).toBe(`${expectedMax}px`);
  });

  test("switching beside while editing keeps a short draft fitted to its text", async () => {
    contentScrollHeight = 52;
    const { rerender } = await renderPage(
      <HistoryTextBox
        text="two lines"
        highlights={[]}
        newest={false}
        beside={false}
        editing={true}
        draft="two lines"
        editLabel="Correct the text"
      />,
    );
    const area = screen.getByRole("textbox", { name: "Correct the text" });
    expect(area.style.height).toBe("54px");

    await act(async () => {
      rerender(
        <HistoryTextBox
          text="two lines"
          highlights={[]}
          newest={false}
          beside={true}
          editing={true}
          draft="two lines"
          editLabel="Correct the text"
        />,
      );
    });
    expect(area.style.height).toBe("54px");
  });

  test("changing the box's width while editing refits the height to the wrapped text", async () => {
    contentScrollHeight = 52; // 2 lines at 500px wide
    await renderPage(
      <HistoryTextBox
        text="two lines at wide width"
        highlights={[]}
        newest={true}
        beside={true}
        editing={true}
        draft="two lines at wide width"
        editLabel="Correct the text"
      />,
    );
    const area = screen.getByRole("textbox", { name: "Correct the text" });
    expect(area.style.height).toBe("54px");

    // Narrower: text wraps to 4 lines (92px + 2px border = 94px).
    await resizeBoxTo(250, 92);
    expect(area.style.height).toBe("94px");

    // Wider again: text shrinks back to 2 lines (52px + 2px border = 54px).
    await resizeBoxTo(500, 52);
    expect(area.style.height).toBe("54px");
  });

  test("double-clicking the grip shrinks a tall edit field back to its two-line text", async () => {
    contentScrollHeight = 52;
    await renderPage(
      <HistoryTextBox
        text="short"
        highlights={[]}
        newest={true}
        beside={true}
        editing={true}
        draft="short"
        editLabel="Correct the text"
      />,
    );
    const area = screen.getByRole("textbox", { name: "Correct the text" });
    const grip = screen.getByRole("separator");

    // Drag the grip down to 200px.
    await act(async () => {
      fireEvent.pointerDown(grip, { button: 0, clientY: 100, pointerId: 1 });
      fireEvent.pointerMove(grip, { clientY: 246, pointerId: 1 });
      fireEvent.pointerUp(grip, { clientY: 246, pointerId: 1 });
    });
    expect(area.style.height).toBe("200px");

    // A width change does not override what the person dragged in this edit.
    await resizeBoxTo(400, 52);
    expect(area.style.height).toBe("200px");

    // Double-clicking the grip shrinks back to the 2-line text (54px).
    await act(async () => {
      fireEvent.click(grip, { detail: 2 });
    });
    expect(area.style.height).toBe("54px");
  });
});
