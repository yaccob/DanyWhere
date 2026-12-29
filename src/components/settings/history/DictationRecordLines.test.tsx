// DanyWhere (V6 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md; user, 2026-12-06):
// what a dictation's entry keeps of its making and delivery shows in the
// lines it belongs to. The post-processing line names the profile and the
// end it ended with, and why a post-processing asked for gave nothing; the
// line "Sent" says where the text went, and "Show what was sent" shows the
// text as it went in, also for a dictation that sent nothing to a provider
// (question 2 (a)). An entry from before has none of it and looks as before.
import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import React from "react";
import type {
  DictationRecord,
  EntryWindowContext,
  HistoryVersion,
  RecordedDelivery,
  VersionStep,
} from "@/bindings";
import { MadeWithLine, type MadeWithLineEntry } from "./MadeWithLine";
import { SentLine, type SentLineEntry } from "./SentLine";
import { switchTestLanguage } from "@/test/i18n";
import { setOsType } from "@/test/tauri-mock";
import { press } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";

const AT = Math.floor(new Date(2026, 11, 6, 4, 53).getTime() / 1000);

const transcription: HistoryVersion = {
  text: "Übergib das Nachsehen bitte an die Koordinatorin",
  steps: [{ by: "transcription", at: AT * 1000, prompt_name: null }],
};

const aiStep: VersionStep = {
  by: "ai",
  at: AT * 1000,
  prompt_name: "Diktat (DE/EN) · Arbeit",
  prompts: [{ name: "Diktat (DE/EN) · Arbeit", text: "Clean it up." }],
  profile: { id: "profile_1795300000001", name: "Arbeit" },
  provider: "anthropic",
  model: "claude-fable-5-2",
};

const context = (): EntryWindowContext => ({
  window_app_id: "com.googlecode.iterm2",
  window_app_name: "iTerm2",
  window_title: "hetzner-gex45-gpu-angebot",
  context_requested: false,
  context_entry_ids: [],
  sent_as_context_at: null,
  word_replacements: [],
});

const pasted = (fields: Partial<RecordedDelivery> = {}): RecordedDelivery => ({
  way: "pasted",
  paste_method: "ctrl_v",
  app_name: "iTerm2",
  text: "Übergib das Nachsehen bitte an die Koordinatorin.",
  append_text: "",
  at: AT + 2,
  ...fields,
});

const record = (fields: Partial<DictationRecord> = {}): DictationRecord => ({
  profile: { id: "profile_1795300000001", name: "Arbeit" },
  end: {
    id: "end_1795307930035",
    name: "",
    shortcut: "ctrl+space",
    prompt_id: "",
  },
  post_process_failure: null,
  delivered: pasted(),
  ...fields,
});

const madeLine = (fields: Partial<MadeWithLineEntry> = {}) =>
  render(
    <MadeWithLine
      entry={{
        versions: [transcription],
        post_processed_text: null,
        post_process_prompt: null,
        post_process_requested: false,
        spoken_instruction: null,
        ...fields,
      }}
      shown={(fields.versions ?? [transcription]).length - 1}
    />,
  );

const sentLine = (fields: Partial<SentLineEntry> = {}) =>
  render(
    <SentLine
      entry={{
        id: 1858,
        timestamp: AT,
        versions: [transcription],
        spoken_instruction: null,
        window_context: context(),
        post_processed_text: null,
        post_process_prompt: null,
        ...fields,
      }}
      contextUsers={[]}
      providers={[{ id: "anthropic", label: "Anthropic" }]}
    />,
  );

const toggle = () => screen.queryByRole("button", { name: /what was sent/u });

const nameOf = (button: HTMLElement): string =>
  (button.textContent ?? "").trim();

/** The buttons there are, each by the name it shows. */
const buttonNames = (): string[] => screen.queryAllByRole("button").map(nameOf);

const has = (name: string): boolean =>
  screen.queryByRole("button", { name }) !== null;

const expanded = (name: string): string | null | undefined =>
  screen.queryByRole("button", { name })?.getAttribute("aria-expanded");

