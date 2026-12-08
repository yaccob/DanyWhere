// DanyWhere (V2 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md; user, 2026-12-06):
// under every open History entry one line "Sent" says what left this
// computer: each AI step's request with its provider, model and what went
// along, the later dictations that took the entry as context, or nothing.
// "Show what was sent" shows each request exactly as it went out, frame and
// tags included; a request from before that was recorded shows what is
// known.
import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import React from "react";
import type {
  EntryWindowContext,
  HistoryEntry,
  HistoryVersion,
  VersionStep,
} from "@/bindings";
import { SentLine, type SentLineEntry } from "./SentLine";
import { timeOfDay } from "./historyDays";
import { formatDateTime } from "@/utils/dateFormat";
import { switchTestLanguage } from "@/test/i18n";
import { press, settle } from "@/test/render";
import { answerLocalModels, localModel } from "@/test/postProcessSetupFixtures";
import { rawTextIn, visibleText } from "@/test/visible";

const PROVIDERS = [
  { id: "anthropic", label: "Anthropic" },
  { id: "openrouter", label: "OpenRouter" },
  { id: "local", label: "DanyWhere (local)" },
  { id: "apple_intelligence", label: "Apple Intelligence" },
];

// 2026-12-06 04:48 local time, and minutes after it.
const AT = Math.floor(new Date(2026, 11, 6, 4, 48).getTime() / 1000);

const context = (
  fields: Partial<EntryWindowContext> = {},
): EntryWindowContext => ({
  window_app_id: "com.googlecode.iterm2",
  window_app_name: "iTerm2",
  window_title: "hetzner-gex45-gpu-angebot",
  context_requested: false,
  context_entry_ids: [],
  sent_as_context_at: null,
  word_replacements: [],
  ...fields,
});

const step = (
  by: VersionStep["by"],
  fields: Partial<VersionStep> = {},
): VersionStep => ({ by, at: null, prompt_name: null, ...fields });

const transcription: HistoryVersion = {
  text: "also die mail kannst du abschicken",
  steps: [step("transcription", { at: AT * 1000 })],
};

const FRAME =
  'You clean up dictations.\n\n<instructions name="Diktat (DE/EN) · Arbeit">\n  Clean it up.\n</instructions>';
const MESSAGE =
  "<context>\n<earlier_dictation>Also es schaut so aus</earlier_dictation>\n</context>\n\n<spoken_instruction>nichts verstanden</spoken_instruction>\n\n<transcript>\nalso die mail kannst du abschicken\n</transcript>";

const aiStep = (fields: Partial<VersionStep> = {}): VersionStep =>
  step("ai", {
    at: AT * 1000,
    prompt_name: "Diktat (DE/EN) · Arbeit",
    prompts: [{ name: "Diktat (DE/EN) · Arbeit", text: "Clean it up." }],
    profile: { id: "profile_1795300000001", name: "Arbeit" },
    provider: "anthropic",
    model: "claude-fable-5-2",
    spoken_instruction: true,
    instruction: "nichts verstanden",
    request: {
      system: FRAME,
      user: MESSAGE,
      context_entry_ids: [1851, 1852, 1853, 1854, 1855],
    },
    ...fields,
  });

const processed = (fields: Partial<VersionStep> = {}): HistoryVersion => ({
  text: "Du kannst die E-Mail abschicken.",
  steps: [step("transcription", { at: AT * 1000 }), aiStep(fields)],
});

const entry = (
  id: number,
  fields: Partial<SentLineEntry> = {},
): SentLineEntry => ({
  id,
  timestamp: AT,
  versions: [transcription],
  spoken_instruction: null,
  window_context: context(),
  post_processed_text: null,
  post_process_prompt: null,
  ...fields,
});

const line = (
  shownEntry: SentLineEntry,
  contextUsers: Pick<
    HistoryEntry,
    "id" | "timestamp" | "versions" | "window_context"
  >[] = [],
) =>
  render(
    <SentLine
      entry={shownEntry}
      contextUsers={contextUsers}
      providers={PROVIDERS}
    />,
  );

