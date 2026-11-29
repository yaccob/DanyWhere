// DanyWhere: the onboarding's "Linux setup guide" on Linux. It opens the
// chapter of DanyWhere's own manual, on the manual's website (onboarding has
// no manual page of its own), in the interface's language where the manual
// has it; never another project's documentation.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
import { ipcCalls, setOsType } from "@/test/tauri-mock";
import { LinuxGuide } from "./LinuxGuide";

/** The addresses the default browser was asked to open. */
const openedInBrowser = (): string[] =>
  ipcCalls()
    .filter((call) => call.cmd === "plugin:opener|open_url")
    .map((call) => (call.args as { url: string }).url);

describe("the onboarding's Linux setup guide", () => {
  test("opens the manual's Linux chapter on its website", async () => {
    setOsType("linux");
    await renderPage(<LinuxGuide i18nKey="onboarding.linux.tryIt" />);

    await press(screen.getByText("Linux setup guide"));

    expect(openedInBrowser()).toEqual([
      "https://yaccob.github.io/DanyWhere/troubleshooting/linux/",
    ]);
  });

  test("in French the French chapter", async () => {
    setOsType("linux");
    await switchTestLanguage("fr");
    await renderPage(<LinuxGuide i18nKey="onboarding.linux.done" />);

    await press(screen.getByText("Guide de configuration Linux"));

    expect(openedInBrowser()).toEqual([
      "https://yaccob.github.io/DanyWhere/fr/troubleshooting/linux/",
    ]);
  });

  test("in a language the manual lacks the English chapter", async () => {
    setOsType("linux");
    await switchTestLanguage("ja");
    await renderPage(<LinuxGuide i18nKey="onboarding.linux.tryIt" />);

    await press(screen.getByRole("button"));

    expect(openedInBrowser()).toEqual([
      "https://yaccob.github.io/DanyWhere/troubleshooting/linux/",
    ]);
  });
});
