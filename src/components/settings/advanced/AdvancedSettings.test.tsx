// DanyWhere: the "?" next to the title of the group Word Lists on the page
// Advanced opens the manual's chapter on speech models and word lists at
// its part on word lists, on the manual's page of the settings window
// (`OpenManualProvider`), as the "?" of the page Server does.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import { AdvancedSettings } from "./AdvancedSettings";
import { OpenManualProvider } from "@/hooks/useOpenManual";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage } from "@/test/render";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn } from "@/test/visible";

const NAME = "Open the manual: Word Lists";
const PART = "how-it-works/speech-models-and-word-lists/#wordlists";
const WORK = "profile_1795300000001";

const settings = settingsWith({
  profiles: [{ id: WORK, name: "Work" }],
});

const renderInSettingsWindow = async (scope: Scope = DEFAULTS_SCOPE) => {
  const opened: (string | undefined)[] = [];
  await renderPage(
    <OpenManualProvider value={(page) => opened.push(page)}>
      <AdvancedSettings />
    </OpenManualProvider>,
    { settings, scope },
  );
  return opened;
};

const wordListsTitle = () =>
  screen.getByRole("heading", { name: "Word Lists" });

describe("the manual's part on word lists from Advanced", () => {
  test("a button next to the group's title opens it", async () => {
    const opened = await renderInSettingsWindow();

    const help = screen.getByRole("button", { name: NAME });
    expect(wordListsTitle().parentElement?.contains(help)).toBe(true);
    expect(help.getAttribute("title")).toBe(NAME);

    await press(help);

    expect(opened).toEqual([PART]);
    expect(rawTextIn()).toEqual([]);
  });

  test("on a profile's page too", async () => {
    const opened = await renderInSettingsWindow({ kind: "profile", id: WORK });

    await press(screen.getByRole("button", { name: NAME }));

    expect(opened).toEqual([PART]);
  });

  test("names the part in German", async () => {
    await switchTestLanguage("de");
    const opened = await renderInSettingsWindow();

    await press(
      screen.getByRole("button", { name: "Handbuch öffnen: Wortlisten" }),
    );

    expect(opened).toEqual([PART]);
    expect(rawTextIn()).toEqual([]);
  });

  test("outside the settings window there is no button that does nothing", async () => {
    await renderPage(<AdvancedSettings />, { settings });

    expect(wordListsTitle()).toBeTruthy();
    expect(screen.queryByRole("button", { name: NAME }) === null).toBe(true);
  });
});
