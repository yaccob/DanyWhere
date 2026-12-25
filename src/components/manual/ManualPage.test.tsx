// DanyWhere: the manual window (user, 2026-12-23: beside the settings, so
// that the setting one asks about stays in sight). A frame fills it with the
// manual in the interface's language, at the chapter a "?" asked for or
// where one read last. Inside it, links to other pages of the manual stay
// there, paths to a setting lead to the settings window, links leaving the
// app open in the default browser, and the page on screen follows Application
// Theme. A page the build lacks gives way to its language's home page; a
// build without the manual says so.
import { afterEach, describe, expect, test } from "bun:test";
import { useEffect, useState } from "react";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import ManualWindow from "@/ManualWindow";
import { ThemeSelector } from "@/components/settings/ThemeSelector";
import { keepLastRead, lastRead } from "@/lib/lastRead";
import type { ManualLocation } from "@/lib/navigation";
import {
  searchManual,
  useNavigationRequest,
} from "@/stores/navigationRequestStore";
import { useNoticeStore } from "@/stores/noticeStore";
import { callsOf, emitEvent } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { putBack } from "@/test/putBack";
import { expectSame } from "@/test/same";
import { press, renderPage, settle } from "@/test/render";
import { switchTestLanguage } from "@/test/i18n";
import { ipcCalls, setOsType } from "@/test/tauri-mock";
import { isVisible, rawTextIn, visibleText } from "@/test/visible";
import { askedOfTheOther, asWindow, playBackend } from "@/test/windows";
import {
  APP_INDEX,
  manualPage,
  manualRequests,
  serveManualPages,
  withoutManual,
} from "@/test/manual-frame";

const CHAPTER = "how-it-works/start-and-end-shortcuts/";
const HISTORY = "how-it-works/history/";

let stop = () => {};
afterEach(() => stop());

/** The manual window made for `asked`, as `main.tsx` makes it: with its
 * place taken before its page is drawn. */
const renderWindow = async (
  asked: ManualLocation = { kind: "manual" },
  settings = settingsWith(),
  beside: React.ReactNode = null,
) => {
  asWindow("manual");
  ({ stop } = await playBackend(
    asked.page
      ? {
          manual: {
            kind: "named",
            value: {
              page: "manual",
              opens: { kind: "manual_chapter", value: asked.page },
            },
          },
        }
      : {},
  ));
  return renderPage(
    <>
      <ManualWindow />
      {beside}
    </>,
    { settings },
  );
};

/** Asks for the manual in the window that is there, as a "?" does. */
const ask = async (page?: string) => {
  await act(async () =>
    useNavigationRequest.getState().open({ kind: "manual", page }),
  );
  await settle();
};

const frame = (): HTMLIFrameElement | null => document.querySelector("iframe");

/** The frame, once its page has loaded. */
const loadedFrame = async (): Promise<HTMLIFrameElement> => {
  await waitFor(() =>
    expect(
      frame()?.contentDocument?.querySelector('meta[name="generator"]'),
    ).toBeTruthy(),
  );
  await settle();
  return frame() as HTMLIFrameElement;
};

const times = (path: string) =>
  manualRequests().filter((requested) => requested === path).length;

/** The addresses the default browser was asked to open. */
const openedInBrowser = (): string[] =>
  ipcCalls()
    .filter((call) => call.cmd === "plugin:opener|open_url")
    .map((call) => (call.args as { url: string }).url);

