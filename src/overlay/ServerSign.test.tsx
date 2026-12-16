// DanyWhere: the overlay's sign that a dictation's audio goes to a server
// (`danywhere_core::server_sign`): a cloud from the recording's first
// moment, last in the pill's segment, with the tray's line as its tooltip
// and accessible name; nothing while this computer transcribes.
import { describe, expect, test } from "bun:test";
import { act, render } from "@testing-library/react";
import React from "react";
import RecordingOverlay from "./RecordingOverlay";
import type { ServerSign } from "@/bindings";
import {
  emitEvent,
  type EventName,
  type PayloadOf,
} from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { expectSame } from "@/test/same";

const send = async <K extends EventName>(event: K, payload: PayloadOf<K>) => {
  await act(async () => {
    emitEvent(event, payload);
  });
  await settle();
};

/** What the backend tells the overlay of the server, as the dictation
 * starts and on every change after. */
const told = async (sign: ServerSign | null) => {
  await act(async () => {
    emitEvent("serverSignChanged", {
      sign,
      text: { sent: null, with_audio: null, along: null },
    });
  });
  await settle();
};

/** The overlay as a recording starts: its sign first, as the backend
 * sends it with the dictation's profile, then the pill. */
const recording = async (sign: ServerSign | null, state = "recording") => {
  render(<RecordingOverlay />);
  await settle();
  await told(sign);
  await send("showOverlay", state);
};

const cloud = () => document.querySelector<HTMLElement>(".ssrv");
const card = () => document.querySelector<HTMLElement>(".scard");

const ANOTHER: ServerSign = { kind: "server", name: "api.example.net" };
const OWN: ServerSign = { kind: "danywhere_server" };
const WAITING: ServerSign = {
  kind: "waiting",
  reason: "unreachable",
  sent: false,
};

describe("the sign of the server a dictation goes to", () => {
  test("shows nothing, and leaves no gap, on this computer", async () => {
    await recording(null);
    expectSame(cloud(), null);
    expectSame(document.querySelector(".sprofile"), null);
    expect(card()!.style.width).toBe("");
  });

  test("shows a cloud for a server, named as the tray names it", async () => {
    await recording(ANOTHER);
    expect(cloud()).not.toBeNull();
    expect(cloud()!.querySelector("svg")).not.toBeNull();
    expect(cloud()!.getAttribute("role")).toBe("img");
    expect(cloud()!.getAttribute("aria-label")).toBe(
      "Server api.example.net transcribes",
    );
    expect(cloud()!.getAttribute("title")).toBe(
      "Server api.example.net transcribes",
    );
    expect(cloud()!.classList.contains("off")).toBe(false);
  });

  test("names DanyWhere's own server as such", async () => {
    await recording(OWN);
    expect(cloud()!.getAttribute("aria-label")).toBe(
      "Dictation via DanyWhere's server",
    );
    expect(cloud()!.getAttribute("title")).toBe(
      "Dictation via DanyWhere's server",
    );
  });

  test("goes when this computer takes the recording over", async () => {
    await recording(ANOTHER);
    expect(cloud()).not.toBeNull();
    await told(null);
    expectSame(cloud(), null);
    expectSame(document.querySelector(".sprofile"), null);
  });

  test("comes when the server takes the recording during it", async () => {
    await recording(null);
    expectSame(cloud(), null);
    await told(OWN);
    expect(cloud()).not.toBeNull();
  });

  test("is crossed out while the recording waits in History", async () => {
    await recording(ANOTHER);
    await told(WAITING);
    expect(cloud()!.classList.contains("off")).toBe(true);
    expect(cloud()!.getAttribute("aria-label")).toBe(
      "⚠ Server can't be reached: dictations wait in History",
    );
    await told({ kind: "waiting", reason: "sign_in_expired", sent: false });
    expect(cloud()!.getAttribute("title")).toBe(
      "⚠ Server sign-in expired: dictations wait in History",
    );
    await told({ kind: "waiting", reason: "not_unlocked", sent: false });
    expect(cloud()!.getAttribute("title")).toBe(
      "⚠ Not let in by the server: dictations wait in History",
    );
    await told({ kind: "waiting", reason: "busy", sent: false });
    expect(cloud()!.getAttribute("title")).toBe(
      "⚠ Server busy: dictations wait in History",
    );
    await told(ANOTHER);
    expect(cloud()!.classList.contains("off")).toBe(false);
  });

  test("says it in the app's language", async () => {
    await switchTestLanguage("de");
    await recording(ANOTHER);
    expect(cloud()!.getAttribute("aria-label")).toBe(
      "Server api.example.net transkribiert",
    );
  });

  test("stands last, after the keys that wait", async () => {
    await recording(ANOTHER);
    await send("overlayDictationContext", true);
    await act(async () => {
      emitEvent("waitingKeysChanged", { keys: 3 });
    });
    await settle();
    const segment = document.querySelector(".sprofile")!;
    expectSame(segment.lastElementChild, cloud());
    expectSame(document.querySelector(".skeys")!.nextElementSibling, cloud());
  });

  test("stands alone after the separator without other signs", async () => {
    await recording(ANOTHER);
    expectSame(document.querySelector(".ssep")!.nextElementSibling, cloud());
  });

  test("widens the pill by its room and no more", async () => {
    await recording(null);
    // Wider than the resting pill already.
    await send("overlayDictationContext", true);
    await act(async () => {
      emitEvent("waitingKeysChanged", { keys: 3 });
    });
    await settle();
    const without = parseFloat(card()!.style.width);
    await told(ANOTHER);
    expect(parseFloat(card()!.style.width)).toBe(without + 20);
  });

  test("stays while the dictation is transcribed and post-processed", async () => {
    await recording(ANOTHER);
    await send("showOverlay", "transcribing");
    expect(cloud()).not.toBeNull();
    await send("showOverlay", "processing");
    expect(cloud()).not.toBeNull();
  });

  test("shows in the Live look, recording and working", async () => {
    await recording(ANOTHER, "streaming");
    expect(document.querySelector(".scard .sbase .ssrv")).not.toBeNull();
    await act(async () => {
      emitEvent("streamPhaseEvent", { phase: "working", kind: "transcribing" });
    });
    await settle();
    expect(cloud()).not.toBeNull();
  });

  test("shows while a spoken instruction is recorded", async () => {
    await recording(ANOTHER);
    await send("overlayDictationInstruction", {
      textReady: false,
      heard: null,
    });
    expect(document.querySelector(".sinstr .ssrv")).not.toBeNull();
  });

  test("adds no visible text", async () => {
    await recording(ANOTHER);
    expect(visibleText()).toBe("");
    expect(rawTextIn()).toEqual([]);
  });

  test("keeps its place in a right-to-left language", async () => {
    await switchTestLanguage("he");
    await recording(ANOTHER);
    await send("overlayDictationContext", true);
    expect(document.querySelector(".ov-stage")!.getAttribute("dir")).toBe(
      "rtl",
    );
    expectSame(document.querySelector(".sctx")!.nextElementSibling, cloud());
  });
});

