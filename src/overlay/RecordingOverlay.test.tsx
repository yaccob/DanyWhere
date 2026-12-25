import { afterEach, describe, expect, test, setSystemTime } from "bun:test";
import { act, cleanup, render } from "@testing-library/react";
import React from "react";
import RecordingOverlay from "./RecordingOverlay";
import type {
  CollectedNotice,
  LocalModelActivityChanged,
  Notice,
  NotTaken,
} from "@/bindings";
import i18n from "@/i18n";
import { labelPill, OVERLAY_WINDOW } from "@/lib/overlayProfile";
import { collectedNoticeText } from "./collectedNotice";
import {
  callsOf,
  emitEvent,
  type EventName,
  type PayloadOf,
} from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { withSizes } from "@/test/layout";
import { press, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { expectSame } from "@/test/same";

const send = async <K extends EventName>(event: K, payload: PayloadOf<K>) => {
  await act(async () => {
    emitEvent(event, payload);
  });
  await settle();
};

/** What the backend says the local post-processing model is doing, with
 * the model it does it with (none while idle). */
const localModel = async (
  payload: Omit<LocalModelActivityChanged, "model_id">,
) => {
  await act(async () => {
    emitEvent("localModelActivityChanged", {
      model_id: payload.activity.state === "idle" ? null : "gemma-4-12b",
      ...payload,
    });
  });
  await settle();
};

/** The overlay as a recording starts: whether the dictation sends context,
 * then the pill. */
const recording = async (sends: boolean, state = "recording") => {
  render(<RecordingOverlay />);
  await settle();
  await send("overlayDictationContext", sends);
  await send("showOverlay", state);
};

// DanyWhere: after the 0.9.0 update the first dictation waited 32 s for the
// local post-processing model to load while the overlay only said
// "Processing..." (sidecar qa/2026-12-04_0825_lokales-modell-zustand.md).
// The working pill says so while a post-processing request waits for the
// local model; the warm-up at a recording's start alone never does.
describe("a dictation waiting for the local model", () => {
  const working = async (state: string) => {
    render(<RecordingOverlay />);
    await settle();
    await send("showOverlay", state);
  };

  const waitsFor = (state: "loading" | "preparing" | "unloading") =>
    localModel({ activity: { state }, request_waits: true });

  test("says the local model is loading while post-processing waits", async () => {
    await working("processing");
    await waitsFor("loading");
    expect(visibleText()).toContain("Loading local model...");
    expect(visibleText().includes("Processing...")).toBe(false);
  });

  test("says so while the model is being prepared, too", async () => {
    await working("processing");
    await waitsFor("preparing");
    expect(visibleText()).toContain("Loading local model...");
  });

  // The app ends the idle helper just as the dictation ends: the model
  // loads right after, and the post-processing waits for that.
  test("says so while the idle helper ends before the model loads again", async () => {
    await working("processing");
    await waitsFor("unloading");
    expect(visibleText()).toContain("Loading local model...");
  });

  test("keeps a wait that began before the pill turned to processing", async () => {
    await working("transcribing");
    await waitsFor("loading");
    await send("showOverlay", "processing");
    expect(visibleText()).toContain("Loading local model...");
  });

  test("goes back to processing once the model is ready", async () => {
    await working("processing");
    await waitsFor("loading");
    await localModel({ activity: { state: "ready" }, request_waits: false });
    expect(visibleText()).toContain("Processing...");
    expect(visibleText().includes("Loading local model...")).toBe(false);
  });

  test("goes back to processing when the load fails", async () => {
    await working("processing");
    await waitsFor("loading");
    await localModel({
      activity: { state: "failed", reason: "helper exited" },
      request_waits: false,
    });
    expect(visibleText()).toContain("Processing...");
  });

  test("goes back to processing when nothing waits any more", async () => {
    await working("processing");
    await waitsFor("loading");
    await localModel({ activity: { state: "loading" }, request_waits: false });
    expect(visibleText()).toContain("Processing...");
  });

  test("stays at processing while only the warm-up loads the model", async () => {
    await working("processing");
    await localModel({ activity: { state: "loading" }, request_waits: false });
    expect(visibleText()).toContain("Processing...");
    expect(visibleText().includes("Loading local model...")).toBe(false);
  });

  test("leaves the speech model's own loading label first", async () => {
    await working("transcribing");
    await send("modelStateChanged", {
      event_type: "loading_started",
      model_id: "parakeet-tdt-0.6b-v3",
      model_name: null,
      error: null,
    });
    await waitsFor("loading");
    expect(visibleText()).toContain("Loading model...");
    expect(visibleText().includes("Loading local model...")).toBe(false);
  });

  test("says it in the Live preview's post-processing", async () => {
    await working("streaming");
    await act(async () => {
      emitEvent("streamPhaseEvent", { phase: "working", kind: "polishing" });
    });
    await settle();
    await waitsFor("loading");
    expect(visibleText()).toContain("Loading local model...");
  });

  test("is measured for the pill's width", async () => {
    render(<RecordingOverlay />);
    await settle();
    await send("overlayDictationProfile", { name: "Arbeit", mode: "auto" });
    await send("showOverlay", "processing");
    await waitsFor("loading");
    const probes = Array.from(document.querySelectorAll(".sprobe"));
    expect(
      probes.some((probe) => probe.textContent === "Loading local model..."),
    ).toBe(true);
  });

  test("says it in the app's language", async () => {
    await switchTestLanguage("de");
    await working("processing");
    await waitsFor("loading");
    expect(visibleText()).toContain("Lokales Modell wird geladen...");
  });
});

// DanyWhere: the pill of a spoken instruction is as wide as its parts
// (`instructionPill`), the label "Instruction" measured by a probe. The
// label is bold, so a probe in the regular weight measured it a few pixels
// short and the check mark ran into the cancel button (3.4 px in English,
// sidecar qa/2026-12-06_0720_nachtlauf-0.9.2.md, section F).
describe("the instruction's label", () => {
  test("is measured as it is drawn, in the label's own style", async () => {
    render(<RecordingOverlay />);
    await settle();
    await send("showOverlay", "recording");
    await send("overlayDictationInstruction", {
      textReady: true,
      heard: null,
    });
    const probe = Array.from(document.querySelectorAll(".sprobe")).find(
      (element) => element.textContent === "Instruction",
    );
    expect(probe).toBeDefined();
    // `.sprobe.sinstr-probe` shares the label's font in RecordingOverlay.css.
    expect(probe!.classList.contains("sinstr-probe")).toBe(true);
    expect(probe!.getAttribute("aria-hidden")).toBe("true");
  });
});

// DanyWhere: the Live overlay's text (sidecar
// qa/2026-12-07_0015_auftrag-live-vorschau-ueber-sharplight-einbauen.md). The
// preview's model confirms a word as soon as the next begins; the overlay
// shows that by drawing the tentative part paler. A model that confirms only
// at the end sends everything as tentative: paler, its whole text would be,
// so it stays as it was.
describe("the Live overlay's text", () => {
  const live = async (payload: {
    committed: string;
    tentative: string;
    confirms_while_recording: boolean;
  }) => {
    render(<RecordingOverlay />);
    await settle();
    await send("showOverlay", "streaming");
    await act(async () => {
      emitEvent("streamTextEvent", payload);
    });
    await settle();
  };

  const paragraph = () => document.querySelector<HTMLElement>(".stext-cap p");

  test("marks tentative text of a source that confirms while it records", async () => {
    await live({
      committed: "Heute prüfen",
      tentative: " wir",
      confirms_while_recording: true,
    });
    expect(visibleText()).toContain("Heute prüfen wir");
    expect(paragraph()!.classList.contains("confirming")).toBe(true);
    expect(paragraph()!.querySelector(".committed")!.textContent).toBe(
      "Heute prüfen ",
    );
    expect(paragraph()!.querySelector(".tentative")!.textContent).toBe(" wir");
  });

  test("leaves the text of a model that confirms at the end as it was", async () => {
    await live({
      committed: "",
      tentative: "Heute prüfen wir",
      confirms_while_recording: false,
    });
    expect(visibleText()).toContain("Heute prüfen wir");
    expect(paragraph()!.classList.contains("confirming")).toBe(false);
  });

  test("forgets the mark with the next recording", async () => {
    await live({
      committed: "Heute",
      tentative: " prüfen",
      confirms_while_recording: true,
    });
    await send("showOverlay", "streaming");
    await act(async () => {
      emitEvent("streamTextEvent", {
        committed: "",
        tentative: "Morgen",
        confirms_while_recording: false,
      });
    });
    await settle();
    expect(paragraph()!.classList.contains("confirming")).toBe(false);
  });
});

// DanyWhere: the live text ends on the recognition's final text, which
// comes after the end shortcut, while the overlay works
// (`danywhere_core::live_text_end`).
describe("the Live overlay's final text", () => {
  const text = async (
    committed: string,
    tentative: string,
    confirms_while_recording: boolean,
  ) => {
    await act(async () => {
      emitEvent("streamTextEvent", {
        committed,
        tentative,
        confirms_while_recording,
      });
    });
    await settle();
  };
  const paragraph = () => document.querySelector<HTMLElement>(".stext-cap p");

  test("shows in place of the preview's words once the recording ended", async () => {
    render(<RecordingOverlay />);
    await settle();
    await send("showOverlay", "streaming");
    await text("Heute prüfen", " wi", true);
    await act(async () => {
      emitEvent("streamPhaseEvent", { phase: "working", kind: "transcribing" });
    });
    await settle();
    await text("Heute prüfen wir den Plan", "", false);
    expect(visibleText()).toContain("Heute prüfen wir den Plan");
    expect(visibleText()).not.toContain(" wi ");
    expect(paragraph()!.classList.contains("confirming")).toBe(false);
  });

  test("never shows in the next dictation's overlay", async () => {
    render(<RecordingOverlay />);
    await settle();
    await send("showOverlay", "streaming");
    await text("Heute prüfen wir den Plan", "", false);
    await send("showOverlay", "streaming");
    expect(visibleText()).not.toContain("Heute");
  });
});

// DanyWhere: "Forward Typed Keys" holds what is typed while a dictation runs
// until its text is in. The pill shows a keyboard sign with how many keys
// wait, beside the speech bubble, and nothing while none wait.
describe("the keys that wait for the dictation's text", () => {
  const sign = () => document.querySelector<HTMLElement>(".skeys");
  const waiting = async (keys: number) => {
    await act(async () => {
      emitEvent("waitingKeysChanged", { keys });
    });
    await settle();
  };
  const card = () => document.querySelector<HTMLElement>(".scard");

  test("shows nothing, and leaves no gap, while none wait", async () => {
    await recording(false);
    await waiting(0);
    expectSame(sign(), null);
    expectSame(document.querySelector(".sprofile"), null);
    expect(card()!.style.width).toBe("");
  });

  test("shows the sign with the number", async () => {
    await recording(false);
    await waiting(1);
    expect(sign()).not.toBeNull();
    expect(sign()!.querySelector("svg")).not.toBeNull();
    expect(sign()!.textContent).toBe("1");
    await waiting(12);
    expect(sign()!.textContent).toBe("12");
  });

  test("reads 99+ above 99", async () => {
    await recording(false);
    await waiting(99);
    expect(sign()!.textContent).toBe("99");
    await waiting(100);
    expect(sign()!.textContent).toBe("99+");
    await waiting(4321);
    expect(sign()!.textContent).toBe("99+");
  });

  test("goes when the keys went out", async () => {
    await recording(false);
    await waiting(3);
    await waiting(0);
    expectSame(sign(), null);
    expectSame(document.querySelector(".sprofile"), null);
  });

  test("stands after the speech bubble", async () => {
    await recording(true);
    await waiting(12);
    const marks = document.querySelector(".sprofile")!;
    const bubble = marks.querySelector(".sctx");
    expect(bubble).not.toBeNull();
    expectSame(bubble!.nextElementSibling, sign());
  });

  test("stands alone after the separator without the bubble", async () => {
    await recording(false);
    await waiting(12);
    expectSame(document.querySelector(".sctx"), null);
    expectSame(document.querySelector(".ssep")!.nextElementSibling, sign());
  });

  test("widens the pill by its room", async () => {
    await recording(true);
    const without = parseFloat(card()!.style.width);
    await waiting(12);
    const beside = parseFloat(card()!.style.width);
    expect(beside).toBeGreaterThan(without);
  });

  test("stays while the dictation is transcribed and post-processed", async () => {
    await recording(true);
    await waiting(12);
    await send("showOverlay", "transcribing");
    expect(sign()!.textContent).toBe("12");
    await send("showOverlay", "processing");
    expect(sign()!.textContent).toBe("12");
  });

  test("shows in the Live look, recording and working", async () => {
    await recording(false, "streaming");
    await waiting(12);
    expect(document.querySelector(".scard .sbase .skeys")!.textContent).toBe(
      "12",
    );
    await act(async () => {
      emitEvent("streamPhaseEvent", { phase: "working", kind: "transcribing" });
    });
    await settle();
    expect(sign()!.textContent).toBe("12");
  });

  test("shows while a spoken instruction is recorded", async () => {
    await recording(true);
    await waiting(12);
    await send("overlayDictationInstruction", {
      textReady: false,
      heard: null,
    });
    expect(document.querySelector(".sinstr .skeys")!.textContent).toBe("12");
  });

  test("never comes along into the next recording", async () => {
    await recording(false);
    await waiting(5);
    await send("showOverlay", "recording");
    expectSame(sign(), null);
  });

  test("adds no text", async () => {
    await recording(true);
    await waiting(100);
    expect(rawTextIn()).toEqual([]);
    expect(visibleText()).toBe("99+");
    expect(sign()!.getAttribute("aria-label")).toBeNull();
  });

  test("keeps its order in a right-to-left language", async () => {
    await switchTestLanguage("he");
    await recording(true);
    await waiting(12);
    expect(document.querySelector(".ov-stage")!.getAttribute("dir")).toBe(
      "rtl",
    );
    expect(sign()!.textContent).toBe("12");
    expectSame(document.querySelector(".sctx")!.nextElementSibling, sign());
  });
});

// DanyWhere: what a shortcut of the collected context did
// (`danywhere_core::context_keys`), in a pill with one label that goes by
// itself: the application and the length of a piece and how many there
// are, or why nothing was taken. Never a text or a window's title.
describe("the collected context's notice", () => {
  const collected = async (notice: CollectedNotice) => {
    render(<RecordingOverlay />);
    await settle();
    await act(async () => {
      emitEvent("collectedContextNotice", { notice, removal: null });
    });
    await send("showOverlay", "collected");
  };

  test("says what was added, from where, into which, and how many there are now", async () => {
    await collected({
      kind: "added",
      app: "Notes",
      chars: 245,
      pieces: 3,
      role: "context",
    });
    expect(visibleText()).toBe(
      "To the context from Notes: 245 characters · 3 pieces",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("a piece added to the text says so", async () => {
    await collected({
      kind: "added",
      app: "Mail",
      chars: 980,
      pieces: 1,
      role: "text",
    });
    expect(visibleText()).toBe(
      "To the text from Mail: 980 characters · 1 piece",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("one piece, one character, and no application", async () => {
    await collected({
      kind: "added",
      app: null,
      chars: 1,
      pieces: 1,
      role: "context",
    });
    expect(visibleText()).toBe("To the context: 1 character · 1 piece");
  });

  test("to the text, without an application", async () => {
    await collected({
      kind: "added",
      app: null,
      chars: 2,
      pieces: 2,
      role: "text",
    });
    expect(visibleText()).toBe("To the text: 2 characters · 2 pieces");
  });

  test("says what was removed and how many are left, or that it is empty", async () => {
    await collected({
      kind: "removed",
      app: "Mail",
      chars: 12,
      pieces: 2,
      role: "text",
    });
    expect(visibleText()).toBe(
      "Removed from the text (Mail): 12 characters · 2 pieces left",
    );
  });

  test("the last piece removed: empty", async () => {
    await collected({
      kind: "removed",
      app: "Mail",
      chars: 1234,
      pieces: 0,
      role: "context",
    });
    expect(visibleText()).toBe(
      "Removed from the context (Mail): 1,234 characters · the context is empty",
    );
  });

  test("all removed, and nothing to remove", async () => {
    await collected({ kind: "removed_all", pieces: 12 });
    expect(visibleText()).toBe(
      "Removed 12 pieces · the text and the context are empty",
    );
  });

  test("clearing one collection names it and counts its pieces", async () => {
    await collected({ kind: "cleared", role: "text", pieces: 3 });
    expect(visibleText()).toBe("Cleared the text: 3 pieces removed");
  });

  test("clearing an empty collection names it", async () => {
    await collected({ kind: "role_empty", role: "context" });
    expect(visibleText()).toBe("The context has no pieces");
  });

  test("removing from the text without an application, the last one", async () => {
    await collected({
      kind: "removed",
      app: null,
      chars: 5,
      pieces: 0,
      role: "text",
    });
    expect(visibleText()).toBe(
      "Removed from the text: 5 characters · the text is empty",
    );
  });

  test("every reason for nothing taken has its own sentence", async () => {
    const reasons: NotTaken[] = [
      "nothing_selected",
      "not_given_away",
      "excluded_app",
      "secret_field",
      "own_app",
      "no_accessibility",
      "unavailable",
      "app_changed",
      "no_primary_selection",
      "marked_secret",
      "already_added",
      "runs_as_administrator",
      "copy_first",
    ];
    const said = new Set<string>();
    for (const reason of reasons) {
      said.add(
        collectedNoticeText({ kind: "not_taken", reason }, i18n.t, "en"),
      );
    }
    said.add(collectedNoticeText({ kind: "not_added" }, i18n.t, "en"));
    said.add(collectedNoticeText({ kind: "not_removed" }, i18n.t, "en"));
    said.add(collectedNoticeText({ kind: "empty" }, i18n.t, "en"));
    said.add(collectedNoticeText({ kind: "reading" }, i18n.t, "en"));
    expect(said.size).toBe(reasons.length + 4);
    for (const text of said) {
      expect(text).not.toContain("{{");
      expect(text).not.toContain("overlay.");
    }
    await collected({ kind: "not_taken", reason: "unavailable" });
    expect(visibleText()).toBe("Adding pieces isn't available here yet");
  });

  test("says that it reads while a browser builds what it gives away", async () => {
    await collected({ kind: "reading" });
    expect(visibleText()).toBe("Reading the selection …");
  });

  // GNOME under Wayland: nothing in DanyWhere gets around it, and the
  // notice names what does.
  test("says when the desktop keeps no selection to read, and what helps (Linux)", async () => {
    await collected({ kind: "not_taken", reason: "no_primary_selection" });
    expect(visibleText()).toBe(
      "Nothing added: this desktop lets no app read the selection; only an X11 session or another desktop helps",
    );
  });

  test("says when a password manager marked the selection (Linux)", async () => {
    await collected({ kind: "not_taken", reason: "marked_secret" });
    expect(visibleText()).toBe(
      "Nothing added: a password manager marked the selection as a password",
    );
  });

  test("says when the text came from the clipboard (Windows)", async () => {
    await collected({
      kind: "added_from_clipboard",
      chars: 245,
      pieces: 3,
      role: "context",
    });
    expect(visibleText()).toBe(
      "To the context from the clipboard: 245 characters · 3 pieces",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("names the text as the collection a copied piece went into", async () => {
    await collected({
      kind: "added_from_clipboard",
      chars: 1,
      pieces: 1,
      role: "text",
    });
    expect(visibleText()).toBe(
      "To the text from the clipboard: 1 character · 1 piece",
    );
  });

  test("asks to copy first where an app gives nothing (Windows)", async () => {
    await collected({ kind: "not_taken", reason: "copy_first" });
    expect(visibleText()).toBe(
      "No selection could be read here. Copy the text first, then press again.",
    );
  });

  // happy-dom measures nothing: 6.5px a character, more than a 12px text
  // has on average in the systems' fonts.
  const PER_CHARACTER = 6.5;
  const measured = () =>
    withSizes({
      ".sprobe": { width: (e) => (e.textContent ?? "").length * PER_CHARACTER },
    });
  const pill = () => document.querySelector<HTMLElement>(".scard.compact")!;

  const LONG: CollectedNotice[] = [
    { kind: "not_taken", reason: "copy_first" },
    { kind: "not_taken", reason: "marked_secret" },
    {
      kind: "added",
      app: "Visual Studio Code",
      chars: 1234,
      pieces: 3,
      role: "context",
    },
  ];
  for (const language of ["en", "de"]) {
    for (const notice of LONG) {
      const name = notice.kind === "not_taken" ? notice.reason : notice.kind;
      test(`${language}, ${name}: a long sentence takes two lines and isn't cut`, async () => {
        measured();
        await switchTestLanguage(language);
        await collected(notice);
        expect(pill().classList.contains("two-lines")).toBe(true);
        expect(pill().style.width).toBe(`${OVERLAY_WINDOW.live - 2}px`);
        expect(pill().textContent).toBe(
          collectedNoticeText(notice, i18n.t, language),
        );
      });
    }

    test(`${language}: a short sentence keeps its one line and its width`, async () => {
      measured();
      await switchTestLanguage(language);
      const notice: CollectedNotice = {
        kind: "not_taken",
        reason: "nothing_selected",
      };
      await collected(notice);
      const text = collectedNoticeText(notice, i18n.t, language);
      expect(pill().textContent).toBe(text);
      expect(pill().classList.contains("two-lines")).toBe(false);
      expect(pill().style.width).toBe(
        `${labelPill(Math.ceil(text.length * PER_CHARACTER))}px`,
      );
    });
  }

  test("names a program run as administrator (Windows)", async () => {
    await collected({ kind: "not_taken", reason: "runs_as_administrator" });
    expect(visibleText()).toBe(
      "Nothing read: this program runs as administrator",
    );
  });

  test("says when an old selection is the newest piece already", async () => {
    await collected({ kind: "not_taken", reason: "already_added" });
    expect(visibleText()).toBe(
      "Not added again: this text is already the newest piece",
    );
  });

  test("says when another app came to the front meanwhile", async () => {
    await collected({ kind: "not_taken", reason: "app_changed" });
    expect(visibleText()).toBe("Nothing added: another app came to the front");
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await collected({
      kind: "added",
      app: "Notizen",
      chars: 245,
      pieces: 3,
      role: "text",
    });
    expect(visibleText()).toBe(
      "Zum Text aus Notizen: 245 Zeichen · 3 Bausteine",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("right to left, in Arabic", async () => {
    await switchTestLanguage("ar");
    await collected({
      kind: "added",
      app: "Notes",
      chars: 245,
      pieces: 3,
      role: "context",
    });
    expect(document.querySelector(".ov-stage")!.getAttribute("dir")).toBe(
      "rtl",
    );
    expect(visibleText()).toContain("Notes");
    expect(visibleText()).not.toContain("context");
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: the collected context in a dictation's pill
// (`collected_pill.rs`): a paperclip with how many pieces and their length,
// plain while they go along, crossed out while they stay behind; nothing
// without pieces. The backend sends the number live while the recording
// runs and keeps it from its end on; the pill shows what it is told.
describe("the collected context in a dictation's pill", () => {
  const clip = () => document.querySelector<HTMLElement>(".sclip");
  const card = () => document.querySelector<HTMLElement>(".scard");
  const pieces = async (
    shown: { pieces: number; chars: number; goes: boolean } | null,
  ) => {
    await act(async () => {
      emitEvent("dictationPiecesChanged", {
        shown: shown && { text: null, context: shown },
      });
    });
    await settle();
  };
  const waiting = async (keys: number) => {
    await act(async () => {
      emitEvent("waitingKeysChanged", { keys });
    });
    await settle();
  };

  test("shows the paperclip, the number and the length while they go along", async () => {
    await recording(true);
    await pieces({ pieces: 2, chars: 1234, goes: true });
    expect(clip()).not.toBeNull();
    expect(clip()!.classList.contains("off")).toBe(false);
    expect(clip()!.querySelector("svg")).not.toBeNull();
    expect(clip()!.querySelector(".sclip-count")!.textContent).toBe("2");
    expect(clip()!.querySelector(".sclip-length")!.textContent).toBe("· 1.2K");
    expect(clip()!.getAttribute("aria-label")).toBe(
      "Context: 2 pieces (1.2K characters) go along. Nothing of it leaves this computer.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("is crossed out while they stay behind", async () => {
    await recording(false);
    await pieces({ pieces: 1, chars: 5, goes: false });
    expect(clip()!.classList.contains("off")).toBe(true);
    expect(clip()!.textContent).toBe("1· 5");
    expect(clip()!.getAttribute("aria-label")).toBe(
      "Context: 1 piece (5 characters) doesn't go along",
    );
  });

  test("says one character in the singular, and a short length by its number", async () => {
    await recording(false);
    await pieces({ pieces: 3, chars: 1, goes: false });
    expect(clip()!.getAttribute("aria-label")).toBe(
      "Context: 3 pieces (1 character) don't go along",
    );
    await pieces({ pieces: 1, chars: 2, goes: true });
    expect(clip()!.getAttribute("aria-label")).toBe(
      "Context: 1 piece (2 characters) goes along. Nothing of it leaves this computer.",
    );
  });

  test("changes while the recording runs, and when the end changes", async () => {
    await recording(true);
    await pieces({ pieces: 1, chars: 40, goes: true });
    await pieces({ pieces: 2, chars: 8_040, goes: true });
    expect(clip()!.querySelector(".sclip-count")!.textContent).toBe("2");
    expect(clip()!.querySelector(".sclip-length")!.textContent).toBe("· 8K");
    // The end it takes doesn't send them.
    await pieces({ pieces: 2, chars: 8_040, goes: false });
    expect(clip()!.classList.contains("off")).toBe(true);
    // All removed.
    await pieces(null);
    expectSame(clip(), null);
  });

  test("stays at what the dictation took while it is transcribed and post-processed", async () => {
    await recording(true);
    await pieces({ pieces: 3, chars: 1_200_000, goes: true });
    await send("showOverlay", "transcribing");
    expect(clip()!.textContent).toBe("3· 1.2M");
    await send("showOverlay", "processing");
    expect(clip()!.textContent).toBe("3· 1.2M");
  });

  test("shows in the Live look and while a spoken instruction is recorded", async () => {
    await recording(false, "streaming");
    await pieces({ pieces: 12, chars: 900, goes: true });
    expect(
      document.querySelector(".scard .sbase .sclip .sclip-count")!.textContent,
    ).toBe("12");
    await send("overlayDictationInstruction", {
      textReady: false,
      heard: null,
    });
    expect(
      document.querySelector(".sinstr .sclip .sclip-count")!.textContent,
    ).toBe("12");
  });

  test("keeps what it was told for the next recording before it shows", async () => {
    await recording(true);
    await pieces({ pieces: 1, chars: 40, goes: true });
    await send("showOverlay", "transcribing");
    // The next recording's start tells its own number, then the pill shows.
    await pieces({ pieces: 2, chars: 80, goes: false });
    await send("showOverlay", "recording");
    expect(clip()!.querySelector(".sclip-count")!.textContent).toBe("2");
    expect(clip()!.classList.contains("off")).toBe(true);
  });

  test("stands before the waiting keys", async () => {
    await recording(true);
    await pieces({ pieces: 2, chars: 100, goes: true });
    await waiting(3);
    expectSame(clip()!.nextElementSibling, document.querySelector(".skeys"));
  });

  test("widens the pill by its room, and without pieces the pill is today's", async () => {
    await recording(true);
    const today = card()!.style.width;
    await pieces({ pieces: 2, chars: 100, goes: true });
    expect(parseFloat(card()!.style.width)).toBeGreaterThan(parseFloat(today));
    await pieces(null);
    expect(card()!.style.width).toBe(today);
  });

  test("shows nothing, and leaves no gap, without pieces", async () => {
    await recording(false);
    await pieces(null);
    expectSame(clip(), null);
    expectSame(document.querySelector(".sprofile"), null);
    expect(card()!.style.width).toBe("");
  });

  test("says it in German", async () => {
    await switchTestLanguage("de");
    await recording(false);
    await pieces({ pieces: 2, chars: 1234, goes: false });
    expect(clip()!.querySelector(".sclip-length")!.textContent).toBe("· 1234");
    expect(clip()!.getAttribute("aria-label")).toBe(
      "Kontext: 2 Bausteine (1234 Zeichen) gehen nicht mit",
    );
  });

  test("keeps its order right to left, in Arabic", async () => {
    await switchTestLanguage("ar");
    await recording(true);
    await pieces({ pieces: 2, chars: 1234, goes: true });
    expect(document.querySelector(".ov-stage")!.getAttribute("dir")).toBe(
      "rtl",
    );
    expectSame(document.querySelector(".sctx")!.nextElementSibling, clip());
    expect(clip()!.querySelector(".sclip-count")!.textContent).toBe("2");
    expect(clip()!.getAttribute("aria-label")).toBe(
      "السياق: تُرسَل 2 قطعتان (1.2\u00a0ألف حرفًا). لا شيء من ذلك يغادر هذا الحاسوب.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: the collected text pieces in a dictation's pill
// (`collected_pill.rs`): a page with lines before the paperclip, with how
// many and their length, never crossed out, since the text goes in with
// whatever end; it shows beside the paperclip and differs from it by its
// shape, its class and its name.
describe("the collected text pieces in a dictation's pill", () => {
  type Sign = { pieces: number; chars: number; goes: boolean } | null;
  const page = () => document.querySelector<HTMLElement>(".stxt");
  const clip = () => document.querySelector<HTMLElement>(".sclip");
  const signs = async (text: Sign, context: Sign) => {
    await act(async () => {
      emitEvent("dictationPiecesChanged", {
        shown: text || context ? { text, context } : null,
      });
    });
    await settle();
  };

  test("shows the page with its number and length, and names the text", async () => {
    await recording(true);
    await signs({ pieces: 2, chars: 1234, goes: true }, null);
    expect(page()).not.toBeNull();
    expectSame(clip(), null);
    expect(page()!.classList.contains("off")).toBe(false);
    expect(page()!.querySelector(".stxt-count")!.textContent).toBe("2");
    expect(page()!.querySelector(".stxt-length")!.textContent).toBe("· 1.2K");
    expect(page()!.getAttribute("aria-label")).toBe(
      "Text with this dictation: 2 pieces, 1.2K characters",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("stands before the paperclip, each with its own number, glyph and name", async () => {
    await recording(true);
    await signs(
      { pieces: 1, chars: 40, goes: true },
      { pieces: 3, chars: 900, goes: true },
    );
    expectSame(page()!.nextElementSibling, clip());
    expect(page()!.querySelector(".stxt-count")!.textContent).toBe("1");
    expect(clip()!.querySelector(".sclip-count")!.textContent).toBe("3");
    // Not the same glyph in another colour: another drawing.
    expect(page()!.querySelector("svg")!.innerHTML).not.toBe(
      clip()!.querySelector("svg")!.innerHTML,
    );
    expect(page()!.getAttribute("aria-label")).toContain("Text");
    expect(clip()!.getAttribute("aria-label")).toStartWith("Context: ");
  });

  test("is never crossed out while the context stays behind", async () => {
    await recording(false);
    await signs(
      { pieces: 1, chars: 5, goes: true },
      { pieces: 1, chars: 5, goes: false },
    );
    expect(clip()!.classList.contains("off")).toBe(true);
    expect(page()!.classList.contains("off")).toBe(false);
  });

  test("changes with each piece, and goes with the last", async () => {
    await recording(true);
    await signs({ pieces: 1, chars: 40, goes: true }, null);
    await signs({ pieces: 2, chars: 8_040, goes: true }, null);
    expect(page()!.querySelector(".stxt-count")!.textContent).toBe("2");
    expect(page()!.querySelector(".stxt-length")!.textContent).toBe("· 8K");
    await signs(null, { pieces: 1, chars: 5, goes: true });
    expectSame(page(), null);
    expect(clip()).not.toBeNull();
  });

  test("shows in the Live look and while a spoken instruction is recorded", async () => {
    await recording(false, "streaming");
    await signs({ pieces: 4, chars: 900, goes: true }, null);
    expect(
      document.querySelector(".scard .sbase .stxt .stxt-count")!.textContent,
    ).toBe("4");
    await send("overlayDictationInstruction", {
      textReady: false,
      heard: null,
    });
    expect(
      document.querySelector(".sinstr .stxt .stxt-count")!.textContent,
    ).toBe("4");
  });

  test("keeps its order right to left, in Arabic", async () => {
    await switchTestLanguage("ar");
    await recording(true);
    await signs(
      { pieces: 2, chars: 1234, goes: true },
      { pieces: 1, chars: 5, goes: true },
    );
    expect(document.querySelector(".ov-stage")!.getAttribute("dir")).toBe(
      "rtl",
    );
    expectSame(page()!.nextElementSibling, clip());
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: a notice over a recording that goes on (the server can't take
// the dictation that starts, say) gives the recording's overlay back once
// it is over (`danywhere_core::dictation_state::notice_return`), as the
// recording left it.
describe("a notice over a running recording", () => {
  const START = new Date("2026-12-16T09:00:00Z");
  const at = (seconds: number) =>
    setSystemTime(new Date(START.getTime() + seconds * 1000));
  afterEach(() => setSystemTime());

  const notice: Notice = {
    code: "ServerNeededForDictation",
    level: "warning",
    source: "dictation",
    detail: null,
    cause: "person",
  };
  const noticeRow = () => document.querySelector(".snotice");

  /** The Live panel's words; the panel, and its time, show with them. */
  const words = async (committed: string) => {
    await act(async () => {
      emitEvent("streamTextEvent", {
        committed,
        tentative: "",
        confirms_while_recording: false,
      });
    });
    await settle();
  };

  /** The notice is over and gives the recording's overlay back. */
  const givenBack = async (live: boolean) => {
    await act(async () => {
      emitEvent("overlayGivenBack", { live });
    });
    await settle();
  };

  /** A recording shows `state`, its microphone ready at second 0. */
  const recordingAs = async (state: "recording" | "streaming") => {
    at(0);
    render(<RecordingOverlay />);
    await settle();
    await send("showOverlay", state);
    await send("recordingReady", null);
  };

  /** A notice takes the overlay's place at `seconds`. */
  const noticeAt = async (seconds: number, live: boolean) => {
    at(seconds);
    await send("overlayNotice", notice);
    await send("showOverlay", live ? "live_notice" : "notice");
    expect(noticeRow()).not.toBeNull();
  };

  test("gives the Live panel back with its words and the recording's time", async () => {
    await recordingAs("streaming");
    await words("Heute prüfen");
    await noticeAt(2, true);
    at(11);
    await givenBack(true);
    expectSame(noticeRow(), null);
    expect(visibleText()).toContain("Heute prüfen");
    expect(document.querySelector(".stimer")?.textContent).toBe("0:11");
  });

  test("gives the pill back with its buttons working", async () => {
    await recordingAs("recording");
    await noticeAt(0, false);
    at(4);
    await givenBack(false);
    expectSame(noticeRow(), null);
    const cancel = document.querySelector<HTMLElement>(
      'button[aria-label="Cancel"]',
    );
    expect(cancel).not.toBeNull();
    await press(cancel!);
    expect(callsOf("cancelOperation")).toHaveLength(1);
    await press(document.querySelector<HTMLElement>(".scard")!);
    expect(callsOf("dismissOverlayNotice")).toHaveLength(0);
  });

  test("gives a Live panel at work back with its work", async () => {
    await recordingAs("streaming");
    await words("Heute prüfen");
    await noticeAt(2, true);
    // The recording ends under the notice: the Live panel turns to its
    // work without a show of its own.
    await act(async () => {
      emitEvent("streamPhaseEvent", { phase: "working", kind: "polishing" });
    });
    await settle();
    expect(noticeRow()).not.toBeNull();
    await givenBack(true);
    expectSame(noticeRow(), null);
    expect(visibleText()).toContain("Heute prüfen");
    expect(visibleText()).toContain("Processing");
  });

  test("leaves the next recording's time at zero", async () => {
    await recordingAs("streaming");
    await words("Heute");
    await noticeAt(1, true);
    at(5);
    await givenBack(true);
    expect(document.querySelector(".stimer")?.textContent).toBe("0:05");
    at(9);
    await send("showOverlay", "streaming");
    await send("recordingReady", null);
    await words("Morgen");
    expect(document.querySelector(".stimer")?.textContent).toBe("0:00");
  });
});

describe("Switch Profile with one profile only", () => {
  test("the overlay says that there is no other profile", async () => {
    render(<RecordingOverlay />);
    await settle();
    await send("showOverlay", "one_profile");

    expect(visibleText()).toBe("Only one profile");
    expect(rawTextIn()).toEqual([]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    render(<RecordingOverlay />);
    await settle();
    await send("showOverlay", "one_profile");

    expect(visibleText()).toBe("Nur ein Profil");
  });
});
