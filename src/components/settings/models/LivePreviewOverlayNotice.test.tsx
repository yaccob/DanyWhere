// DanyWhere: a speech model marked "Live preview" shows its words in the
// Live overlay only. On Linux the overlay is off wherever an installation
// has it stored that way, and out of the box wherever it would be an
// ordinary window, so the mark promised a preview that never showed and
// nothing led to the setting (sidecar
// qa/2026-12-07_2018_auftrag-linux-live-vorschau-werkseinstellung.md). The
// Models page now says so over its table, with the way to the overlay's
// setting, and the mark's tooltip names where it is. Linux only: the other
// systems have the Live overlay out of the box and keep what they had.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import type { OverlayStyle } from "@/bindings";
import { capabilityLine } from "@/components/shared/modelTable/capabilities";
import { previewLacksOverlay } from "@/lib/models/livePreviewOverlay";
import type { NavLocation } from "@/lib/navigation";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { useModelStore } from "@/stores/modelStore";
import { mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith, type SettingsSpec } from "@/test/fixtures";
import i18n from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { setOsType, type TestOsType } from "@/test/tauri-mock";
import { isVisible, rawTextIn, visibleText } from "@/test/visible";
import { OpenLocationProvider } from "../profiles/scope/SettingsScope";
import { useSettingJump } from "../profiles/scope/settingJumpStore";
import { LivePreviewOverlayNotice } from "./LivePreviewOverlayNotice";

const WORK = "profile_1795300000001";

// Made-up ids: the mark comes from what the app lists, not from a name.
const STREAMING = "test-streaming";
const PLAIN = "test-plain";
const STREAMING_NAME = "Nemotron Streaming 3.5";

const notice = (style: string) =>
  `${STREAMING_NAME} shows your words while you talk, but only in the Live overlay. Here the overlay is set to ${style}.`;
const OPEN = "Open Overlay Setting";

const PREVIEW_TIP =
  "Shows your words in the Live overlay while you talk, then types them when you stop";
const PREVIEW_TIP_WITHOUT_OVERLAY =
  "Shows your words in the Live overlay while you talk, then types them when you stop. The overlay isn't set to Live here: Workflow › Defaults … › Recording › Overlay.";

/** The places the notice asked the settings window to show. */
const opened: NavLocation[] = [];

interface Case {
  os?: TestOsType;
  style?: OverlayStyle;
  model?: string;
  spec?: SettingsSpec;
  scope?: Scope;
}

/** The notice on a Models page of `scope`, on `os`, with `style` as the
 * defaults' overlay and `model` as their speech model. */
const renderNotice = async ({
  os = "linux",
  style = "none",
  model = STREAMING,
  spec = {},
  scope = DEFAULTS_SCOPE,
}: Case = {}) => {
  setOsType(os);
  const models = [
    modelInfo(PLAIN, "Parakeet Ultra"),
    modelInfo(STREAMING, STREAMING_NAME, { supports_streaming: true }),
  ];
  mockCommand("getAvailableModels", () => ok(models));
  mockCommand("getCurrentModel", () => ok(PLAIN));
  await useModelStore.getState().initialize();
  await settle();
  opened.length = 0;
  const page = await renderPage(
    <OpenLocationProvider value={(location) => opened.push(location)}>
      <LivePreviewOverlayNotice />
    </OpenLocationProvider>,
    {
      settings: settingsWith({
        ...spec,
        defaults: {
          overlay_style: style,
          selected_model: model,
          ...spec.defaults,
        },
      }),
      scope,
    },
  );
  await settle();
  return page;
};

const openButton = (): HTMLElement | null =>
  screen.queryAllByRole("button", { name: OPEN }).filter(isVisible)[0] ?? null;

describe("a speech model with a live preview while the overlay isn't Live, on Linux", () => {
  test("says that its words show nowhere, and how the overlay is set", async () => {
    for (const [style, name] of [
      ["none", "None"],
      ["minimal", "Minimal"],
    ] as const) {
      const page = await renderNotice({ style });
      expect(visibleText()).toContain(notice(name));
      expect(openButton()).not.toBeNull();
      expect(rawTextIn()).toEqual([]);
      page.unmount();
    }
  });

  test("says nothing with the Live overlay", async () => {
    await renderNotice({ style: "live" });
    expect(visibleText()).toBe("");
  });

  test("says nothing for a speech model without the mark", async () => {
    await renderNotice({ model: PLAIN });
    expect(visibleText()).toBe("");
  });

  test("says nothing on macOS and Windows", async () => {
    for (const os of ["macos", "windows"] as const) {
      const page = await renderNotice({ os });
      expect([os, visibleText()]).toEqual([os, ""]);
      page.unmount();
    }
  });

  test("opens the defaults' page of the overlay and jumps to it", async () => {
    await renderNotice();
    await press(openButton()!);
    expect(opened).toEqual([{ kind: "defaults", page: "workflow" }]);
    expect(useSettingJump.getState().jump).toMatchObject({
      profileId: null,
      field: "overlay_style",
    });
  });

  test("opens a profile's page of the overlay and jumps to its overlay", async () => {
    await renderNotice({
      spec: { profiles: [{ id: WORK, name: "Work" }] },
      scope: { kind: "profile", id: WORK },
    });
    expect(visibleText()).toContain(notice("None"));
    await press(openButton()!);
    expect(opened).toEqual([
      { kind: "profile", profileId: WORK, page: "workflow" },
    ]);
    expect(useSettingJump.getState().jump).toMatchObject({
      profileId: WORK,
      field: "overlay_style",
    });
  });

  test("reads the overlay and the speech model of its page, not the defaults'", async () => {
    const spec: SettingsSpec = {
      profiles: [
        {
          id: WORK,
          name: "Work",
          values: { overlay_style: "live" },
          own: ["overlay_style"],
        },
      ],
    };
    const profile = await renderNotice({
      spec,
      scope: { kind: "profile", id: WORK },
    });
    expect(visibleText()).toBe("");
    profile.unmount();

    await renderNotice({ spec });
    expect(visibleText()).toContain(notice("None"));
  });
});

describe("whether a live preview lacks its overlay", () => {
  test("on Linux, while the overlay isn't Live", () => {
    expect(previewLacksOverlay("linux", "none")).toBe(true);
    expect(previewLacksOverlay("linux", "minimal")).toBe(true);
    expect(previewLacksOverlay("linux", "live")).toBe(false);
  });

  test("an overlay not read yet counts as Live, as the setting's row shows it", () => {
    expect(previewLacksOverlay("linux", null)).toBe(false);
    expect(previewLacksOverlay("linux", undefined)).toBe(false);
  });

  test("never on the other systems", () => {
    for (const os of ["macos", "windows", "unknown"]) {
      for (const style of ["none", "minimal", "live"] as const) {
        expect([os, style, previewLacksOverlay(os, style)]).toEqual([
          os,
          style,
          false,
        ]);
      }
    }
  });
});

describe("the tooltip of the mark “Live preview”", () => {
  test("names where the overlay is set while the preview lacks it", () => {
    expect(capabilityLine("preview", i18n.t, true)).toBe(
      PREVIEW_TIP_WITHOUT_OVERLAY,
    );
  });

  test("says what it said, with an overlay to show the words in", () => {
    expect(capabilityLine("preview", i18n.t, false)).toBe(PREVIEW_TIP);
  });

  test("the other marks say what they said", () => {
    for (const key of ["translate", "wordLists"] as const) {
      expect(capabilityLine(key, i18n.t, true)).toBe(
        capabilityLine(key, i18n.t, false),
      );
    }
  });
});
