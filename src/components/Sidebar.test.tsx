// DanyWhere: the order of the settings window's sidebar: its three areas, then
// Manual and About, and no History, which has a window of its own; and the
// entry for the user manual, which like About shows a page of its own
// (`ManualPage`), marked as the current page while shown.
import { describe, expect, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { SettingsLocation } from "@/lib/navigation";
import { Sidebar } from "./Sidebar";
import { press, renderPage } from "@/test/render";
import { settingsWith } from "@/test/fixtures";
import { setLaptop } from "@/test/laptop";
import { setOsType } from "@/test/tauri-mock";
import { switchTestLanguage } from "@/test/i18n";
import { withSizes } from "@/test/layout";
import { asWindow } from "@/test/windows";
import { notify, useNoticeStore } from "@/stores/noticeStore";

const CHAPTER = "how-it-works/start-and-end-shortcuts/";
const navigated: SettingsLocation[] = [];

const renderSidebar = (
  location: SettingsLocation = { kind: "defaults", page: "general" },
  profiles: { id: string; name: string }[] = [],
) => {
  navigated.length = 0;
  return renderPage(
    <Sidebar location={location} onNavigate={(next) => navigated.push(next)} />,
    { settings: settingsWith({ profiles }) },
  );
};

/** The names of the sidebar's rows, top to bottom. */
const rowNames = (): string[] =>
  within(screen.getByRole("navigation"))
    .getAllByRole("button")
    .map((row) => row.textContent ?? "");

const isCurrent = (name: string): boolean =>
  screen.getByRole("button", { name }).getAttribute("aria-current") === "page";

const PROFILES = [
  { id: "profile_1795300000001", name: "Terminal" },
  { id: "profile_1795300000002", name: "Mail" },
];

describe("the sidebar's order", () => {
  test("the three areas on top, Manual and About last, and no History", async () => {
    await renderSidebar(undefined, PROFILES);

    expect(rowNames()).toEqual([
      "Defaults",
      "General",
      "Workflow",
      "Models",
      "Post Process",
      "Advanced",
      "Profile Settings",
      "Terminal",
      "Mail",
      "App Settings",
      "General",
      "Server",
      "Updates",
      "Storage",
      "Accessibility",
      "Manual",
      "About",
    ]);
  });

  test("the rows of an area are indented under it, step by step", async () => {
    await renderSidebar(
      { kind: "profile", profileId: PROFILES[0].id, page: "models" },
      PROFILES,
    );
    /** How far a row's text begins from the edge, by its class `ps-…`. */
    const indent = (name: string): number => {
      const row = screen.getAllByRole("button", { name })[0];
      const step = Array.from(row.classList).find((c) => c.startsWith("ps-"));
      const px = step?.match(/^ps-\[(\d+)px\]$/)?.[1];
      return px ? Number(px) : Number(step?.slice(3)) * 4;
    };
    for (const area of ["Profile Settings", "App Settings", "Manual"]) {
      expect(indent(area)).toBe(indent("Defaults"));
    }
    expect(indent("Server")).toBeGreaterThan(indent("App Settings"));
    expect(indent("Terminal")).toBe(indent("Server"));
    expect(indent("Profile")).toBeGreaterThan(indent("Terminal"));
  });

  test("an area's name opens its first page", async () => {
    await renderSidebar({ kind: "about" });

    await press(screen.getByRole("button", { name: "Defaults" }));
    await press(screen.getByRole("button", { name: "App Settings" }));

    expect(navigated).toEqual([
      { kind: "defaults", page: "general" },
      { kind: "application", page: "general" },
    ]);
  });

  test("reads Grundeinstellungen in German", async () => {
    await switchTestLanguage("de");
    await renderSidebar();

    expect(rowNames().slice(0, 2)).toEqual(["Grundeinstellungen", "Allgemein"]);
  });
});

// The settings' own messages that wait to be read; the backend's are counted
// in the main window's footer.
describe("the sidebar's chip of the window's own messages", () => {
  const chip = () => screen.queryAllByRole("button", { name: /warning|error/ });

  test("counts what this window said and kept, no notice of the app's", async () => {
    asWindow("settings");
    await renderSidebar();
    await act(async () => {
      useNoticeStore.setState({
        notices: [{ code: "PasteFailed", source: "Dictation" } as never],
      });
    });
    expect(chip().length).toBe(0);
    await act(async () =>
      notify({
        title: "Download failed",
        key: "download:whisper",
        cause: "person",
      }),
    );
    expect(chip().length).toBe(1);
    expect(chip()[0].textContent).toBe("1 error");
  });
});

describe("the sidebar's Manual entry", () => {
  test("shows the manual's page, at its home page", async () => {
    await renderSidebar();

    await press(screen.getByRole("button", { name: "Manual" }));

    expect(navigated).toEqual([{ kind: "manual" }]);
  });

  test("is the current page while the manual shows", async () => {
    await renderSidebar({ kind: "manual" });

    expect(isCurrent("Manual")).toBe(true);
    expect(isCurrent("About")).toBe(false);
  });

  test("is current at any chapter of the manual too", async () => {
    await renderSidebar({ kind: "manual", page: CHAPTER });

    expect(isCurrent("Manual")).toBe(true);
  });

  test("isn't current on another page", async () => {
    await renderSidebar({ kind: "about" });

    expect(isCurrent("Manual")).toBe(false);
  });

  test("reads Handbuch in German", async () => {
    await switchTestLanguage("de");
    await renderSidebar();

    await press(screen.getByRole("button", { name: "Handbuch" }));

    expect(navigated).toEqual([{ kind: "manual" }]);
  });
});

describe("the sidebar's own-value counts for hidden fields", () => {
  const WORK = "profile_1795300000001";
  const settings = settingsWith({
    profiles: [
      {
        id: WORK,
        name: "Work",
        own: ["clamshell_microphone"],
        values: { clamshell_microphone: "Desk Mic" },
      },
    ],
  });

  test("does not count clamshell_microphone off a laptop Mac", async () => {
    for (const os of ["windows", "linux", "macos"] as const) {
      cleanup();
      setOsType(os);
      setLaptop(false);
      await renderPage(
        <Sidebar
          location={{ kind: "profile", profileId: WORK, page: "workflow" }}
          onNavigate={() => {}}
        />,
        { settings },
      );
      await act(async () => {});
      expect(screen.getByRole("button", { name: "Work" }).textContent).toBe(
        "Work",
      );
      const workflowRows = screen
        .getAllByRole("button", { name: "Workflow" })
        .map((button) => button.textContent);
      expect(workflowRows).toEqual(["Workflow", "Workflow"]);
    }

    cleanup();
    setOsType("macos");
    setLaptop(true);
    await renderPage(
      <Sidebar
        location={{ kind: "profile", profileId: WORK, page: "workflow" }}
        onNavigate={() => {}}
      />,
      { settings },
    );
    await act(async () => {});
    expect(screen.getByRole("button", { name: /^Work\b/ }).textContent).toBe(
      "Work1",
    );
    const workflowRows = screen
      .getAllByRole("button", { name: /^Workflow\b/ })
      .map((button) => button.textContent);
    expect(workflowRows).toEqual(["Workflow", "Workflow1"]);
  });
});

// Where the tree doesn't fit, more profiles or a small window, an arrow at
// the edge says that it goes on there: macOS shows no scroll bar. Whether it
// fits is `scripts/check-window-fit-in-browser.ts`'s to say.
describe("the sidebar's sign that it goes on", () => {
  const signs = (): string[] =>
    ["above", "below"].filter(
      (edge) => document.querySelector(`[data-more="${edge}"]`) !== null,
    );
  const scrollTo = (top: number) => {
    const nav = screen.getByRole("navigation");
    nav.scrollTop = top;
    fireEvent.scroll(nav);
  };

  test("none while every row is in sight", async () => {
    withSizes({ nav: { scrollHeight: 500, clientHeight: 500 } });
    await renderSidebar();
    expect(signs()).toEqual([]);
  });

  test("none for the margin below the last row", async () => {
    withSizes({ nav: { scrollHeight: 504, clientHeight: 500 } });
    await renderSidebar();
    expect(signs()).toEqual([]);
  });

  test("below at the start, on both sides on the way, above at the end", async () => {
    withSizes({ nav: { scrollHeight: 611, clientHeight: 500 } });
    await renderSidebar(undefined, PROFILES);
    expect(signs()).toEqual(["below"]);
    scrollTo(50);
    expect(signs()).toEqual(["above", "below"]);
    scrollTo(111);
    expect(signs()).toEqual(["above"]);
    scrollTo(0);
    expect(signs()).toEqual(["below"]);
  });

  test("it is for the eye only and takes no click from the row beneath", async () => {
    withSizes({ nav: { scrollHeight: 611, clientHeight: 500 } });
    await renderSidebar(undefined, PROFILES);
    const sign = document.querySelector('[data-more="below"]');
    expect(sign?.getAttribute("aria-hidden")).toBe("true");
    expect(sign?.classList.contains("pointer-events-none")).toBe(true);
  });
});