describe("the manual window", () => {
  test("shows the English manual's home page the first time", async () => {
    await renderWindow();
    expect(frame()?.getAttribute("src")).toBe("/manual/");
    expect(screen.queryAllByRole("navigation").length).toBe(0);
    expect(rawTextIn()).toEqual([]);
  });

  test("in German it shows the German manual", async () => {
    await switchTestLanguage("de");
    await renderWindow();
    expect(frame()?.getAttribute("src")).toBe("/manual/de/");
  });

  test("every other interface language gets the English manual", async () => {
    await switchTestLanguage("ar");
    await renderWindow({ kind: "manual", page: CHAPTER });
    expect(frame()?.getAttribute("src")).toBe(`/manual/${CHAPTER}`);
  });

  test("the frame fills the window, without a border", async () => {
    await renderWindow();
    // happy-dom lays nothing out: the frame takes the column's whole width
    // and the height left, in a column as high as the window.
    const classes = frame()?.getAttribute("class")?.split(/\s+/) ?? [];
    expect(classes).toContain("border-0");
    expect(classes).toContain("w-full");
    expect(classes).toContain("flex-1");
    expect(frame()?.getAttribute("title")).toBe("Manual");
  });

  test("made for a chapter it loads that one and nothing before it", async () => {
    await switchTestLanguage("de");
    await renderWindow({ kind: "manual", page: CHAPTER });
    await loadedFrame();
    expect(manualRequests()).toEqual([`/manual/de/${CHAPTER}`]);
  });

  test("open already it goes to the chapter asked for, in the same frame", async () => {
    await renderWindow();
    const shown = await loadedFrame();
    await ask(CHAPTER);
    await waitFor(() => expect(times(`/manual/${CHAPTER}`)).toBe(1));
    expect(frame() === shown).toBe(true);
  });

  test("the same chapter asked for again shows again, wherever one read on", async () => {
    await renderWindow({ kind: "manual", page: CHAPTER });
    await loadedFrame();
    await ask(CHAPTER);
    await waitFor(() => expect(times(`/manual/${CHAPTER}`)).toBe(2));
    await settle();
    await ask(CHAPTER);
    await waitFor(() => expect(times(`/manual/${CHAPTER}`)).toBe(3));
  });

  test("asked for without a chapter it stays where one reads", async () => {
    await renderWindow({ kind: "manual", page: CHAPTER });
    await loadedFrame();
    await ask();
    expect(manualRequests()).toEqual([`/manual/${CHAPTER}`]);
    expect(useNavigationRequest.getState().requested).toBeNull();
  });

  test("a change of the language shows the page one reads in the new one", async () => {
    await renderWindow({ kind: "manual", page: CHAPTER });
    await loadedFrame();
    await act(async () => {
      await switchTestLanguage("fr");
    });
    await waitFor(() => expect(times(`/manual/fr/${CHAPTER}`)).toBe(1));
    await settle();
    // Japanese has the English manual, and so has Arabic: nothing to load.
    await act(async () => {
      await switchTestLanguage("ja");
    });
    await waitFor(() => expect(times(`/manual/${CHAPTER}`)).toBe(2));
    await settle();
    await act(async () => {
      await switchTestLanguage("ar");
    });
    await settle();
    expect(manualRequests().length).toBe(3);
  });

  // The window begins in English until the settings said the language.
  for (const [asked, kept, shown] of [
    ["the chapter asked for", CHAPTER, CHAPTER],
    ["the page one read last", undefined, HISTORY],
  ] as const) {
    test(`a language that comes before the first page did keeps ${asked}`, async () => {
      keepLastRead({ page: HISTORY, top: 1234 });
      const Late = () => {
        // Once the frame is drawn, which it is with the first effect.
        const [drawn, setDrawn] = useState(false);
        useEffect(() => {
          if (drawn) void switchTestLanguage("de");
          else setDrawn(true);
        }, [drawn]);
        return null;
      };
      await renderWindow({ kind: "manual", page: kept }, undefined, <Late />);
      await waitFor(() =>
        expect(frame()?.getAttribute("src")).toStartWith("/manual/de/"),
      );
      const view = (await loadedFrame()).contentWindow as Window;
      expect(frame()?.getAttribute("src")).toBe(`/manual/de/${shown}`);
      expect(view.scrollY).toBe(kept ? 0 : 1234);
      expect(lastRead().page).toBe(shown);
    });
  }
});

describe("where one read last", () => {
  /** A new start of the app: local storage stays, all else is new. */
  const startAnew = async (asked?: ManualLocation) => {
    const kept = localStorage.getItem("danywhere.manualLastRead");
    stop();
    await putBack();
    if (kept !== null) localStorage.setItem("danywhere.manualLastRead", kept);
    await renderWindow(asked);
  };

  test("is where a window made anew begins, and how far down", async () => {
    await renderWindow({ kind: "manual", page: HISTORY });
    const view = (await loadedFrame()).contentWindow as Window;
    await act(async () => {
      Object.defineProperty(view, "scrollY", { value: 1234 });
      view.dispatchEvent(new Event("scroll"));
      await new Promise((resolve) => setTimeout(resolve, 250));
    });
    expect(lastRead()).toEqual({ page: HISTORY, top: 1234 });

    await startAnew();
    expect(frame()?.getAttribute("src")).toBe(`/manual/${HISTORY}`);
    const again = (await loadedFrame()).contentWindow as Window;
    expect(again.scrollY).toBe(1234);
  });

  test("gives way to a chapter asked for", async () => {
    await renderWindow({ kind: "manual", page: HISTORY });
    await loadedFrame();
    await startAnew({ kind: "manual", page: CHAPTER });
    await loadedFrame();
    expect(manualRequests()).toEqual([`/manual/${CHAPTER}`]);
  });

  test("is the home page where nothing readable was kept", async () => {
    for (const kept of ["", "{", "7", '{"page":3,"top":0}', '{"page":"a/"}']) {
      localStorage.setItem("danywhere.manualLastRead", kept);
      expect(lastRead()).toEqual({ page: "", top: 0 });
    }
  });
});

