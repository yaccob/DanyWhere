// DanyWhere: an entry's last post-processing that gave no text
// (`failed_step`), shown beside the steps that worked: a line marked as
// failed under "How this version was made", and under "Show what was sent"
// the request in its parts, or a server job's values.
import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import React from "react";
import type {
  DictationRecord,
  EntryWindowContext,
  FailedStep,
  HistoryVersion,
} from "@/bindings";
import { SentLine, type SentLineEntry } from "./SentLine";
import { FailedStepLine } from "./FailedStepView";
import { press } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";

const AT = Math.floor(new Date(2026, 11, 15, 9, 12).getTime() / 1000);
const SPOKEN = "so the numbers for march are in the sheet now";

const transcription: HistoryVersion = {
  text: SPOKEN,
  steps: [{ by: "transcription", at: AT * 1000, prompt_name: null }],
};

const context = (): EntryWindowContext => ({
  window_app_id: "com.apple.mail",
  window_app_name: "Mail",
  window_title: "Re: Quarterly numbers",
  context_requested: false,
  context_entry_ids: [],
  sent_as_context_at: null,
  word_replacements: [],
});

const SYSTEM =
  'You process the output of a speech recognition system.\n\nInstructions:\n<instructions name="Clean up">\nCorrect the punctuation.\n</instructions>';

const failedStep = (fields: Partial<FailedStep> = {}): FailedStep => ({
  step: {
    by: "ai",
    at: (AT + 7) * 1000,
    prompt_name: "Clean up",
    prompts: [{ name: "Clean up", text: "Correct the punctuation." }],
    profile: { id: "profile_1795300000001", name: "Mail" },
    provider: "openai",
    model: "gpt-5.4-mini",
    request: {
      system: SYSTEM,
      user: `<transcript>\n${SPOKEN}\n</transcript>`,
    },
    took_ms: 412,
  },
  failure:
    '{"reason":"status","providerId":"openai","provider":"OpenAI","model":"gpt-5.4-mini","status":500}',
  answer: "The server had an error while processing your request.",
  reached: "yes",
  ...fields,
});

const record = (step: FailedStep): DictationRecord => ({
  profile: { id: "profile_1795300000001", name: "Mail" },
  post_process_failure: step.failure,
  failed_requests: [
    {
      at: AT + 7,
      provider: { id: "openai", model: "gpt-5.4-mini", reached: step.reached },
    },
  ],
  failed_step: step,
});

const sentLine = (step: FailedStep, fields: Partial<SentLineEntry> = {}) =>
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
        dictation: record(step),
        ...fields,
      }}
      contextUsers={[]}
      providers={[
        { id: "openai", label: "OpenAI" },
        { id: "local", label: "DanyWhere (local)" },
      ]}
    />,
  );

const open = async () =>
  press(screen.getByRole("button", { name: "Show what was sent" }));

