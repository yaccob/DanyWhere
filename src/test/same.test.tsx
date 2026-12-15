// DanyWhere: the comparisons of elements in component tests
// (`src/test/same.ts`): identity, and a failure that says each side in one
// line however big the window around it is.
import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import {
  describeNode,
  expectNotSame,
  expectSame,
  expectSameList,
} from "./same";

/** The message `run` fails with; fails the test if it doesn't. */
function failureOf(run: () => void): string {
  try {
    run();
  } catch (error) {
    return (error as Error).message;
  }
  throw new Error("expected a failure, got none");
}

const SAVE = "Save";
const NAME = "Name";
const HERE = "Here";

/** A window big enough that printing it would be megabytes. */
function BigWindow() {
  return (
    <main>
      {Array.from({ length: 2000 }, (_, i) => (
        <section key={i} aria-label={`Section ${i}`}>
          <p>{`Paragraph ${i} with some text in it`}</p>
        </section>
      ))}
      <button type="button">{SAVE}</button>
      <button type="button">{SAVE}</button>
      <button type="button" aria-label="Close the window">
        ×
      </button>
      <label>
        {NAME}
        <input type="text" />
      </label>
      <a href="#here">{HERE}</a>
    </main>
  );
}

describe("expectSame", () => {
  test("the very node passes, and so does the same nothing", () => {
    render(<BigWindow />);
    const close = screen.getByRole("button", { name: "Close the window" });
    expectSame(close, close);
    expectSame(null, null);
    expectSame(undefined, undefined);
    expectSame(document.body, document.body);
  });

  test("two elements of the same look are two, and the failure says so", () => {
    render(<BigWindow />);
    const [first, second] = screen.getAllByRole("button", { name: "Save" });
    const message = failureOf(() => expectSame(first, second));
    expect(message).toBe(
      [
        "expectSame: not the same element",
        '  expected: button "Save" <button>',
        '  received: button "Save" <button>',
        "  (two different elements that look alike)",
      ].join("\n"),
    );
  });

  test("an element against nothing says both, in a few lines below 2 kB", () => {
    render(<BigWindow />);
    const focused = document.activeElement;
    const close = screen.getByRole("button", { name: "Close the window" });
    const message = failureOf(() => expectSame(focused, close));
    expect(message).toBe(
      [
        "expectSame: not the same element",
        '  expected: button "Close the window" <button>',
        "  received: the body <body>",
      ].join("\n"),
    );
    expect(message.length < 2048).toBe(true);
    expect(failureOf(() => expectSame(close, null))).toContain(
      "expected: nothing (null)",
    );
    expect(failureOf(() => expectSame(undefined, null))).toContain(
      "received: nothing (undefined)",
    );
  });

  test("null and undefined are not the same nothing", () => {
    expect(failureOf(() => expectSame(null, undefined))).toContain(
      "expected: nothing (undefined)",
    );
  });
});

describe("expectNotSame", () => {
  test("two elements pass, the very node fails in one line", () => {
    render(<BigWindow />);
    const [first, second] = screen.getAllByRole("button", { name: "Save" });
    expectNotSame(first, second);
    expectNotSame(first, null);
    expect(failureOf(() => expectNotSame(first, first))).toBe(
      'expectNotSame: the same element\n  both: button "Save" <button>',
    );
  });
});

describe("expectSameList", () => {
  test("the same nodes in the same order pass", () => {
    render(<BigWindow />);
    const buttons = screen.getAllByRole("button");
    expectSameList([], []);
    expectSameList(buttons, [...buttons]);
    expectSameList(document.querySelectorAll("button"), buttons);
  });

  test("another order, another node of the same look or another length fail", () => {
    render(<BigWindow />);
    const [first, second, close] = screen.getAllByRole("button");
    expect(failureOf(() => expectSameList([first, close], [close, first])))
      .toBe(`expectSameList: not the same elements
  expected 2:
    button "Close the window" <button>
    button "Save" <button>
  received 2:
    button "Save" <button>
    button "Close the window" <button>`);
    expect(failureOf(() => expectSameList([first], [second]))).toContain(
      "(two different elements that look alike)",
    );
    expect(failureOf(() => expectSameList([first], []))).toContain(
      "expected 0:\n  received 1:",
    );
  });

  test("a long list names ten and counts the rest", () => {
    render(<BigWindow />);
    const sections = screen.getAllByRole("region");
    const message = failureOf(() => expectSameList(sections, []));
    expect(message).toContain("received 2000:");
    expect(message).toContain("… and 1990 more");
    expect(message.split("\n").length).toBe(14);
    expect(message.length < 2048).toBe(true);
  });
});

describe("describeNode", () => {
  test("role, name and tag as the queries know them", () => {
    render(<BigWindow />);
    expect(describeNode(screen.getByRole("textbox"))).toBe(
      'textbox "Name" <input>',
    );
    expect(describeNode(screen.getByRole("link"))).toBe('link "Here" <a>');
    expect(describeNode(screen.getByRole("main"))).toBe(
      "main without a name <main>",
    );
    expect(describeNode(screen.getAllByRole("region")[1])).toBe(
      'region "Section 1" <section>',
    );
    const note = document.createElement("div");
    note.innerHTML = "<b>Saved</b><i>just now</i>";
    expect(describeNode(note)).toBe(
      'no role, text "Saved just now" <div>, not in the document',
    );
    const item = document.createElement("div");
    item.setAttribute("role", "menuitem");
    item.id = "first";
    expect(describeNode(item)).toBe(
      "menuitem without a name <div#first>, not in the document",
    );
    expect(describeNode(document.createTextNode(" a  b "))).toBe(
      'text "a b", not in the document',
    );
    expect(describeNode(document)).toBe("the document");
  });
});
