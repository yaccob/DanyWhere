// DanyWhere: the overlay's sign for where a dictation's text goes
// (`danywhere_core::words_go::sign`): ➤ with the receiver's name where the
// text goes to somebody else than the server that gets the audio, one cloud
// that names both where they go to the same server, nothing where the text
// stays here; the signs of what goes along name the receiver.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { act, render } from "@testing-library/react";
import React from "react";
import RecordingOverlay from "./RecordingOverlay";
import type { Recipient, ServerSign, TextSign } from "@/bindings";
import {
  emitEvent,
  type EventName,
  type PayloadOf,
} from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { expectSame } from "@/test/same";
import { replaceMethod } from "@/test/prototypes";

const send = async <K extends EventName>(event: K, payload: PayloadOf<K>) => {
  await act(async () => {
    emitEvent(event, payload);
  });
  await settle();
};

const told = (sign: ServerSign | null, text: TextSign) =>
  send("serverSignChanged", { sign, text });

const recording = async (
  sign: ServerSign | null,
  text: TextSign,
  state = "recording",
) => {
  render(<RecordingOverlay />);
  await settle();
  await told(sign, text);
  await send("showOverlay", state);
};

// happy-dom lays nothing out: the receiver's name, as the overlay's probe
// measures it, is given a width here, 7px a letter.
const realRect = HTMLElement.prototype.getBoundingClientRect;
let restoreRect = () => {};
beforeEach(() => {
  restoreRect = replaceMethod(
    HTMLElement.prototype,
    "getBoundingClientRect",
    function (this: HTMLElement) {
      const rect = realRect.call(this);
      if (!this.classList.contains("splane-probe")) return rect;
      const width = (this.textContent ?? "").length * 7;
      return { ...rect.toJSON(), width, right: width } as DOMRect;
    },
  );
});
afterEach(() => {
  restoreRect();
});

const plane = () => document.querySelector<HTMLElement>(".splane");
const cloud = () => document.querySelector<HTMLElement>(".ssrv");
const card = () => document.querySelector<HTMLElement>(".scard");
const bubble = () => document.querySelector<Element>(".sctx");

const OPENAI: Recipient = {
  kind: "provider",
  id: "openai",
  name: "OpenAI",
  seat: { kind: "country", code: "US" },
};
const SERVICE: Recipient = { kind: "danywhere_service", country: "DE" };
const OWN: ServerSign = { kind: "danywhere_server" };
const ANOTHER: ServerSign = { kind: "server", name: "api.example.net" };

const NOTHING: TextSign = { sent: null, with_audio: null, along: null };
const toOpenAi: TextSign = {
  sent: {
    receiver: { to: OPENAI, via: null },
    purpose: "post_processing",
    fallback: false,
  },
  with_audio: null,
  along: { to: OPENAI, via: null },
};

const ANTHROPIC: Recipient = {
  kind: "provider",
  id: "anthropic",
  name: "Anthropic",
  seat: { kind: "country", code: "US" },
};

/** The dictation's text goes to OpenAI, a redo's beside it to Anthropic
 * (`danywhere_core::server_sign::told`: the runs add up). */
const toBoth: TextSign = {
  ...toOpenAi,
  others: [
    {
      receiver: { to: ANTHROPIC, via: null },
      purpose: "post_processing",
      fallback: false,
    },
  ],
};

describe("➤ of several runs at once", () => {
  test("names the first receiver and counts the others, while the tooltip names each", async () => {
    await recording(null, toBoth);
    expect(plane()!.querySelector(".splane-name")!.textContent).toBe("OpenAI");
    expect(plane()!.querySelector(".splane-more")!.textContent).toBe("+1");
    expect(visibleText()).toBe("OpenAI +1");
    expect(plane()!.getAttribute("aria-label")).toBe(
      "The text goes to “OpenAI” (United States) for post-processing. " +
        "The text goes to “Anthropic” (United States) for post-processing.",
    );
    expect(document.querySelectorAll(".splane")).toHaveLength(1);
    expect(rawTextIn()).toEqual([]);
  });

  test("counts the others in the app's language and names them in its tooltip", async () => {
    await switchTestLanguage("de");
    await recording(null, toBoth);
    expect(plane()!.querySelector(".splane-name")!.textContent).toBe("OpenAI");
    expect(plane()!.querySelector(".splane-more")!.textContent).toBe("+1");
    expect(plane()!.getAttribute("aria-label")).toContain("Anthropic");
  });

  test("counts two others behind the first name", async () => {
    await recording(null, {
      ...toBoth,
      others: [
        ...(toBoth.others ?? []),
        {
          receiver: { to: SERVICE, via: null },
          purpose: "name_check",
          fallback: false,
        },
      ],
    });
    expect(plane()!.querySelector(".splane-name")!.textContent).toBe("OpenAI");
    expect(plane()!.querySelector(".splane-more")!.textContent).toBe("+2");
  });

  test("shows no count for a single receiver", async () => {
    await recording(null, toOpenAi);
    expectSame(plane()!.querySelector(".splane-more"), null);
  });

  test("names a receiver once, also where it comes back with a server's", async () => {
    await recording(null, {
      ...toOpenAi,
      others: [
        {
          receiver: { to: ANTHROPIC, via: null },
          purpose: "name_check",
          fallback: false,
        },
        {
          receiver: { to: { ...OPENAI }, via: SERVICE },
          purpose: "post_processing",
          fallback: false,
        },
      ],
    });
    expect(plane()!.querySelector(".splane-name")!.textContent).toBe("OpenAI");
    expect(plane()!.querySelector(".splane-more")!.textContent).toBe("+1");
  });
});

