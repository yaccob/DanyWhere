// DanyWhere: the search field in the settings' sidebar and its hits: the keys
// in it, what a hit does and what stands there without one.
import { afterEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import SettingsWindow from "@/SettingsWindow";
import { callsOf } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { asWindow, playBackend, type Backend } from "@/test/windows";

let backend: Backend;
afterEach(() => backend.stop());

const start = async (profiles: { id: string; name: string }[] = []) => {
  asWindow("settings");
  setOsType("linux");
  backend = await playBackend();
  await renderPage(<SettingsWindow />, {
    settings: settingsWith({ profiles }),
  });
  await settle();
};

const field = () =>
  screen.getByRole("combobox", { name: "Search" }) as HTMLInputElement;
const type = async (value: string) => {
  await act(async () => {
    field().focus();
    fireEvent.change(field(), { target: { value } });
  });
  await settle();
};
const key = async (name: string, on: Element = field()) => {
  let left = true;
  await act(async () => {
    left = fireEvent.keyDown(on, { key: name, code: name });
  });
  await settle();
  return left;
};
const options = () => screen.queryAllByRole("option");
const chosen = () =>
  options()
    .filter((one) => one.getAttribute("aria-selected") === "true")
    .map((one) => one.textContent);
const current = () =>
  document.querySelector('nav [aria-current="page"]')?.textContent;
const treeHidden = () =>
  document.querySelector("nav")?.parentElement?.classList.contains("hidden");

describe("the search in the settings", () => {
  test("typing puts the hits in the tree's place, the page stays", async () => {
    await start();
    expect(treeHidden()).toBe(false);
    await type("theme");
    expect(treeHidden()).toBe(true);
    expect(options().map((one) => one.textContent)).toEqual([
      "Sound Theme Workflow › Recording",
      "Application Theme General",
    ]);
    expect(screen.getByText("Results: 2")).toBeTruthy();
    expect(current()).toBe("General");
    expect(callsOf("setProfileValue")).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("the arrows go through the hits, Enter opens one, and the list stays", async () => {
    await start();
    await type("theme");
    expect(chosen()).toEqual(["Sound Theme Workflow › Recording"]);
    await key("ArrowUp");
    expect(chosen()).toEqual(["Sound Theme Workflow › Recording"]);
    await key("ArrowDown");
    await key("ArrowDown");
    expect(chosen()).toEqual(["Application Theme General"]);
    expect(field().getAttribute("aria-activedescendant")).toBe(options()[1].id);
    await key("Enter");
    expect(
      screen.getByRole("heading", { name: "Application Theme" }),
    ).toBeTruthy();
    expect(options().length).toBe(2);
    expect(field().value).toBe("theme");
  });

  test("a click opens a hit of another page", async () => {
    await start();
    await type("storage");
    await press(screen.getByRole("option", { name: "Storage" }));
    expect(current()).toBe("Storage");
  });

  test("Escape empties the field, a second one gives the focus back", async () => {
    await start();
    const row = within(screen.getByRole("navigation")).getByRole("button", {
      name: "About",
    });
    await act(async () => row.focus());
    await type("theme");
    await key("Escape");
    expect(field().value).toBe("");
    expect(treeHidden()).toBe(false);
    expectSame(document.activeElement, field());
    await key("Escape");
    expectSame(document.activeElement, row);
    expect(current()).toBe("General");
  });

  test("Enter that ends an input method's word opens nothing", async () => {
    await start();
    await type("storage");
    await act(async () => {
      fireEvent.keyDown(field(), { key: "Enter", isComposing: true });
    });
    await settle();
    expect(current()).toBe("General");
  });

  test("without a hit it says so and takes the word to the manual", async () => {
    await start();
    await type(" printer ");
    expect(options().length).toBe(0);
    expect(screen.getByText("No setting with “printer”.")).toBeTruthy();
    expect(await key("Enter")).toBe(true);
    await press(screen.getByRole("button", { name: "Search in the Manual" }));
    expect(callsOf("showPlace")).toEqual([
      [
        {
          kind: "named",
          value: {
            page: "manual",
            opens: { kind: "manual_search", value: "printer" },
          },
        },
      ],
    ]);
  });

  test("in a profile the hits are the profile's", async () => {
    await start([{ id: "work", name: "Work" }]);
    await press(
      within(screen.getByRole("navigation")).getByRole("button", {
        name: "Work",
      }),
    );
    await type("preferred languages");
    expect(
      screen.getByRole("group", { name: "Profile Settings › Work" }),
    ).toBeTruthy();
    await key("Enter");
    expect(current()).toBe("General");
    expect(
      within(
        document.querySelector("[data-scrolls-page]") as HTMLElement,
      ).getByText("Work"),
    ).toBeTruthy();
  });

  test("the hits read in the interface's language", async () => {
    await start();
    await act(() => switchTestLanguage("de"));
    await act(async () => {
      const input = screen.getByRole("combobox", { name: "Suchen" });
      fireEvent.change(input, { target: { value: "drucker" } });
    });
    expect(screen.getByText("Keine Einstellung mit „drucker“.")).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });

  test("in the sidebar over the page Escape empties the search first", async () => {
    await start();
    await press(document.querySelector("[data-opens-sidebar]") as Element);
    const opens = () =>
      document
        .querySelector("[data-opens-sidebar]")
        ?.getAttribute("aria-expanded");
    await type("theme");
    await key("Escape");
    expect([field().value, opens()]).toEqual(["", "true"]);
    await key("Escape");
    expect(opens()).toBe("false");
  });

  test("choosing a hit closes the sidebar over the page", async () => {
    await start();
    await press(document.querySelector("[data-opens-sidebar]") as Element);
    await type("preferred languages");
    await key("Enter");
    expect(
      document
        .querySelector("[data-opens-sidebar]")
        ?.getAttribute("aria-expanded"),
    ).toBe("false");
  });
});
