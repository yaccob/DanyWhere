// DanyWhere: the line "Sent" for a post-processing that gave no text. It
// said "Sent: nothing. Everything stayed on this computer." although the
// provider had refused the key, failed, or never answered: the line read
// the steps that succeeded only. The entry's record now keeps whom such a
// request was for and whether it reached them (`failed_requests`), and an
// entry from before reads as what its failure tells (the storage's
// `FailedRequest::inferred`); one from before records were kept doesn't
// say "nothing" either.
import { describe, expect, test } from "bun:test";
import { render } from "@testing-library/react";
import React from "react";
import type {
  DictationRecord,
  EntryWindowContext,
  FailedRequest,
  HistoryVersion,
} from "@/bindings";
import { SentLine, type SentLineEntry } from "./SentLine";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn, visibleText } from "@/test/visible";

const AT = Math.floor(new Date(2026, 11, 15, 9, 12).getTime() / 1000);

const transcription: HistoryVersion = {
  text: "Übergib das Nachsehen bitte an die Koordinatorin",
  steps: [{ by: "transcription", at: AT * 1000, prompt_name: null }],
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

const failedRequest = (fields: Partial<FailedRequest> = {}): FailedRequest => ({
  at: AT + 4,
  ...fields,
});

const toAnthropic = (
  reached: "yes" | "maybe" | "no",
): FailedRequest["provider"] => ({
  id: "anthropic",
  model: "claude-fable-5-2",
  reached,
});

const record = (fields: Partial<DictationRecord> = {}): DictationRecord => ({
  profile: { id: "profile_1795300000001", name: "Arbeit" },
  end: {
    id: "end_1795307930035",
    name: "",
    shortcut: "ctrl+space",
    prompt_id: "",
  },
  post_process_failure:
    '{"reason":"key-refused","providerId":"anthropic","provider":"Anthropic"}',
  delivered: null,
  ...fields,
});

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
        post_process_requested: true,
        ...fields,
      }}
      contextUsers={[]}
      providers={[
        { id: "anthropic", label: "Anthropic" },
        { id: "openai", label: "OpenAI" },
        { id: "local", label: "DanyWhere (local)" },
      ]}
    />,
  );

const NOTHING = "Sent: nothing. Everything stayed on this computer.";
const UNKNOWN =
  "Post-processing gave no result. Whether the dictation was sent for it isn't known.";

const lineOf = (
  failed: FailedRequest[],
  fields: Partial<SentLineEntry> = {},
) => {
  sentLine({ dictation: record({ failed_requests: failed }), ...fields });
  return visibleText(document.body);
};

