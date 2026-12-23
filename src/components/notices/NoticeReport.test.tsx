// DanyWhere: a notice whose fault is the app's, which the person can do
// nothing about, offers "Report a Problem…" in its panel (the user's
// decision: only there, as a second step). It opens the same preview as the
// page About, asked for exactly that notice by its code and source, never
// its detail, also when another notice came meanwhile. A notice the person
// can put right offers nothing; the overlay offers nothing; the same fault
// again offers the same one link, without a second row or a count.
import { describe, expect, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import type {
  Notice,
  NoticeAsked,
  NoticeCause,
  NoticeCode,
  NoticeSource,
  ProblemReport,
} from "@/bindings";
import { notify, useNoticeStore } from "@/stores/noticeStore";
import { callsOf, emitEvent, mockCommand } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";
import RecordingOverlay from "@/overlay/RecordingOverlay";
import { NoticePanel } from "./NoticePanel";

const LINK = "Report a Problem…";

const notice = (
  code: NoticeCode,
  source: NoticeSource,
  cause: NoticeCause,
  detail: string | null = null,
): Notice => ({ code, level: "error", source, detail, cause });

/** The settings file couldn't be read: the app's fault. */
const RESET = notice(
  "SettingsReset",
  "settingsfile",
  "app",
  "/home/erika/.config/DanyWhere/settings_store.json.unreadable sk-test-4f9a",
);
/** No microphone: the person's to put right. */
const NO_MICROPHONE = notice("NoMicrophone", "dictation", "person");

/** The core's report as a fake: its last line names the notice asked. */
const reportFor = (asked: NoticeAsked | null): ProblemReport => {
  const value = !asked
    ? "none"
    : asked.kind === "window"
      ? `${asked.fault} (window)`
      : `${asked.code} (${asked.source})`;
  return {
    lines: [
      {
        field: "last_notice",
        value,
        included: true,
        text: `Last notice: ${value}`,
        query: `last_notice=${encodeURIComponent(value)}`,
      },
    ],
    form_address:
      "https://github.com/yaccob/DanyWhere/issues/new?template=bug_report.yml",
  };
};

/** The panel open with `notices`, newest first. */
const showPanel = async (...notices: Notice[]) => {
  mockCommand("getProblemReport", async (asked) => reportFor(asked));
  await renderPage(<NoticePanel />);
  await act(async () => {
    useNoticeStore.setState({ notices, panelOpen: true });
  });
};

const links = () => screen.queryAllByRole("button", { name: LINK });

/** The row whose title is `title`. */
const rowOf = (title: string): HTMLElement => {
  const heading = screen.getByText(title);
  const row = heading.closest("[data-notice-row]");
  if (!(row instanceof HTMLElement)) throw new Error(`no row for ${title}`);
  return row;
};

describe("Report a Problem from a notice", () => {
  test("only a fault of the app offers it", async () => {
    await showPanel(NO_MICROPHONE, RESET);
    expect(links()).toHaveLength(1);
    expect(
      within(rowOf("Settings Reset")).queryAllByRole("button", { name: LINK }),
    ).toHaveLength(1);
    expect(
      within(rowOf("No Microphone Found")).queryAllByRole("button", {
        name: LINK,
      }),
    ).toHaveLength(0);
    expect(rawTextIn()).toEqual([]);
  });

  test("a notice the person can put right offers nothing", async () => {
    await showPanel(NO_MICROPHONE);
    expect(links()).toHaveLength(0);
    expect(visibleText()).not.toContain("Report a Problem");
  });

  test("opens the preview for exactly that notice, without its detail, whatever came since", async () => {
    // The fault came first, a newer error after it.
    const newer = notice(
      "DictationInterrupted",
      "dictation",
      "app",
      "Quarterly report.docx 10.0.0.7",
    );
    await showPanel(newer, RESET);
    await press(
      within(rowOf("Settings Reset")).getByRole("button", { name: LINK }),
    );
    await settle();

    expect(callsOf("getProblemReport")).toEqual([
      [{ kind: "notice", code: "SettingsReset", source: "settingsfile" }],
    ]);
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByRole("region").textContent).toBe(
      "Last notice: SettingsReset (settingsfile)",
    );
    const sent = JSON.stringify(callsOf("getProblemReport"));
    for (const secret of ["erika", "sk-test", "Quarterly", "10.0.0.7"]) {
      expect(sent).not.toContain(secret);
    }
    // The card gives way to the dialog.
    expect(useNoticeStore.getState().panelOpen).toBe(false);
  });

  test("a newer notice raised while the preview is open changes nothing in it", async () => {
    await showPanel(RESET);
    await press(screen.getByRole("button", { name: LINK }));
    await settle();
    await act(async () => {
      useNoticeStore.setState({
        notices: [notice("HistoryNotSaved", "dictation", "app"), RESET],
      });
    });
    await settle();
    expect(callsOf("getProblemReport")).toHaveLength(1);
    expect(
      within(screen.getByRole("dialog")).getByRole("region").textContent,
    ).toBe("Last notice: SettingsReset (settingsfile)");
  });

  test("is a button for the keyboard, described by its notice for a screen reader", async () => {
    await showPanel(RESET);
    const [link] = links();
    expect(link.tagName).toBe("BUTTON");
    expect(link.getAttribute("type")).toBe("button");
    link.focus();
    expectSame(document.activeElement, link);
    const describedBy = link.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(describedBy)?.textContent).toBe(
      "Settings Reset",
    );
  });

  test("the same fault again offers the same one link, without a count", async () => {
    mockCommand("getProblemReport", async (asked) => reportFor(asked));
    await renderPage(<NoticePanel />);
    await act(async () => {
      await useNoticeStore.getState().initialize();
    });
    for (let again = 0; again < 3; again++) {
      await act(async () => {
        emitEvent("noticesChanged", {
          notices: [RESET],
          raised: RESET,
          tell_in: "main",
        });
      });
    }
    await settle();
    expect(links()).toHaveLength(1);
    expect(document.querySelectorAll("[data-notice-row]")).toHaveLength(1);
    expect(visibleText()).not.toMatch(/[×x]\s?3|\(3\)/);
    expect(useNoticeStore.getState().toasts).toEqual(["settingsfile"]);
  });

  test("says it in German", async () => {
    await switchTestLanguage("de");
    await showPanel(RESET);
    expect(
      screen.queryAllByRole("button", { name: "Problem melden …" }),
    ).toHaveLength(1);
    expect(rawTextIn()).toEqual([]);
  });
});

