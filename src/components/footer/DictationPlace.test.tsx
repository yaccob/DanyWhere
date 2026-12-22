// DanyWhere: the footer's line that says where a dictation with the
// selected model is transcribed now, the same line as the tray's (user,
// 2026-12-12, 298 b, point 3: "Anzeige, wo diktiert wird: an einer Stelle,
// die man ohne Suchen sieht"). What it says is the core's
// (`danywhere_core::dictation_place`); the window asks when it opens and
// when its model changes, and hears every other change as an event.
import { describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import DictationPlace from "./DictationPlace";
import type {
  DictationPlace as Place,
  LineRecipient,
  ServerNeeded,
} from "@/bindings";
import { callsOf, emitEvent, mockCommand } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { useModelStore } from "@/stores/modelStore";
import { useNavigationRequest } from "@/stores/navigationRequestStore";
import { SERVER_PAGE } from "@/lib/navigation";

const MODEL = "Parakeet V3";

/** Every place, each with its names filled in, and the English line. */
const EVERY_PLACE: [Place, string][] = [
  [{ kind: "danywhere_server" }, "Dictation via DanyWhere's server"],
  [{ kind: "server", name: "Studio" }, "Server Studio transcribes"],
  [
    { kind: "local", model: MODEL },
    "Dictation on this computer (model Parakeet V3)",
  ],
  [
    { kind: "local_server_down", model: MODEL, reason: "unreachable" },
    "⚠ Server can't be reached: dictation on this computer (model Parakeet V3)",
  ],
  [
    { kind: "server_does_not_offer_no_files", model: MODEL },
    "⚠ Server doesn't offer Parakeet V3: dictations wait in History",
  ],
  [
    { kind: "waits_in_history", reason: "unreachable" },
    "⚠ Server can't be reached: dictations wait in History",
  ],
  // Signed out, or not let in: not "not connected" (finding 3 of the
  // sidecar's qa/2026-12-12_1257_auftrag-testerweg-probe-mit-zweitem-google-konto.md).
  [
    { kind: "waits_in_history", reason: "not_signed_in" },
    "⚠ Signed out of the server: dictations wait in History",
  ],
  [
    { kind: "waits_in_history", reason: "not_unlocked" },
    "⚠ Not let in by the server: dictations wait in History",
  ],
  [
    { kind: "no_server_no_files", model: MODEL },
    "⚠ Parakeet V3 isn't on this computer: dictations wait in History",
  ],
  [
    { kind: "no_server_does_not_run_here", model: MODEL },
    "⚠ Parakeet V3 doesn't run on this computer: dictations wait in History",
  ],
];

/** Renders the line with the backend answering `place` when asked. */
const renderLine = async (place: Place | null) => {
  mockCommand("getDictationPlace", async () => place);
  return renderPage(<DictationPlace />);
};

/** The line as a button, by what it says. */
const line = (text: string) => screen.queryByRole("button", { name: text });

describe("the footer's dictation place line", () => {
  test("says each place as the tray's line does, with no key or placeholder left", async () => {
    for (const [place, text] of EVERY_PLACE) {
      const { unmount } = await renderLine(place);
      expect(visibleText()).toBe(text);
      expect(line(text) !== null).toBe(true);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  // Each state of DanyWhere's service names its reason in the words of the
  // notice's title (the overlay's pill), on a computer with a speech model
  // of its own and on one without.
  test("names each state's reason as the notice's title does", async () => {
    const states: [ServerNeeded, string, string][] = [
      ["sign_in_expired", "Server sign-in expired", "Server Sign-In Expired"],
      ["not_unlocked", "Not let in by the server", "Not Let In by the Server"],
      [
        "sign_in_misconfigured",
        "Server sign-in not set up correctly",
        "Server Sign-In Not Set Up Correctly",
      ],
      ["not_signed_in", "Signed out of the server", "Signed Out of the Server"],
      ["busy", "Server busy", "Server Busy"],
      ["unreachable", "Server can't be reached", "Server Can't Be Reached"],
      [
        "no_model_for_languages",
        "No model for your languages",
        "No Model for Your Languages",
      ],
      [
        "key_refused",
        "Server doesn't accept the key",
        "Server Doesn't Accept the Key",
      ],
    ];
    for (const [reason, label, title] of states) {
      expect(label.toLowerCase()).toBe(title.toLowerCase());
      for (const [place, text] of [
        [
          { kind: "local_server_down", model: MODEL, reason },
          `⚠ ${label}: dictation on this computer (model Parakeet V3)`,
        ],
        [
          { kind: "waits_in_history", reason },
          `⚠ ${label}: dictations wait in History`,
        ],
      ] as [Place, string][]) {
        const { unmount } = await renderLine(place);
        expect(visibleText()).toBe(text);
        expect(rawTextIn()).toEqual([]);
        unmount();
      }
    }
  });

  test("says that a dictation goes through DanyWhere's server, in German too", async () => {
    await switchTestLanguage("de");
    await renderLine({ kind: "danywhere_server" });
    expect(visibleText()).toBe("Diktat über den Server von DanyWhere");
  });

  test("says local with the model's name, in German too", async () => {
    await switchTestLanguage("de");
    await renderLine({ kind: "local", model: MODEL });
    expect(visibleText()).toBe(
      "Diktat auf diesem Computer (Modell Parakeet V3)",
    );
  });

  test("shows nothing while there is nothing to say", async () => {
    await renderLine(null);
    expect(visibleText()).toBe("");
    expect(screen.queryAllByRole("button").length).toBe(0);
  });

  test("follows each change the backend tells", async () => {
    await renderLine({ kind: "local", model: MODEL });
    await act(async () => {
      emitEvent("dictationPlaceChanged", {
        text_to: [],
        text_fallback: null,
        place: { kind: "danywhere_server" },
      });
    });
    expect(visibleText()).toBe("Dictation via DanyWhere's server");
    await act(async () => {
      emitEvent("dictationPlaceChanged", {
        text_to: [],
        text_fallback: null,
        place: { kind: "waits_in_history", reason: "unreachable" },
      });
    });
    expect(visibleText()).toBe(
      "⚠ Server can't be reached: dictations wait in History",
    );
    await act(async () => {
      emitEvent("dictationPlaceChanged", {
        place: null,
        text_to: [],
        text_fallback: null,
      });
    });
    expect(visibleText()).toBe("");
  });

  test("asks again when the selected model changes", async () => {
    await renderLine({ kind: "danywhere_server" });
    const before = callsOf("getDictationPlace").length;
    expect(before).toBeGreaterThan(0);
    mockCommand("getDictationPlace", async () => ({
      kind: "local",
      model: "Whisper Large v3 Turbo",
    }));
    await act(async () => {
      useModelStore.getState().setCurrentModel("whisper-large-v3-turbo");
    });
    await settle();
    expect(callsOf("getDictationPlace").length).toBe(before + 1);
    expect(visibleText()).toBe(
      "Dictation on this computer (model Whisper Large v3 Turbo)",
    );
  });

  test("an answer that comes after a newer event doesn't take its place", async () => {
    let answer: (place: Place | null) => void = () => {};
    mockCommand(
      "getDictationPlace",
      () => new Promise<Place | null>((resolve) => (answer = resolve)),
    );
    await renderPage(<DictationPlace />);
    await act(async () => {
      emitEvent("dictationPlaceChanged", {
        text_to: [],
        text_fallback: null,
        place: { kind: "danywhere_server" },
      });
    });
    await act(async () => {
      answer({ kind: "local", model: MODEL });
    });
    await settle();
    expect(visibleText()).toBe("Dictation via DanyWhere's server");
  });

  test("a click opens the page Server, as the tray's line does", async () => {
    await renderLine({ kind: "waits_in_history", reason: "unreachable" });
    const button = line(
      "⚠ Server can't be reached: dictations wait in History",
    );
    expect(button !== null).toBe(true);
    if (button) await press(button);
    expect(useNavigationRequest.getState().requested === SERVER_PAGE).toBe(
      true,
    );
  });
});

// Whom a dictation's text goes to (`danywhere_core::words_go`): the line
// never says "local" while text goes out, and names the server once where
// speech and text go to it. The same lines as the tray's
// (`src-tauri/src/tray/place_line.rs`).
describe("the footer's line names whom the text goes to", () => {
  const local: Place = { kind: "local", model: MODEL };
  const openai: LineRecipient = { kind: "provider", name: "OpenAI" };
  const EVERY_KIND: [Place, LineRecipient[], string][] = [
    [local, [], "Dictation on this computer (model Parakeet V3)"],
    [
      local,
      [openai],
      "Speech on this computer (model Parakeet V3) · text to “OpenAI”",
    ],
    [{ kind: "danywhere_server" }, [], "Dictation via DanyWhere's server"],
    [
      { kind: "danywhere_server" },
      [openai],
      "Dictation via DanyWhere's server · text to “OpenAI”",
    ],
    [
      local,
      [{ kind: "danywhere_service" }],
      "Speech on this computer (model Parakeet V3) · text to DanyWhere's server",
    ],
    [
      local,
      [{ kind: "via_danywhere_service", provider: "OpenAI" }],
      "Speech on this computer (model Parakeet V3) · text to “OpenAI” via DanyWhere's server",
    ],
    [
      local,
      [{ kind: "via_server", provider: "Anthropic", server: "Studio" }],
      "Speech on this computer (model Parakeet V3) · text to “Anthropic” via Studio",
    ],
    [
      local,
      [{ kind: "danywhere_service" }, openai],
      "Speech on this computer (model Parakeet V3) · text to DanyWhere's server, “OpenAI”",
    ],
    [
      { kind: "server", name: "Studio" },
      [{ kind: "named", name: "llm.example.org" }],
      "Server Studio transcribes · text to llm.example.org",
    ],
    [
      { kind: "local_server_down", model: MODEL, reason: "unreachable" },
      [openai],
      "⚠ Server can't be reached: speech on this computer (model Parakeet V3) · text to “OpenAI”",
    ],
    [
      { kind: "no_server_no_files", model: MODEL },
      [openai],
      "⚠ Parakeet V3 isn't on this computer: dictations wait in History · text to “OpenAI”",
    ],
    [
      local,
      [{ kind: "on_request", to: openai }],
      "Speech on this computer (model Parakeet V3) · text to “OpenAI” on request",
    ],
  ];

  const renderWith = async (place: Place, textTo: LineRecipient[]) => {
    mockCommand("getDictationPlace", async () => place);
    mockCommand("getDictationTextTo", async () => textTo);
    return renderPage(<DictationPlace />);
  };

  test("says each kind of case as the tray's line does", async () => {
    for (const [place, textTo, text] of EVERY_KIND) {
      const { unmount } = await renderWith(place, textTo);
      expect(visibleText()).toBe(text);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("in German too", async () => {
    await switchTestLanguage("de");
    await renderWith(local, [openai]);
    expect(visibleText()).toBe(
      "Sprache auf diesem Computer (Modell Parakeet V3) · Text an „OpenAI“",
    );
  });

  test("on request, in German", async () => {
    await switchTestLanguage("de");
    await renderWith(local, [{ kind: "on_request", to: openai }]);
    expect(visibleText()).toBe(
      "Sprache auf diesem Computer (Modell Parakeet V3) · Text an „OpenAI“ auf Wunsch",
    );
  });

  test("follows whom the text goes to as the backend tells it", async () => {
    await renderWith(local, []);
    expect(visibleText()).toBe(
      "Dictation on this computer (model Parakeet V3)",
    );
    await act(async () => {
      emitEvent("dictationPlaceChanged", {
        place: local,
        text_to: [openai],
        text_fallback: null,
      });
    });
    expect(visibleText()).toBe(
      "Speech on this computer (model Parakeet V3) · text to “OpenAI”",
    );
    await act(async () => {
      emitEvent("dictationPlaceChanged", {
        place: local,
        text_to: [],
        text_fallback: null,
      });
    });
    expect(visibleText()).toBe(
      "Dictation on this computer (model Parakeet V3)",
    );
  });
});

// The way back: the provider gets the text only where the server can't, so
// the line names the server alone and the sentence one sees when pointing
// at it adds the provider.
describe("the footer's line and the way back", () => {
  const local: Place = { kind: "local", model: MODEL };
  const openai: LineRecipient = { kind: "provider", name: "OpenAI" };

  const renderWith = async (
    place: Place,
    textTo: LineRecipient[],
    fallback: LineRecipient | null,
  ) => {
    mockCommand("getDictationPlace", async () => place);
    mockCommand("getDictationTextTo", async () => textTo);
    mockCommand("getDictationTextFallback", async () => fallback);
    return renderPage(<DictationPlace />);
  };

  /** The sentence one sees when pointing at the line. */
  const pointing = () => screen.getByRole("button").getAttribute("title");

  test("names the server; pointing adds the provider if it can't", async () => {
    await renderWith({ kind: "danywhere_server" }, [], openai);
    expect(visibleText()).toBe("Dictation via DanyWhere's server");
    expect(pointing()).toBe(
      "Dictation via DanyWhere's server. If it can't, “OpenAI” gets the text.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("speech here, the server's model: the same", async () => {
    await renderWith(local, [{ kind: "danywhere_service" }], openai);
    expect(visibleText()).toBe(
      "Speech on this computer (model Parakeet V3) · text to DanyWhere's server",
    );
    expect(pointing()).toBe(
      "Speech on this computer (model Parakeet V3) · text to DanyWhere's server. If it can't, “OpenAI” gets the text.",
    );
  });

  test("on request, in German", async () => {
    await switchTestLanguage("de");
    await renderWith({ kind: "danywhere_server" }, [], {
      kind: "on_request",
      to: openai,
    });
    expect(pointing()).toBe(
      "Diktat über den Server von DanyWhere. Wenn er es nicht kann, bekommt „OpenAI“ auf Wunsch den Text.",
    );
  });

  test("without a way back, pointing says the line alone", async () => {
    await renderWith({ kind: "danywhere_server" }, [], null);
    expect(pointing()).toBe("Dictation via DanyWhere's server");
  });

  test("follows the way back as the backend tells it", async () => {
    await renderWith({ kind: "danywhere_server" }, [], null);
    await act(async () => {
      emitEvent("dictationPlaceChanged", {
        place: { kind: "danywhere_server" },
        text_to: [],
        text_fallback: openai,
      });
    });
    expect(visibleText()).toBe("Dictation via DanyWhere's server");
    expect(pointing()).toBe(
      "Dictation via DanyWhere's server. If it can't, “OpenAI” gets the text.",
    );
  });
});