describe("a failed post-processing in History", () => {
  test("its line is marked as failed and says why and how long", () => {
    render(<FailedStepLine step={failedStep()} />);
    const line = screen.getByRole("group", {
      name: "Last failed post-processing",
    });
    expect(visibleText(line)).toBe(
      "Failed: Post-processed with “Clean up” · “OpenAI” answered with HTTP status 500 · Profile “Mail” · after 0.4 s",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("a model of the server's own is named by its server, and a quick failure in hundredths", () => {
    const step = failedStep();
    render(
      <FailedStepLine
        step={failedStep({
          step: {
            ...step.step,
            provider: null,
            model: "gemma-4-26b",
            request: null,
            took_ms: 31,
            server: { name: "trooper-frankfurt", part: "failed", sent: true },
          },
          failure: '{"reason":"timeout","model":"gemma-4-26b","seconds":30}',
          answer: null,
          reached: "maybe",
        })}
      />,
    );
    expect(visibleText(document.body)).toBe(
      "Failed: Post-processed with “Clean up” · “trooper-frankfurt” didn't answer within the time limit (30 s) · Profile “Mail” · after 0.03 s",
    );
  });

  test("what was sent shows in its parts, with the answer", async () => {
    sentLine(failedStep());
    await open();
    const section = screen.getByRole("region", {
      name: "Last failed post-processing",
    });
    const text = visibleText(section);
    expect(text).toContain(
      "Failed post-processing · 09:12 AM · OpenAI · gpt-5.4-mini · after 0.4 s",
    );
    // The answer is folded, with the sentence that it wasn't inserted.
    expect(text).not.toContain("The server had an error");
    expect(text).toContain("DanyWhere didn't insert this answer.");
    const cameBack = screen.getByRole("button", { name: /^What came back/ });
    expect(cameBack.getAttribute("aria-expanded")).toBe("false");
    await press(cameBack);
    expect(cameBack.getAttribute("aria-expanded")).toBe("true");
    expect(visibleText(section)).toContain(
      "The server had an error while processing your request.",
    );
    expect(text).toContain("Your instructions");
    expect(text).toContain("Dictation");
    expect(text).not.toContain("Nothing was sent.");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("an answer that would have lost text shows folded, and wasn't inserted", async () => {
    const came = '{"parts":["So the numbers","for March"]}';
    sentLine(
      failedStep({
        failure:
          '{"reason":"implausible-reply","providerId":"openai","provider":"OpenAI","model":"gpt-5.4-mini"}',
        answer: came,
      }),
    );
    await open();
    const section = screen.getByRole("region", {
      name: "Last failed post-processing",
    });
    expect(visibleText(section)).not.toContain("So the numbers");
    expect(visibleText(section)).toContain(
      "DanyWhere didn't insert this answer.",
    );
    await press(screen.getByRole("button", { name: /^What came back/ }));
    expect(visibleText(section)).toContain(came);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("a failure before anything went out says that nothing was sent", async () => {
    sentLine(failedStep({ reached: "no", answer: null }));
    // Nothing went out: the button is named by the text, as before.
    await press(screen.getByRole("button", { name: "Show the text" }));
    const text = visibleText(document.body);
    expect(text).toContain("Nothing was sent.");
    expect(text).toContain(
      "Sent: nothing. Everything stayed on this computer.",
    );
  });

  test("a request without an answer may have arrived", async () => {
    sentLine(
      failedStep({
        reached: "maybe",
        answer: null,
        failure:
          '{"reason":"timeout","providerId":"openai","provider":"OpenAI","seconds":30}',
      }),
    );
    await open();
    expect(visibleText(document.body)).toContain(
      "No answer came, so it may have arrived.",
    );
  });

  test("a job a server got shows its values and who builds the request", async () => {
    const step = failedStep();
    sentLine(
      failedStep({
        step: {
          ...step.step,
          provider: null,
          model: "gemma-4-12b",
          request: null,
          server: {
            name: "trooper-frankfurt",
            part: "failed",
            sent: true,
          },
        },
        failure: '{"reason":"empty-reply","model":"gemma-4-12b"}',
        answer: null,
        job: { text: SPOKEN, known_terms: ["DanyWhere"] },
      }),
    );
    await open();
    const text = visibleText(document.body);
    expect(text).toContain(
      "Sent to the server as a job: the server builds the request from these values.",
    );
    expect(text).toContain("trooper-frankfurt");
    expect(text).toContain("Known terms");
    expect(text).toContain("Dictation");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("the window shows no address and no key", async () => {
    sentLine(failedStep());
    await open();
    const text = visibleText(document.body);
    for (const secret of ["http", "sk-", "Bearer", "key="]) {
      expect(text).not.toContain(secret);
    }
  });

  test("an entry from before has no failed step and no section", () => {
    sentLine(failedStep(), {
      dictation: { ...record(failedStep()), failed_step: null },
    });
    expect(
      screen.queryAllByRole("button", { name: "Show what was sent" }),
    ).toHaveLength(0);
  });
});