describe("Report a Problem from a message of the window", () => {
  test("only a fault of the app offers it, for its fault and never its detail", async () => {
    mockCommand("getProblemReport", async (asked) => reportFor(asked));
    await renderPage(<NoticePanel />);
    await act(async () => {
      // Open first, so the messages show as the open list, not as toasts.
      useNoticeStore.setState({ panelOpen: true });
      notify({
        cause: "person",
        title: "This key is already used by another shortcut",
      });
      notify({
        cause: { app: "HistoryNotChanged" },
        title: "Couldn't delete the entry",
        detail: "database is locked: /home/erika/history.db sk-test-4f9a",
      });
    });
    expect(links()).toHaveLength(1);
    expect(
      within(
        rowOf("This key is already used by another shortcut"),
      ).queryAllByRole("button", { name: LINK }),
    ).toHaveLength(0);
    await press(
      within(rowOf("Couldn't delete the entry")).getByRole("button", {
        name: LINK,
      }),
    );
    await settle();
    expect(callsOf("getProblemReport")).toEqual([
      [{ kind: "window", fault: "HistoryNotChanged" }],
    ]);
    expect(
      within(screen.getByRole("dialog")).getByRole("region").textContent,
    ).toBe("Last notice: HistoryNotChanged (window)");
    const sent = JSON.stringify(callsOf("getProblemReport"));
    for (const secret of ["erika", "sk-test", "database"]) {
      expect(sent).not.toContain(secret);
    }
  });

  test("a message the person can put right offers nothing", async () => {
    await renderPage(<NoticePanel />);
    await act(async () => {
      notify({ cause: "person", title: "Couldn't check for updates" });
    });
    expect(links()).toHaveLength(0);
  });
});

describe("the overlay", () => {
  test("offers no report, also for a fault of the app", async () => {
    render(<RecordingOverlay />);
    await settle();
    const fault = notice("DictationInterrupted", "dictation", "app");
    await act(async () => {
      emitEvent("overlayNotice", fault);
      emitEvent("showOverlay", "notice");
    });
    await settle();
    expect(visibleText()).toContain("Dictation");
    expect(visibleText()).not.toContain("Report");
    expect(screen.queryAllByRole("button", { name: LINK })).toHaveLength(0);
  });
});
