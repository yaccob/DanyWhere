// DanyWhere: the About page credits Handy under its own name. DanyWhere
// grew out of Handy, and the row says so and thanks Handy's makers (one of
// the few texts that name Handy, `src/i18n/productName.test.ts`), and its
// button opens Handy's repository. A second row
// opens the open-source licenses that every package ships.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import React from "react";
import { AboutSettings } from "./AboutSettings";
import { UPSTREAM_URL } from "@/lib/constants/branding";
import { switchTestLanguage } from "@/test/i18n";
import { callsOf } from "@/test/bindings-mock";
import { press, renderPage, settle } from "@/test/render";
import { ipcCalls } from "@/test/tauri-mock";
import { rawTextIn, readableTexts, visibleText } from "@/test/visible";

/** The addresses the default browser was asked to open. */
const openedInBrowser = (): string[] =>
  ipcCalls()
    .filter((call) => call.cmd === "plugin:opener|open_url")
    .map((call) => (call.args as { url: string }).url);

describe("About: where DanyWhere comes from", () => {
  test("the row says DanyWhere grew out of Handy, not out of DanyWhere", async () => {
    await renderPage(<AboutSettings />);

    expect(visibleText()).toContain("Grown out of Handy");
    expect(visibleText()).not.toContain("Grown out of DanyWhere");
    expect(visibleText()).not.toContain("Based on");
    expect(rawTextIn()).toEqual([]);
  });

  test("its thanks to Handy's makers is on the page, not behind an icon", async () => {
    await renderPage(<AboutSettings />);

    expect(visibleText()).toContain(
      "DanyWhere grew out of Handy by CJ Pais and contributors. Thanks to them for the groundwork it still stands on.",
    );
  });

  test("its button opens Handy's repository", async () => {
    await renderPage(<AboutSettings />);

    await press(
      screen.getByRole("button", { name: "Visit Handy" }) as HTMLElement,
    );

    expect(openedInBrowser()).toEqual([UPSTREAM_URL]);
  });

  test("in German too it names Handy", async () => {
    await switchTestLanguage("de");
    await renderPage(<AboutSettings />);

    expect(visibleText()).toContain("Aus Handy entstanden");
    expect(visibleText()).toContain(
      "DanyWhere ist aus Handy von CJ Pais und Mitwirkenden entstanden. Danke für das Fundament, auf dem es bis heute steht.",
    );
    expect(screen.getByRole("button", { name: "Handy besuchen" })).toBeTruthy();
  });
});

describe("About: the open-source licenses", () => {
  test("a row names the licenses of DanyWhere and of what it includes", async () => {
    await renderPage(<AboutSettings />);

    expect(visibleText()).toContain("Open-Source Licenses");
    // Behind the info icon, as the Source Code row's description next to it.
    const heading = screen.getByRole("heading", {
      level: 3,
      name: "Open-Source Licenses",
    });
    await act(async () => {
      fireEvent.pointerDown(within(heading.parentElement!).getByRole("button"));
    });
    await settle();
    expect(readableTexts().join(" ")).toContain(
      "The license of DanyWhere (FSL-1.1-MIT) and the licenses of the software it includes",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("its button opens the notices the app ships, not a web page", async () => {
    await renderPage(<AboutSettings />);

    await press(
      screen.getByRole("button", { name: "View Licenses" }) as HTMLElement,
    );

    expect(callsOf("openLicenseNotices")).toEqual([[]]);
    expect(openedInBrowser()).toEqual([]);
  });

  test("in German too", async () => {
    await switchTestLanguage("de");
    await renderPage(<AboutSettings />);

    expect(visibleText()).toContain("Open-Source-Lizenzen");
    expect(
      screen.getByRole("button", { name: "Lizenzen anzeigen" }),
    ).toBeTruthy();
  });
});