describe("➤, where the dictation's text goes", () => {
  test("shows with the receiver's name when a provider gets the text from here", async () => {
    await recording(null, toOpenAi);
    expect(plane()).not.toBeNull();
    expect(plane()!.querySelector("svg")).not.toBeNull();
    expect(plane()!.getAttribute("role")).toBe("img");
    expect(plane()!.querySelector(".splane-name")!.textContent).toBe("OpenAI");
    expect(plane()!.getAttribute("aria-label")).toBe(
      "The text goes to “OpenAI” (United States) for post-processing.",
    );
    expect(plane()!.getAttribute("title")).toBe(
      plane()!.getAttribute("aria-label"),
    );
    expect(visibleText()).toBe("OpenAI");
    expect(rawTextIn()).toEqual([]);
  });

  test("says that the text may go out for the check of the word lists' names", async () => {
    await recording(null, {
      sent: {
        receiver: { to: OPENAI, via: null },
        purpose: "name_check",
        fallback: false,
      },
      with_audio: null,
      along: null,
    });
    expect(plane()!.getAttribute("aria-label")).toBe(
      "The text may go to “OpenAI” (United States) to check the names in your word lists.",
    );
  });

  test("names the server it goes by, and the provider as the receiver", async () => {
    await recording(OWN, {
      sent: {
        receiver: { to: OPENAI, via: SERVICE },
        purpose: "post_processing",
        fallback: false,
      },
      with_audio: null,
      along: { to: OPENAI, via: SERVICE },
    });
    expect(plane()!.querySelector(".splane-name")!.textContent).toBe("OpenAI");
    expect(plane()!.getAttribute("aria-label")).toBe(
      "The text goes to “OpenAI” (United States) for post-processing. It goes by way of DanyWhere's server (Germany).",
    );
  });

  test("names DanyWhere's server with its country where it gets the text only", async () => {
    await recording(null, {
      sent: {
        receiver: { to: SERVICE, via: null },
        purpose: "post_processing",
        fallback: false,
      },
      with_audio: null,
      along: { to: SERVICE, via: null },
    });
    expect(plane()!.querySelector(".splane-name")!.textContent).toBe(
      "DanyWhere",
    );
    expect(plane()!.getAttribute("aria-label")).toBe(
      "The text goes to DanyWhere's server (Germany) for post-processing.",
    );
  });

  test("says at the way back that the server didn't post-process", async () => {
    await recording(OWN, {
      sent: {
        receiver: { to: OPENAI, via: null },
        purpose: "post_processing",
        fallback: true,
      },
      with_audio: null,
      along: { to: OPENAI, via: null },
    });
    expect(plane()!.getAttribute("aria-label")).toBe(
      "The server didn't post-process, so this computer asks the configured provider. The text goes to “OpenAI” (United States) for post-processing.",
    );
  });

  test("audio and text to the same server: one cloud that names both, no ➤", async () => {
    await recording(OWN, {
      sent: null,
      with_audio: "post_processing",
      along: { to: SERVICE, via: null },
    });
    expectSame(plane(), null);
    expect(cloud()!.getAttribute("aria-label")).toBe(
      "Dictation via DanyWhere's server. The text goes there too, for post-processing.",
    );
    expect(cloud()!.getAttribute("title")).toBe(
      cloud()!.getAttribute("aria-label"),
    );
  });

  test("the cloud says that the text may go there too for the check", async () => {
    await recording(OWN, {
      sent: null,
      with_audio: "name_check",
      along: null,
    });
    expectSame(plane(), null);
    expect(cloud()!.getAttribute("aria-label")).toBe(
      "Dictation via DanyWhere's server. The text may go there too, to check the names in your word lists.",
    );
  });

  test("shows nothing where the text stays here", async () => {
    await recording(ANOTHER, NOTHING);
    expectSame(plane(), null);
    expect(cloud()!.getAttribute("aria-label")).toBe(
      "Server api.example.net transcribes",
    );
    expect(visibleText()).toBe("");
  });

  test("goes when the dictation ends without post-processing, and comes back", async () => {
    await recording(null, toOpenAi);
    expect(plane()).not.toBeNull();
    await told(null, NOTHING);
    expectSame(plane(), null);
    expectSame(document.querySelector(".sprofile"), null);
    await told(null, toOpenAi);
    expect(plane()).not.toBeNull();
  });

  test("stands last, after the cloud", async () => {
    await recording(ANOTHER, toOpenAi);
    await send("overlayDictationContext", true);
    const segment = document.querySelector(".sprofile")!;
    expectSame(segment.lastElementChild, plane());
    expectSame(cloud()!.nextElementSibling, plane());
  });

  test("keeps its place right to left, in Hebrew", async () => {
    await switchTestLanguage("he");
    await recording(ANOTHER, toOpenAi);
    expect(document.querySelector(".ov-stage")!.getAttribute("dir")).toBe(
      "rtl",
    );
    expectSame(cloud()!.nextElementSibling, plane());
    expect(plane()!.getAttribute("aria-label")).toBe(
      "הטקסט נשלח אל „OpenAI” (ארצות הברית) לעיבוד משלים.",
    );
  });

  test("says it in the app's language", async () => {
    await switchTestLanguage("de");
    await recording(null, toOpenAi);
    expect(plane()!.getAttribute("aria-label")).toBe(
      "Der Text geht zur Nachbearbeitung an „OpenAI“ (Vereinigte Staaten).",
    );
  });

  test("shows in the Live look and while a spoken instruction is recorded", async () => {
    await recording(null, toOpenAi, "streaming");
    expect(document.querySelector(".scard .sbase .splane")).not.toBeNull();
    await send("overlayDictationInstruction", {
      textReady: false,
      heard: null,
    });
    expect(document.querySelector(".sinstr .splane")).not.toBeNull();
  });
});

