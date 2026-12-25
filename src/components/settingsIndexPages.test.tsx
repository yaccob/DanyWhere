// DanyWhere: the search in the settings and the pages it leads to: every row
// a page shows is in the index (`lib/settingsIndex.ts`), and every setting
// chosen in the search is found on its page, lit and with the focus.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import i18n from "i18next";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import SettingsWindow from "@/SettingsWindow";
import { HIGHLIGHT_MS } from "@/lib/settingJump";
import {
  APPLICATION_PAGES,
  DEFAULTS_PAGES,
  locationOfKey,
  type NavLocation,
} from "@/lib/navigation";
import { SETTINGS_INDEX, entryOfValue, rowsOf } from "@/lib/settingsIndex";
import { useModelStore } from "@/stores/modelStore";
import { useNavigationRequest } from "@/stores/navigationRequestStore";
import { useSettingHunt } from "@/stores/settingHuntStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { setLaptop } from "@/test/laptop";
import { renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { setOsType, type TestOsType } from "@/test/tauri-mock";
import { asWindow, playBackend, type Backend } from "@/test/windows";
import { useSettingJump } from "./settings/profiles/scope/settingJumpStore";
import states from "./settings/workflow/testdata/states.json";

let backend: Backend;
beforeEach(() => {
  const [{ view, editing }] = states as unknown as {
    view: WorkflowView;
    editing: WorkflowEditing;
  }[];
  mockCommand("getAvailableAccelerators", async () => ({ transcribe: [] }));
  useModelStore.setState({ loading: false });
  mockCommand("getWorkflowView", async () => ok(view));
  mockCommand("getWorkflowEditing", async () => editing);
});
afterEach(() => backend.stop());

const WORK = { id: "work", name: "Work" };

const start = async (
  os: TestOsType,
  { debug = true, app = {}, profiles = [WORK] } = {},
) => {
  asWindow("settings");
  setOsType(os);
  if (os === "macos") setLaptop(true);
  backend = await playBackend();
  await renderPage(<SettingsWindow />, {
    settings: settingsWith({ profiles, app: { debug_mode: debug, ...app } }),
  });
  await settle();
};

const goTo = async (place: NavLocation) => {
  await act(async () => useNavigationRequest.getState().open(place));
  await settle();
};
const field = () => screen.getByRole("combobox", { name: "Search" });
const lit = () => document.querySelector<HTMLElement>("[data-lit]");
const frames = (ms = 60) =>
  act(() => new Promise<void>((resolve) => setTimeout(resolve, ms)));
/** Until something is lit, `ms` at most. */
const untilLit = async (ms: number) => {
  for (let waited = 0; waited < ms && !lit(); waited += 60) await frames();
};

/** Searches `typed` and chooses the hit `id`. */
const choose = async (typed: string, id: string) => {
  await act(async () => {
    field().focus();
    fireEvent.change(field(), { target: { value: typed } });
  });
  const hit = document.querySelector(`[data-hit="${id}"]`);
  if (!hit) throw new Error(`"${typed}" doesn't find ${id}`);
  await act(async () => {
    fireEvent.click(hit);
  });
  await settle();
};

/** Rows that are no settings to look for, each with its reason. */
const NOT_SEARCHED: Record<string, string> = {
  "settings.languages.detector.title":
    "a download offered only while it is missing",
};

describe("every row of a page is in the index", () => {
  const titles = new Set([
    ...SETTINGS_INDEX.flatMap((entry) => [entry.name, ...rowsOf(entry)]),
    ...Object.keys(NOT_SEARCHED),
  ]);
  for (const os of ["macos", "windows", "linux"] as const)
    test(`on ${os}, in debug mode and without Accessibility`, async () => {
      await start(os, { app: { accessibility_skipped: true } });
      const known = new Set([...titles].map((key) => i18n.t(key)));
      const missing: string[] = [];
      for (const key of [
        ...DEFAULTS_PAGES.map((page) => `defaults/${page}`),
        ...DEFAULTS_PAGES.map((page) => `profile/work/${page}`),
        ...APPLICATION_PAGES.map((page) => `application/${page}`),
        "profiles",
        "about",
      ]) {
        await goTo(locationOfKey(key) as NavLocation);
        const rows =
          document.querySelectorAll<HTMLElement>("[data-setting-row]");
        for (const { dataset } of rows)
          if (!known.has(dataset.settingRow ?? ""))
            missing.push(`${key}: ${dataset.settingRow}`);
      }
      expect(missing).toEqual([]);
    });
});

describe("a setting chosen in the search", () => {
  /** What a page shows only in a case the fixtures don't have. */
  const ELSEWHERE = new Set([
    // A microphone with several channels.
    "selected_channel",
  ]);
  for (const [os, at] of [
    ["macos", "defaults/general"],
    ["linux", "profile/work/general"],
  ] as const)
    test(`is lit on its page and has the focus: ${os}, from ${at}`, async () => {
      await start(os, { app: { accessibility_skipped: true } });
      const lost: string[] = [];
      let looked = 0;
      await goTo(locationOfKey(at) as NavLocation);
      await act(async () => {
        fireEvent.change(field(), { target: { value: "e" } });
      });
      const ids = [...document.querySelectorAll<HTMLElement>("[data-hit]")]
        .map(({ dataset }) => dataset.hit ?? "")
        .filter((id) => !/^(page|profile):/.test(id) && !ELSEWHERE.has(id));
      for (const id of ids) {
        await goTo(locationOfKey(at) as NavLocation);
        await choose("e", id);
        await untilLit(1500);
        looked += 1;
        const row = lit();
        const entry = SETTINGS_INDEX.find((one) => one.id === id);
        const title = row?.dataset.settingRow ?? row?.dataset.settingGroup;
        const wanted = entry ? rowsOf(entry).map((key) => i18n.t(key)) : [];
        if (!title || !wanted.includes(title)) lost.push(`${id}: ${title}`);
        else if (!row?.contains(document.activeElement))
          lost.push(`${id}: no focus`);
        // What opened closes, and the light goes out at the next one.
        delete row?.dataset.lit;
        await act(async () => {
          fireEvent.keyDown(document.activeElement ?? document.body, {
            key: "Escape",
          });
        });
        await settle();
        if (document.querySelector('[role="dialog"]'))
          lost.push(`${id}: a dialog stays`);
      }
      expect(lost).toEqual([]);
      expect(looked).toBeGreaterThan(60);
      // Looking for a setting changes none.
      expect(callsOf("setProfileValue")).toEqual([]);
      expect(callsOf("editWorkflow")).toEqual([]);
    }, 120_000);

  test("goes dark again and is named for a screen reader meanwhile", async () => {
    await start("linux");
    await choose("application theme", "general:theme.title");
    await untilLit(600);
    const row = lit() as HTMLElement;
    expect(row.getAttribute("role")).toBe("group");
    expect(row.getAttribute("aria-label")).toBe("Application Theme");
    expect(document.activeElement?.tagName).toBe("BUTTON");
    await frames(HIGHLIGHT_MS + 100);
    expect(lit() === null).toBe(true);
    expect(row.hasAttribute("aria-label")).toBe(false);
  });

  test("of a profile is the profile's", async () => {
    await start("linux");
    await goTo({ kind: "profile", profileId: "work", page: "general" });
    await choose("preferred languages", "spoken_languages");
    await untilLit(600);
    expect(lit()?.dataset.settingRow).toBe("Preferred Languages");
    expect(callsOf("noteShownPage").pop()).toEqual(["profile/work/general"]);
  });

  test("that isn't there now leaves the focus where it is after the first key", async () => {
    await start("linux");
    await choose("input channel", "selected_channel");
    expect(useSettingHunt.getState().hunt?.page).toBe("defaults/general");
    await act(async () => {
      fireEvent.keyDown(field(), { key: "ArrowDown" });
    });
    expect(useSettingHunt.getState().hunt).toBeNull();
    expectSame(document.activeElement, field());
    expect(lit() === null).toBe(true);
  });

  test("an Enter still held presses nothing there", async () => {
    await start("linux");
    await act(async () => {
      field().focus();
      fireEvent.change(field(), { target: { value: "launch on startup" } });
    });
    const enter = (repeat: boolean) =>
      fireEvent.keyDown(document.activeElement as Element, {
        key: "Enter",
        repeat,
      });
    await act(async () => {
      enter(false);
    });
    await untilLit(600);
    expect(lit() === null).toBe(false);
    expect(enter(true)).toBe(false);
    fireEvent.keyUp(window, { key: "Enter" });
    expect(enter(true)).toBe(true);
  });

  test("a jump to a value of the workflow's defaults goes the same way, also where they are open", async () => {
    await start("linux");
    await goTo({ kind: "defaults", page: "workflow" });
    // The second one takes the control away that has the focus.
    // The last two have their own page elsewhere, and one another name here.
    for (const [value, tab, title] of [
      ["overlay_style", "Recording"],
      ["clipboard_handling", "Insert"],
      ["context_max_entries", "Post-Process"],
      ["custom_words", "Recognize", "Word Lists"],
    ]) {
      await act(async () =>
        useSettingJump.getState().request({ profileId: null, field: value }),
      );
      await untilLit(2500);
      const row = lit();
      expect([
        screen.getByRole("tab", { selected: true }).textContent?.split(" (")[0],
        row?.dataset.settingRow,
        row?.contains(document.activeElement),
      ]).toEqual([tab, title ?? i18n.t(entryOfValue(value)?.name ?? ""), true]);
      delete row?.dataset.lit;
    }
    expect(callsOf("setProfileValue")).toEqual([]);
  });

  test("closing what opened for it goes back to the hits", async () => {
    await start("linux");
    await choose("clipboard handling", "clipboard_handling");
    await untilLit(1500);
    expect(screen.getByRole("tab", { selected: true }).textContent).toContain(
      "Insert",
    );
    await act(async () => {
      fireEvent.keyDown(document.activeElement as Element, { key: "Escape" });
    });
    await settle();
    expectSame(document.activeElement, field());
    expect(document.querySelectorAll("[data-hit]").length).toBeGreaterThan(0);
  });
});
