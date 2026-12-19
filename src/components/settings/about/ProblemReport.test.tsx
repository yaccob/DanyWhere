// DanyWhere: "Report a Problem" on the page About. The row opens a preview
// of exactly the text that goes out; the lines are made in the core once
// per opening (`get_problem_report`,
// `src-tauri/crates/danywhere-core/src/problem_report.rs`), and the window
// takes lines out and joins what is left without asking again, so what it
// shows is what goes out at every moment; GitHub opens only once the person
// presses its button, beside the sentence that everybody can read the
// report once it is submitted; "Copy" copies the same text; once "Open
// GitHub" was pressed, the address is shown to be copied.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import React from "react";
import type { ProblemReport, ReportField, ReportLine } from "@/bindings";
import { AboutSettings } from "./AboutSettings";
import { callsOf, commandCalls, err, mockCommand } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { ipcCalls, mockIpc } from "@/test/tauri-mock";
import { expectSame } from "@/test/same";
import { isVisible, rawTextIn, visibleText } from "@/test/visible";

const LABELS: Record<ReportField, string> = {
  version: "Version",
  system: "System",
  installed: "Installed as",
  speech_model: "Speech model",
  transcribed_by: "Transcribed by",
  gpu: "GPU",
  last_notice: "Last notice",
  accessibility: "Accessibility",
  display: "Display",
};

const FORM =
  "https://github.com/yaccob/DanyWhere/issues/new?template=bug_report.yml";

const line = (
  field: ReportField,
  value: string,
  included: boolean,
): ReportLine => ({
  field,
  value,
  included,
  text: `${LABELS[field]}: ${value}`,
  query: `${field}=${encodeURIComponent(value)}`,
});

const LINES: ReportLine[] = [
  line("version", "0.10.1 (commit 4ad9ecab2c1d)", true),
  line("system", "Linux (ubuntu 24.04), x86_64", true),
  line("installed", "AppImage", true),
  line("speech_model", "Parakeet Unified English 0.6B", true),
  line("transcribed_by", "this computer, on the GPU", true),
  line("gpu", "AMD Radeon RX 7800 XT", false),
  line("last_notice", "PasteFailed (Dictation)", true),
  line("display", "Wayland, GNOME", true),
];

/** The core's report as a fake. */
const REPORT: ProblemReport = { lines: LINES, form_address: FORM };

/** What goes out with the lines `leftOut` taken out, as the core says it. */
const expected = (leftOut: ReportField[]) => {
  const kept = LINES.filter((each) => !leftOut.includes(each.field));
  return {
    text: kept.map((each) => each.text).join("\n"),
    address: FORM + kept.map((each) => `&${each.query}`).join(""),
  };
};

const opened = (): string[] =>
  ipcCalls()
    .filter((call) => call.cmd === "plugin:opener|open_url")
    .map((call) => (call.args as { url: string }).url);

const copied = (): string[] =>
  callsOf("copyToClipboard").map(([text]) => text as string);

const openReport = async () => {
  mockCommand("getProblemReport", async () => REPORT);
  await renderPage(<AboutSettings />);
  await press(screen.getByRole("button", { name: "Report a Problem…" }));
  await settle();
  return screen.getByRole("dialog", { name: "Report a Problem" });
};

const LOG_SENTENCE =
  "A log can hold paths with your user name, the addresses of the servers and providers you set up, the names of your microphone, speakers, graphics card and model files, and the identifiers of the apps you dictated into. Look through it before you attach it.";

const preview = (): string =>
  screen.getByRole("region", { name: "What goes out" }).textContent ?? "";

const checkbox = (name: string): HTMLInputElement =>
  screen.getByRole("checkbox", {
    name: new RegExp(`^${name}`),
  }) as HTMLInputElement;