describe("the post-processing line with the dictation's record", () => {
  test("a dictation not post-processed names its profile and its end", () => {
    setOsType("macos");
    madeLine({ dictation: record() });
    expect(visibleText(document.body)).toContain(
      "Not post-processed · Profile “Arbeit” · Ended with ⌃ Space",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("an end with a name of its own is named by it, with its keys", () => {
    setOsType("windows");
    madeLine({
      dictation: record({
        end: {
          id: "end_1",
          name: "Senden",
          shortcut: "ctrl+enter",
          prompt_id: "",
        },
      }),
    });
    expect(visibleText(document.body)).toContain(
      "Ended with “Senden” (Ctrl+Enter)",
    );
  });

  test("an end at a box a person drew is named by the box's key", () => {
    setOsType("macos");
    madeLine({
      dictation: record({
        end: { id: "box:w7", name: "", shortcut: "return", prompt_id: "" },
      }),
    });
    expect(visibleText(document.body)).toContain(
      "Profile “Arbeit” · Ended with ↩",
    );
  });

  test("an end kept without a name and a key isn't mentioned", () => {
    setOsType("macos");
    const end = { id: "box:w7", name: "", shortcut: "", prompt_id: "" };
    const { unmount } = madeLine({ dictation: record({ end }) });
    expect(visibleText(document.body).trim()).toBe(
      "Not post-processed · Profile “Arbeit”",
    );
    unmount();
    madeLine({
      versions: [
        transcription,
        { text: "Übergib das Nachsehen.", steps: [aiStep] },
      ],
      post_process_requested: true,
      dictation: record({ end }),
    });
    const text = visibleText(document.body);
    expect(text).toContain("Profile “Arbeit”");
    expect(text).not.toContain("Ended with");
  });

  test("a post-processing asked for without a result names its reason", () => {
    setOsType("macos");
    madeLine({
      post_process_requested: true,
      dictation: record({
        post_process_failure:
          '{"reason":"timeout","providerId":"anthropic","provider":"Anthropic","seconds":30}',
      }),
    });
    expect(visibleText(document.body)).toContain(
      "Post-processing requested, without a result: “Anthropic” didn't answer within the time limit (30 s).",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("a reason not known still says it gave nothing", () => {
    madeLine({
      post_process_requested: true,
      dictation: record({ post_process_failure: "{}" }),
    });
    const text = visibleText(document.body);
    expect(text).toContain("Post-processing requested, without a result");
    expect(text).not.toContain("{}");
  });

  test("a post-processed version adds its end after its profile", () => {
    setOsType("macos");
    madeLine({
      versions: [
        transcription,
        { text: "Übergib das Nachsehen.", steps: [aiStep] },
      ],
      post_process_requested: true,
      dictation: record(),
    });
    expect(visibleText(document.body)).toContain(
      "Profile “Arbeit” · Ended with ⌃ Space",
    );
  });

  test("an entry from before looks as before", () => {
    madeLine();
    expect(visibleText(document.body).trim()).toBe("Not post-processed");
  });

  test("German", async () => {
    await switchTestLanguage("de");
    setOsType("macos");
    madeLine({ dictation: record() });
    expect(visibleText(document.body)).toContain("Beendet mit ⌃ Leertaste");
    expect(rawTextIn(document.body)).toEqual([]);
  });
});

describe("the line Sent with where the text went", () => {
  test("a dictation that sent nothing says where its text went and shows it", async () => {
    setOsType("macos");
    sentLine({ dictation: record() });
    const text = visibleText(document.body);
    expect(text).toContain(
      "Sent: nothing. Everything stayed on this computer.",
    );
    expect(text).toContain("Inserted into iTerm2: Clipboard (⌘V)");
    // No request to show: the button is named by the text it shows.
    expect(buttonNames()).toEqual(["Show the text"]);
    await press(screen.getByRole("button"));
    const open = visibleText(document.body);
    expect(open).toContain("Text as it left DanyWhere");
    expect(open).toContain("Übergib das Nachsehen bitte an die Koordinatorin.");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("each way says what happened to the text", () => {
    const cases: [RecordedDelivery, string][] = [
      [
        pasted({ way: "input_method", paste_method: null }),
        "Inserted into iTerm2 through DanyWhere's input method",
      ],
      [
        pasted({ way: "service", paste_method: null }),
        "Inserted into iTerm2 by the macOS service",
      ],
      [
        pasted({ way: "clipboard", paste_method: null, app_name: null }),
        "Left on the clipboard, not inserted",
      ],
      [
        pasted({ way: "selection_kept", paste_method: null, app_name: null }),
        "Left on the clipboard, not inserted",
      ],
      [
        pasted({ way: "kept", paste_method: null, app_name: null }),
        "Not inserted: it waited in History",
      ],
      [
        pasted({ way: "copied", paste_method: null, app_name: null }),
        "Copied to the clipboard instead of inserted",
      ],
      [
        pasted({ way: "failed", paste_method: null }),
        "Not inserted into iTerm2: inserting failed",
      ],
      [
        pasted({ way: "blocked", paste_method: null }),
        "Not inserted into iTerm2: inserting failed",
      ],
      [
        pasted({ way: "input_method", paste_method: null, app_name: null }),
        "Inserted into the app in front through DanyWhere's input method",
      ],
    ];
    setOsType("macos");
    for (const [delivered, expected] of cases) {
      const { unmount } = sentLine({ dictation: record({ delivered }) });
      expect(visibleText(document.body)).toContain(expected);
      expect(rawTextIn(document.body)).toEqual([]);
      unmount();
    }
  });

  test("a post-processed dictation shows its requests and then the text as it left", async () => {
    setOsType("macos");
    sentLine({
      versions: [
        transcription,
        {
          text: "Übergib das Nachsehen.",
          steps: [
            {
              ...aiStep,
              request: {
                system: null,
                user: "Clean it up.\n\n<transcript>\nÜbergib\n</transcript>",
                context_entry_ids: [],
              },
            },
          ],
        },
      ],
      dictation: record({
        delivered: pasted({ text: "Übergib das Nachsehen." }),
      }),
    });
    await press(toggle() as HTMLElement);
    const open = visibleText(document.body);
    expect(open).toContain("<transcript>");
    expect(open).toContain("Text as it left DanyWhere");
    expect(open.indexOf("<transcript>")).toBeLessThan(
      open.indexOf("Text as it left DanyWhere"),
    );
  });

  test("an entry from before shows nothing to open when it sent nothing", () => {
    sentLine();
    expect(buttonNames()).toEqual([]);
    expect(visibleText(document.body)).not.toContain("Inserted");
  });

  test("German", async () => {
    await switchTestLanguage("de");
    setOsType("macos");
    sentLine({ dictation: record() });
    expect(visibleText(document.body)).toContain(
      "Eingefügt in iTerm2: Zwischenablage (⌘V)",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });
});

// DanyWhere (user, 2026-12-08, "C 15: a"): under "Sent: nothing. Everything
// stayed on this computer." a button named "Show what was sent" promised
// what the line above it had just denied. There the button shows only the
// text as it left DanyWhere, so it is named by that: "Show the text" and
// "Hide the text". The same where only the recording went to a DanyWhere
// server (his "c" on how far that reaches): the recording went out, and the
// button shows the text. Where the entry went out as context of a later
// dictation it keeps its name, since there this very text was sent; and so
// it does with a request. What the button shows is as before everywhere.
describe("the button under the line Sent, named by what it shows", () => {
  const heardByServer: HistoryVersion = {
    text: transcription.text,
    steps: [
      {
        by: "transcription",
        at: AT * 1000,
        prompt_name: null,
        model: "parakeet-ultra",
        server: { name: "trooper-frankfurt", part: "ran", sent: true },
      },
    ],
  };

  const withRequest = (): Partial<SentLineEntry> => ({
    versions: [
      transcription,
      {
        text: "Übergib das Nachsehen.",
        steps: [
          {
            ...aiStep,
            request: {
              system: null,
              user: "Clean it up.\n\n<transcript>\nÜbergib\n</transcript>",
              context_entry_ids: [],
            },
          },
        ],
      },
    ],
    dictation: record({
      delivered: pasted({ text: "Übergib das Nachsehen." }),
    }),
  });

  test("under Sent: nothing it is Show the text, and Hide the text once open", async () => {
    setOsType("macos");
    sentLine({ dictation: record() });
    expect(visibleText(document.body)).toContain(
      "Sent: nothing. Everything stayed on this computer.",
    );
    expect(buttonNames()).toEqual(["Show the text"]);
    expect(expanded("Show the text")).toBe("false");
    expect(toggle() === null).toBe(true);

    await press(screen.getByRole("button"));
    expect(buttonNames()).toEqual(["Hide the text"]);
    expect(expanded("Hide the text")).toBe("true");
    expect(toggle() === null).toBe(true);
    const open = visibleText(document.body);
    expect(open).toContain("Text as it left DanyWhere");
    expect(open).toContain("Übergib das Nachsehen bitte an die Koordinatorin.");

    await press(screen.getByRole("button"));
    expect(buttonNames()).toEqual(["Show the text"]);
    expect(visibleText(document.body)).not.toContain(
      "Text as it left DanyWhere",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("with a request it is Show what was sent, and Hide what was sent once open", async () => {
    setOsType("macos");
    sentLine(withRequest());
    expect(buttonNames()).toEqual(["Show what was sent"]);
    expect(expanded("Show what was sent")).toBe("false");

    await press(screen.getByRole("button"));
    expect(expanded("Hide what was sent")).toBe("true");
    expect(has("Show what was sent")).toBe(false);
    expect(has("Show the text")).toBe(false);
    expect(has("Hide the text")).toBe(false);
    const open = visibleText(document.body);
    expect(open).toContain("<transcript>");
    expect(open).toContain("Text as it left DanyWhere");

    await press(screen.getByRole("button", { name: "Hide what was sent" }));
    expect(buttonNames()).toEqual(["Show what was sent"]);
  });

  test("a request of an entry from before, with no text kept, is Show what was sent", async () => {
    sentLine({ versions: withRequest().versions });
    expect(buttonNames()).toEqual(["Show what was sent"]);
    await press(screen.getByRole("button"));
    expect(has("Hide what was sent")).toBe(true);
    expect(has("Hide the text")).toBe(false);
    expect(visibleText(document.body)).not.toContain(
      "Text as it left DanyWhere",
    );
  });

  test("where only the recording went to a DanyWhere server it is Show the text", async () => {
    setOsType("macos");
    sentLine({ versions: [heardByServer], dictation: record() });
    expect(visibleText(document.body)).toContain(
      "Sent to the server trooper-frankfurt: recording",
    );
    expect(buttonNames()).toEqual(["Show the text"]);
    await press(screen.getByRole("button"));
    expect(buttonNames()).toEqual(["Hide the text"]);
    expect(visibleText(document.body)).toContain("Text as it left DanyWhere");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  // As context of a later dictation this very text was sent, so the button
  // keeps its name, though the text is all it has to show there as well.
  test("a dictation that went out as context of a later one keeps Show what was sent", async () => {
    setOsType("macos");
    sentLine({
      window_context: { ...context(), sent_as_context_at: AT + 600 },
      dictation: record(),
    });
    const text = visibleText(document.body);
    expect(text).toContain("Sent as context, ");
    expect(text).not.toContain("Sent: nothing");
    expect(buttonNames()).toEqual(["Show what was sent"]);
    await press(screen.getByRole("button"));
    expect(buttonNames()).toEqual(["Hide what was sent"]);
    expect(visibleText(document.body)).toContain("Text as it left DanyWhere");
  });

  test("a recording at a server and the entry as context together keep Show what was sent", async () => {
    setOsType("macos");
    sentLine({
      versions: [heardByServer],
      window_context: { ...context(), sent_as_context_at: AT + 600 },
      dictation: record(),
    });
    const text = visibleText(document.body);
    expect(text).toContain("Sent to the server trooper-frankfurt: recording");
    expect(text).toContain("Sent as context, ");
    expect(buttonNames()).toEqual(["Show what was sent"]);
    await press(screen.getByRole("button"));
    expect(buttonNames()).toEqual(["Hide what was sent"]);
  });

  test("German, under Gesendet: nichts", async () => {
    await switchTestLanguage("de");
    setOsType("macos");
    sentLine({ dictation: record() });
    expect(visibleText(document.body)).toContain(
      "Gesendet: nichts. Alles blieb auf diesem Computer.",
    );
    expect(buttonNames()).toEqual(["Text zeigen"]);
    await press(screen.getByRole("button"));
    expect(buttonNames()).toEqual(["Text ausblenden"]);
    expect(visibleText(document.body)).toContain(
      "Text, wie er DanyWhere verließ",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("German, with a request", async () => {
    await switchTestLanguage("de");
    setOsType("macos");
    sentLine(withRequest());
    expect(buttonNames()).toEqual(["Zeigen, was gesendet wurde"]);
    await press(screen.getByRole("button"));
    expect(has("Ausblenden, was gesendet wurde")).toBe(true);
    expect(has("Text ausblenden")).toBe(false);
    expect(has("Text zeigen")).toBe(false);
  });
});
