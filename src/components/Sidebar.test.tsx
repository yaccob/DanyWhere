// DanyWhere: the order of the settings window's sidebar: its three areas, then
// About, and neither History nor the user manual, which have windows of their
// own.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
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
import { expectSame } from "@/test/same";
import { useSettingsStore } from "@/stores/settingsStore";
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
  test("the three areas on top, About last, and no History", async () => {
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
    for (const area of ["Profile Settings", "App Settings", "About"]) {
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

test("the manual, which has its own window, is no page of the tree", async () => {
  await renderSidebar();
  expect(screen.queryAllByRole("button", { name: "Manual" }).length).toBe(0);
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

describe("the sidebar's count of a profile's own workflow", () => {
  test("one changed in the diagram counts at the profile and at its page", async () => {
    const id = "profile_1795300000001";
    await renderPage(
      <Sidebar
        location={{ kind: "profile", profileId: id, page: "workflow" }}
        onNavigate={() => {}}
      />,
      {
        settings: settingsWith({
          profiles: [{ id, name: "Work", own: ["workflow"] }],
        }),
      },
    );
    expect(screen.getByRole("button", { name: /^Work\b/ }).textContent).toBe(
      "Work1",
    );
    expect(
      screen
        .getAllByRole("button", { name: /^Workflow\b/ })
        .map((button) => button.textContent),
    ).toEqual(["Workflow", "Workflow1"]);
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

// The row of the page shown is in sight, clear of the arrows, after a start,
// a change of the page and of the window's size; whoever scrolls the tree
// themselves isn't pulled back.
describe("the sidebar's row of the page shown", () => {
  /** Every row's height, and that of the edge an arrow covers. */
  const ROW = 30;
  const EDGE = 36;
  let height = 300;
  const observers = new Set<() => void>();
  const realObserver = globalThis.ResizeObserver;

  const nav = () => screen.getByRole("navigation");
  const allRows = () => [...document.querySelectorAll("nav button")];

  beforeEach(() => {
    height = 300;
    globalThis.ResizeObserver = class {
      private readonly told: () => void;
      constructor(callback: ResizeObserverCallback) {
        this.told = () => callback([], this as unknown as ResizeObserver);
      }
      observe() {
        observers.add(this.told);
      }
      unobserve() {}
      disconnect() {
        observers.delete(this.told);
      }
    } as unknown as typeof ResizeObserver;
    withSizes({
      nav: {
        clientHeight: () => height,
        scrollHeight: () => allRows().length * ROW,
      },
      "nav button": {
        offsetTop: (row) => allRows().indexOf(row) * ROW,
        offsetHeight: ROW,
      },
    });
  });

  afterEach(() => {
    globalThis.ResizeObserver = realObserver;
    observers.clear();
  });

  /** How the row of the page shown stands: "clear", or what hides it. */
  const shownRow = (): string => {
    const row = document.querySelector('nav [aria-current="page"]');
    if (!row) return "none";
    const top = allRows().indexOf(row) * ROW - nav().scrollTop;
    const covers = (edge: string) =>
      document.querySelector(`[data-more="${edge}"]`) ? EDGE : 0;
    if (top < 0) return "above";
    if (top + ROW > height) return "below";
    if (top < covers("above")) return "under the arrow above";
    if (top + ROW > height - covers("below")) return "under the arrow below";
    return "clear";
  };

  const scrollByHand = (top: number) => {
    nav().scrollTop = top;
    fireEvent.scroll(nav());
  };
  /** The browser tells of our own scrolling as of anybody's. */
  const told = () => fireEvent.scroll(nav());
  const resizeTo = async (next: number) => {
    height = next;
    await act(async () => {
      for (const observer of [...observers]) observer();
    });
    told();
  };

  const PAGE_OF: SettingsLocation[] = [
    { kind: "defaults", page: "general" },
    { kind: "defaults", page: "advanced" },
    { kind: "profiles" },
    { kind: "profile", profileId: PROFILES[1].id, page: "models" },
    { kind: "application", page: "server" },
    { kind: "application", page: "accessibility" },
    { kind: "about" },
  ];

  test("in sight after a start, whatever page it shows", async () => {
    const found: string[] = [];
    for (const location of PAGE_OF) {
      cleanup();
      await renderSidebar(location, PROFILES);
      told();
      found.push(shownRow());
    }
    expect(found).toEqual(PAGE_OF.map(() => "clear"));
  });

  test("in sight after each change of the page, up and down", async () => {
    const view = await renderSidebar(undefined, PROFILES);
    const found: string[] = [];
    for (const location of [...PAGE_OF, ...[...PAGE_OF].reverse()]) {
      view.rerender(<Sidebar location={location} onNavigate={() => {}} />);
      told();
      found.push(shownRow());
    }
    expect(found).toEqual(found.map(() => "clear"));
  });

  test("in sight in a window made smaller and larger again", async () => {
    await renderSidebar({ kind: "application", page: "server" }, PROFILES);
    const found: string[] = [];
    for (const next of [600, 400, 200, 120, 600, 150]) {
      await resizeTo(next);
      found.push(shownRow());
    }
    expect(found).toEqual(found.map(() => "clear"));
  });

  test("in sight once more profiles stand above it", async () => {
    await renderSidebar({ kind: "application", page: "server" }, PROFILES);
    told();
    const more = [1, 2, 3, 4, 5, 6].map((n) => ({
      id: `profile_179530000001${n}`,
      name: `Profile ${n}`,
    }));
    await act(async () => {
      useSettingsStore.setState({
        settings: settingsWith({ profiles: [...PROFILES, ...more] }),
      });
    });
    told();
    expect(shownRow()).toBe("clear");
  });

  test("a row in sight and clear stays where it is", async () => {
    const view = await renderSidebar(undefined, PROFILES);
    scrollByHand(30);
    view.rerender(
      <Sidebar
        location={{ kind: "defaults", page: "models" }}
        onNavigate={() => {}}
      />,
    );
    expect(nav().scrollTop).toBe(30);
  });

  test("whoever scrolls isn't pulled back, by a drawing nor a new size", async () => {
    const view = await renderSidebar({ kind: "about" }, PROFILES);
    told();
    scrollByHand(0);
    view.rerender(
      <Sidebar location={{ kind: "about" }} onNavigate={() => {}} />,
    );
    expect(nav().scrollTop).toBe(0);
    await resizeTo(320);
    expect(nav().scrollTop).toBe(0);
  });

  test("nor before the browser told of the scrolling", async () => {
    const view = await renderSidebar({ kind: "about" }, PROFILES);
    told();
    nav().scrollTop = 0;
    view.rerender(
      <Sidebar location={{ kind: "about" }} onNavigate={() => {}} />,
    );
    expect(nav().scrollTop).toBe(0);
  });

  test("the bounce past the tree's end is no scrolling away", async () => {
    await renderSidebar({ kind: "about" }, PROFILES);
    told();
    scrollByHand(allRows().length * ROW - height + 25);
    await resizeTo(200);
    expect(shownRow()).toBe("clear");
  });

  test("in a tree lower than two arrows the row comes to its middle", async () => {
    height = 80;
    await renderSidebar({ kind: "application", page: "server" }, PROFILES);
    const row = document.querySelector('nav [aria-current="page"]');
    const top = allRows().indexOf(row as Element) * ROW - nav().scrollTop;
    expect(top).toBe(25);
  });

  test("the next page is in sight again after that", async () => {
    const view = await renderSidebar({ kind: "about" }, PROFILES);
    scrollByHand(0);
    view.rerender(
      <Sidebar
        location={{ kind: "application", page: "storage" }}
        onNavigate={() => {}}
      />,
    );
    told();
    expect(shownRow()).toBe("clear");
  });

  // The row clicked comes clear of the arrow, and another one lies under the
  // pointer as the second click comes.
  test("a double click opens only the row it began on", async () => {
    await renderSidebar(undefined, PROFILES);
    const row = (name: string) => screen.getByRole("button", { name });
    fireEvent.click(row("Updates"), { detail: 1 });
    fireEvent.click(row("Storage"), { detail: 2 });
    expect(navigated).toEqual([{ kind: "application", page: "updates" }]);
  });

  test("back where its row is in sight, it is kept there again", async () => {
    await renderSidebar({ kind: "about" }, PROFILES);
    scrollByHand(0);
    scrollByHand(allRows().length * ROW - height);
    await resizeTo(200);
    expect(shownRow()).toBe("clear");
  });
});

// In a window that larger text left too narrow for it beside a page a button
// takes its place and opens it over the page. Which of the two shows is the
// window's width's to say (`narrow` in App.css), so both are always there;
// `scripts/check-window-sizes-in-browser.ts` looks at them.
describe("the sidebar over the page of a narrow window", () => {
  const opener = () => screen.getByRole("button", { name: "Settings" });
  const isOpen = () => opener().getAttribute("aria-expanded") === "true";
  /** What holds the tree, put away in a narrow window unless it is open. */
  const away = () =>
    screen.getByRole("navigation").closest(".narrow\\:hidden") !== null;

  test("its button opens it at the row of the page shown", async () => {
    await renderSidebar();
    expect(isOpen()).toBe(false);
    expect(away()).toBe(true);
    await press(opener());
    expect(isOpen()).toBe(true);
    expect(away()).toBe(false);
    expect(document.activeElement?.getAttribute("aria-current")).toBe("page");
  });

  test("a page chosen in it closes it, also the one that shows", async () => {
    await renderSidebar();
    for (const name of ["Models", "General"]) {
      await press(opener());
      await press(screen.getAllByRole("button", { name })[0]);
      expect(isOpen()).toBe(false);
      expectSame(document.activeElement, opener());
    }
    expect(navigated).toEqual([
      { kind: "defaults", page: "models" },
      { kind: "defaults", page: "general" },
    ]);
  });

  test("Escape and a click beside it close it, and nothing else changes", async () => {
    await renderSidebar();
    await press(opener());
    await act(async () => {
      fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    });
    expect(isOpen()).toBe(false);
    expectSame(document.activeElement, opener());

    await press(opener());
    await press(document.querySelector(".bg-backdrop") as HTMLElement);
    expect(isOpen()).toBe(false);
    expect(navigated).toEqual([]);
  });

  test("a page asked for from elsewhere closes it", async () => {
    const shows = (location: SettingsLocation) => (
      <Sidebar location={location} onNavigate={() => {}} />
    );
    const { rerender } = await renderPage(
      shows({ kind: "defaults", page: "general" }),
      { settings: settingsWith() },
    );
    await press(opener());
    await act(async () => rerender(shows({ kind: "about" })));
    expect(isOpen()).toBe(false);
  });
});