// Once audio of the dictation went out, the overlay keeps saying so until
// the dictation ends, also where this computer took it over.
describe("what went to the server stays said", () => {
  const PART: ServerSign = {
    kind: "partly_sent",
    to: { kind: "server", name: "api.example.net" },
  };

  test("the cloud stays, with an arrow up, when this computer takes over", async () => {
    await recording(ANOTHER);
    const before = cloud()!.querySelector("svg")!.getAttribute("class");
    await told(PART);
    expect(cloud()).not.toBeNull();
    expect(cloud()!.classList.contains("sent")).toBe(true);
    expect(cloud()!.classList.contains("off")).toBe(false);
    expect(cloud()!.querySelector("svg")!.getAttribute("class")).not.toBe(
      before,
    );
    expect(cloud()!.getAttribute("aria-label")).toBe(
      "Part of this dictation went to server api.example.net; this computer transcribes it",
    );
    expect(cloud()!.getAttribute("title")).toBe(
      cloud()!.getAttribute("aria-label"),
    );
  });

  test("names DanyWhere's own server as such", async () => {
    await recording({ kind: "partly_sent", to: { kind: "danywhere_server" } });
    expect(cloud()!.getAttribute("aria-label")).toBe(
      "Part of this dictation went to DanyWhere's server; this computer transcribes it",
    );
  });

  test("a crossed-out cloud says that part went out", async () => {
    await recording({ kind: "waiting", reason: "unreachable", sent: true });
    expect(cloud()!.classList.contains("off")).toBe(true);
    expect(cloud()!.getAttribute("title")).toBe(
      "⚠ Server can't be reached: dictations wait in History. Part of it went to the server already",
    );
  });

  test("says it in the app's language", async () => {
    await switchTestLanguage("de");
    await recording(PART);
    expect(cloud()!.getAttribute("aria-label")).toBe(
      "Ein Teil dieses Diktats ging an den Server api.example.net; dieser Computer transkribiert es",
    );
  });

  test("takes the cloud's place and room", async () => {
    await recording(ANOTHER);
    await send("overlayDictationContext", true);
    const width = card()!.style.width;
    await told(PART);
    expect(card()!.style.width).toBe(width);
    expectSame(document.querySelector(".sctx")!.nextElementSibling, cloud());
    expect(visibleText()).toBe("");
    expect(rawTextIn()).toEqual([]);
  });
});
