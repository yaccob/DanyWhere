// DanyWhere: the bar shown while macOS Secure Input blocks shortcuts. Its
// "How to fix" opens DanyWhere's own manual, never another project's
// documentation: on the settings window's manual page, or, where nothing
// can show that page, the same chapter of the manual's website.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import type { SecureInputStatus } from "@/bindings";
import { OpenManualProvider } from "@/hooks/useOpenManual";
import { MANUAL_PAGES } from "@/lib/manual";
import { mockCommand } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
import { ipcCalls } from "@/test/tauri-mock";
import SecureInputWarning from "./SecureInputWarning";

/** Secure Input held for a while by Terminal, one shortcut dead. */
const BLOCKED: SecureInputStatus = {
  enabled: true,
  sustained: true,
  culprit_pid: 4242,
  culprit_name: "Terminal",
  fallback_active: true,
  covered_bindings: [],
  degraded_bindings: [],
  uncovered_bindings: ["transcribe"],
  recorder_blocked: false,
};

/** The addresses the default browser was asked to open. */
const openedInBrowser = (): string[] =>
  ipcCalls()
    .filter((call) => call.cmd === "plugin:opener|open_url")
    .map((call) => (call.args as { url: string }).url);

const renderBar = async (openManual?: (page?: string) => void) => {
  mockCommand("getSecureInputStatus", async () => BLOCKED);
  const bar = <SecureInputWarning />;
  await renderPage(
    openManual ? (
      <OpenManualProvider value={openManual}>{bar}</OpenManualProvider>
    ) : (
      bar
    ),
  );
};

describe("the Secure Input bar's How to fix", () => {
  test("shows the manual's chapter on the settings window's manual page", async () => {
    const shown: (string | undefined)[] = [];
    await renderBar((page) => shown.push(page));
    expect(
      screen.getByText("Terminal may be blocking 1 shortcut"),
    ).toBeTruthy();

    await press(screen.getByRole("button", { name: "How to fix" }));

    expect(shown).toEqual([MANUAL_PAGES.secureInput]);
    expect(openedInBrowser()).toEqual([]);
  });

  test("without a manual page it opens the chapter on the manual's website", async () => {
    await renderBar();

    await press(screen.getByRole("button", { name: "How to fix" }));

    expect(openedInBrowser()).toEqual([
      "https://yaccob.github.io/DanyWhere/troubleshooting/secure-input/",
    ]);
  });

  test("in German the website's German chapter", async () => {
    await switchTestLanguage("de");
    await renderBar();

    await press(screen.getByRole("button", { name: "So behebst du das" }));

    expect(openedInBrowser()).toEqual([
      "https://yaccob.github.io/DanyWhere/de/troubleshooting/secure-input/",
    ]);
  });
});
