// DanyWhere: "Restart Now" in the notice "New version installed": the
// person asks for the restart into the version Homebrew, apt or dnf put in
// DanyWhere's place, sees what it still waits for and, before pressing,
// what it would lose (`updates::replaced::RestartNow`).
import { describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import type { Notice, NoticeCode, RestartNow } from "@/bindings";
import { useNoticeStore } from "@/stores/noticeStore";
import { callsOf, emitEvent, mockCommand } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
import { expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";
import { NoticePanel } from "./NoticePanel";

const notice = (code: NoticeCode, detail: string | null): Notice => ({
  code,
  level: "warning",
  source: "replaced",
  detail,
  cause: "person",
});

const offered = (unsaved_text = false): RestartNow => ({
  state: "offered",
  version: "0.12.0",
  unsaved_text,
});

/** The panel with `shown` as a toast, the backend answering `now`. */
const show = async (shown: Notice, now: RestartNow) => {
  mockCommand("getRestartNow", async () => now);
  await renderPage(<NoticePanel />);
  await act(async () => {
    useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
  });
};

const button = () => screen.queryByRole("button", { name: "Restart Now" });

describe("Restart Now in the notice that a new version waits", () => {
  test("restarts once, however often it is pressed", async () => {
    await show(notice("PackageReplaced", "0.12.0"), offered());
    const found = button();
    expect(found).not.toBeNull();
    expect(found!.tagName).toBe("BUTTON");
    expect(callsOf("restartNow")).toHaveLength(0);
    await press(found!);
    await press(found!);
    expect(callsOf("restartNow")).toHaveLength(1);
    expect(found!.getAttribute("aria-disabled")).toBe("true");
    expect(rawTextIn()).toEqual([]);
  });

  test("describes itself by the notice's title for a screen reader", async () => {
    await show(notice("PackageReplaced", "0.12.0"), offered());
    const described = button()!.getAttribute("aria-describedby") ?? "";
    const title = document.getElementById(described.split(" ")[0]);
    expect(title?.textContent).toBe("New Version Installed");
  });

  test("names what is typed or begun and not saved, which a restart loses", async () => {
    await show(notice("PackageReplaced", "0.12.0"), offered(true));
    const lost =
      "Anything typed or begun in DanyWhere's windows and not saved will be lost.";
    expect(visibleText()).toContain(lost);
    const described = button()!.getAttribute("aria-describedby") ?? "";
    const named = described
      .split(" ")
      .map((id) => document.getElementById(id)?.textContent);
    expect(named).toEqual(["New Version Installed", lost]);
    // Saved meanwhile: no more word of it.
    await act(async () => emitEvent("restartNowChanged", offered(false)));
    expect(visibleText()).not.toContain(lost);
  });

  test("says what it waits for once pressed, as it changes", async () => {
    await show(notice("PackageReplaced", "0.12.0"), offered());
    await press(button()!);
    await act(async () =>
      emitEvent("restartNowChanged", {
        state: "waiting",
        version: "0.12.0",
        waits_for: ["dictation", "download"],
        unsaved_text: false,
      }),
    );
    expectSame(button(), null);
    const status = screen.getByRole("status", {
      name: (_, element) => element.closest("[data-notice-row]") !== null,
    });
    expect(status.textContent).toBe(
      "Restarts as soon as this is over: the dictation and the download.",
    );
    await act(async () =>
      emitEvent("restartNowChanged", {
        state: "waiting",
        version: "0.12.0",
        waits_for: ["work"],
        unsaved_text: false,
      }),
    );
    expect(visibleText()).toContain(
      "Restarts as soon as this is over: a History job.",
    );
    await act(async () =>
      emitEvent("restartNowChanged", {
        state: "restarting",
        version: "0.12.0",
      }),
    );
    expect(visibleText()).toContain("Restarting…");
    expect(rawTextIn()).toEqual([]);
  });

  test("names each kind of work it waits for", async () => {
    await show(notice("PackageReplaced", "0.12.0"), {
      state: "waiting",
      version: "0.12.0",
      waits_for: [
        "context_keys",
        "typed_keys",
        "clipboard",
        "copy",
        "notice",
        "update",
        "history_clear",
      ],
      unsaved_text: true,
    });
    const text = visibleText();
    expect(text).toContain(
      "Restarts as soon as this is over: adding a piece, the keys typed during the dictation, giving back the clipboard, a copy, a notice waiting for the overlay, DanyWhere's own update, and deleting from History.",
    );
    expect(text).toContain(
      "Anything typed or begun in DanyWhere's windows and not saved will be lost.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("says it in German", async () => {
    await switchTestLanguage("de");
    await show(notice("PackageReplaced", "0.12.0"), offered(true));
    expect(
      screen.queryByRole("button", { name: "Jetzt neu starten" }),
    ).not.toBeNull();
    expect(visibleText()).toContain(
      "In den Fenstern von DanyWhere Getipptes oder Begonnenes, das nicht gespeichert ist, geht verloren.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

describe("Restart Now never shows without its notice", () => {
  test("not in the notice that DanyWhere doesn't restart by itself", async () => {
    await show(notice("PackageReplacedNoRestart", "0.12.0"), offered());
    expect(visibleText()).toContain("Open DanyWhere Again");
    expectSame(button(), null);
    expect(callsOf("getRestartNow")).toHaveLength(0);
  });

  test("not in another notice", async () => {
    await show(
      { ...notice("UpdateAvailable", "0.12.0"), source: "update" },
      offered(),
    );
    expectSame(button(), null);
  });

  test("not where the backend offers none", async () => {
    await show(notice("PackageReplaced", "0.12.0"), { state: "not_offered" });
    expect(visibleText()).toContain("New Version Installed");
    expectSame(button(), null);
  });

  test("gone once the backend offers it no more", async () => {
    await show(notice("PackageReplaced", "0.12.0"), offered());
    expect(button()).not.toBeNull();
    await act(async () =>
      emitEvent("restartNowChanged", { state: "not_offered" }),
    );
    expectSame(button(), null);
  });
});
