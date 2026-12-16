// DanyWhere: History's ✨ for an entry with a spoken instruction (sidecar
// qa/2026-11-26_1720_nachbearbeitung-gesprochene-anweisung.md, F6): a click
// on the wand post-processes with the instruction, as the dictation did;
// its menu offers the same without it.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, render, screen } from "@testing-library/react";
import React from "react";
import { PostProcessButton } from "./PostProcessButton";
import type { PromptMenuItem } from "./promptMenu";
import { switchTestLanguage } from "@/test/i18n";
import { press } from "@/test/render";
import { isVisible, rawTextIn } from "@/test/visible";
import { expectSame } from "@/test/same";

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
    expectSame(screen.queryByRole("menu"), null);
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
    expectSame(withoutItem(), null);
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
    expectSame(screen.queryByRole("menu"), null);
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
    expectSame(screen.queryByRole("menu"), null);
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
    expectSame(withItem(), null);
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
    expectSame(withoutItem(), null);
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
    expectSame(withItem(), null);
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

// DanyWhere: with the profile the entry's application has today
// (`appProfile.ts`, `entry_app_profile.rs`), above the prompts.
describe("✨ with the profile of the entry's application", () => {
  const MAIL_ITEM = "With the profile “Mail” (for Outlook)";
  const appProfile = (
    ran: Ran,
    rest: Partial<
      NonNullable<React.ComponentProps<typeof PostProcessButton>["appProfile"]>
    > = {},
  ) => ({
    profile: "Mail",
    app: "Outlook",
    blocked: null,
    onRun: () => ran.push("app profile"),
    ...rest,
  });
  const item = (name = MAIL_ITEM) => screen.queryByRole("menuitem", { name });
  /** The item whose name begins with `MAIL_ITEM`, a reason after it. */
  const itemWithReason = () =>
    screen.queryByRole("menuitem", {
      name: (name) => name.startsWith(MAIL_ITEM),
    });

  test("it runs from the menu, above the prompts", async () => {
    const ran: Ran = [];
    render(
      button(ran, {
        appProfile: appProfile(ran),
        onRunWithInstruction: () => ran.push("field"),
      }),
    );
    await openMenu();
    const menu = screen.getByRole("menu");
    const names = [...menu.querySelectorAll("[role^=menuitem]")].map(
      (element) => element.textContent,
    );
    // "active": the checked prompt's word for a screen reader.
    expect(names).toEqual([
      "With an Instruction …",
      MAIL_ITEM,
      "Dictationactive",
    ]);
    const found = item()!;
    expect(isVisible(found)).toBe(true);
    expect(found.getAttribute("aria-disabled")).toBeNull();
    expect(found.getAttribute("title")).toBe(
      `${MAIL_ITEM}\nPost-processes this version as a dictation into Outlook would be post-processed today. The result is added as a new version.`,
    );
    expect(rawTextIn()).toEqual([]);
    await press(found);
    expect(ran).toEqual(["app profile"]);
    expectSame(screen.queryByRole("menu"), null);
  });

  test("no item without one", async () => {
    const ran: Ran = [];
    render(button(ran));
    await openMenu();
    expectSame(
      screen.queryByRole("menuitem", {
        name: (name) => name.includes("profile"),
      }),
      null,
    );
  });

  test("it is there while the profile in use can't post-process", async () => {
    const ran: Ran = [];
    render(
      button(ran, {
        availability: "off",
        prompts: [],
        menuUsable: false,
        appProfile: appProfile(ran),
      }),
    );
    await openMenu();
    await press(item()!);
    expect(ran).toEqual(["app profile"]);
  });

  test("not while the text is edited", async () => {
    const ran: Ran = [];
    render(button(ran, { disabled: true, appProfile: appProfile(ran) }));
    await openMenu();
    expectSame(screen.queryByRole("menu"), null);
  });

  test("greyed out with the reason where that profile can't run", async () => {
    const reasons = {
      off: "This profile never post-processes.",
      no_provider: "This profile has no provider for post-processing.",
      no_model: "This profile has no model for post-processing.",
      no_prompt: "This profile has no active prompt.",
    } as const;
    for (const [blocked, reason] of Object.entries(reasons)) {
      const ran: Ran = [];
      const { unmount } = render(
        button(ran, {
          appProfile: appProfile(ran, {
            blocked: blocked as keyof typeof reasons,
          }),
        }),
      );
      await openMenu();
      const found = itemWithReason()!;
      expect(found.getAttribute("aria-disabled")).toBe("true");
      expect(found.textContent).toBe(`${MAIL_ITEM}${reason}`);
      expect(found.getAttribute("title")).toBe(`${MAIL_ITEM}\n${reason}`);
      await press(found);
      expect(ran).toEqual([]);
      // The menu stays open; the reason is to be read.
      expect(screen.queryByRole("menu")).not.toBeNull();
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("long names are cut in the menu and whole in its tooltip", async () => {
    const ran: Ran = [];
    const profile = "Geschäftliche Korrespondenz mit Kunden und Lieferanten";
    const app = "Microsoft Outlook (Microsoft 365 Apps for enterprise)";
    render(button(ran, { appProfile: appProfile(ran, { profile, app }) }));
    await openMenu();
    const found = screen.getAllByRole("menuitem")[0];
    expect(found.textContent).toBe(
      "With the profile “Geschäftliche Korrespondenz mit…” (for Microsoft Outlook (Microsoft 36…)",
    );
    expect(found.getAttribute("title")?.split("\n")[0]).toBe(
      `With the profile “${profile}” (for ${app})`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("by keyboard: it takes the focus first, and Enter runs it", async () => {
    const ran: Ran = [];
    render(button(ran, { appProfile: appProfile(ran) }));
    const toggle = screen.getByRole("button", {
      name: "Post-process with an instruction or one prompt",
    });
    toggle.focus();
    await act(async () => {
      fireEvent.keyDown(toggle, { key: "ArrowDown" });
    });
    expectSame(document.activeElement, item());
    const menu = screen.getByRole("menu");
    await act(async () => {
      fireEvent.keyDown(menu, { key: "ArrowDown" });
    });
    expect(document.activeElement?.textContent).toBe("Dictationactive");
    await act(async () => {
      fireEvent.keyDown(menu, { key: "ArrowUp" });
    });
    expectSame(document.activeElement, item());
    // A button's Enter is its click.
    await press(document.activeElement!);
    expect(ran).toEqual(["app profile"]);
  });

  test("a greyed out item still takes the focus, to be read", async () => {
    const ran: Ran = [];
    render(
      button(ran, {
        appProfile: appProfile(ran, { blocked: "no_model" }),
      }),
    );
    await openMenu();
    expectSame(document.activeElement, itemWithReason());
  });

  test("in Hebrew, the names keep their own direction", async () => {
    await switchTestLanguage("he");
    const ran: Ran = [];
    render(button(ran, { appProfile: appProfile(ran) }));
    await press(screen.getAllByRole("button")[1]);
    const found = screen.getAllByRole("menuitem")[0];
    expect(found.textContent).toContain("⁨Mail⁩");
    expect(found.textContent).toContain("⁨Outlook⁩");
    expect(rawTextIn()).toEqual([]);
    await press(found);
    expect(ran).toEqual(["app profile"]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    const ran: Ran = [];
    render(button(ran, { appProfile: appProfile(ran) }));
    await press(
      screen.getByRole("button", {
        name: "Mit Anweisung oder einem Prompt nachbearbeiten",
      }),
    );
    expect(
      screen.queryByRole("menuitem", {
        name: "Mit dem Profil „Mail“ (für Outlook)",
      }),
    ).not.toBeNull();
  });
});
