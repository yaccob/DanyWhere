// DanyWhere: History's ✨ for an entry with a spoken instruction (sidecar
// qa/2026-11-26_1720_nachbearbeitung-gesprochene-anweisung.md, F6): a click
// on the wand post-processes with the instruction, as the dictation did;
// its menu offers the same without it.
import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import React from "react";
import { PostProcessButton } from "./PostProcessButton";
import type { PromptMenuItem } from "./promptMenu";
import { switchTestLanguage } from "@/test/i18n";
import { press } from "@/test/render";
import { isVisible, rawTextIn } from "@/test/visible";

const PROMPTS: PromptMenuItem[] = [
  {
    id: "prompt_1795300000001",
    label: "Dictation",
    tooltip: "Dictation",
    active: true,
  },
];

/** What the button's clicks ran, in order. */
type Ran = string[];

const button = (
  ran: Ran,
  props: Partial<React.ComponentProps<typeof PostProcessButton>> = {},
) => (
  <PostProcessButton
    availability="ready"
    onRun={() => ran.push("with")}
    prompts={PROMPTS}
    onRunPrompt={(id) => ran.push(id)}
    menuUsable
    {...props}
  />
);

const withoutInstruction = (ran: Ran) => () => ran.push("without");

const openMenu = () =>
  press(
    screen.getByRole("button", {
      name: "Post-process with an instruction or one prompt",
    }),
  );

const withoutItem = () =>
  screen.queryByRole("menuitem", { name: "Without the spoken instruction" });

describe("✨ for an entry with a spoken instruction", () => {
  test("its menu offers to post-process without the instruction", async () => {
    const ran: Ran = [];
    render(button(ran, { onRunWithoutInstruction: withoutInstruction(ran) }));
    await openMenu();
    const item = withoutItem();
    expect(item).not.toBeNull();
    expect(isVisible(item!)).toBe(true);
    expect(rawTextIn()).toEqual([]);
    await press(item!);
    expect(ran).toEqual(["without"]);
    expect(screen.queryByRole("menu")).toBeNull();
  });

  test("a click on the wand still runs with the instruction", async () => {
    const ran: Ran = [];
    const { container } = render(
      button(ran, { onRunWithoutInstruction: withoutInstruction(ran) }),
    );
    await press(container.querySelector("button")!);
    expect(ran).toEqual(["with"]);
  });

  test("an entry without one gets no such item", async () => {
    const ran: Ran = [];
    render(button(ran));
    await openMenu();
    expect(withoutItem()).toBeNull();
    expect(screen.getAllByRole("menuitemcheckbox")).toHaveLength(1);
  });

  test("the item is there also without a prompt to choose", async () => {
    const ran: Ran = [];
    render(
      button(ran, {
        prompts: [],
        onRunWithoutInstruction: withoutInstruction(ran),
      }),
    );
    await openMenu();
    expect(withoutItem()).not.toBeNull();
  });

  test("not while post-processing can't run", async () => {
    const ran: Ran = [];
    render(
      button(ran, {
        availability: "off",
        menuUsable: false,
        onRunWithoutInstruction: withoutInstruction(ran),
      }),
    );
    await openMenu();
    expect(screen.queryByRole("menu")).toBeNull();
    expect(ran).toEqual([]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    const ran: Ran = [];
    render(button(ran, { onRunWithoutInstruction: withoutInstruction(ran) }));
    await press(
      screen.getByRole("button", {
        name: "Mit Anweisung oder einem Prompt nachbearbeiten",
      }),
    );
    expect(
      screen.queryByRole("menuitem", {
        name: "Ohne die gesprochene Anweisung",
      }),
    ).not.toBeNull();
  });
});

// DanyWhere (user, 2026-11-29): an instruction of one's own, from the menu.
describe("✨ with an instruction of one's own", () => {
  const withItem = () =>
    screen.queryByRole("menuitem", { name: "With an Instruction …" });

  test("its menu opens the instruction field, first", async () => {
    const ran: Ran = [];
    render(button(ran, { onRunWithInstruction: () => ran.push("field") }));
    await openMenu();
    const items = screen.getAllByRole("menuitem");
    expect(items[0]?.textContent).toBe("With an Instruction …");
    await press(withItem()!);
    expect(ran).toEqual(["field"]);
    expect(screen.queryByRole("menu")).toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("it is there also without prompts to choose", async () => {
    const ran: Ran = [];
    render(
      button(ran, {
        prompts: [],
        menuUsable: false,
        onRunWithInstruction: () => ran.push("field"),
      }),
    );
    await openMenu();
    expect(withItem()).not.toBeNull();
  });

  test("not while post-processing can't run", async () => {
    const ran: Ran = [];
    render(
      button(ran, {
        availability: "off",
        prompts: [],
        menuUsable: false,
        onRunWithInstruction: () => ran.push("field"),
      }),
    );
    await openMenu();
    expect(withItem()).toBeNull();
  });
});

// DanyWhere (ROADMAP section 3, item 6): with no prompt active, an
// instruction of one's own still runs (actions.rs runs it alone): the wand
// needs only post-processing on and a provider with a model, as a prompt
// chosen by name (`menuUsable`).
describe("✨ with no prompt active", () => {
  const INSTRUCTION_ONLY = "Post-process with an instruction of your own";
  const inactive = PROMPTS.map((prompt) => ({ ...prompt, active: false }));
  const withItem = () =>
    screen.queryByRole("menuitem", { name: "With an Instruction …" });

  test("its menu still offers an instruction of one's own", async () => {
    const ran: Ran = [];
    render(
      button(ran, {
        availability: "not_set_up",
        prompts: inactive,
        onRunWithInstruction: () => ran.push("field"),
        onRunWithoutInstruction: withoutInstruction(ran),
      }),
    );
    await openMenu();
    expect(withItem()).not.toBeNull();
    // Without the spoken instruction nothing would be left to run.
    expect(withoutItem()).toBeNull();
    await press(withItem()!);
    expect(ran).toEqual(["field"]);
  });

  test("a click on the wand opens the field for one", async () => {
    const ran: Ran = [];
    render(
      button(ran, {
        availability: "not_set_up",
        prompts: inactive,
        onRunWithInstruction: () => ran.push("field"),
      }),
    );
    const wand = screen.getByRole("button", { name: INSTRUCTION_ONLY });
    expect(wand.getAttribute("aria-disabled")).toBeNull();
    expect(wand.getAttribute("title")).toBe(
      `${INSTRUCTION_ONLY}\nNo prompt is active, so the instruction runs alone. Its result is added as a new version.`,
    );
    await press(wand);
    expect(ran).toEqual(["field"]);
    expect(rawTextIn()).toEqual([]);
  });

  test("not without a provider with a model", async () => {
    const ran: Ran = [];
    render(
      button(ran, {
        availability: "not_set_up",
        prompts: inactive,
        menuUsable: false,
        onRunWithInstruction: () => ran.push("field"),
      }),
    );
    const wand = screen.getByRole("button", {
      name: "Choose a provider, a model and a prompt under Post Process first",
    });
    expect(wand.getAttribute("aria-disabled")).toBe("true");
    await press(wand);
    await openMenu();
    expect(withItem()).toBeNull();
    expect(ran).toEqual([]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    const ran: Ran = [];
    render(
      button(ran, {
        availability: "not_set_up",
        prompts: inactive,
        onRunWithInstruction: () => ran.push("field"),
      }),
    );
    await press(
      screen.getByRole("button", {
        name: "Mit eigener Anweisung nachbearbeiten",
      }),
    );
    expect(ran).toEqual(["field"]);
  });
});
