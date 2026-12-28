// DanyWhere: a prompt begun and not saved: the five ways away from its
// editor that once lost it, the sign the list gives it, and what doesn't
// count as begun. Discarding and "Undo" are in `PromptUndo.test.tsx`,
// random runs in `PromptDraftSequences.test.tsx`.
import { afterEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import SettingsWindow from "@/SettingsWindow";
import type { NavLocation } from "@/lib/navigation";
import { openLocation } from "@/stores/navigationRequestStore";
import { callsOf } from "@/test/bindings-mock";
import { promptBackend, withoutHurry } from "@/test/promptBackend";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";
import { asWindow } from "@/test/windows";

const defaults: NavLocation = { kind: "defaults", page: "postprocessing" };
const show = async (location: NavLocation) => {
  await act(async () => openLocation(location));
  await settle();
};

let stop = () => {};
afterEach(() => stop());

const start = async () => {
  stop();
  stop = withoutHurry();
  const backend = promptBackend(
    [
      { id: "prompt_1", name: "Tidy", prompt: "Tidy it up." },
      { id: "prompt_2", name: "Mail", prompt: "Make an email of it." },
    ],
    [],
  );
  asWindow("settings");
  await renderPage(<SettingsWindow />, { settings: backend.settings() });
  backend.answer();
  await show(defaults);
  return backend;
};

const button = (name: string) => screen.getByRole("button", { name });
const pencil = (name: string) => button(`Edit “${name}”`);
const isOpen = (name: string) =>
  pencil(name).getAttribute("aria-expanded") === "true";
const create = () => button("Create New Prompt");
const nameField = () =>
  screen.queryByPlaceholderText("Enter prompt name") as HTMLInputElement | null;
const textField = () => document.querySelector("textarea");
const type = (field: HTMLElement | null, value: string) =>
  act(async () => {
    fireEvent.change(field!, { target: { value } });
  });
const told = () => callsOf("noteUnsavedInput").slice(-1)[0]?.[0];
/** What a screen reader says of the button besides its name. */
const described = (of: HTMLElement) => {
  const id = of.getAttribute("aria-describedby");
  return id ? (document.getElementById(id)?.textContent ?? null) : null;
};

describe("what is begun and not saved stays", () => {
  test("when another page shows, and its editor is open again after it", async () => {
    await start();
    await press(pencil("Mail"));
    await type(nameField(), "Letter");
    await type(textField(), "Make a letter");
    await show({ kind: "about" });
    await show(defaults);
    expect(isOpen("Mail")).toBe(true);
    expect(nameField()?.value).toBe("Letter");
    expect(textField()?.value).toBe("Make a letter");
  });

  test("when another prompt's pencil is pressed", async () => {
    await start();
    await press(pencil("Mail"));
    await type(textField(), "Make a letter");
    await press(pencil("Tidy"));
    expect(textField()?.value).toBe("Tidy it up.");
    await press(pencil("Mail"));
    expect(textField()?.value).toBe("Make a letter");
  });

  test("when its own pencil is pressed", async () => {
    await start();
    await press(pencil("Mail"));
    await type(textField(), "Make a letter");
    await press(pencil("Mail"));
    if (!isOpen("Mail")) await press(pencil("Mail"));
    expect(textField()?.value).toBe("Make a letter");
  });

  test("when a new prompt is begun, and that one stays too", async () => {
    await start();
    await press(pencil("Mail"));
    await type(textField(), "Make a letter");
    await press(create());
    expect(textField()?.value).toBe("");
    await type(textField(), "Rhyme it.");
    await press(pencil("Mail"));
    expect(textField()?.value).toBe("Make a letter");
    await press(create());
    expect(textField()?.value).toBe("Rhyme it.");
  });

  test("known to a restart also from another page and in a closed editor", async () => {
    await start();
    await press(pencil("Mail"));
    await type(textField(), "Make a letter");
    await press(pencil("Mail"));
    expect(told()).toBe(true);
    await show({ kind: "about" });
    expect(told()).toBe(true);
  });
});

describe("the list says that something isn't saved", () => {
  test("in the row of the prompt it is of, and of no other", async () => {
    await start();
    expect(visibleText()).not.toContain("Not saved");
    await press(pencil("Mail"));
    expect(described(pencil("Mail"))).toBe(null);
    await type(textField(), "Make a letter");
    await press(pencil("Tidy"));
    expect(described(pencil("Mail"))).toBe("Not saved");
    expect(described(pencil("Tidy"))).toBe(null);
    expect(described(create())).toBe(null);
    expect(visibleText()).toContain("Not saved");
    expect(rawTextIn()).toEqual([]);
  });

  test("until it is saved", async () => {
    await start();
    await press(pencil("Mail"));
    await type(textField(), "Make a letter");
    await press(button("Update Prompt"));
    expectSame(textField(), null);
    expect(visibleText()).not.toContain("Not saved");
  });

  test("until it is discarded", async () => {
    await start();
    await press(pencil("Mail"));
    await type(textField(), "Make a letter");
    await press(button("Cancel"));
    expect(described(pencil("Mail"))).toBe(null);
  });

  test("beside “Create New Prompt” for a new one", async () => {
    await start();
    await press(create());
    await type(textField(), "Rhyme it.");
    await press(pencil("Mail"));
    expect(described(create())).toBe("Not saved");
    expect(described(pencil("Mail"))).toBe(null);
    await press(create());
    await press(button("Cancel"));
    expect(described(create())).toBe(null);
  });

  test("in German", async () => {
    await start();
    await press(pencil("Mail"));
    await type(textField(), "Brief");
    await switchTestLanguage("de");
    expect(visibleText()).toContain("Nicht gespeichert");
    expect(rawTextIn()).toEqual([]);
  });
});

describe("nothing is begun", () => {
  test("where only blanks at the ends differ, which saving leaves out", async () => {
    await start();
    await press(pencil("Mail"));
    await type(textField(), "Make an email of it. ");
    // It can be typed on.
    expect(textField()?.value).toBe("Make an email of it. ");
    expect(described(pencil("Mail"))).toBe(null);
    expect(told()).toBe(false);
    await press(pencil("Tidy"));
    await press(create());
    await type(textField(), " ");
    await press(pencil("Tidy"));
    expect(described(create())).toBe(null);
    expect(told()).toBe(false);
  });

  test("once “Undo” of an update stored just what was written", async () => {
    await start();
    await press(pencil("Mail"));
    await type(textField(), "Make a letter");
    await press(button("Update Prompt"));
    await press(pencil("Mail"));
    await type(textField(), "Make an email of it.");
    await press(pencil("Tidy"));
    expect(told()).toBe(true);
    await press(button("Undo"));
    expect(described(pencil("Mail"))).toBe(null);
    expect(told()).toBe(false);
  });

  test("but it is again once another text is stored", async () => {
    await start();
    await press(pencil("Mail"));
    await type(textField(), "Make a letter");
    await press(button("Update Prompt"));
    await press(pencil("Mail"));
    // Only a blank more than what is stored now, not than what was before.
    await type(textField(), "Make a letter ");
    await press(pencil("Tidy"));
    expect(told()).toBe(false);
    await press(button("Undo"));
    expect(described(pencil("Mail"))).toBe("Not saved");
    expect(told()).toBe(true);
  });
});
