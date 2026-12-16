// DanyWhere: moving a prompt by typing its place. The number an active row
// shows is a field: Enter moves the prompt there and the others make room,
// Escape and leaving the field change nothing, a place past the last one
// means the last one, and 0, nothing or text change nothing. The focus stays
// on the moved prompt's number, its row is in view, and a screen reader
// hears the new place.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import React, { useState } from "react";
import type { LLMPrompt, PromptOrderEntry } from "@/bindings";
import { PromptLibraryList } from "./PromptLibraryList";
import { renderPage, settle } from "@/test/render";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn } from "@/test/visible";
import { expectSame } from "@/test/same";

const PROMPTS: LLMPrompt[] = [
  { id: "prompt_1795300000001", name: "Grammar", prompt: "Fix grammar." },
  { id: "prompt_1795300000002", name: "Tone", prompt: "Make it polite." },
  { id: "prompt_1795300000003", name: "Off", prompt: "Not used." },
  { id: "prompt_1795300000004", name: "Short", prompt: "Shorten it." },
  { id: "prompt_1795300000005", name: "English", prompt: "Translate." },
];
const ORDER: PromptOrderEntry[] = [
  { id: "prompt_1795300000001", active: true },
  { id: "prompt_1795300000002", active: true },
  { id: "prompt_1795300000003", active: false },
  { id: "prompt_1795300000004", active: true },
  { id: "prompt_1795300000005", active: true },
];

/** The list as a page holds it: what it reports is what it shows next. */
const render = async (order = ORDER) => {
  const saved: PromptOrderEntry[][] = [];
  const Holder: React.FC = () => {
    const [current, setCurrent] = useState(order);
    return (
      <PromptLibraryList
        prompts={PROMPTS}
        order={current}
        onOrderChange={(next) => {
          saved.push(next);
          setCurrent(next);
        }}
        onSave={async () => true}
        onCreate={async () => true}
        onDelete={async () => {}}
      />
    );
  };
  await renderPage(<Holder />);
  return saved;
};

const nameOf = (id: string) =>
  PROMPTS.find((prompt) => prompt.id === id)?.name ?? id;

/** The rows' names from top to bottom, as the list shows them. */
const shownNames = () =>
  [...document.querySelectorAll("li")].map(
    (row) => row.querySelector("span.truncate")?.textContent ?? "",
  );

/** `name`'s place field, in English or as `label` names it. */
const field = (name: string, label = `Place of “${name}”`) =>
  screen.getByRole("textbox", { name: label });

/** Types `text` into `name`'s place field and presses `key` there. */
const typeIn = async (
  name: string,
  text: string,
  key?: string,
  label?: string,
) => {
  const input = field(name, label);
  await act(async () => {
    input.focus();
    fireEvent.focus(input);
    fireEvent.change(input, { target: { value: text } });
    if (key) fireEvent.keyDown(input, { key, code: key });
  });
  await settle();
};

/** Calls `record` for each element scrolled into view while `run` runs.
 * It replaces `scrollIntoView` on every prototype from `HTMLElement` up to
 * `Element` and then puts back exactly what each held. Another test file
 * that sets the method on `HTMLElement.prototype` only would otherwise
 * hide a spy that sits on `Element.prototype`. */
const recordingScrolls = async (
  record: (element: Element) => void,
  run: () => Promise<void>,
): Promise<void> => {
  const prototypes = [HTMLElement.prototype, Element.prototype];
  const kept = prototypes.map((prototype) =>
    Object.getOwnPropertyDescriptor(prototype, "scrollIntoView"),
  );
  for (const prototype of prototypes) {
    prototype.scrollIntoView = function (this: Element) {
      record(this);
    };
  }
  try {
    await run();
  } finally {
    prototypes.forEach((prototype, i) => {
      const descriptor = kept[i];
      if (descriptor)
        Object.defineProperty(prototype, "scrollIntoView", descriptor);
      else delete (prototype as Partial<Element>).scrollIntoView;
    });
  }
};

const announced = () =>
  document.querySelector('[role="status"]')?.textContent ?? "";

