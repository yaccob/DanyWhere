// DanyWhere: the notice "Server Didn't Transcribe" (a DanyWhere server set
// in the settings didn't answer or couldn't run a recording, and this
// computer transcribed instead) offers the way to the page Server, where
// the reason and the settings are (sidecar
// qa/2026-12-08_1220_auftrag-server-seite-verlauf-und-menue-bauen.md). The
// tray's line about the server asks the window for the same page.
import { describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import type { Notice } from "@/bindings";
import type { NavLocation } from "@/lib/navigation";
import { useNoticeStore } from "@/stores/noticeStore";
import {
  listenForPageRequests,
  useNavigationRequest,
} from "@/stores/navigationRequestStore";
import { emitEvent } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { NoticePanel } from "./NoticePanel";

const SERVER_PAGE: NavLocation = { kind: "application", page: "server" };

const serverDidNotTranscribe: Notice = {
  code: "ServerDidNotTranscribe",
  level: "warning",
  source: "model",
  detail: null,
};

const showToast = async (shown: Notice) => {
  await renderPage(<NoticePanel />);
  await act(async () => {
    useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
  });
};

const button = (name: string) => screen.queryByRole("button", { name });

describe("the notice that the server didn't transcribe", () => {
  test("says what happened, and its button opens the page Server", async () => {
    await showToast(serverDidNotTranscribe);
    const toast = visibleText();
    expect(toast).toContain("Server Didn't Transcribe");
    expect(toast).toContain(
      "The DanyWhere server didn't answer or couldn't do it, so this computer transcribed instead.",
    );
    expect(useNavigationRequest.getState().requested).toBeNull();

    const open = button("Open Server Settings");
    expect(open === null).toBe(false);
    await press(open!);
    expect(useNavigationRequest.getState().requested).toEqual(SERVER_PAGE);
    expect(rawTextIn()).toEqual([]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await showToast(serverDidNotTranscribe);
    expect(visibleText()).toContain("Server hat nicht transkribiert");
    const open = button("Server-Einstellungen öffnen");
    expect(open === null).toBe(false);
    await press(open!);
    expect(useNavigationRequest.getState().requested).toEqual(SERVER_PAGE);
    expect(rawTextIn()).toEqual([]);
  });

  test("another notice about the model has no such button", async () => {
    await showToast({
      code: "ModelLoadFailed",
      level: "error",
      source: "model",
      detail: null,
    });
    expect(button("Open Server Settings")).toBeNull();
  });
});

describe("a page asked for from outside the window", () => {
  test("the tray's line about the server asks for the page Server, and the window is told", async () => {
    const unlisten = await listenForPageRequests();
    expect(useNavigationRequest.getState().requested).toBeNull();
    await act(async () => {
      emitEvent("showSettingsPage", { page: "server" });
    });
    await settle();
    expect(useNavigationRequest.getState().requested).toEqual(SERVER_PAGE);

    // Once nobody listens any more, a request changes nothing.
    useNavigationRequest.getState().done();
    unlisten();
    await act(async () => {
      emitEvent("showSettingsPage", { page: "server" });
    });
    expect(useNavigationRequest.getState().requested).toBeNull();
  });
});
