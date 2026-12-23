// DanyWhere: the settings window at its smallest size, 720 × 600 inside
// (`WINDOW_MIN_SIZE` in `src-tauri/src/app_ports/main_window.rs`), which
// a small screen makes it (`src-tauri/crates/danywhere-core/src/window_fit.rs`)
// and the person may make it.
// Every entry of the sidebar and every setting of a long page must be
// reachable there.
//
// happy-dom lays nothing out, so "reachable" is read from the markup the way
// the browser would lay it out: the element sits in a box that scrolls
// (`overflow-y-auto`), and every box from that one up to the window's
// (`h-screen`) passes the window's height down instead of growing with its
// content (a flex item that may shrink below its content, `min-h-0`, or the
// full height of its parent, `h-full`, inside a box that clips). A box on that
// way that grows with its content would push the end of the page out of the
// window, beyond any scroll bar.
import { afterEach, describe, expect, test } from "bun:test";
import { screen, within } from "@testing-library/react";
import type { AppSettings } from "@/bindings";
import SettingsWindow from "./SettingsWindow";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage } from "@/test/render";
import { mockIpc } from "@/test/tauri-mock";
import { asWindow } from "@/test/windows";

/** The window's smallest inner size, in CSS pixels. */
const INNER = { width: 720, height: 600 };

/** happy-dom's own handle on the window, whose size it sets. */
const viewport = (size: { width: number; height: number }) =>
  (
    window as unknown as {
      happyDOM: {
        setViewport: (size: { width: number; height: number }) => void;
      };
    }
  ).happyDOM.setViewport(size);

// The size `src/test/dom.ts` gives every other file.
afterEach(() => viewport({ width: 1024, height: 768 }));

const classes = (element: Element): string[] => Array.from(element.classList);

const scrolls = (element: Element): boolean =>
  classes(element).some(
    (c) => c === "overflow-y-auto" || c === "overflow-auto",
  );

const isFlexContainer = (element: Element | null): boolean =>
  element !== null &&
  (element.classList.contains("flex") || element.classList.contains("grid"));

const clips = (element: Element | null): boolean =>
  element !== null &&
  classes(element).some((c) =>
    ["overflow-hidden", "overflow-y-auto", "overflow-auto"].includes(c),
  );

/** Why a box on the way from a scroll box to the window doesn't pass the
 * window's height down, or `null` where it does. */
const growsWithContent = (box: Element): string | null => {
  const parent = box.parentElement;
  if (box.classList.contains("h-full")) return null;
  const flexItem =
    isFlexContainer(parent) &&
    (box.classList.contains("flex-1") || box.classList.contains("grow"));
  // A flex item's least height is its content's unless it may shrink below
  // it: `min-h-0`, or a box of its own that clips.
  if (flexItem && (box.classList.contains("min-h-0") || clips(box))) {
    return null;
  }
  return `${box.tagName.toLowerCase()}.${classes(box).join(".")}`;
};

/** The way from `element` up to the window, or why it can't be reached. */
const reachability = (element: Element): string => {
  let box: Element | null = element.parentElement;
  while (box && !scrolls(box)) box = box.parentElement;
  if (!box) return "in no box that scrolls";
  for (let up: Element | null = box; up; up = up.parentElement) {
    if (up.classList.contains("h-screen")) return "reachable";
    const why = growsWithContent(up);
    if (why) return `pushed out of the window by ${why}`;
  }
  return "in no box as high as the window";
};

const start = async () => {
  mockIpc(
    "plugin:macos-permissions|check_accessibility_permission",
    () => true,
  );
  mockIpc("plugin:macos-permissions|check_microphone_permission", () => true);
  viewport(INNER);
  const app: Partial<AppSettings> = { onboarding_completed: true };
  asWindow("settings");
  return renderPage(<SettingsWindow />, { settings: settingsWith({ app }) });
};

describe("the settings window at 720 × 600", () => {
  test("the window is that small", async () => {
    await start();
    expect(window.innerWidth).toBe(INNER.width);
    expect(window.innerHeight).toBe(INNER.height);
  });

  test("the sidebar's last entry can be reached", async () => {
    await start();
    const rows = within(screen.getByRole("navigation")).getAllByRole("button");
    const last = rows[rows.length - 1];
    expect(last.textContent).toBe("About");
    expect(reachability(last)).toBe("reachable");
  });

  test("the last setting of a long page can be reached", async () => {
    await start();
    // Defaults › Post Process, one of the longest pages since the page
    // Workflow took the keys over from Defaults › General.
    const row = (title: string) =>
      within(screen.getByRole("navigation"))
        .getAllByRole("button")
        .find((button) => button.getAttribute("title") === title);
    expect(row("Defaults") === undefined).toBe(false);
    await press(row("Defaults") as HTMLElement);
    expect(row("Post Process") === undefined).toBe(false);
    await press(row("Post Process") as HTMLElement);
    const characters = screen.getByText("Characters");
    // The page's own box that scrolls, not the sidebar's; and Characters is
    // the last setting in it.
    const page = characters.closest(".overflow-y-auto");
    expect(page?.tagName).toBe("DIV");
    const labels = Array.from(page?.querySelectorAll("h3, label") ?? []);
    expect(labels[labels.length - 1]?.textContent?.trim()).toBe("Characters");
    expect(reachability(characters)).toBe("reachable");
  });

  test("a box that grows with its content is caught", async () => {
    await start();
    // The box around the tree, without what lets it be lower than the tree,
    // grows with it.
    const nav = screen.getByRole("navigation");
    const box = nav.parentElement as HTMLElement;
    expect(box.classList.contains("min-h-0")).toBe(true);
    box.classList.remove("min-h-0");
    const rows = within(nav).getAllByRole("button");
    expect(reachability(rows[rows.length - 1])).toBe(
      `pushed out of the window by div.${classes(box).join(".")}`,
    );
  });
});