describe("About: Report a Problem", () => {
  test("the page has a row whose button opens the preview, and nothing else happens", async () => {
    mockCommand("getProblemReport", async () => REPORT);
    await renderPage(<AboutSettings />);

    expect(visibleText()).toContain("Report a Problem");
    expect(callsOf("getProblemReport")).toEqual([]);
    expectSame(screen.queryByRole("dialog"), null);

    await press(screen.getByRole("button", { name: "Report a Problem…" }));
    await settle();

    expect(
      screen.getByRole("dialog", { name: "Report a Problem" }),
    ).toBeTruthy();
    expect(callsOf("getProblemReport")).toEqual([[null]]);
    expect(rawTextIn()).toEqual([]);
  });

  test("the preview shows exactly the text that goes out", async () => {
    await openReport();

    expect(preview()).toBe(expected(["gpu"]).text);
  });

  test("each line is named in the person's language and shows its value; the GPU's is shown but taken out", async () => {
    await openReport();

    for (const line of LINES) {
      const box = checkbox(LABELS[line.field]);
      expect(box.checked).toBe(line.included);
      expect(visibleText()).toContain(line.value);
    }
    expect(preview()).not.toContain("Radeon");
  });

  test("a line taken out is in neither the preview, the address nor the copy", async () => {
    await openReport();

    await press(checkbox("System"));

    expect(checkbox("System").checked).toBe(false);
    expect(preview()).not.toContain("ubuntu");

    await press(screen.getByRole("button", { name: "Copy" }));
    await press(screen.getByRole("button", { name: "Open GitHub" }));

    expect(copied()).toHaveLength(1);
    expect(copied()[0]).not.toContain("ubuntu");
    expect(opened()).toHaveLength(1);
    expect(opened()[0]).not.toContain("ubuntu");
    expect(opened()[0]).not.toContain("system=");
  });

  test("a line put back in goes out again", async () => {
    await openReport();

    await press(checkbox("GPU"));

    expect(preview()).toContain("GPU: AMD Radeon RX 7800 XT");
  });

  test("preview, address and copy hold the same", async () => {
    await openReport();
    await press(checkbox("Last notice"));
    const out = expected(["gpu", "last_notice"]);

    await press(screen.getByRole("button", { name: "Copy" }));
    await press(screen.getByRole("button", { name: "Open GitHub" }));

    expect(preview()).toBe(out.text);
    expect(copied()).toEqual([out.text]);
    expect(opened()).toEqual([out.address]);
  });

  test("nothing goes out before the person presses a button", async () => {
    await openReport();
    await press(checkbox("System"));
    await press(checkbox("GPU"));
    await settle();

    expect(opened()).toEqual([]);
    expect(copied()).toEqual([]);
    expect(
      commandCalls()
        .map((call) => call.command)
        .filter(
          (name) => name !== "getProblemReport" && name !== "getAppSettings",
        ),
    ).not.toContain("copyToClipboard");
  });

  test("the sentence that everybody can read it stands beside the button that opens GitHub", async () => {
    const dialog = await openReport();

    const github = within(dialog).getByRole("button", { name: "Open GitHub" });
    const sentence = within(dialog).getByText(
      "Everybody can read this report once you submit it on GitHub.",
    );
    expect(isVisible(sentence)).toBe(true);
    expectSame(sentence.parentElement, github.parentElement);
    // Not in small print: the text of the dialog, not a footnote's.
    expect(sentence.className).not.toContain("text-xs");
  });

  test("Copy says so once the text is on the clipboard", async () => {
    await openReport();

    await press(screen.getByRole("button", { name: "Copy" }));

    expect(screen.getByRole("status").textContent).toContain(
      "The report is on the clipboard.",
    );
  });

  test("Show Log Folder opens it, with the sentence to look through the log first", async () => {
    await openReport();

    expect(visibleText()).toContain(LOG_SENTENCE);
    await press(screen.getByRole("button", { name: "Show Log Folder" }));

    expect(callsOf("openLogDir")).toEqual([[]]);
    expect(opened()).toEqual([]);
  });

  test("where no browser opens, the address is shown to be copied", async () => {
    mockIpc("plugin:opener|open_url", () => {
      throw new Error("no browser");
    });
    await openReport();

    await press(screen.getByRole("button", { name: "Open GitHub" }));
    await settle();

    const field = screen.getByRole("textbox", {
      name: "Address of the report",
    }) as HTMLInputElement;
    expect(field.value).toBe(expected(["gpu"]).address);
    expect(field.readOnly).toBe(true);
    await press(screen.getByRole("button", { name: "Copy Address" }));
    expect(copied()).toEqual([expected(["gpu"]).address]);
  });

  test("where the launcher says it opened and no browser came (Linux without one), the address is there to be copied all the same", async () => {
    // xdg-open is found and started, so the opener answers ok, but it ends
    // without a browser: nothing tells the window.
    await openReport();

    await press(screen.getByRole("button", { name: "Open GitHub" }));
    await settle();

    expect(opened()).toEqual([expected(["gpu"]).address]);
    expect(visibleText()).toContain(
      "If no browser opened, open this address in one yourself:",
    );
    const field = screen.getByRole("textbox", {
      name: "Address of the report",
    }) as HTMLInputElement;
    expect(field.value).toBe(expected(["gpu"]).address);
    await press(screen.getByRole("button", { name: "Copy Address" }));
    expect(copied()).toEqual([expected(["gpu"]).address]);
  });

  test("the address shown after Open GitHub follows a line taken out afterwards", async () => {
    await openReport();
    await press(screen.getByRole("button", { name: "Open GitHub" }));
    await settle();

    await press(checkbox("System"));

    const field = screen.getByRole("textbox", {
      name: "Address of the report",
    }) as HTMLInputElement;
    expect(field.value).toBe(expected(["gpu", "system"]).address);
    expect(field.value).not.toContain("system=");
  });

  test("Cancel and Escape close it without sending anything", async () => {
    await openReport();
    await press(screen.getByRole("button", { name: "Cancel" }));
    expectSame(screen.queryByRole("dialog"), null);

    await press(screen.getByRole("button", { name: "Report a Problem…" }));
    await settle();
    await act(async () => {
      fireEvent.keyDown(document, { key: "Escape" });
    });
    expectSame(screen.queryByRole("dialog"), null);
    expect(opened()).toEqual([]);
    expect(copied()).toEqual([]);
  });

  test("the lines that go out stay English in another language, their names don't", async () => {
    await switchTestLanguage("de");
    mockCommand("getProblemReport", async () => REPORT);
    await renderPage(<AboutSettings />);
    await press(screen.getByRole("button", { name: "Problem melden …" }));
    await settle();

    const shown = screen.getByRole("region", { name: "Was hinausgeht" });
    expect(shown.textContent).toBe(expected(["gpu"]).text);
    expect(shown.getAttribute("lang")).toBe("en");
    expect(shown.getAttribute("dir")).toBe("ltr");
    expect(
      screen.getByRole("checkbox", { name: /^Installiert als/ }),
    ).toBeTruthy();
    expect(visibleText()).toContain(
      "Jeder kann diesen Bericht lesen, sobald du ihn auf GitHub absendest.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("a line taken out and GitHub opened at once: the line doesn't go", async () => {
    await openReport();

    // No await between: the press on Open GitHub comes before anything
    // else could answer.
    await act(async () => {
      fireEvent.click(checkbox("System"));
      fireEvent.click(screen.getByRole("button", { name: "Open GitHub" }));
      fireEvent.click(screen.getByRole("button", { name: "Copy" }));
    });
    await settle();

    expect(opened()).toEqual([expected(["gpu", "system"]).address]);
    expect(copied()).toEqual([expected(["gpu", "system"]).text]);
    // The lines were gathered once; taking one out asks nobody.
    expect(callsOf("getProblemReport")).toEqual([[null]]);
  });

  test("two lines taken out one right after the other are both out", async () => {
    await openReport();

    await act(async () => {
      fireEvent.click(checkbox("System"));
      fireEvent.click(checkbox("Installed as"));
    });
    await press(screen.getByRole("button", { name: "Open GitHub" }));

    const out = expected(["gpu", "system", "installed"]);
    expect(preview()).toBe(out.text);
    expect(opened()).toEqual([out.address]);
  });

  test("while the details are gathered the dialog says so, and nothing can go out yet", async () => {
    let answer: (report: ProblemReport) => void = () => {};
    mockCommand(
      "getProblemReport",
      () => new Promise<ProblemReport>((resolve) => (answer = resolve)),
    );
    await renderPage(<AboutSettings />);
    await press(screen.getByRole("button", { name: "Report a Problem…" }));

    expect(visibleText()).toContain("Gathering the details…");
    const github = screen.getByRole("button", {
      name: "Open GitHub",
    }) as HTMLButtonElement;
    expect(github.disabled).toBe(true);
    expect(
      (screen.getByRole("button", { name: "Copy" }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);

    await act(async () => answer(REPORT));
    await settle();

    expect(visibleText()).not.toContain("Gathering the details…");
    expect(preview()).toBe(expected(["gpu"]).text);
    expect(github.disabled).toBe(false);
  });

  test("where the details can't be gathered the dialog says so instead of staying empty", async () => {
    mockCommand("getProblemReport", async () => {
      throw new Error("the helper hung");
    });
    await renderPage(<AboutSettings />);
    await press(screen.getByRole("button", { name: "Report a Problem…" }));
    await settle();

    expect(visibleText()).toContain(
      "The details couldn't be gathered. Close this and try again, or report the problem through View on GitHub.",
    );
    expect(visibleText()).not.toContain("Gathering the details…");
    expect(rawTextIn()).toEqual([]);
  });

  test("Copy is offered for whoever has no GitHub account", async () => {
    await openReport();

    expect(visibleText()).toContain(
      "No GitHub account? Copy the report and give it to somebody who has one: they can report the problem for you.",
    );
  });

  test("a log folder that doesn't open says so", async () => {
    mockCommand("openLogDir", async () => err("no file manager"));
    await openReport();

    await press(screen.getByRole("button", { name: "Show Log Folder" }));

    expect(screen.getByRole("status").textContent).toContain(
      "The log folder couldn't be opened.",
    );
  });
});

describe("a copy refused for a restart", () => {
  test("says so once, not as a toast and in the dialog too", async () => {
    const { raisedNotices } = await import("@/test/render");
    await openReport();
    mockCommand("copyToClipboard", async () => err("restarting-for-update"));
    const sentence =
      "DanyWhere starts again in a moment. Nothing was copied: copy again once it is back.";
    await press(screen.getByRole("button", { name: "Copy" }));
    const inDialog = visibleText().split(sentence).length - 1;
    const toasts = raisedNotices().filter((n) => n === sentence).length;
    expect({ inDialog, toasts, said: inDialog + toasts }).toEqual({
      inDialog,
      toasts,
      said: 1,
    });
  });
});
