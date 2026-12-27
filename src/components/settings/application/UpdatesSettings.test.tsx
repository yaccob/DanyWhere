// DanyWhere: App Settings › Updates (the sketch's pictures 14 and 15): one
// choice how often DanyWhere looks, in place of the switch of before; the
// version skipped with its way back; and the switch for the news after an
// update, which stays (A231).
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import { UpdatesSettings } from "./UpdatesSettings";
import { callsOf, mockCommand } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
import { expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";
import { useSettingsStore } from "@/stores/settingsStore";
import type { AppSettings, UpdateChecks, UpdateNotice } from "@/bindings";

const SKIPPED: UpdateNotice = {
  version: "0.10.1",
  told: true,
  reminded: false,
  put_off: { kind: "skipped" },
};

const render = async (
  app: Partial<AppSettings> = {},
  locked: boolean = false,
) => {
  const result = await renderPage(<UpdatesSettings />, {
    settings: settingsWith({ app }),
  });
  useSettingsStore.setState({ updateChecksLocked: locked });
  return result;
};

const choice = () =>
  screen.getByRole("combobox", { name: "Look for New Versions" });

describe("how often DanyWhere looks (picture 14)", () => {
  for (const [checks, label] of [
    ["daily", "At start and once a day"],
    ["start", "Only at start"],
    ["never", "Never"],
  ] as [UpdateChecks, string][]) {
    test(`shows ${checks} as "${label}"`, async () => {
      await render({ update_checks: checks });
      expect(choice().textContent?.includes(label)).toBe(true);
    });
  }

  test("a choice is stored as it is", async () => {
    await render({ update_checks: "daily" });
    await press(choice());
    await press(screen.getByRole("option", { name: "Only at start" }));
    expect(callsOf("changeUpdateChecksSetting")).toEqual([["start"]]);
  });

  test("Never says where to look by hand", async () => {
    await render({ update_checks: "never" });
    expect(
      visibleText().includes(
        "You can always look yourself at the bottom of the window with History.",
      ),
    ).toBe(true);
  });

  test("the switch for the news after an update stays beside it", async () => {
    await render();
    expect(
      screen.queryAllByRole("switch", { name: /Show What's New/ }).length +
        screen.queryAllByRole("checkbox", { name: /Show What's New/ }).length,
    ).toBe(1);
    expect(rawTextIn()).toEqual([]);
  });

  test("German: every text in German", async () => {
    await switchTestLanguage("de");
    await render();
    expect(
      screen
        .getByRole("combobox", { name: "Nach neuen Versionen sehen" })
        .textContent?.includes("Beim Start und täglich"),
    ).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });
});

describe("a skipped version (picture 15)", () => {
  test("is named, and can be shown again", async () => {
    mockCommand("getUpdateOffer", async (found) => ({
      version: found,
      shows: false,
      skipped: true,
      announce_now: false,
      reminded: false,
    }));
    await render({ update_notice: SKIPPED });
    expect(visibleText().includes("Skipped: version 0.10.1")).toBe(true);
    await press(screen.getByRole("button", { name: "Show it again" }));
    expect(callsOf("takeBackUpdateSkip")).toEqual([[]]);
  });

  test("one no longer newer than the installed one isn't named", async () => {
    // The rules say it is no update any more: installed meanwhile.
    mockCommand("getUpdateOffer", async () => null);
    await render({ update_notice: SKIPPED });
    expect(visibleText().includes("Skipped")).toBe(false);
  });

  test("nothing skipped, nothing named and nothing asked", async () => {
    await render();
    expectSame(screen.queryByRole("button", { name: "Show it again" }), null);
    expect(callsOf("getUpdateOffer")).toEqual([]);
  });
});

describe("where the system keeps DanyWhere up to date", () => {
  test("the choice is locked, says why and shows Never", async () => {
    mockCommand("isUpdateChecksLocked", async () => true);
    await render({ update_checks: "daily" }, true);
    expect(
      choice().getAttribute("aria-disabled") === "true" ||
        choice().hasAttribute("disabled"),
    ).toBe(true);
    expect(choice().textContent?.includes("Never")).toBe(true);
  });

  test("the locked choice promises no looking by hand", async () => {
    mockCommand("isUpdateChecksLocked", async () => true);
    await render({ update_checks: "never" }, true);
    expect(visibleText().includes("You can always look yourself")).toBe(false);
  });
});
