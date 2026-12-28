// DanyWhere: the component test environment itself (AGENTS.md, "Component
// tests"): a real component renders with the real English texts, a click
// reaches the replaced `bindings.ts`, a placeholder the code doesn't fill
// shows, and nothing of one test leaks into the next.
import { describe, expect, setSystemTime, test } from "bun:test";
import { Glob } from "bun";
import { readFileSync } from "fs";
import { join } from "path";
import { screen } from "@testing-library/react";
import { type } from "@tauri-apps/plugin-os";
import i18n from "i18next";
import { commands } from "@/bindings";
import { fieldSaved, saving } from "@/lib/fieldSaves";
import { inTurn } from "@/lib/inTurn";
import { DoneSound } from "@/test/doneSoundSwitch";
import { useSettingsStore } from "@/stores/settingsStore";
import { useOnboardingStore } from "@/components/onboarding/onboardingStore";
import { callsOf, emitEvent, err, mockCommand } from "./bindings-mock";
import { settingsWith } from "./fixtures";
import { withSizes } from "./layout";
import { press, renderPage } from "./render";
import { switchTestLanguage } from "./i18n";
import { putBack } from "./putBack";
import { storesMade } from "./stores";
import { setOsType } from "./tauri-mock";
import { rawTextIn, visibleText } from "./visible";

/** The folder `src/`, which the app's modules lie under. */
const srcDir = join(import.meta.dir, "..");

interface Resettable {
  getState: () => unknown;
  setState: (state: object) => void;
}

describe("component test environment", () => {
  test("a component renders with the real texts and its click reaches the replaced command", async () => {
    await renderPage(<DoneSound />, {
      settings: settingsWith({ defaults: { done_sound: false } }),
    });

    expect(screen.getByText("Sound When Done")).toBeTruthy();
    const toggle = screen.getByRole("checkbox", { name: "Sound When Done" });
    await press(toggle);

    expect(callsOf("changeDoneSoundSetting")).toEqual([[true]]);
  });

  test("a test answers a command its own way", async () => {
    mockCommand("changeDoneSoundSetting", async () => err("busy"));
    expect(await commands.changeDoneSoundSetting(true)).toEqual({
      status: "error",
      error: "busy",
    });
  });

  test("every other command answers by its return type", async () => {
    expect(await commands.listApplications()).toEqual([]);
    expect(await commands.getAvailableMicrophones()).toEqual({
      status: "ok",
      data: [],
    });
    expect(await commands.isUpdateChecksLocked()).toBe(false);
  });

  test("answers and calls are gone in the next test", () => {
    expect(callsOf("changeDoneSoundSetting")).toEqual([]);
    expect(useSettingsStore.getState().settings).toBeNull();
  });

  test("the texts are DanyWhere's, and a missing placeholder shows", () => {
    expect(i18n.t("settings.about.title")).not.toContain("Handy");
    const unfilled = i18n.t("settings.profileView.value.items", { count: 3 });
    expect(unfilled).toContain("{{number}}");
    document.body.innerHTML = `<p>${unfilled}</p>`;
    expect(rawTextIn()).toEqual([`unfilled placeholder: ${unfilled}`]);
  });

  test("a missing key of the manual shows as a raw key", () => {
    const missing = i18n.t("manual.pages.noSuchPage");
    expect(missing).toBe("manual.pages.noSuchPage");
    document.body.innerHTML = `<p>${missing}</p>`;
    expect(rawTextIn()).toEqual([`translation key: ${missing}`]);
  });

  test("a missing key of two parts shows as a raw key, as text and as a label", () => {
    const missing = i18n.t("theme.noSuchTheme");
    expect(missing).toBe("theme.noSuchTheme");
    document.body.innerHTML = `<p>${missing}</p><button aria-label="${missing}">x</button>`;
    expect(rawTextIn()).toEqual([
      `translation key: ${missing}`,
      `translation key: ${missing}`,
    ]);
  });

  test("a key of two parts the locale has shows as a raw key inside a sentence too", () => {
    document.body.innerHTML = "<p>The heading theme.title stays.</p>";
    expect(rawTextIn()).toEqual([
      "translation key: The heading theme.title stays.",
    ]);
  });

  test("every root of the locale counts, and a key at a sentence's end too", () => {
    document.body.innerHTML =
      "<p>keyNames.space.long</p><p>See signInBrowser.title.main.</p>";
    expect(rawTextIn()).toEqual([
      "translation key: keyNames.space.long",
      "translation key: See signInBrowser.title.main.",
    ]);
  });

  test("a file name, a web address and an abbreviation are no keys", () => {
    document.body.innerHTML = [
      "<p>Open theme.css, which changes the app's colors.</p>",
      "<p>settings.json</p>",
      "<p>Read https://manual.danywhere.net/settings/general.html first.</p>",
      '<a title="www.settings.example.com/manual.pdf">link</a>',
      "<p>Write to support@common.example.org.</p>",
      "<p>Pick a model, e.g. Whisper, i.e. one that runs here (z.B. Parakeet).</p>",
      "<p>Version 0.9.8 of overlay_look.rs</p>",
    ].join("");
    expect(rawTextIn()).toEqual([]);
  });

  test("hidden markup is not visible text", () => {
    document.body.innerHTML =
      '<div><span>shown</span><span class="hidden">gone</span><span aria-hidden="true">icon</span></div>';
    expect(visibleText()).toBe("shown");
  });

  test("the system is macOS unless a test says otherwise", () => {
    expect(type()).toBe("macos");
    setOsType("linux");
    expect(type()).toBe("linux");
  });

  test("events reach what listens to them", async () => {
    const seen: unknown[] = [];
    const { events } = await import("@/bindings");
    await events.noticesChanged.listen((event) => seen.push(event.payload));
    emitEvent("noticesChanged", { notices: [] } as never);
    expect(seen).toEqual([{ notices: [] }]);
  });
});