describe("what every window does", () => {
  test("work in the frame counts as use of the window, which holds a restart off", async () => {
    await renderWindow();
    const shown = await loadedFrame();
    expect(callsOf("noteWindowUse").length).toBe(0);
    fireEvent.wheel(shown.contentDocument?.body as HTMLElement);
    expect(callsOf("noteWindowUse").length).toBe(1);
  });

  test("a Quit and a restart get its answer", async () => {
    await renderWindow();
    await act(async () => emitEvent("quitAsked", null));
    await settle();
    expect(callsOf("answerQuit").length).toBe(1);
    await act(async () =>
      emitEvent("unsavedInputAsked", { asked: 7, leave_field: false }),
    );
    await settle();
    expect(callsOf("answerUnsavedInput")).toEqual([[7, false]]);
  });

  // Left to itself the key would bring History forward, over the manual.
  for (const [os, held] of [
    ["macos", "metaKey"],
    ["windows", "ctrlKey"],
    ["linux", "ctrlKey"],
  ] as const) {
    test(`the search asked for before the manual is there opens with it on ${os}`, async () => {
      setOsType(os);
      serveManualPages({
        "/manual/": manualPage(
          "<site-search><button data-open-modal>Search</button>" +
            "<dialog open><input></dialog></site-search>",
        ),
      });
      let left = true;
      const Early = () => {
        useEffect(() => {
          left = fireEvent.keyDown(document.body, {
            key: "f",
            code: "KeyF",
            [held]: true,
          });
        }, []);
        return null;
      };
      await renderWindow(undefined, undefined, <Early />);
      const inside = (await loadedFrame()).contentDocument as Document;
      expect(left).toBe(false);
      expect(callsOf("openPage")).toEqual([]);
      expectSame(inside.activeElement, inside.querySelector("input"));
    });
  }

  test("a word looked for from the settings stands in the manual's search", async () => {
    // Its field comes once the page has nothing else to do.
    serveManualPages({
      "/manual/": manualPage(
        "<site-search><button data-open-modal>Search</button>" +
          "<dialog><div></div></dialog></site-search>",
      ),
    });
    await renderWindow();
    const inside = (await loadedFrame()).contentDocument as Document;
    const opened: string[] = [];
    inside
      .querySelector("button[data-open-modal]")
      ?.addEventListener("click", () => opened.push("search"));
    await act(async () => {
      searchManual("printer");
    });
    await settle();
    expect(opened).toEqual(["search"]);
    const heard: string[] = [];
    const input = inside.createElement("input");
    input.addEventListener("input", () => heard.push(input.value));
    inside.querySelector("dialog > div")?.append(input);
    await act(() => new Promise((resolve) => setTimeout(resolve, 80)));
    expect(heard).toEqual(["printer"]);
    expectSame(inside.activeElement, input);
    // The page read stays under it.
    expect(manualRequests()).toEqual(["/manual/"]);
  });

  test("a message of its own that waits to be read has its chip", async () => {
    await renderWindow();
    expect(
      screen.queryAllByRole("button", { name: /warning|error/ }).length,
    ).toBe(0);
    await act(async () =>
      useNoticeStore
        .getState()
        .notify({ title: "Made up", key: "made-up", cause: "person" }),
    );
    expect(screen.getAllByRole("button", { name: "1 error" }).length).toBe(1);
  });
});