const toggle = () => screen.queryByRole("button", { name: /what was sent/u });

const blocks = () => Array.from(document.querySelectorAll("pre"));

describe("the line Sent", () => {
  test("an entry that sent nothing says so, with nothing to show", () => {
    line(entry(1858));
    expect(visibleText(document.body)).toContain(
      "Sent: nothing. Everything stayed on this computer.",
    );
    expect(toggle() === null).toBe(true);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("names the provider, the model and what went along", () => {
    line(
      entry(1857, {
        versions: [transcription, processed()],
        spoken_instruction: "nichts verstanden",
      }),
    );
    expect(visibleText(document.body)).toContain(
      "Sent to Anthropic (claude-fable-5-2): dictation, prompt, spoken instruction, and 5 earlier dictations",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("counts the prompts, names a typed instruction and the selection", () => {
    line(
      entry(1857, {
        versions: [
          transcription,
          processed({
            prompts: [
              { name: "Grammar", text: "Fix the grammar." },
              { name: "Formal", text: "Make it formal." },
            ],
            spoken_instruction: false,
            instruction: "kürzer",
            selection: "context",
            request: { system: FRAME, user: MESSAGE, context_entry_ids: [] },
          }),
        ],
      }),
    );
    expect(visibleText(document.body)).toContain(
      "Sent to Anthropic (claude-fable-5-2): dictation, 2 prompts, your instruction, and selected text",
    );
  });

  test("a model on this computer kept it here, named as in its menu", async () => {
    answerLocalModels([localModel()]);
    line(
      entry(1857, {
        versions: [
          transcription,
          processed({
            provider: "local",
            model: "gemma-4-12b",
            spoken_instruction: false,
            instruction: null,
            request: { system: FRAME, user: MESSAGE, context_entry_ids: [] },
          }),
        ],
      }),
    );
    await settle();
    const text = visibleText(document.body);
    expect(text).toContain(
      "To the local model Gemma 4 12B, stayed on this computer: dictation and prompt",
    );
    expect(text).not.toContain("Sent to");
    expect(text).not.toContain("gemma-4-12b");
  });

  test("so does Apple Intelligence", () => {
    line(
      entry(1857, {
        versions: [
          transcription,
          processed({
            provider: "apple_intelligence",
            model: null,
            spoken_instruction: false,
            instruction: null,
            request: { system: FRAME, user: MESSAGE, context_entry_ids: [] },
          }),
        ],
      }),
    );
    expect(visibleText(document.body)).toContain(
      "To Apple Intelligence, stayed on this computer: dictation and prompt",
    );
  });

  test("several requests, each with its version", () => {
    line(
      entry(1857, {
        versions: [
          transcription,
          processed({ spoken_instruction: false, instruction: null }),
          processed({
            provider: "openrouter",
            model: "baidu/ernie-5.5-flash",
            spoken_instruction: false,
            instruction: null,
            request: null,
          }),
        ],
      }),
    );
    const text = visibleText(document.body);
    expect(text).toContain(
      "Version 2: Sent to Anthropic (claude-fable-5-2): dictation, prompt, and 5 earlier dictations",
    );
    expect(text).toContain(
      "Version 3: Sent to OpenRouter (baidu/ernie-5.5-flash): dictation and prompt",
    );
  });
});

describe("sent as context of later dictations", () => {
  const later = (id: number, minutes: number, provider: string) => ({
    id,
    timestamp: AT + minutes * 60,
    versions: [
      transcription,
      processed({ provider, request: null, spoken_instruction: false }),
    ],
    window_context: context({
      context_requested: true,
      context_entry_ids: [1855],
    }),
  });

  test("names when and to whom", () => {
    line(entry(1855), [
      later(1856, -2, "anthropic"),
      later(1857, 0, "anthropic"),
    ]);
    const times = [AT - 120, AT].map((at) => timeOfDay(at, "en"));
    expect(visibleText(document.body)).toContain(
      `Sent as context of ${times[0]} and ${times[1]} to Anthropic`,
    );
    // Only its own requests are shown; it made none.
    expect(toggle() === null).toBe(true);
  });

  test("as context of a model on this computer it stayed here", () => {
    line(entry(1855), [later(1856, 0, "local")]);
    expect(visibleText(document.body)).toContain(
      `Given as context of ${timeOfDay(AT, "en")} to DanyWhere (local), stayed on this computer`,
    );
  });

  test("with the later dictations not loaded, when it last went", () => {
    line(entry(1855, { window_context: context({ sent_as_context_at: AT }) }));
    // On the entry's day its time, as every other line says it.
    expect(visibleText(document.body)).toContain(
      `Sent as context, ${timeOfDay(AT, "en")}`,
    );
    expect(visibleText(document.body)).not.toContain(
      formatDateTime(String(AT), "en"),
    );
    expect(visibleText(document.body)).not.toContain("nothing");
  });
});

describe("Show what was sent", () => {
  const sentEntry = (fields: Partial<VersionStep> = {}) =>
    entry(1857, {
      versions: [transcription, processed(fields)],
      spoken_instruction: "nichts verstanden",
    });

  test("shows the request word for word, frame and tags included", async () => {
    line(sentEntry());
    expect(blocks().length).toBe(0);
    await press(toggle() as HTMLElement);
    expect(toggle()?.getAttribute("aria-expanded")).toBe("true");
    const text = visibleText(document.body);
    // On the entry's day its time, as the lines above say it.
    expect(text).toContain(
      `Version 2 · ${timeOfDay(AT, "en")} · Anthropic · claude-fable-5-2`,
    );
    expect(text).not.toContain(formatDateTime(String(AT), "en"));
    expect(text).toContain("System message");
    expect(text).toContain("Message");
    const shown = blocks().map((block) => block.textContent);
    expect(shown.length).toBe(2);
    expect(shown[0] === FRAME).toBe(true);
    expect(shown[1] === MESSAGE).toBe(true);
    await press(toggle() as HTMLElement);
    expect(blocks().length).toBe(0);
  });

  test("a request made on another day names its date", async () => {
    const nextDay = AT + 24 * 3600;
    line(sentEntry({ at: nextDay * 1000 }));
    await press(toggle() as HTMLElement);
    expect(visibleText(document.body)).toContain(
      `Version 2 · ${formatDateTime(String(nextDay), "en")} · Anthropic`,
    );
  });

  test("one message without a system message is the request", async () => {
    line(sentEntry({ request: { system: null, user: MESSAGE } }));
    await press(toggle() as HTMLElement);
    const text = visibleText(document.body);
    expect(text).toContain("Request");
    expect(text).not.toContain("System message");
    expect(blocks().length).toBe(1);
    expect(blocks()[0].textContent === MESSAGE).toBe(true);
  });

  test("a request from before it was recorded shows what is known", async () => {
    line(sentEntry({ request: null }));
    await press(toggle() as HTMLElement);
    const text = visibleText(document.body);
    expect(text).toContain(
      "The frame and tags of this request weren't recorded yet.",
    );
    expect(text).toContain("Clean it up.");
    expect(text).toContain("Spoken instruction:");
    expect(text).toContain("nichts verstanden");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("an old version shows the text Handy's column kept for it", async () => {
    line(
      entry(1600, {
        versions: [
          transcription,
          { text: "Clean.", steps: [step("ai", { prompt_name: "Grammar" })] },
        ],
        post_processed_text: "Clean.",
        post_process_prompt: "Fix the grammar, old text.",
      }),
    );
    await press(toggle() as HTMLElement);
    const text = visibleText(document.body);
    expect(text).toContain("Sent:");
    expect(text).toContain("Fix the grammar, old text.");
  });

  test("an old version with only the prompt's name says so", async () => {
    line(
      entry(1700, {
        versions: [
          transcription,
          { text: "Clean.", steps: [step("ai", { prompt_name: "Grammar" })] },
        ],
      }),
    );
    // Its provider wasn't recorded either.
    expect(visibleText(document.body)).toContain(
      "Sent to the post-processing provider: dictation and prompt",
    );
    await press(toggle() as HTMLElement);
    expect(visibleText(document.body)).toContain(
      "Only the prompt's name was kept for this version.",
    );
  });
});

describe("in the user's language", () => {
  test("German", async () => {
    await switchTestLanguage("de");
    line(
      entry(1857, {
        versions: [transcription, processed()],
        spoken_instruction: "nichts verstanden",
      }),
    );
    expect(visibleText(document.body)).toContain(
      "Gesendet an Anthropic (claude-fable-5-2): Diktat, Prompt, gesprochene Anweisung und 5 frühere Diktate",
    );
    await press(
      screen.getByRole("button", { name: "Zeigen, was gesendet wurde" }),
    );
    const text = visibleText(document.body);
    expect(text).toContain("Fassung 2");
    expect(text).toContain("Systemnachricht");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("German, nothing sent", async () => {
    await switchTestLanguage("de");
    line(entry(1858));
    expect(visibleText(document.body)).toContain(
      "Gesendet: nichts. Alles blieb auf diesem Computer.",
    );
  });
});

// DanyWhere (user, 2026-12-08): with a DanyWhere server set, a dictation's
// recording goes to that server, for its text or for the words shown while
// it records. Until now the line said "nothing" of such a dictation when it
// had no post-processing.
describe("a recording a DanyWhere server got", () => {
  type Server = NonNullable<VersionStep["server"]>;
  const heardWith = (server: Server): HistoryVersion => ({
    text: "also die mail kannst du abschicken",
    steps: [
      step("transcription", {
        at: AT * 1000,
        model: "parakeet-ultra",
        server,
      }),
    ],
  });
  const RAN: Server = { name: "trooper-frankfurt", part: "ran", sent: true };

  test("names the server and what it got", () => {
    line(entry(1860, { versions: [heardWith(RAN)] }));
    const text = visibleText(document.body);
    expect(text).toContain(
      "Sent to the DanyWhere server trooper-frankfurt: recording",
    );
    expect(text).not.toContain("Sent: nothing");
    // No request to show word for word.
    expect(toggle() === null).toBe(true);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("also when this computer wrote the text and the server got the audio", () => {
    line(
      entry(1861, {
        versions: [
          heardWith({ name: "trooper-frankfurt", part: "failed", sent: true }),
        ],
      }),
    );
    expect(visibleText(document.body)).toContain(
      "Sent to the DanyWhere server trooper-frankfurt: recording",
    );
  });

  test("a server whose name isn't known is the DanyWhere server", () => {
    line(
      entry(1862, {
        versions: [heardWith({ part: "not_asked", sent: true })],
      }),
    );
    expect(visibleText(document.body)).toContain(
      "Sent to the DanyWhere server: recording",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("a recording the server never got stayed here", () => {
    line(entry(1863, { versions: [heardWith({ part: "unreachable" })] }));
    expect(visibleText(document.body)).toContain(
      "Sent: nothing. Everything stayed on this computer.",
    );
  });

  test("stands beside the request of its post-processing", () => {
    const polished: HistoryVersion = {
      text: "Du kannst die E-Mail abschicken.",
      steps: [aiStep()],
    };
    line(entry(1864, { versions: [heardWith(RAN), polished] }));
    const text = visibleText(document.body);
    expect(text).toContain(
      "Sent to the DanyWhere server trooper-frankfurt: recording",
    );
    expect(text).toContain("Sent to Anthropic (claude-fable-5-2): dictation");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("several recordings, each with its version", () => {
    line(entry(1865, { versions: [heardWith(RAN), heardWith(RAN)] }));
    const text = visibleText(document.body);
    expect(text).toContain(
      "Version 1: Sent to the DanyWhere server trooper-frankfurt: recording",
    );
    expect(text).toContain(
      "Version 2: Sent to the DanyWhere server trooper-frankfurt: recording",
    );
  });

  test("German", async () => {
    await switchTestLanguage("de");
    line(entry(1866, { versions: [heardWith(RAN)] }));
    expect(visibleText(document.body)).toContain(
      "Gesendet an den DanyWhere Server trooper-frankfurt: Aufnahme",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });
});
