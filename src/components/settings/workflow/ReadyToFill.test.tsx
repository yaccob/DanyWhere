// DanyWhere: the form of a new exit opens at its top, with the key in sight,
// also where it is longer than the field. A DOM lays nothing out, so the
// places are given here: the row that says where it leads at 200 to 230, the
// foot at 210.
import { afterEach, beforeEach, expect, test } from "bun:test";
import { act, cleanup, fireEvent, render } from "@testing-library/react";
import { ReadyToFill } from "./ReadyToFill";

const PLACES: Record<string, [top: number, bottom: number]> = {
  "data-field-body": [0, 260],
  "data-leads-to": [200, 230],
  "data-form-foot": [210, 260],
};
const observer = globalThis.ResizeObserver;
// Where the other tests that lay something out replace it too: one replaced
// at `Element` isn't asked once another test has put back its own here.
const placeOf = Object.getOwnPropertyDescriptor(
  HTMLElement.prototype,
  "getBoundingClientRect",
);
let laidOut: (() => void)[] = [];

beforeEach(() => {
  laidOut = [];
  globalThis.ResizeObserver = class {
    constructor(private readonly tell: () => void) {
      laidOut.push(tell);
    }
    observe() {}
    unobserve() {}
    disconnect() {
      laidOut = laidOut.filter((one) => one !== this.tell);
    }
  } as unknown as typeof ResizeObserver;
  HTMLElement.prototype.getBoundingClientRect = function () {
    const name = Object.keys(PLACES).find((one) => this.hasAttribute(one));
    const [top, bottom] = name ? PLACES[name] : [0, 20];
    const by =
      name === "data-leads-to"
        ? this.closest("[data-field-body]")!.scrollTop
        : 0;
    return new DOMRect(0, top - by, 100, bottom - top);
  };
});
afterEach(() => {
  cleanup();
  globalThis.ResizeObserver = observer;
  if (placeOf)
    Object.defineProperty(
      HTMLElement.prototype,
      "getBoundingClientRect",
      placeOf,
    );
  else
    delete (HTMLElement.prototype as Partial<HTMLElement>)
      .getBoundingClientRect;
});

const show = (now: boolean) => {
  const { container } = render(
    <div data-field-body="">
      <ReadyToFill now={now}>
        <button />
        <div data-leads-to="" />
        <div data-form-foot="" />
      </ReadyToFill>
    </div>,
  );
  return container.querySelector<HTMLElement>("[data-field-body]")!;
};
const layOut = () => act(() => laidOut.forEach((tell) => tell()));

test("opened to add an exit, it stays at its top, though where it leads is below", () => {
  const body = show(true);
  layOut();
  expect(body.scrollTop).toBe(0);
});

test("a state opened for itself stays at its top", () => {
  const body = show(false);
  layOut();
  expect(body.scrollTop).toBe(0);
});

test("once the person goes on in the field nothing scrolls by itself", () => {
  const body = show(true);
  fireEvent.wheel(body);
  layOut();
  expect(body.scrollTop).toBe(0);
});