describe("a path to a setting", () => {
  const PATHS =
    "<strong id='prompts'>Defaults › Post Process › Prompts</strong>" +
    "<strong id='terminal'>Profile Settings › Terminal › Workflow</strong>" +
    "<strong id='system'>System Settings › Keyboard › Shortcuts</strong>";

  test("leads to its page in the settings window, and the manual stays", async () => {
    serveManualPages({ "/manual/": manualPage(PATHS) });
    await renderWindow();
    const doc = (await loadedFrame()).contentDocument as Document;
    const link = (id: string) => doc.querySelector(`#${id} a`);
    expectSame(link("system"), null);
    expect(link("prompts")?.textContent).toBe(
      "Defaults › Post Process › Prompts",
    );
    expect(fireEvent.click(link("prompts") as Element)).toBe(false);
    expect(fireEvent.click(link("terminal") as Element)).toBe(false);
    expect(askedOfTheOther()).toEqual(["defaults/postprocessing", "profiles"]);
    expect(openedInBrowser()).toEqual([]);
    expect(manualRequests()).toEqual(["/manual/"]);
  });

  test("goes by the language of the page shown", async () => {
    await switchTestLanguage("ja");
    serveManualPages({
      "/manual/": manualPage(PATHS),
      "/manual/fr/": manualPage(
        "<strong>Paramètres de l’application › Mises à jour</strong>",
      ).replace('lang="en"', 'lang="fr"'),
    });
    await renderWindow();
    await loadedFrame();
    expect(frame()?.contentDocument?.querySelectorAll("strong a").length).toBe(
      2,
    );
    await act(async () => {
      await switchTestLanguage("fr");
    });
    await waitFor(() =>
      expect(
        frame()?.contentDocument?.querySelector("strong a")?.textContent,
      ).toContain("Mises"),
    );
    fireEvent.click(
      frame()?.contentDocument?.querySelector("strong a") as Element,
    );
    expect(askedOfTheOther()).toEqual(["application/updates"]);
  });
});

describe("links inside the manual", () => {
  const LINKS =
    '<a id="web" href="https://github.com/cjpais/Handy">Handy</a>' +
    '<a id="mail" href="mailto:someone@example.com">Mail</a>' +
    '<a id="chapter" href="/manual/how-it-works/start-and-end-shortcuts/">Chapter</a>' +
    '<a id="relative" href="how-it-works/">Relative</a>' +
    '<a id="anchor" href="#intro">Anchor</a>' +
    '<a id="app" href="/">App</a>' +
    '<a id="script" href="javascript:void(0)">Script</a>' +
    '<a id="blank" href="/manual/de/" target="_blank">New window</a>' +
    '<a id="top" href="/manual/fr/" target="_top">Top</a>' +
    '<a id="nested" href="https://example.com/"><span id="inner">Inside</span></a>';

  /** Clicks `id` in the manual's page; true when the page may follow it. */
  const click = (shown: HTMLIFrameElement, id: string): boolean => {
    const link = shown.contentDocument?.getElementById(id);
    if (!link) throw new Error(`no ${id} on the page`);
    return fireEvent.click(link);
  };

  const showLinks = async () => {
    serveManualPages({ "/manual/": manualPage(LINKS) });
    await renderWindow({ kind: "manual" });
    return loadedFrame();
  };

  test("a website opens in the default browser, the manual stays", async () => {
    const shown = await showLinks();

    expect(click(shown, "web")).toBe(false);

    expect(openedInBrowser()).toEqual(["https://github.com/cjpais/Handy"]);
    expect(shown.contentWindow?.location.pathname).toBe("/manual/");
  });

  test("an e-mail address opens in the mail program", async () => {
    const shown = await showLinks();

    expect(click(shown, "mail")).toBe(false);

    expect(openedInBrowser()).toEqual(["mailto:someone@example.com"]);
  });

  test("a click on what a link holds counts as the link's", async () => {
    const shown = await showLinks();

    expect(click(shown, "inner")).toBe(false);

    expect(openedInBrowser()).toEqual(["https://example.com/"]);
  });

  test("another page of the manual opens in the frame", async () => {
    const shown = await showLinks();

    expect(click(shown, "chapter")).toBe(true);

    await waitFor(() =>
      expect(manualRequests()).toContain(
        "/manual/how-it-works/start-and-end-shortcuts/",
      ),
    );
    expect(openedInBrowser()).toEqual([]);
  });

  test("an anchor and a relative link stay in the manual", async () => {
    const shown = await showLinks();

    expect(click(shown, "anchor")).toBe(true);
    expect(click(shown, "relative")).toBe(true);

    await waitFor(() =>
      expect(manualRequests()).toContain("/manual/how-it-works/"),
    );
    expect(openedInBrowser()).toEqual([]);
  });

  // Each page the frame loads gets its links decided. (happy-dom keeps the
  // first page's window after a navigation inside the frame, so the next
  // page comes here by the page's own address, as the "?" brings it.)
  test("the links of the next page are decided too", async () => {
    serveManualPages({
      "/manual/": manualPage("<h1>Home</h1>"),
      "/manual/how-it-works/start-and-end-shortcuts/": manualPage(LINKS),
    });
    await renderWindow();
    const shown = await loadedFrame();

    await ask(CHAPTER);
    await waitFor(() =>
      expect(shown.contentDocument?.getElementById("web")).toBeTruthy(),
    );
    await settle();

    expect(click(shown, "web")).toBe(false);
    expect(openedInBrowser()).toEqual(["https://github.com/cjpais/Handy"]);
  });

  test("the app's own page and scripts open nothing", async () => {
    const shown = await showLinks();

    expect(click(shown, "app")).toBe(false);
    expect(click(shown, "script")).toBe(false);

    expect(openedInBrowser()).toEqual([]);
    expect(shown.contentWindow?.location.pathname).toBe("/manual/");
  });

  test("a page of the manual that asks for another window opens in the frame", async () => {
    const shown = await showLinks();

    expect(click(shown, "blank")).toBe(false);
    await waitFor(() => expect(manualRequests()).toContain("/manual/de/"));

    expect(openedInBrowser()).toEqual([]);
  });

  test("a page of the manual can't take over the window", async () => {
    const shown = await showLinks();

    expect(click(shown, "top")).toBe(false);
    await waitFor(() => expect(manualRequests()).toContain("/manual/fr/"));

    expect(window.location.pathname).toBe("/");
  });
});

