// DanyWhere: the setting for the app's icon, the one for starting hidden
// and, on macOS, the one for the Dock name the place the icon has on the
// system: the menu bar on macOS, the notification area (system tray) on
// Windows and Linux; in every language of the app.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import i18n from "@/i18n";
import { ApplicationGeneralSettings } from "./application/ApplicationGeneralSettings";
import { settingsWith } from "@/test/fixtures";
import { SUPPORTED_LANGUAGES, switchTestLanguage } from "@/test/i18n";
import { renderPage } from "@/test/render";
import { setOsType, type TestOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";

const open = async (os: TestOsType, language = "en") => {
  setOsType(os);
  await switchTestLanguage(language);
  await renderPage(<ApplicationGeneralSettings />, {
    settings: settingsWith(),
  });
};

/** The name of the menu bar in each language, as far as its endings leave it
 * alone; the same word as in `onboarding.done.placeMac`. */
const MENU_BAR: Record<string, RegExp> = {
  ar: /شريط القوائم/u,
  bg: /лентата с менюта/u,
  ca: /barra de menús/u,
  cs: /řádku nabídek/u,
  da: /menulinje/u,
  de: /Menüleiste/u,
  en: /menu bar/iu,
  es: /barra de menús/u,
  fr: /barre des menus/u,
  he: /שורת התפריטים/u,
  hi: /मेन्यू बार/u,
  hu: /menüsor/u,
  id: /bilah menu/iu,
  it: /barra dei menu/u,
  ja: /メニューバー/u,
  ko: /메뉴 막대/u,
  ne: /मेनु बार/u,
  nl: /menubalk/u,
  pl: /pasku menu/u,
  pt: /barra de menus/u,
  ru: /строке меню/u,
  sl: /menijski vrstici/u,
  sv: /menyraden/u,
  tr: /menü çubuğu/iu,
  uk: /рядку меню/u,
  vi: /thanh menu/u,
  zh: /菜单栏/u,
  "zh-TW": /選單列/u,
};

/** The page's labels and explanations that name the menu bar. */
const namingTheMenuBar = (language: string): string[] =>
  Array.from(document.body.querySelectorAll("*"))
    .flatMap((element) => Array.from(element.childNodes))
    .filter((node) => node.nodeType === Node.TEXT_NODE)
    .map((node) => node.textContent ?? "")
    .filter((text) => MENU_BAR[language].test(text));

describe("the place of the app's icon by its name on each system", () => {
  test("macOS: the menu bar", async () => {
    await open("macos");
    expect(
      screen.getAllByRole("checkbox", { name: "Show Menu Bar Icon" }),
    ).toHaveLength(1);
    expect(screen.queryAllByText(/tray icon/iu)).toHaveLength(0);
  });

  for (const os of ["windows", "linux"] as const) {
    test(`${os}: the tray`, async () => {
      await open(os);
      expect(
        screen.getAllByRole("checkbox", { name: "Show Tray Icon" }),
      ).toHaveLength(1);
      expect(namingTheMenuBar("en")).toEqual([]);
    });
  }

  test("German on Windows: the notification area, not the taskbar", async () => {
    await open("windows", "de");
    expect(
      screen.getAllByRole("checkbox", {
        name: "Symbol im Infobereich anzeigen",
      }),
    ).toHaveLength(1);
  });

  test("every language has a name for the menu bar", () => {
    expect(SUPPORTED_LANGUAGES.map(({ code }) => code).sort()).toEqual(
      Object.keys(MENU_BAR).sort(),
    );
  });

  for (const language of Object.keys(MENU_BAR)) {
    test(`${language}: named on macOS, by neither setting elsewhere`, async () => {
      await open("macos", language);
      const naming = namingTheMenuBar(language);
      // The setting's name, its explanation, the one of starting hidden and
      // the Dock's, which says what holds without the icon.
      expect(naming.length).toBeGreaterThanOrEqual(4);
      expect(naming).toContain(
        i18n.t("settings.advanced.showInDock.description"),
      );
      expect(rawTextIn()).toEqual([]);
    });
    test(`${language}: not on Windows`, async () => {
      await open("windows", language);
      expect(namingTheMenuBar(language)).toEqual([]);
    });
  }
});
