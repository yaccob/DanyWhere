// DanyWhere: the way to the overlay's setting that the app names (Try it's
// line on Linux, the tooltip of the mark "Live preview") and the button of
// the page Models that opens it. No test here knows where the setting is:
// each follows the names, or presses the button, in the real settings
// window, and what it arrives at has to change `overlay_style`. So they fail
// when the setting moves and the way doesn't.
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  setDefaultTimeout,
  test,
} from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import { readdirSync } from "node:fs";
import { join } from "node:path";
import type { WorkflowView } from "@/bindings";
import SettingsWindow from "@/SettingsWindow";
import { HeardLine } from "@/components/onboarding/screens/KeyTest";
import { capabilityLine } from "@/components/shared/modelTable/capabilities";
import type { Scope } from "@/lib/profileScope";
import { useModelStore } from "@/stores/modelStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import i18n, { switchTestLanguage } from "@/test/i18n";
import { recordScrolls } from "@/test/prototypes";
import { acceptValueWrites, press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { isVisible, rawTextIn } from "@/test/visible";
import { asWindow, playBackend, type Backend } from "@/test/windows";
import { editingOfView } from "@/test/workflowEditing";
import { useSettingJump } from "./profiles/scope/settingJumpStore";
import stored from "./workflow/testdata/views.json";

setDefaultTimeout(30_000);

const WORK = "profile_1795300000001";
const STREAMING = "test-streaming";
const LANGUAGES = readdirSync(join(import.meta.dir, "../../i18n/locales"));

// The overlay as it comes from the factory, which the defaults of the
// workflow fold away.
const settings = settingsWith({
  defaults: { overlay_style: "none", selected_model: STREAMING },
  profiles: [{ id: WORK, name: "Work" }],
  app: { onboarding_completed: true },
});

let backend: Backend;
let stopRecording: () => void;
const scrolledTo: Element[] = [];

beforeEach(() => {
  setOsType("linux");
  asWindow("settings");
  useSettingJump.setState({ jump: null });
  scrolledTo.length = 0;
  stopRecording = recordScrolls((element) => scrolledTo.push(element));
});
afterEach(() => {
  stopRecording();
  backend?.stop();
});

const openSettings = async () => {
  const view = (stored as unknown as Record<string, WorkflowView>)[
    "factory-macos"
  ];
  mockCommand("getWorkflowView", async () => ok(structuredClone(view)));
  mockCommand("getWorkflowEditing", async () => editingOfView(view));
  mockCommand("getAvailableModels", () =>
    ok([modelInfo(STREAMING, "Streaming", { supports_streaming: true })]),
  );
  mockCommand("getCurrentModel", () => ok(STREAMING));
  await useModelStore.getState().initialize();
  backend = await playBackend();
  acceptValueWrites(settings);
  await renderPage(<SettingsWindow />, { settings });
  acceptValueWrites(settings);
  await settle();
};

const dialog = () =>
  document.querySelector<HTMLElement>('[role="dialog"][aria-modal="true"]');

/** What can be pressed in front and says `name`, a tab's count aside. */
const pressable = (name: string): HTMLElement | undefined =>
  Array.from(
    (dialog() ?? document).querySelectorAll<HTMLElement>("button"),
  ).find(
    (button) =>
      isVisible(button) &&
      (button.textContent ?? "").replace(/ \(\d+\)$/, "").trim() === name,
  );

const go = async (name: string) => {
  await waitFor(() =>
    expect([name, pressable(name) !== undefined]).toEqual([name, true]),
  );
  await press(pressable(name)!);
};

/** The row in front whose own name is `name`. */
const rowNamed = (name: string): HTMLElement | undefined =>
  within(dialog() ?? document.body)
    .queryAllByText(name, { exact: true, selector: "li span" })
    .filter(isVisible)[0]
    ?.closest("li") ?? undefined;

/** The row's control changes the overlay of `scope`, and nothing else. */
const expectSetsOverlay = async (row: HTMLElement, scope: Scope) => {
  await press(row.querySelector<HTMLElement>("button[aria-expanded]")!);
  await press(within(row).getByRole("combobox"));
  await press(
    screen.getByRole("option", {
      name: i18n.t("settings.advanced.overlay.style.options.live"),
    }),
  );
  expect(callsOf("setProfileValue")).toEqual([
    [scope, "overlay_style", "live"],
  ]);
};

/** Goes the way `names` from the settings' sidebar to the overlay. */
const follow = async (names: string[]) => {
  const [name] = names.slice(-1);
  for (const step of names.slice(0, -1)) await go(step);
  // What is as from the factory stands behind its button.
  const rest = Array.from(
    dialog()?.querySelectorAll<HTMLElement>("button[aria-expanded]") ?? [],
  ).find((button) => !button.closest("li"));
  if (rest) await press(rest);
  const row = rowNamed(name);
  expect([name, row !== undefined]).toEqual([name, true]);
  await expectSetsOverlay(row!, { kind: "defaults" });
};

/** The names of the way that Try it says. */
const inTryIt = (): string[] => {
  const { container, unmount } = render(<HeardLine heldMs={900} overlayOff />);
  const text = container.textContent ?? "";
  unmount();
  const [before, after] = i18n
    .t("onboarding.keyTest.overlayOff", { path: "\n" })
    .split("\n");
  const from = text.indexOf(before) + before.length;
  return text.slice(from, text.lastIndexOf(after)).split(" › ");
};

/** The names of the way that the tooltip says after its last colon. */
const inTooltip = (): string[] =>
  capabilityLine("preview", i18n.t, true)
    .split(/[:：]/)
    .pop()!
    .trim()
    .replace(/[.。।]$/, "")
    .split(" › ");

describe("the way to the overlay's setting that is named", () => {
  for (const language of ["en", "de", "ar"]) {
    test(`in Try it leads to it, in ${language}`, async () => {
      await switchTestLanguage(language);
      const [area, ...way] = inTryIt();
      await openSettings();
      // The part of the sidebar whose pages show already.
      expect(area).toBe(i18n.t("sidebar.areas.defaults"));
      await follow(way);
    });

    test(`in the tooltip of “Live preview” leads to it, in ${language}`, async () => {
      await switchTestLanguage(language);
      const way = inTooltip();
      await openSettings();
      await follow(way);
    });
  }

  test("is the same in both, in every language", async () => {
    for (const language of LANGUAGES) {
      await switchTestLanguage(language);
      const way = inTooltip();
      expect([language, way.length]).toEqual([language, 4]);
      expect(inTryIt()).toEqual([i18n.t("sidebar.areas.defaults"), ...way]);
    }
  });
});

describe("the button “Open Overlay Setting” of the page Models", () => {
  const openOverlay = async (scope: Scope) => {
    await press(screen.getByRole("button", { name: "Open Overlay Setting" }));
    // It shows without another press.
    await waitFor(() => expect(rowNamed("Overlay") !== undefined).toBe(true), {
      timeout: 10_000,
    });
    const row = rowNamed("Overlay")!;
    await waitFor(() => expect(scrolledTo.includes(row)).toBe(true));
    expect(rawTextIn()).toEqual([]);
    await expectSetsOverlay(row, scope);
  };

  test("shows the defaults' setting", async () => {
    await openSettings();
    await go("Models");
    await openOverlay({ kind: "defaults" });
  });

  test("shows the profile's setting", async () => {
    await openSettings();
    await go("Work");
    const models = Array.from(
      screen.getByRole("navigation").querySelectorAll("button"),
    ).filter((button) => button.textContent === "Models");
    await press(models[models.length - 1]);
    await openOverlay({ kind: "profile", id: WORK });
  });
});