describe("the manual and Application Theme", () => {
  const choose = async (current: string, option: string) => {
    await press(
      screen
        .getAllByRole("combobox")
        .find((field) => field.textContent === current)!,
    );
    await press(screen.getByRole("option", { name: option }));
  };

  const themeOf = (shown: HTMLIFrameElement) => ({
    theme: shown.contentDocument?.documentElement.dataset.theme,
    menu: (
      shown.contentDocument?.querySelector(
        "starlight-theme-select select",
      ) as HTMLSelectElement | null
    )?.value,
  });

  test("a right click and F5 in the manual load nothing anew", async () => {
    await renderWindow();
    const doc = (await loadedFrame()).contentDocument!;
    const goesOn = (event: Event) =>
      doc.querySelector("h1")!.dispatchEvent(event);
    const init = { bubbles: true, cancelable: true };

    expect(goesOn(new MouseEvent("contextmenu", init))).toBe(false);
    expect(goesOn(new KeyboardEvent("keydown", { ...init, key: "F5" }))).toBe(
      false,
    );
  });

  test("the page on screen follows a change of the theme", async () => {
    await renderWindow(
      { kind: "manual" },
      settingsWith({ app: { theme: "dark" } }),
      <ThemeSelector />,
    );
    const shown = await loadedFrame();

    await choose("Dark", "Light");
    expect(themeOf(shown)).toEqual({ theme: "light", menu: "light" });

    await choose("Light", "Dark");
    expect(themeOf(shown)).toEqual({ theme: "dark", menu: "dark" });

    // System: the system's appearance, light in the test's DOM.
    await choose("Dark", "System");
    expect(themeOf(shown)).toEqual({ theme: "light", menu: "auto" });
  });
});

describe("a build without the page", () => {
  test("a chapter the build lacks gives way to its language's home page", async () => {
    await switchTestLanguage("de");
    serveManualPages({
      "/manual/de/how-it-works/start-and-end-shortcuts/": APP_INDEX,
    });

    await renderWindow({ kind: "manual", page: CHAPTER });

    await waitFor(() =>
      expect(frame()?.getAttribute("src")).toBe("/manual/de/"),
    );
    await loadedFrame();
    expect(manualRequests()).toEqual([
      "/manual/de/how-it-works/start-and-end-shortcuts/",
      "/manual/de/",
    ]);
  });

  test("a language the build lacks gives way to the English home page", async () => {
    await switchTestLanguage("fr");
    serveManualPages({ "/manual/fr/": APP_INDEX });

    await renderWindow({ kind: "manual" });

    await waitFor(() => expect(frame()?.getAttribute("src")).toBe("/manual/"));
  });

  test("a build without the manual says so", async () => {
    withoutManual();

    await renderWindow({ kind: "manual" });

    await waitFor(() =>
      expect(visibleText()).toContain("This build of DanyWhere has no manual."),
    );
    const shown = frame();
    expect(shown === null || !isVisible(shown)).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });
});
