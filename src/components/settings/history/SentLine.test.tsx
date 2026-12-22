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
      "Sent to “Anthropic” (claude-fable-5-2): dictation, prompt, spoken instruction, and 5 earlier dictations",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("names the text pieces that went with the dictation", () => {
    line(
      entry(1857, {
        versions: [transcription, processed({ text_pieces: 1 })],
      }),
    );
    expect(visibleText(document.body)).toContain(
      "Sent to “Anthropic” (claude-fable-5-2): dictation, 1 piece of text, prompt, spoken instruction, and 5 earlier dictations",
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
      "Sent to “Anthropic” (claude-fable-5-2): dictation, 2 prompts, your instruction, and selected text",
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
      "To “Apple Intelligence”, stayed on this computer: dictation and prompt",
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
      "Version 2: Sent to “Anthropic” (claude-fable-5-2): dictation, prompt, and 5 earlier dictations",
    );
    expect(text).toContain(
      "Version 3: Sent to “OpenRouter” (baidu/ernie-5.5-flash): dictation and prompt",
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
      `Sent as context of ${times[0]} and ${times[1]} to “Anthropic”`,
    );
    // Only its own requests are shown; it made none.
    expect(toggle() === null).toBe(true);
  });

  // DanyWhere: the later dictation ran with the local model, and the
  // profile of the application it went into did it again with Anthropic,
  // again with the entry (`VersionStep.replaced` keeps the local step).
  test("a redo that took it to a provider names the provider, whichever step comes first", () => {
    const took = (provider: string) =>
      aiStep({
        provider,
        request: { system: FRAME, user: MESSAGE, context_entry_ids: [1855] },
      });
    for (const [own, redo] of [
      ["local", "anthropic"],
      ["anthropic", "local"],
    ]) {
      const { unmount } = line(entry(1855), [
        {
          id: 1856,
          timestamp: AT,
          versions: [
            transcription,
            {
              text: "Du kannst die E-Mail abschicken.",
              steps: [
                step("transcription", { at: AT * 1000 }),
                { ...took(redo), replaced: took(own) },
              ],
            },
          ],
          window_context: context({
            context_requested: true,
            context_entry_ids: [1855],
          }),
        },
      ]);
      const text = visibleText(document.body);
      expect(text).toContain(
        `Sent as context of ${timeOfDay(AT, "en")} to “Anthropic”`,
      );
      expect(text).not.toContain("stayed on this computer");
      unmount();
    }
  });

  test("as context of a model on this computer it stayed here", () => {
    line(entry(1855), [later(1856, 0, "local")]);
    expect(visibleText(document.body)).toContain(
      `Given as context of ${timeOfDay(AT, "en")} to “DanyWhere (local)”, stayed on this computer`,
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
      "Gesendet an „Anthropic“ (claude-fable-5-2): Diktat, Prompt, gesprochene Anweisung und 5 frühere Diktate",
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
    expect(text).toContain("Sent to the server trooper-frankfurt: recording");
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
      "Sent to the server trooper-frankfurt: recording",
    );
  });

  test("a server whose name isn't known is the DanyWhere server", () => {
    line(
      entry(1862, {
        versions: [heardWith({ part: "not_asked", sent: true })],
      }),
    );
    expect(visibleText(document.body)).toContain(
      "Sent to the server: recording",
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
    expect(text).toContain("Sent to the server trooper-frankfurt: recording");
    expect(text).toContain("Sent to “Anthropic” (claude-fable-5-2): dictation");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("several recordings, each with its version", () => {
    line(entry(1865, { versions: [heardWith(RAN), heardWith(RAN)] }));
    const text = visibleText(document.body);
    expect(text).toContain(
      "Version 1: Sent to the server trooper-frankfurt: recording",
    );
    expect(text).toContain(
      "Version 2: Sent to the server trooper-frankfurt: recording",
    );
  });

  test("kept with the entry once the version that said it is gone", () => {
    line(
      entry(1867, {
        versions: [heardWith({ part: "unreachable" })],
        recording_servers: [{ name: "trooper-frankfurt", at: AT * 1000 }],
      }),
    );
    const text = visibleText(document.body);
    expect(text).toContain("Sent to the server trooper-frankfurt: recording");
    expect(text).not.toContain("Version");
    expect(text).not.toContain("Sent: nothing");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("says it isn't known where the kept servers can't be read here", () => {
    line(
      entry(1870, {
        versions: [heardWith({ part: "unreachable" })],
        recording_servers_unreadable: true,
      }),
    );
    const text = visibleText(document.body);
    expect(text).toContain(
      "Which servers got the recording isn't known: a newer version of DanyWhere wrote that part of the entry.",
    );
    expect(text).not.toContain("Sent: nothing");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("kept beside the versions that still say it", () => {
    line(
      entry(1868, {
        versions: [heardWith(RAN), heardWith(RAN)],
        recording_servers: [
          { name: "trooper-frankfurt", at: AT * 1000 },
          { name: "DanyWhere", at: AT * 1000 },
        ],
      }),
    );
    const text = visibleText(document.body);
    expect(text).toContain(
      "Version 2: Sent to the server trooper-frankfurt: recording",
    );
    expect(text).toContain("Sent to the server DanyWhere: recording");
    expect(text.match(/trooper-frankfurt: recording/g)?.length).toBe(2);
  });

  test("German", async () => {
    await switchTestLanguage("de");
    line(entry(1866, { versions: [heardWith(RAN)] }));
    expect(visibleText(document.body)).toContain(
      "Gesendet an den Server trooper-frankfurt: Aufnahme",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });
});

// DanyWhere (user, 2026-12-08, "63: a"): a post-processing a DanyWhere
// server had to do with. What reached the server stands as sent to it, with
// what went along: to the server alone where a model of its own
// post-processed (no provider got anything), to the server and through it
// to the profile's provider where it handed the request on, and to the
// server and then to the provider where the server didn't get it done.
describe("a post-processing a DanyWhere server had to do with", () => {
  type Server = NonNullable<VersionStep["server"]>;
  const RAN: Server = { name: "trooper-frankfurt", part: "ran", sent: true };
  const PLAIN = { spoken_instruction: false, instruction: null };
  const REQUEST = { system: FRAME, user: MESSAGE, context_entry_ids: [] };

  /** A dictation post-processed by a model of the server's own. */
  const byServerModel = (fields: Partial<VersionStep> = {}) =>
    entry(1870, {
      versions: [
        transcription,
        processed({
          ...PLAIN,
          provider: null,
          model: "gemma-4-12b",
          request: REQUEST,
          server: RAN,
          ...fields,
        }),
      ],
    });

  /** One the profile's provider post-processed, with what `server` had to
   * do with it. */
  const byProvider = (server: Server, fields: Partial<VersionStep> = {}) =>
    entry(1871, {
      versions: [
        transcription,
        processed({ ...PLAIN, request: REQUEST, server, ...fields }),
      ],
    });

  test("a model of the server's own: sent to the server, to no provider", async () => {
    answerLocalModels([localModel()]);
    line(byServerModel());
    await settle();
    const text = visibleText(document.body);
    // The model by the name the app has for it, as the settings show it.
    expect(text).toContain(
      "Sent to the server trooper-frankfurt (Gemma 4 12B): dictation and prompt",
    );
    expect(text).not.toContain("gemma-4-12b");
    expect(text).not.toContain("post-processing provider");
    expect(text).not.toContain("Sent: nothing");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("a model the app has no name for goes by the server's id", async () => {
    answerLocalModels([localModel()]);
    line(byServerModel({ model: "ministral-3-3b" }));
    await settle();
    expect(visibleText(document.body)).toContain(
      "Sent to the server trooper-frankfurt (ministral-3-3b): dictation and prompt",
    );
  });

  test("names what went along, as for a provider", async () => {
    answerLocalModels([localModel()]);
    line(
      byServerModel({
        prompts: [
          { name: "Grammar", text: "Fix the grammar." },
          { name: "Formal", text: "Make it formal." },
        ],
        instruction: "kürzer",
        selection: "context",
        request: { system: FRAME, user: MESSAGE, context_entry_ids: [1851] },
      }),
    );
    await settle();
    expect(visibleText(document.body)).toContain(
      "Sent to the server trooper-frankfurt (Gemma 4 12B): dictation, 2 prompts, your instruction, selected text, and 1 earlier dictation",
    );
  });

  test("a server whose name isn't known is the DanyWhere server", () => {
    line(byServerModel({ server: { part: "ran", sent: true } }));
    const text = visibleText(document.body);
    expect(text).toContain("Sent to the server: dictation and prompt");
    expect(text).not.toContain("post-processing provider");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("handed on: sent to the server and through it to the provider", () => {
    line(byProvider(RAN));
    const text = visibleText(document.body);
    expect(text).toContain(
      "Sent to the server trooper-frankfurt and through it to “Anthropic” (claude-fable-5-2): dictation and prompt",
    );
    // One row says both, and no row of the provider's own follows it (the
    // row under it is the profile's API key's, see below).
    expect(text).not.toContain("Sent to “Anthropic”");
    expect(
      Array.from(document.querySelectorAll("li")).filter((row) =>
        visibleText(row).startsWith("Sent to"),
      ).length,
    ).toBe(1);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("handed on by a server whose name isn't known", () => {
    line(byProvider({ part: "ran", sent: true }));
    expect(visibleText(document.body)).toContain(
      "Sent to the server and through it to “Anthropic” (claude-fable-5-2): dictation and prompt",
    );
  });

  test("the server got it and didn't get it done: sent to it, then to the provider", () => {
    line(byProvider({ name: "trooper-frankfurt", part: "failed", sent: true }));
    const rows = Array.from(document.querySelectorAll("li")).map((row) =>
      visibleText(row).trim(),
    );
    expect(rows).toEqual([
      "Sent to the server trooper-frankfurt: dictation and prompt",
      "Sent to “Anthropic” (claude-fable-5-2): dictation and prompt",
    ]);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("the server never got it: sent to the provider alone", () => {
    for (const server of [
      { part: "unreachable" },
      { name: "trooper-frankfurt", part: "not_offered" },
    ] as Server[]) {
      const { unmount } = line(byProvider(server));
      const rows = Array.from(document.querySelectorAll("li")).map((row) =>
        visibleText(row).trim(),
      );
      expect(rows).toEqual([
        "Sent to “Anthropic” (claude-fable-5-2): dictation and prompt",
      ]);
      unmount();
    }
  });

  test("the server got it, a model on this computer post-processed then", async () => {
    answerLocalModels([localModel()]);
    line(
      byProvider(
        { name: "trooper-frankfurt", part: "failed", sent: true },
        { provider: "local", model: "gemma-4-12b" },
      ),
    );
    await settle();
    const rows = Array.from(document.querySelectorAll("li")).map((row) =>
      visibleText(row).trim(),
    );
    expect(rows).toEqual([
      "Sent to the server trooper-frankfurt: dictation and prompt",
      "To the local model Gemma 4 12B, stayed on this computer: dictation and prompt",
    ]);
    // The upload sign, not the laptop: the server got it.
    expect(document.querySelector("svg[class*='cloud-upload']")).not.toBeNull();
  });

  test("stands beside the recording the server got", async () => {
    answerLocalModels([localModel()]);
    const heard: HistoryVersion = {
      text: "also die mail kannst du abschicken",
      steps: [
        step("transcription", {
          at: AT * 1000,
          model: "parakeet-ultra",
          server: RAN,
        }),
      ],
    };
    const polished: HistoryVersion = {
      text: "Du kannst die E-Mail abschicken.",
      steps: [
        aiStep({
          ...PLAIN,
          provider: null,
          model: "gemma-4-12b",
          request: REQUEST,
          server: RAN,
        }),
      ],
    };
    line(entry(1872, { versions: [heard, polished] }));
    await settle();
    const rows = Array.from(document.querySelectorAll("li")).map((row) =>
      visibleText(row).trim(),
    );
    expect(rows).toEqual([
      "Sent to the server trooper-frankfurt: recording",
      "Sent to the server trooper-frankfurt (Gemma 4 12B): dictation and prompt",
    ]);
  });

  test("several requests, each row with its version", () => {
    line(
      entry(1873, {
        versions: [
          transcription,
          processed({ ...PLAIN, request: REQUEST, server: RAN }),
          processed({
            ...PLAIN,
            request: REQUEST,
            server: { name: "trooper-frankfurt", part: "failed", sent: true },
          }),
        ],
      }),
    );
    const rows = Array.from(document.querySelectorAll("li")).map((row) =>
      visibleText(row).trim(),
    );
    expect(rows).toEqual([
      "Version 2: Sent to the server trooper-frankfurt and through it to “Anthropic” (claude-fable-5-2): dictation and prompt",
      // The profile's API key went along (see the tests below).
      "Version 2: The profile's API key for “Anthropic” went to the server with it.",
      "Version 3: Sent to the server trooper-frankfurt: dictation and prompt",
      "Version 3: Sent to “Anthropic” (claude-fable-5-2): dictation and prompt",
    ]);
  });

  test("Show what was sent names the server and its model over the request", async () => {
    answerLocalModels([localModel()]);
    line(byServerModel());
    await settle();
    await press(toggle() as HTMLElement);
    const text = visibleText(document.body);
    expect(text).toContain(
      `Version 2 · ${timeOfDay(AT, "en")} · trooper-frankfurt · Gemma 4 12B`,
    );
    const shown = blocks().map((block) => block.textContent);
    expect(shown.length).toBe(2);
    expect(shown[0] === FRAME).toBe(true);
    expect(shown[1] === MESSAGE).toBe(true);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("Show what was sent names the server before the provider it asked", async () => {
    line(byProvider(RAN));
    await press(toggle() as HTMLElement);
    expect(visibleText(document.body)).toContain(
      `Version 2 · ${timeOfDay(AT, "en")} · trooper-frankfurt · Anthropic · claude-fable-5-2`,
    );
  });

  test("a post-processing no server was to run reads as before", () => {
    line(
      entry(1874, {
        versions: [transcription, processed({ ...PLAIN, request: REQUEST })],
      }),
    );
    const rows = Array.from(document.querySelectorAll("li")).map((row) =>
      visibleText(row).trim(),
    );
    expect(rows).toEqual([
      "Sent to “Anthropic” (claude-fable-5-2): dictation and prompt",
    ]);
  });

  test("German", async () => {
    await switchTestLanguage("de");
    answerLocalModels([localModel()]);
    const { unmount } = line(byServerModel());
    await settle();
    expect(visibleText(document.body)).toContain(
      "Gesendet an den Server trooper-frankfurt (Gemma 4 12B): Diktat und Prompt",
    );
    expect(rawTextIn(document.body)).toEqual([]);
    unmount();
    line(byProvider(RAN));
    expect(visibleText(document.body)).toContain(
      "Gesendet an den Server trooper-frankfurt und über ihn an „Anthropic“ (claude-fable-5-2): Diktat und Prompt",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });
});

// DanyWhere (user, 2026-12-08, "79 Alle drei jetzt beheben."): three gaps in
// what History says left this computer once a DanyWhere server
// post-processes. What the tests below share:

type ServerOfStep = NonNullable<VersionStep["server"]>;
const SERVER_RAN: ServerOfStep = {
  name: "trooper-frankfurt",
  part: "ran",
  sent: true,
};
const SERVER_FAILED: ServerOfStep = {
  name: "trooper-frankfurt",
  part: "failed",
  sent: true,
};
/** The server was to run it and never got the request. */
const NEVER_GOT_IT: ServerOfStep[] = [
  { part: "unreachable" },
  { name: "trooper-frankfurt", part: "not_offered" },
  { name: "trooper-frankfurt", part: "failed", sent: false },
];
const NO_INSTRUCTION = { spoken_instruction: false, instruction: null };
const STORED = { system: FRAME, user: MESSAGE, context_entry_ids: [] };

/** A post-processing by a model of the server's own: no provider. */
const ownModelStep = (
  fields: Partial<VersionStep> = {},
): Partial<VersionStep> => ({
  ...NO_INSTRUCTION,
  provider: null,
  model: "gemma-4-12b",
  request: STORED,
  server: SERVER_RAN,
  ...fields,
});

/** One by the profile's provider, with what `server` had to do with it. */
const providerStep = (
  server: ServerOfStep | null | undefined,
  fields: Partial<VersionStep> = {},
): Partial<VersionStep> => ({
  ...NO_INSTRUCTION,
  request: STORED,
  server,
  ...fields,
});

/** A dictation with one post-processed version per step of `steps`. */
const dictation = (id: number, ...steps: Partial<VersionStep>[]) =>
  entry(id, {
    versions: [transcription, ...steps.map((fields) => processed(fields))],
  });

/** The rows of the line "Sent", as they read. */
const rowTexts = () =>
  Array.from(document.querySelectorAll("li")).map((row) =>
    visibleText(row).trim(),
  );

/** Whether the page shows `text` anywhere. */
const shows = (text: string): boolean =>
  visibleText(document.body).includes(text);

// Gap 1 (the user's "84: a": a sentence of its own under the row): a
// request the server handed on carried the profile's API key for the
// provider to the server. A model of the server's own is asked without a
// key. A step the server got and didn't get done says what kind of job the
// server got only since that is kept (the tests on the way back below); one
// from before says nothing of a key.
describe("the profile's API key at a DanyWhere server", () => {
  const KEY =
    "The profile's API key for “Anthropic” went to the server with it.";
  const VIA =
    "Sent to the server trooper-frankfurt and through it to “Anthropic” (claude-fable-5-2): dictation and prompt";
  const TO_PROVIDER =
    "Sent to “Anthropic” (claude-fable-5-2): dictation and prompt";

  test("handed on: a row of its own under it says the key went to the server", () => {
    line(dictation(1880, providerStep(SERVER_RAN)));
    expect(rowTexts()).toEqual([VIA, KEY]);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("handed on by a server whose name isn't known: the same sentence", () => {
    line(dictation(1881, providerStep({ part: "ran", sent: true })));
    expect(rowTexts()).toEqual([
      "Sent to the server and through it to “Anthropic” (claude-fable-5-2): dictation and prompt",
      KEY,
    ]);
  });

  test("names the provider the key is for, without its model", () => {
    line(
      dictation(
        1882,
        providerStep(SERVER_RAN, {
          provider: "openrouter",
          model: "baidu/ernie-5.5-flash",
        }),
      ),
    );
    expect(rowTexts()[1]).toBe(
      "The profile's API key for “OpenRouter” went to the server with it.",
    );
  });

  test("not for a model of the server's own: it is asked without a key", async () => {
    answerLocalModels([localModel()]);
    line(dictation(1883, ownModelStep()));
    await settle();
    expect(rowTexts()).toEqual([
      "Sent to the server trooper-frankfurt (Gemma 4 12B): dictation and prompt",
    ]);
    expect(shows("API key")).toBe(false);
  });

  test("not without a server", () => {
    for (const server of [undefined, null]) {
      const { unmount } = line(dictation(1884, providerStep(server)));
      expect(rowTexts()).toEqual([TO_PROVIDER]);
      expect(shows("API key")).toBe(false);
      unmount();
    }
  });

  test("not where the server didn't get it done and the step says nothing of a key", () => {
    // A step from before the key was kept, and one whose server got a job
    // for a model of its own.
    for (const server of [
      SERVER_FAILED,
      { name: "trooper-frankfurt", part: "unreachable", sent: true },
      { ...SERVER_FAILED, with_key: false },
    ] as ServerOfStep[]) {
      const { unmount } = line(dictation(1885, providerStep(server)));
      expect(rowTexts()).toEqual([
        "Sent to the server trooper-frankfurt: dictation and prompt",
        TO_PROVIDER,
      ]);
      expect(shows("API key")).toBe(false);
      unmount();
    }
  });

  test("not where the server never got the request", () => {
    for (const server of NEVER_GOT_IT) {
      const { unmount } = line(dictation(1886, providerStep(server)));
      expect(rowTexts()).toEqual([TO_PROVIDER]);
      expect(shows("API key")).toBe(false);
      unmount();
    }
  });

  test("German", async () => {
    await switchTestLanguage("de");
    line(dictation(1887, providerStep(SERVER_RAN)));
    expect(rowTexts()).toEqual([
      "Gesendet an den Server trooper-frankfurt und über ihn an „Anthropic“ (claude-fable-5-2): Diktat und Prompt",
      "Der API-Schlüssel des Profils für „Anthropic“ ging mit an den Server.",
    ]);
    expect(rawTextIn(document.body)).toEqual([]);
  });
});

// DanyWhere (user, 2026-12-08, "102: a"): a step keeps whether the job the
// server got carried the profile's API key (`StepServer.with_key`). So the
// key's row stands on the way back too, where the server got a job to hand
// on and didn't get it done: directly under the server's row, before the
// row of the provider this computer asked then. An entry from before that
// was kept stays without the row.
describe("the profile's API key on the way back", () => {
  const WITH_KEY: ServerOfStep = { ...SERVER_FAILED, with_key: true };
  const TO_SERVER =
    "Sent to the server trooper-frankfurt: dictation and prompt";
  const KEY =
    "The profile's API key for “Anthropic” went to the server with it.";
  const TO_PROVIDER =
    "Sent to “Anthropic” (claude-fable-5-2): dictation and prompt";
  const VIA =
    "Sent to the server trooper-frankfurt and through it to “Anthropic” (claude-fable-5-2): dictation and prompt";

  test("the server got a job to hand on and didn't get it done: the key's row under the server's, before the provider's", () => {
    for (const server of [
      WITH_KEY,
      {
        name: "trooper-frankfurt",
        part: "unreachable",
        sent: true,
        with_key: true,
      },
    ] as ServerOfStep[]) {
      const { unmount } = line(dictation(1900, providerStep(server)));
      expect(rowTexts()).toEqual([TO_SERVER, KEY, TO_PROVIDER]);
      expect(rawTextIn(document.body)).toEqual([]);
      unmount();
    }
  });

  test("by a server whose name isn't known", () => {
    line(
      dictation(
        1901,
        providerStep({ part: "failed", sent: true, with_key: true }),
      ),
    );
    expect(rowTexts()).toEqual([
      "Sent to the server: dictation and prompt",
      KEY,
      TO_PROVIDER,
    ]);
  });

  test("names the provider of the step, the one the key is for", () => {
    line(
      dictation(
        1902,
        providerStep(WITH_KEY, {
          provider: "openrouter",
          model: "baidu/ernie-5.5-flash",
        }),
      ),
    );
    expect(rowTexts()).toEqual([
      TO_SERVER,
      "The profile's API key for “OpenRouter” went to the server with it.",
      "Sent to “OpenRouter” (baidu/ernie-5.5-flash): dictation and prompt",
    ]);
  });

  test("not where the request never reached the server, whatever the step says", () => {
    for (const server of [
      { part: "unreachable", with_key: true },
      { name: "trooper-frankfurt", part: "not_offered", with_key: true },
      {
        name: "trooper-frankfurt",
        part: "failed",
        sent: false,
        with_key: true,
      },
    ] as ServerOfStep[]) {
      const { unmount } = line(dictation(1903, providerStep(server)));
      expect(rowTexts()).toEqual([TO_PROVIDER]);
      expect(shows("API key")).toBe(false);
      unmount();
    }
  });

  test("handed on: one row of the key, with the step saying so as without", () => {
    for (const server of [
      SERVER_RAN,
      { ...SERVER_RAN, with_key: true },
      { ...SERVER_RAN, with_key: false },
    ] as ServerOfStep[]) {
      const { unmount } = line(dictation(1904, providerStep(server)));
      expect(rowTexts()).toEqual([VIA, KEY]);
      unmount();
    }
  });

  test("never for a model of the server's own, whatever the step says", async () => {
    answerLocalModels([localModel()]);
    line(
      dictation(
        1905,
        ownModelStep({ server: { ...SERVER_RAN, with_key: true } }),
      ),
    );
    await settle();
    expect(rowTexts()).toEqual([
      "Sent to the server trooper-frankfurt (Gemma 4 12B): dictation and prompt",
    ]);
    expect(shows("API key")).toBe(false);
  });

  test("several requests: the row stands with the request whose server got the key", () => {
    line(
      dictation(
        1906,
        providerStep(SERVER_FAILED),
        providerStep(WITH_KEY),
        providerStep(undefined),
        providerStep(SERVER_RAN),
      ),
    );
    expect(rowTexts()).toEqual([
      // An entry from before the key was kept, or a job for a model of the
      // server's own: no row.
      `Version 2: ${TO_SERVER}`,
      `Version 2: ${TO_PROVIDER}`,
      `Version 3: ${TO_SERVER}`,
      `Version 3: ${KEY}`,
      `Version 3: ${TO_PROVIDER}`,
      `Version 4: ${TO_PROVIDER}`,
      `Version 5: ${VIA}`,
      `Version 5: ${KEY}`,
    ]);
  });

  test("the note over the request shown stays as it is", async () => {
    line(dictation(1907, providerStep(WITH_KEY)));
    await press(toggle() as HTMLElement);
    const text = visibleText(document.body);
    expect(text).toContain(
      "The server trooper-frankfurt got the same contents first and didn't post-process them. What it got wasn't kept; this is the request to “Anthropic”.",
    );
    // The key is named once, in the row above; the request shows as stored.
    expect(text.split(KEY).length - 1).toBe(1);
    const shown = blocks().map((block) => block.textContent);
    expect(shown.length).toBe(2);
    expect(shown[0] === FRAME).toBe(true);
    expect(shown[1] === MESSAGE).toBe(true);
  });

  test("as context of a later dictation nothing is said of that dictation's key", () => {
    const laterWith = (
      id: number,
      minutes: number,
      fields: Partial<VersionStep>,
    ) => ({
      id,
      timestamp: AT + minutes * 60,
      versions: [transcription, processed({ ...fields, request: null })],
      window_context: context({
        context_requested: true,
        context_entry_ids: [1855],
      }),
    });
    const at = (minutes: number) => timeOfDay(AT + minutes * 60, "en");
    line(entry(1855), [
      laterWith(1856, -2, providerStep(SERVER_FAILED)),
      laterWith(1857, 0, providerStep(WITH_KEY)),
    ]);
    // With the key and without it, the dictations went the same way.
    expect(rowTexts()).toEqual([
      `Sent as context of ${at(-2)} and ${at(0)} to the server trooper-frankfurt`,
      `Sent as context of ${at(-2)} and ${at(0)} to “Anthropic”`,
    ]);
    expect(shows("API key")).toBe(false);
  });

  test("German", async () => {
    await switchTestLanguage("de");
    line(dictation(1908, providerStep(WITH_KEY)));
    expect(rowTexts()).toEqual([
      "Gesendet an den Server trooper-frankfurt: Diktat und Prompt",
      "Der API-Schlüssel des Profils für „Anthropic“ ging mit an den Server.",
      "Gesendet an „Anthropic“ (claude-fable-5-2): Diktat und Prompt",
    ]);
    expect(rawTextIn(document.body)).toEqual([]);
  });
});

// Gap 2: a later dictation that took the entry as context sent it wherever
// its own request went. Until now the row named no destination where a
// model of the server's own post-processed, and only the provider where the
// server handed the request on or didn't get it done.
describe("sent as context of later dictations a DanyWhere server had to do with", () => {
  /** A later dictation that took entry 1855 as context, post-processed as
   * `fields` say. */
  const laterWith = (
    id: number,
    minutes: number,
    fields: Partial<VersionStep>,
  ) => ({
    id,
    timestamp: AT + minutes * 60,
    versions: [transcription, processed({ ...fields, request: null })],
    window_context: context({
      context_requested: true,
      context_entry_ids: [1855],
    }),
  });
  const at = (minutes = 0, language = "en") =>
    timeOfDay(AT + minutes * 60, language);
  const TO_SERVER = `Sent as context of ${at()} to the server trooper-frankfurt`;
  const TO_PROVIDER = `Sent as context of ${at()} to “Anthropic”`;

  test("a model of the server's own: to the server, and to no provider", () => {
    line(entry(1855), [laterWith(1856, 0, ownModelStep())]);
    expect(rowTexts()).toEqual([TO_SERVER]);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("a model of a server whose name isn't known", () => {
    line(entry(1855), [
      laterWith(1856, 0, ownModelStep({ server: { part: "ran", sent: true } })),
    ]);
    expect(rowTexts()).toEqual([`Sent as context of ${at()} to the server`]);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("handed on: to the server and through it to the provider", () => {
    line(entry(1855), [laterWith(1856, 0, providerStep(SERVER_RAN))]);
    expect(rowTexts()).toEqual([`${TO_SERVER} and through it to “Anthropic”`]);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("handed on by a server whose name isn't known", () => {
    line(entry(1855), [
      laterWith(1856, 0, providerStep({ part: "ran", sent: true })),
    ]);
    expect(rowTexts()).toEqual([
      `Sent as context of ${at()} to the server and through it to “Anthropic”`,
    ]);
  });

  test("the server got it and didn't get it done: to it, then to the provider", () => {
    for (const server of [
      SERVER_FAILED,
      { name: "trooper-frankfurt", part: "unreachable", sent: true },
    ] as ServerOfStep[]) {
      const { unmount } = line(entry(1855), [
        laterWith(1856, 0, providerStep(server)),
      ]);
      expect(rowTexts()).toEqual([TO_SERVER, TO_PROVIDER]);
      unmount();
    }
  });

  test("a job the server may have got, then the provider: of the server what the dictation says", () => {
    const unsure: ServerOfStep = {
      name: "trooper-frankfurt",
      part: "unreachable",
      sent: true,
      unsure: true,
    };
    const later = laterWith(1856, 0, providerStep(unsure));
    const { unmount } = line(entry(1855), [later]);
    expect(rowTexts()).toEqual([
      `Not certain, no answer came: ${TO_SERVER}`,
      TO_PROVIDER,
    ]);
    unmount();
    // The dictation's own line says the same of the server.
    line(entry(1856, { versions: later.versions }), []);
    expect(rowTexts()[0]?.startsWith("Not certain, no answer came:")).toBe(
      true,
    );
  });

  test("the server got it, a model on this computer post-processed then: it left this computer", () => {
    line(entry(1855), [
      laterWith(
        1856,
        0,
        providerStep(SERVER_FAILED, { provider: "local", model: null }),
      ),
    ]);
    expect(rowTexts()).toEqual([
      TO_SERVER,
      `Given as context of ${at()} to “DanyWhere (local)”, stayed on this computer`,
    ]);
    // The upload sign, not the laptop: the server got it.
    expect(document.querySelector("svg[class*='cloud-upload']") !== null).toBe(
      true,
    );
  });

  test("the server never got it: to the provider alone, as without a server", () => {
    for (const server of [...NEVER_GOT_IT, undefined, null]) {
      const { unmount } = line(entry(1855), [
        laterWith(1856, 0, providerStep(server)),
      ]);
      expect(rowTexts()).toEqual([TO_PROVIDER]);
      unmount();
    }
  });

  test("the dictations that went the same way share a row, another way has its own", () => {
    line(entry(1855), [
      laterWith(1856, -2, providerStep(SERVER_RAN)),
      laterWith(1857, 0, providerStep(SERVER_RAN)),
      laterWith(1858, 3, providerStep(undefined)),
    ]);
    expect(rowTexts()).toEqual([
      `Sent as context of ${at(-2)} and ${at()} to the server trooper-frankfurt and through it to “Anthropic”`,
      `Sent as context of ${at(3)} to “Anthropic”`,
    ]);
  });

  test("German", async () => {
    await switchTestLanguage("de");
    const { unmount } = line(entry(1855), [laterWith(1856, 0, ownModelStep())]);
    const time = at(0, "de");
    expect(rowTexts()).toEqual([
      `Gesendet als Kontext von ${time} an den Server trooper-frankfurt`,
    ]);
    expect(rawTextIn(document.body)).toEqual([]);
    unmount();
    line(entry(1855), [laterWith(1856, 0, providerStep(SERVER_RAN))]);
    expect(rowTexts()).toEqual([
      `Gesendet als Kontext von ${time} an den Server trooper-frankfurt und über ihn an „Anthropic“`,
    ]);
    expect(rawTextIn(document.body)).toEqual([]);
  });
});

// Gap 3 (the user's "85: a": a note over the request shown, nothing changed
// in what is stored): where the server got a request and didn't get it
// done, only the request this computer then sent to the provider is kept.
// "Show what was sent" says so over that request.
describe("Show what was sent, where a DanyWhere server got it first", () => {
  const FIRST = "got the same contents first";
  const NOTE =
    "The server trooper-frankfurt got the same contents first and didn't post-process them. What it got wasn't kept; this is the request to “Anthropic”.";

  test("the server didn't get it done: a note over the request to the provider", async () => {
    line(dictation(1890, providerStep(SERVER_FAILED)));
    // Nothing of it before the request is shown.
    expect(shows(FIRST)).toBe(false);
    await press(toggle() as HTMLElement);
    const text = visibleText(document.body);
    expect(text).toContain(NOTE);
    // Under the request's heading, over the request.
    const heading = `Version 2 · ${timeOfDay(AT, "en")} · Anthropic · claude-fable-5-2`;
    expect(text.indexOf(heading) < text.indexOf(NOTE)).toBe(true);
    expect(text.indexOf(NOTE) < text.indexOf("System message")).toBe(true);
    // What is stored shows as it is.
    const shown = blocks().map((block) => block.textContent);
    expect(shown.length).toBe(2);
    expect(shown[0] === FRAME).toBe(true);
    expect(shown[1] === MESSAGE).toBe(true);
    expect(rawTextIn(document.body)).toEqual([]);
    // And goes with it.
    await press(toggle() as HTMLElement);
    expect(shows(FIRST)).toBe(false);
  });

  test("also where the session ended after the request had gone out", async () => {
    line(
      dictation(
        1891,
        providerStep({
          name: "trooper-frankfurt",
          part: "unreachable",
          sent: true,
        }),
      ),
    );
    await press(toggle() as HTMLElement);
    expect(shows(NOTE)).toBe(true);
  });

  test("a server whose name isn't known is the DanyWhere server", async () => {
    line(dictation(1892, providerStep({ part: "failed", sent: true })));
    await press(toggle() as HTMLElement);
    expect(visibleText(document.body)).toContain(
      "The server got the same contents first and didn't post-process them. What it got wasn't kept; this is the request to “Anthropic”.",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("names the provider this computer asked then, a model on it too", async () => {
    line(
      dictation(
        1893,
        providerStep(SERVER_FAILED, { provider: "local", model: null }),
      ),
    );
    await press(toggle() as HTMLElement);
    expect(visibleText(document.body)).toContain(
      "What it got wasn't kept; this is the request to “DanyWhere (local)”.",
    );
  });

  test("not where a model of the server's own post-processed", async () => {
    answerLocalModels([localModel()]);
    line(dictation(1894, ownModelStep()));
    await settle();
    await press(toggle() as HTMLElement);
    expect(blocks().length).toBe(2);
    expect(shows(FIRST)).toBe(false);
  });

  test("not where the server handed the request on", async () => {
    line(dictation(1895, providerStep(SERVER_RAN)));
    await press(toggle() as HTMLElement);
    expect(blocks().length).toBe(2);
    expect(shows(FIRST)).toBe(false);
  });

  test("not without a server", async () => {
    line(dictation(1896, providerStep(undefined)));
    await press(toggle() as HTMLElement);
    expect(blocks().length).toBe(2);
    expect(shows(FIRST)).toBe(false);
  });

  test("not where the request never reached the server", async () => {
    for (const server of NEVER_GOT_IT) {
      const { unmount } = line(dictation(1897, providerStep(server)));
      await press(toggle() as HTMLElement);
      expect(blocks().length).toBe(2);
      expect(shows(FIRST)).toBe(false);
      unmount();
    }
  });

  test("several requests: only over the one the server got first", async () => {
    line(
      dictation(
        1898,
        providerStep(SERVER_RAN),
        providerStep(SERVER_FAILED),
        providerStep(undefined),
      ),
    );
    await press(toggle() as HTMLElement);
    const sections = Array.from(document.querySelectorAll("section")).map(
      (section) => visibleText(section),
    );
    expect(sections.map((text) => text.includes(FIRST))).toEqual([
      false,
      true,
      false,
    ]);
    expect(sections[1]).toContain(NOTE);
  });

  test("German", async () => {
    await switchTestLanguage("de");
    line(dictation(1899, providerStep(SERVER_FAILED)));
    await press(
      screen.getByRole("button", { name: "Zeigen, was gesendet wurde" }),
    );
    expect(visibleText(document.body)).toContain(
      "Der Server trooper-frankfurt bekam zuerst dieselben Inhalte und hat sie nicht nachbearbeitet. Was er bekam, wurde nicht aufbewahrt; dies ist die Anfrage an „Anthropic“.",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });
});

// DanyWhere (user, 2026-12-22, "613: a"): a provider's name stands in the
// language's quotation marks wherever a sentence names it, so a provider
// one entered oneself reads as a name and not as part of the sentence; the
// heading of a request in "Show what was sent" names it alone.
describe("a provider's name in the line's sentences", () => {
  const custom = () =>
    render(
      <SentLine
        entry={entry(1860, {
          versions: [
            transcription,
            processed({ provider: "custom", model: "my-model" }),
          ],
          spoken_instruction: "nichts verstanden",
        })}
        contextUsers={[]}
        providers={[...PROVIDERS, { id: "custom", label: "Custom" }]}
      />,
    );

  test("the custom provider in quotation marks, in English", () => {
    custom();
    expect(visibleText(document.body)).toContain(
      "Sent to “Custom” (my-model): dictation",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("the custom provider in German quotation marks, by its German name", async () => {
    await switchTestLanguage("de");
    custom();
    expect(visibleText(document.body)).toContain(
      "Gesendet an „Eigener Anbieter“ (my-model):",
    );
  });

  test("the heading of what was sent names it without the marks", async () => {
    custom();
    await press(toggle()!);
    const shown = visibleText(document.body);
    expect(shown).toContain("· Custom ·");
    expect(shown).not.toContain("· “Custom” ·");
  });
});