describe("the line Sent after a post-processing that gave no text", () => {
  test("a provider that refused the key got the dictation", () => {
    const text = lineOf([failedRequest({ provider: toAnthropic("yes") })]);
    expect(text).toContain(
      "Sent to “Anthropic” (claude-fable-5-2), without a result: the dictation and what went with it",
    );
    expect(text).not.toContain(NOTHING);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("a request without an answer may have reached the provider", () => {
    const text = lineOf([failedRequest({ provider: toAnthropic("maybe") })]);
    expect(text).toContain(
      "May have reached “Anthropic” (claude-fable-5-2); no answer came: the dictation and what went with it",
    );
    expect(text).not.toContain(NOTHING);
  });

  test("a request that never went out leaves the line at nothing", () => {
    expect(lineOf([failedRequest({ provider: toAnthropic("no") })])).toContain(
      NOTHING,
    );
  });

  test("a request nobody was to get leaves the line at nothing", () => {
    expect(lineOf([failedRequest()])).toContain(NOTHING);
  });

  test("the model on this computer kept it here", () => {
    const text = lineOf([
      failedRequest({
        provider: { id: "local", model: "gemma", reached: "yes" },
      }),
    ]);
    expect(text).toContain(NOTHING);
  });

  test("a provider not known is named as the post-processing provider", () => {
    const text = lineOf([
      failedRequest({ provider: { id: "", reached: "maybe" }, inferred: true }),
    ]);
    expect(text).toContain(
      "May have reached the post-processing provider; no answer came",
    );
    expect(text).not.toContain(NOTHING);
  });

  test("a server that failed the job of its own model got the dictation", () => {
    const text = lineOf([
      failedRequest({
        server: { name: "trooper-frankfurt", reached: "yes" },
      }),
    ]);
    expect(text).toContain(
      "Sent to the server trooper-frankfurt, without a result: the dictation and what went with it",
    );
    expect(text).not.toContain(NOTHING);
  });

  test("a job lost on the way may have reached the server", () => {
    const text = lineOf([failedRequest({ server: { reached: "maybe" } })]);
    expect(text).toContain("May have reached the server; no answer came");
  });

  test("a job to hand on names the provider and the key", () => {
    const text = lineOf([
      failedRequest({
        server: { name: "trooper-frankfurt", reached: "yes", with_key: true },
        provider: {
          id: "openai",
          model: "gpt-5",
          reached: "yes",
          through_server: true,
        },
      }),
    ]);
    expect(text).toContain(
      "Sent to the server trooper-frankfurt, without a result: the dictation and what went with it",
    );
    expect(text).toContain("The server passed it on to “OpenAI” (gpt-5).");
    expect(text).toContain(
      "The profile's API key for “OpenAI” went to the server with it.",
    );
  });

  test("a job lost on the way may have taken the key", () => {
    const text = lineOf([
      failedRequest({
        server: { name: "trooper-frankfurt", reached: "maybe", with_key: true },
        provider: { id: "openai", reached: "maybe", through_server: true },
      }),
    ]);
    expect(text).toContain("The server may have passed it on to “OpenAI”.");
    expect(text).toContain(
      "The profile's API key for “OpenAI” may have gone to the server with it.",
    );
  });

  test("the server refused and the provider asked from here failed too", () => {
    const text = lineOf([
      failedRequest({
        server: { name: "trooper-frankfurt", reached: "yes" },
        provider: toAnthropic("yes"),
      }),
    ]);
    expect(text).toContain(
      "Sent to the server trooper-frankfurt, without a result",
    );
    expect(text).toContain(
      "Sent to “Anthropic” (claude-fable-5-2), without a result",
    );
  });

  test("History's own post-processing is named as such", () => {
    const text = lineOf([
      failedRequest({ provider: toAnthropic("yes") }),
      failedRequest({ from_history: true, provider: toAnthropic("maybe") }),
    ]);
    expect(text).toContain(
      "Sent to “Anthropic” (claude-fable-5-2), without a result",
    );
    expect(text).toContain(
      "From History: May have reached “Anthropic” (claude-fable-5-2); no answer came",
    );
  });

  test("German", async () => {
    await switchTestLanguage("de");
    lineOf([
      failedRequest({ provider: toAnthropic("yes") }),
      failedRequest({
        from_history: true,
        server: { name: "trooper-frankfurt", reached: "maybe", with_key: true },
        provider: { id: "openai", reached: "maybe", through_server: true },
      }),
    ]);
    expect(rawTextIn(document.body)).toEqual([]);
    expect(visibleText(document.body)).not.toContain("Gesendet: nichts");
  });
});

describe("entries from before", () => {
  test("0.10: a failure the storage read as reaching the provider names it", () => {
    // As the storage hands such an entry over: its failure, and what the
    // failure's reason tells (`FailedRequest::inferred`).
    const text = lineOf([
      failedRequest({
        at: AT,
        inferred: true,
        provider: { id: "anthropic", reached: "yes" },
      }),
    ]);
    expect(text).toContain("Sent to “Anthropic”, without a result");
    expect(text).not.toContain(NOTHING);
  });

  test("0.10: a failure without a connection still says nothing went", () => {
    const text = lineOf([
      failedRequest({
        at: AT,
        inferred: true,
        provider: { id: "anthropic", reached: "no" },
      }),
    ]);
    expect(text).toContain(NOTHING);
  });

  test("0.9.0: no record, post-processing asked for, no result: not known", () => {
    sentLine({ dictation: null });
    const text = visibleText(document.body);
    expect(text).not.toContain(NOTHING);
    expect(text).toContain(
      "Post-processing gave no result. Whether the dictation was sent for it isn't known.",
    );
  });

  test("restored after the app ended while its request was out: not known", () => {
    // The note kept the profile and the end, and nothing of the request.
    sentLine({ dictation: record({ post_process_failure: null }) });
    const text = visibleText(document.body);
    expect(text).not.toContain(NOTHING);
    expect(text).toContain(UNKNOWN);
  });

  test("0.10.1: failed only when transcribed again, no reason kept: not known", () => {
    sentLine({
      dictation: record({ post_process_failure: null, failed_requests: [] }),
    });
    expect(visibleText(document.body)).toContain(UNKNOWN);
    expect(visibleText(document.body)).not.toContain(NOTHING);
  });

  test("0.9.0: a later try of History's that sent nothing keeps it unknown", () => {
    sentLine({
      dictation: {
        profile: null,
        end: null,
        post_process_failure: null,
        delivered: null,
        failed_requests: [
          failedRequest({
            from_history: true,
            provider: toAnthropic("no"),
          }),
        ],
      },
    });
    expect(visibleText(document.body)).toContain(UNKNOWN);
    expect(visibleText(document.body)).not.toContain(NOTHING);
  });

  test("a dictation whose post-processing asked nobody says nothing went", () => {
    sentLine({
      dictation: record({
        post_process_failure: null,
        failed_requests: [failedRequest()],
      }),
    });
    expect(visibleText(document.body)).toContain(NOTHING);
    expect(visibleText(document.body)).not.toContain(UNKNOWN);
  });

  test("0.9.0: no record and no post-processing asked for: nothing", () => {
    sentLine({ dictation: null, post_process_requested: false });
    expect(visibleText(document.body)).toContain(NOTHING);
  });
});

// What else the record keeps (`FailedRequest.kind`), and the requests whose
// answer didn't come.
describe("what may have gone out, and what nobody knows", () => {
  const noPostProcessing = (failed: FailedRequest[]) =>
    lineOf(failed, { post_process_requested: false });

  test("a recording an app that ended left while a server was in use may have reached it", () => {
    const text = noPostProcessing([
      failedRequest({ kind: "recording", server: { reached: "maybe" } }),
    ]);
    expect(text).toContain(
      "May have reached the server; no answer came: recording",
    );
    expect(text).not.toContain(NOTHING);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("a recording an app that ended left without a word on a server: not known", () => {
    const text = noPostProcessing([failedRequest({ kind: "recording" })]);
    expect(text).toContain(
      "The app ended before the entry was made. Whether a server got the recording isn't known.",
    );
    expect(text).not.toContain(NOTHING);
  });

  test("History's transcription that gave no text names the server it sent the recording to", () => {
    const text = noPostProcessing([
      failedRequest({
        kind: "recording",
        from_history: true,
        server: { name: "trooper-frankfurt", reached: "yes" },
      }),
    ]);
    expect(text).toContain(
      "From History: Sent to the server trooper-frankfurt, without a result: recording",
    );
  });

  test("the word lists' check names the provider that got the transcript", () => {
    const text = noPostProcessing([
      failedRequest({ kind: "word_check", provider: toAnthropic("yes") }),
    ]);
    expect(text).toContain(
      "Sent to “Anthropic” (claude-fable-5-2) to check the word lists' names: dictation",
    );
    expect(text).not.toContain(NOTHING);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("a check without an answer isn't certain", () => {
    const text = noPostProcessing([
      failedRequest({ kind: "word_check", provider: toAnthropic("maybe") }),
    ]);
    expect(text).toContain(
      "Not certain, no answer came: Sent to “Anthropic” (claude-fable-5-2) to check the word lists' names: dictation",
    );
  });

  test("a check the model on this computer made sent nothing", () => {
    const text = noPostProcessing([
      failedRequest({
        kind: "word_check",
        provider: { id: "local", reached: "yes" },
      }),
    ]);
    expect(text).toContain(NOTHING);
  });

  test("a later post-processing of History's with the local model keeps the dictation's unknown", () => {
    sentLine({
      dictation: record({ post_process_failure: null, failed_requests: [] }),
      versions: [
        transcription,
        {
          text: "Übergib das Nachsehen an die Koordinatorin.",
          steps: [
            {
              by: "ai",
              at: (AT + 60) * 1000,
              prompt_name: "Korrektur",
              provider: "local",
              model: "gemma-4-e4b",
              added_later: true,
            },
          ],
        },
      ],
    });
    const text = visibleText(document.body);
    expect(text).toContain(UNKNOWN);
    expect(text).toContain("stayed on this computer");
  });

  test("the dictation's own step with the local model says what became of it", () => {
    sentLine({
      dictation: record({ post_process_failure: null, failed_requests: [] }),
      versions: [
        transcription,
        {
          text: "Übergib das Nachsehen an die Koordinatorin.",
          steps: [
            {
              by: "ai",
              at: (AT + 5) * 1000,
              prompt_name: "Korrektur",
              provider: "local",
              model: "gemma-4-e4b",
            },
          ],
        },
      ],
    });
    expect(visibleText(document.body)).not.toContain(UNKNOWN);
  });

  test("a job the server took and lost before an answer may have reached it", () => {
    sentLine({
      post_process_requested: true,
      versions: [
        transcription,
        {
          text: "Übergib das Nachsehen an die Koordinatorin.",
          steps: [
            {
              by: "ai",
              at: (AT + 5) * 1000,
              prompt_name: "Korrektur",
              provider: "openai",
              model: "gpt-5",
              server: {
                name: "trooper-frankfurt",
                part: "unreachable",
                sent: true,
                unsure: true,
                with_key: true,
              },
            },
          ],
        },
      ],
    });
    const text = visibleText(document.body);
    expect(text).toContain(
      "Not certain, no answer came: Sent to the server trooper-frankfurt:",
    );
    expect(text).toContain(
      "The profile's API key for “OpenAI” may have gone to the server with it.",
    );
    expect(text).toContain("Sent to “OpenAI” (gpt-5):");
  });

  test("an entry that may have gone as context says it isn't certain", () => {
    sentLine({
      post_process_requested: false,
      dictation: null,
      window_context: { ...context(), maybe_sent_as_context_at: AT + 120 },
    });
    const text = visibleText(document.body);
    expect(text).toContain("Not certain, no answer came: Sent as context, ");
    expect(text).not.toContain(NOTHING);
  });
});

// DanyWhere: History's wand, a transcription again with post-processing, a
// file's transcription and the redo for another application's profile set
// the mark `post_process_requested`, which said whether the dictation
// itself asked for post-processing; an entry that never asked anybody then
// said that nobody knew whether it was sent. The entry keeps the
// dictation's own ask (`own_post_process_requested`) once the mark changes.
describe("post-processing asked for later, not by the dictation", () => {
  const later = (provider: string, model: string): HistoryVersion => ({
    text: "Übergib das Nachsehen an die Koordinatorin.",
    steps: [
      {
        by: "ai",
        at: (AT + 60) * 1000,
        prompt_name: "Korrektur",
        provider,
        model,
        added_later: true,
      },
    ],
  });
  const local = later("local", "gemma-4-e4b");

  const ways: [string, Partial<SentLineEntry>][] = [
    [
      "History's wand",
      {
        dictation: record({ post_process_failure: null }),
        versions: [transcription, local],
      },
    ],
    [
      "a transcription again with post-processing",
      {
        dictation: record({ post_process_failure: null }),
        versions: [
          transcription,
          {
            text: "Übergib das Nachsehen bitte an die Koordinatorin!",
            steps: [
              {
                by: "transcription",
                at: (AT + 50) * 1000,
                prompt_name: null,
                added_later: true,
              },
            ],
          },
          local,
        ],
      },
    ],
    ["a file's transcription", { dictation: undefined, versions: [local] }],
    [
      "the redo for another application's profile",
      {
        dictation: record({ post_process_failure: null }),
        versions: [transcription, later("apple_intelligence", "")],
      },
    ],
  ];
  for (const [way, fields] of ways) {
    test(`${way} on this computer: it stayed here, and that is known`, () => {
      sentLine({
        ...fields,
        post_process_requested: true,
        own_post_process_requested: false,
      });
      const text = visibleText(document.body);
      expect(text).toContain("stayed on this computer");
      expect(text).not.toContain(UNKNOWN);
      expect(text).not.toContain("May have");
    });
  }

  test("0.9.0's own request not known stays not known after a later local success", () => {
    sentLine({
      dictation: undefined,
      versions: [transcription, local],
      post_process_requested: true,
      own_post_process_requested: true,
    });
    const text = visibleText(document.body);
    expect(text).toContain(UNKNOWN);
    expect(text).not.toContain(NOTHING);
  });
});

// DanyWhere: the redo for another application's profile takes the place
// of the dictation's own post-processing; what is known of its sending
// stays (`VersionStep.replaced`), so the line doesn't turn a known "sent
// to Anthropic" into "nothing" or "not known".
describe("the redo in place of the dictation's own post-processing", () => {
  test("still names whom the dictation's own request went to", () => {
    sentLine({
      dictation: record({ post_process_failure: null }),
      post_process_requested: true,
      own_post_process_requested: true,
      versions: [
        transcription,
        {
          text: "Übergib das Nachsehen an die Koordinatorin.",
          steps: [
            {
              by: "ai",
              at: (AT + 60) * 1000,
              prompt_name: "Korrektur",
              provider: "local",
              model: "gemma-4-e4b",
              added_later: true,
              replaced: {
                by: "ai",
                at: (AT + 5) * 1000,
                prompt_name: "Korrektur",
                provider: "anthropic",
                model: "claude-fable-5-2",
              },
            },
          ],
        },
      ],
    });
    const text = visibleText(document.body);
    expect(text).toContain("Anthropic");
    expect(text).toContain("Sent to");
    expect(text).not.toContain(NOTHING);
    expect(text).not.toContain(UNKNOWN);
  });
});

// DanyWhere: the redo for another application's profile that transcribes
// again starts the stack anew (`update_transcription`); it keeps the
// dictation's own ask and its own step without texts, on the redo's AI
// step or, where that gave no text, on the new transcription.
describe("the redo that transcribes again", () => {
  const anew = (replaced: boolean): HistoryVersion => ({
    text: "Übergib das Nachsehen bitte an die Koordinatorin!",
    steps: [
      {
        by: "transcription",
        at: (AT + 50) * 1000,
        prompt_name: null,
        ...(replaced
          ? {
              replaced: {
                by: "ai",
                at: (AT + 5) * 1000,
                prompt_name: "Korrektur",
                provider: "anthropic",
                model: "claude-fable-5-2",
              },
            }
          : {}),
      },
    ],
  });

  test("of a dictation that never asked, with no text from History's try here, says nothing went", () => {
    sentLine({
      dictation: record({
        post_process_failure: null,
        failed_requests: [
          failedRequest({
            provider: { id: "local", model: "gemma-4-e4b", reached: "no" },
            from_history: true,
          }),
        ],
      }),
      versions: [anew(false)],
      post_process_requested: true,
      own_post_process_requested: false,
    });
    const text = visibleText(document.body);
    expect(text).toContain(NOTHING);
    expect(text).not.toContain(UNKNOWN);
  });

  test("of a dictation whose own request went to Anthropic still names it", () => {
    sentLine({
      dictation: record({ post_process_failure: null }),
      versions: [anew(true)],
      post_process_requested: true,
      own_post_process_requested: true,
    });
    const text = visibleText(document.body);
    expect(text).toContain("Sent to");
    expect(text).toContain("Anthropic");
    expect(text).not.toContain(NOTHING);
    expect(text).not.toContain(UNKNOWN);
    expect(rawTextIn(document.body)).toEqual([]);
  });
});

// The word lists' check over the language model of a server: what the
// person reads names the server, by the words a post-processing over a
// server uses; one handed on names the provider behind it and the key
// that went along. The line said "nothing" for a check over the server.
describe("the line Sent after a check of the word lists' names over a server", () => {
  const checkOf = (failed: FailedRequest[]) =>
    lineOf(failed, {
      post_process_requested: false,
      dictation: record({
        post_process_failure: null,
        failed_requests: failed,
      }),
    });

  test("the server's own model checked the names", () => {
    const text = checkOf([
      failedRequest({
        kind: "word_check",
        server: { name: "api.danywhere.net", reached: "yes" },
      }),
    ]);
    expect(text).toContain(
      "Sent to the server api.danywhere.net to check the word lists' names: dictation",
    );
    expect(text).not.toContain(NOTHING);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("a server without a name, and one that may have got it", () => {
    const text = checkOf([
      failedRequest({ kind: "word_check", server: { reached: "maybe" } }),
    ]);
    expect(text).toContain(
      "Not certain, no answer came: Sent to the server to check the word lists' names: dictation",
    );
    expect(text).not.toContain(NOTHING);
  });

  test("handed on to a provider: the server, the provider and the key", () => {
    const text = checkOf([
      failedRequest({
        kind: "word_check",
        server: { name: "trooper-frankfurt", reached: "yes", with_key: true },
        provider: {
          id: "openai",
          model: "gpt-5",
          reached: "yes",
          through_server: true,
        },
      }),
    ]);
    expect(text).toContain(
      "Sent to the server trooper-frankfurt to check the word lists' names: dictation",
    );
    expect(text).toContain("The server passed it on to “OpenAI” (gpt-5).");
    expect(text).toContain(
      "The profile's API key for “OpenAI” went to the server with it.",
    );
    expect(text).not.toContain(NOTHING);
  });

  test("a job the server refused reached no provider, but the key went to the server", () => {
    const text = checkOf([
      failedRequest({
        kind: "word_check",
        server: { name: "trooper-frankfurt", reached: "yes", with_key: true },
        provider: {
          id: "openai",
          model: "gpt-5",
          reached: "no",
          through_server: true,
        },
      }),
    ]);
    expect(text).toContain(
      "Sent to the server trooper-frankfurt to check the word lists' names: dictation",
    );
    expect(text).not.toContain("passed it on");
    expect(text).toContain(
      "The profile's API key for “OpenAI” went to the server with it.",
    );
  });

  test("a check that never reached the server sent nothing", () => {
    const text = checkOf([
      failedRequest({
        kind: "word_check",
        server: { name: "api.danywhere.net", reached: "no" },
      }),
    ]);
    expect(text).toContain(NOTHING);
  });

  test("in German too", () => {
    switchTestLanguage("de");
    const text = checkOf([
      failedRequest({
        kind: "word_check",
        server: { name: "api.danywhere.net", reached: "yes" },
      }),
    ]);
    expect(text).toContain("api.danywhere.net");
    expect(text).not.toContain("Gesendet: nichts");
    expect(rawTextIn(document.body)).toEqual([]);
  });
});