// What a test leaves behind must be gone for the next one, in its own file
// or another: all files share one process, in an order that differs from
// machine to machine (`putBack.ts`).
describe("what a test leaves the next one", () => {
  /** Every module under src/ that makes a zustand store, by its path. */
  const storeModules = () =>
    [...new Glob("**/*.{ts,tsx}").scanSync(srcDir)]
      .filter(
        (path) => !/\.test\.tsx?$/.test(path) && !path.startsWith("test/"),
      )
      .filter((path) => {
        const text = readFileSync(join(srcDir, path), "utf8");
        return /from "zustand"/.test(text) && /\bcreate\b/.test(text);
      });

  test("every store of the app goes back to its first state", async () => {
    const stores: { path: string; store: Resettable }[] = [];
    for (const path of storeModules()) {
      const module = (await import(join(srcDir, path))) as Record<
        string,
        unknown
      >;
      for (const value of Object.values(module)) {
        if (typeof value === "function" && "getInitialState" in value)
          stores.push({ path, store: value as unknown as Resettable });
      }
    }
    // The onboarding's store, the one that leaked (Try it's keys), among them.
    expect(stores.map(({ path }) => path)).toContain(
      "components/onboarding/onboardingStore.ts",
    );
    // Every module made its store through the stand-in, so it is reset,
    // also one it keeps to itself (the Models page's).
    expect(storesMade()).toBeGreaterThanOrEqual(storeModules().length);

    for (const { store } of stores) store.setState({ leftBehind: true });
    useOnboardingStore
      .getState()
      .set({ step: "done", lessons: { hold: true, tap: true } });
    await putBack();

    const leaking = stores
      .filter(({ store }) => "leftBehind" in (store.getState() as object))
      .map(({ path }) => path);
    expect(leaking).toEqual([]);
    expect(useOnboardingStore.getState().step).toBe("welcome");
    expect(useOnboardingStore.getState().lessons).toEqual({
      hold: false,
      tap: false,
    });
  });

  /** What `work` answers, or "waits" where it isn't over at once. */
  const atOnce = (work: Promise<unknown>) =>
    Promise.race([
      work,
      new Promise((resolve) => setTimeout(resolve, 200, "waits")),
    ]);
  const never = () => new Promise(() => {});

  test("a command one never answered holds up no Quit", async () => {
    void saving(never());
    expect(await atOnce(fieldSaved())).toBe("waits");
    await putBack();
    expect(await atOnce(fieldSaved())).toBeUndefined();
  });

  test("a change one never ended holds up no other of its place", async () => {
    void inTurn("left behind", never);
    const next = async () => "made";
    expect(await atOnce(inTurn("left behind", next))).toBe("waits");
    await putBack();
    expect(await atOnce(inTurn("left behind", next))).toBe("made");
  });

  test("the storages are empty and the clock is the real one", async () => {
    localStorage.setItem("left", "behind");
    sessionStorage.setItem("left", "behind");
    setSystemTime(new Date("2001-02-03T04:05:06Z"));
    await putBack();

    expect(localStorage.length).toBe(0);
    expect(sessionStorage.length).toBe(0);
    expect(new Date().getFullYear()).toBeGreaterThan(2001);
  });

  test("the sizes given to elements are gone", async () => {
    withSizes({ div: { clientWidth: 420, width: 420 } });
    const element = document.createElement("div");
    expect(element.clientWidth).toBe(420);
    await putBack();

    expect(element.clientWidth).toBe(0);
    expect(element.getBoundingClientRect().width).toBe(0);
  });

  test("the language, the system and the stand-ins' answers go back", async () => {
    await switchTestLanguage("de");
    setOsType("linux");
    mockCommand("changeDoneSoundSetting", async () => err("busy"));
    await commands.changeDoneSoundSetting(true);
    await putBack();

    expect(i18n.language).toBe("en");
    expect(type()).toBe("macos");
    expect(callsOf("changeDoneSoundSetting")).toEqual([]);
    expect(await commands.changeDoneSoundSetting(true)).not.toEqual({
      status: "error",
      error: "busy",
    });
  });
});