describe("typing a prompt's place", () => {
  test("each active row's number is a field, an inactive row has none", async () => {
    await render();
    expect((field("Grammar") as HTMLInputElement).value).toBe("1");
    expect((field("Tone") as HTMLInputElement).value).toBe("2");
    expect((field("Short") as HTMLInputElement).value).toBe("3");
    expect((field("English") as HTMLInputElement).value).toBe("4");
    expectSame(screen.queryByRole("textbox", { name: "Place of “Off”" }), null);
    expect(rawTextIn()).toEqual([]);
  });

  test("Enter moves a prompt up and the others make room", async () => {
    const saved = await render();
    await typeIn("English", "1", "Enter");
    expect(saved).toHaveLength(1);
    expect(saved[0].map((entry) => nameOf(entry.id))).toEqual([
      "English",
      "Grammar",
      "Tone",
      "Off",
      "Short",
    ]);
    expect(shownNames()).toEqual(saved[0].map((entry) => nameOf(entry.id)));
    expect((field("English") as HTMLInputElement).value).toBe("1");
    expect((field("Grammar") as HTMLInputElement).value).toBe("2");
    // Nothing but the order changed.
    expect(saved[0].filter((entry) => entry.active)).toHaveLength(4);
    expect(saved[0].find((entry) => nameOf(entry.id) === "Off")?.active).toBe(
      false,
    );
  });

  test("Enter moves a prompt down", async () => {
    const saved = await render();
    await typeIn("Grammar", "3", "Enter");
    expect(saved).toHaveLength(1);
    expect(shownNames()).toEqual([
      "Tone",
      "Off",
      "Short",
      "Grammar",
      "English",
    ]);
    expect(saved[0].map((entry) => nameOf(entry.id))).toEqual(shownNames());
    expect((field("Grammar") as HTMLInputElement).value).toBe("3");
    expect((field("Short") as HTMLInputElement).value).toBe("2");
  });

  test("a place past the last one means the last one", async () => {
    const saved = await render();
    await typeIn("Tone", "99", "Enter");
    expect(saved).toHaveLength(1);
    expect(shownNames()).toEqual([
      "Grammar",
      "Off",
      "Short",
      "English",
      "Tone",
    ]);
    expect((field("Tone") as HTMLInputElement).value).toBe("4");
  });

  test("Escape leaves everything as it was", async () => {
    const saved = await render();
    await typeIn("English", "1", "Escape");
    expect(saved).toEqual([]);
    expect((field("English") as HTMLInputElement).value).toBe("4");
    expect(shownNames()).toEqual([
      "Grammar",
      "Tone",
      "Off",
      "Short",
      "English",
    ]);
  });

  test("leaving the field without Enter changes nothing", async () => {
    const saved = await render();
    await typeIn("English", "1");
    await act(async () => {
      fireEvent.blur(field("English"));
    });
    await settle();
    expect(saved).toEqual([]);
    expect((field("English") as HTMLInputElement).value).toBe("4");
    expect(shownNames()).toEqual([
      "Grammar",
      "Tone",
      "Off",
      "Short",
      "English",
    ]);
  });

  test("0, nothing or text change nothing", async () => {
    const saved = await render();
    for (const text of ["0", "", "two", "-1", "1.5"]) {
      await typeIn("English", text, "Enter");
      expect((field("English") as HTMLInputElement).value).toBe("4");
    }
    // Its own place is no move either.
    await typeIn("English", "4", "Enter");
    expect(saved).toEqual([]);
    expect(shownNames()).toEqual([
      "Grammar",
      "Tone",
      "Off",
      "Short",
      "English",
    ]);
  });

  test("after the move the focus stays on the moved prompt's number, its row in view", async () => {
    const scrolled: Element[] = [];
    await render();
    await recordingScrolls(
      (element) => scrolled.push(element),
      () => typeIn("English", "2", "Enter"),
    );
    const moved = field("English");
    expect(document.activeElement === moved).toBe(true);
    expect(scrolled.some((element) => element.contains(moved))).toBe(true);
    expect(announced()).toBe("“English” is now in place 2.");
  });

  test("dragging's ↑ and ↓ on the handle still move a prompt", async () => {
    const saved = await render();
    const handle = screen.getByRole("button", { name: /^Move “Short”/ });
    await act(async () => {
      fireEvent.keyDown(handle, { key: "ArrowUp" });
    });
    await settle();
    expect(saved).toHaveLength(1);
    expect(shownNames()).toEqual([
      "Grammar",
      "Tone",
      "Short",
      "Off",
      "English",
    ]);
  });

  test("German", async () => {
    await switchTestLanguage("de");
    await render();
    await typeIn("English", "1", "Enter", "Platz von „English“");
    expect(announced()).toBe("„English“ steht jetzt an Platz 1.");
    expect(rawTextIn()).toEqual([]);
  });
});