describe("the overlay doesn't jump when ➤ changes", () => {
  test("its coming widens the pill after the other signs, which stay where they are", async () => {
    await recording(ANOTHER, NOTHING);
    await send("overlayDictationContext", true);
    const without = parseFloat(card()!.style.width);
    const before = bubble()!.nextElementSibling;
    await told(ANOTHER, toOpenAi);
    // ➤ 20px, 3px, and the name, six letters of 7px.
    expect(parseFloat(card()!.style.width)).toBe(without + 20 + 3 + 42);
    expectSame(bubble()!.nextElementSibling, before);
  });

  test("the way back to the same provider keeps the pill to the pixel", async () => {
    await recording(OWN, toOpenAi);
    const width = card()!.style.width;
    await told(OWN, {
      ...toOpenAi,
      sent: { ...toOpenAi.sent!, fallback: true },
    });
    expect(card()!.style.width).toBe(width);
  });

  test("another receiver of the same length keeps the pill to the pixel", async () => {
    await recording(null, toOpenAi);
    const width = card()!.style.width;
    await told(null, {
      ...toOpenAi,
      sent: {
        ...toOpenAi.sent!,
        receiver: {
          to: { kind: "server", name: "Studio" },
          via: null,
        },
      },
    });
    expect(plane()!.querySelector(".splane-name")!.textContent).toBe("Studio");
    expect(card()!.style.width).toBe(width);
  });
});

describe("what goes along names the receiver", () => {
  test("the speech bubble names it, or says it stays here", async () => {
    await recording(null, toOpenAi);
    await send("overlayDictationContext", true);
    expect(bubble()!.getAttribute("aria-label")).toBe(
      "Earlier dictations go along as context. Receiver: “OpenAI” (United States).",
    );
    await told(null, NOTHING);
    expect(bubble()!.getAttribute("aria-label")).toBe(
      "Earlier dictations go along as context. Nothing of it leaves this computer.",
    );
    expect(visibleText()).toBe("");
  });

  test("the paperclip names it while the pieces go along, and not while they stay", async () => {
    await recording(null, toOpenAi);
    await send("dictationPiecesChanged", {
      shown: { text: null, context: { pieces: 2, chars: 1234, goes: true } },
    });
    const clip = () => document.querySelector<HTMLElement>(".sclip")!;
    expect(clip().getAttribute("aria-label")).toBe(
      "Context: 2 pieces (1.2K characters) go along. Receiver: “OpenAI” (United States).",
    );
    await send("dictationPiecesChanged", {
      shown: { text: null, context: { pieces: 2, chars: 1234, goes: false } },
    });
    expect(clip().getAttribute("aria-label")).toBe(
      "Context: 2 pieces (1.2K characters) don't go along",
    );
  });
});
