// DanyWhere: "Try it" on the connected card (user, 2026-12-04, 0.9.0 with
// the model on this computer: "wenn ich … auf Ausprobieren klicke, tut sich
// genau gar nichts"; sidecar qa 2026-12-04_0825). Every click reached the
// backend and came back with a result after 9 to 17 s, the same sentence as
// before; meanwhile the button only greyed out and the sample's result line
// below it turned into a grey "Trying …". The button itself now says that
// it runs, for every provider, and the previous result gives way at once.
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  setSystemTime,
  test,
} from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import { PostProcessingSettings } from "../PostProcessingSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import {
  answerLocalModel,
  answerStatus,
  localModel,
  ready,
  readyLocal,
  setupSettings,
} from "@/test/postProcessSetupFixtures";
import type { SetupStatus } from "@/bindings";
import { expectNotSame, expectSame } from "@/test/same";

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });

type Sample = { output: string; model: string; millis: number };

/** `run_post_process_sample` answers each call when the test says so. */
const samplesOnCue = () => {
  const pending: Array<(sample: Sample) => void> = [];
  mockCommand(
    "runPostProcessSample",
    () =>
      new Promise((resolve) => {
        pending.push((sample) => resolve(ok(sample)));
      }),
  );
  return async (sample: Sample) => {
    await act(async () => {
      pending.shift()?.(sample);
    });
    await settle();
  };
};

const WAYS: Array<[string, () => SetupStatus, string]> = [
  ["OpenRouter", () => ready(), "nvidia/nemotron-3.5-super-vl:free"],
  ["the model on this computer", () => readyLocal(), "gemma-4-12b"],
];

beforeEach(() => {
  setOsType("macos");
});

describe("Try it shows at once that it runs", () => {
  for (const [name, status, model] of WAYS) {
    test(`${name}: the button says Trying … until the result is there`, async () => {
      const answer = samplesOnCue();
      answerStatus(status());
      answerLocalModel(
        localModel({ downloaded: true, activity: { state: "ready" } }),
      );
      await renderPage(<PostProcessingSettings />, {
        settings: setupSettings(null, {}, { finished: true }),
        scope: DEFAULTS_SCOPE,
      });

      await press(button("Try it")!);
      expect(callsOf("runPostProcessSample").length).toBe(1);
      const running = button("Trying …");
      expect(running).not.toBeNull();
      expect(running!.hasAttribute("disabled")).toBe(true);
      expectSame(button("Try it"), null);

      await answer({ output: "First answer.", model, millis: 9000 });
      expect(button("Try it")).not.toBeNull();
      expectSame(button("Trying …"), null);
      expect(visibleText()).toContain("Result: “First answer.”");

      // A second click: the earlier result gives way while it runs.
      await press(button("Try it")!);
      expect(button("Trying …")).not.toBeNull();
      expect(visibleText()).not.toContain("First answer.");
      await answer({ output: "Second answer.", model, millis: 8000 });
      expect(visibleText()).toContain("Result: “Second answer.”");
    });
  }

  test("in German", async () => {
    await switchTestLanguage("de");
    samplesOnCue();
    answerStatus(readyLocal());
    answerLocalModel(
      localModel({ downloaded: true, activity: { state: "ready" } }),
    );
    await renderPage(<PostProcessingSettings />, {
      settings: setupSettings(null, {}, { finished: true }),
      scope: DEFAULTS_SCOPE,
    });
    await press(button("Ausprobieren")!);
    expect(button("Probiere …")).not.toBeNull();
  });
});

// DanyWhere: what Try it will do and what it is doing (user, 2026-12-04,
// after seeing the fix above: "das übersieht man leicht … dass das klarer
// ist, was passieren sollte und was passieren wird"; ROADMAP "say what Try
// it will do and what it is doing", proposals (a) to (c)).
const START = new Date("2026-12-04T11:31:00Z");
const later = async (seconds: number) => {
  setSystemTime(new Date(START.getTime() + seconds * 1000));
  // The counter ticks on its own; give it a tick.
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 600));
  });
};
const clock = (at: Date, language = "en") =>
  new Intl.DateTimeFormat(language, {
    hour: "numeric",
    minute: "2-digit",
  }).format(at);
const sampleBox = () => document.querySelector("[data-sample]");

const renderConnected = async (status: SetupStatus = ready()) => {
  answerStatus(status);
  answerLocalModel(
    localModel({ downloaded: true, activity: { state: "ready" } }),
  );
  await renderPage(<PostProcessingSettings />, {
    settings: setupSettings(null, {}, { finished: true }),
    scope: DEFAULTS_SCOPE,
  });
};

describe("Try it says what it will do and what it is doing", () => {
  beforeEach(() => setSystemTime(START));
  afterEach(() => setSystemTime());

  // (a), the line before the first sample, gave way to the sample box that
  // stands from the start (variant C, below).

  test("(b) while it runs, a busy line and the seconds counting up", async () => {
    const answer = samplesOnCue();
    await renderConnected();
    await press(button("Try it")!);
    expect(sampleBox()?.querySelector("[data-sample-progress]")).not.toBeNull();
    expect(visibleText()).toContain("Trying … 0 s");
    await later(3);
    expect(visibleText()).toContain("Trying … 3 s");
    await later(12);
    expect(visibleText()).toContain("Trying … 12 s");
    await answer({ output: "Done.", model: "m", millis: 12000 });
    expectSame(sampleBox()?.querySelector("[data-sample-progress]"), null);
    expect(visibleText()).not.toContain("Trying …");
  });

  test("(b) while the model on this computer loads, it says so", async () => {
    const answer = samplesOnCue();
    await renderConnected(readyLocal());
    await press(button("Try it")!);
    // The backend names the model the activity is about (several local
    // models since sidecar qa 2026-12-04_1255); here the suggested one.
    await act(async () => {
      emitEvent("localModelActivityChanged", {
        model_id: "gemma-4-12b",
        activity: { state: "loading" },
        request_waits: true,
      });
    });
    await later(5);
    expect(visibleText()).toContain(
      "The model is loading, which takes about half a minute … 5 s",
    );
    await act(async () => {
      emitEvent("localModelActivityChanged", {
        model_id: "gemma-4-12b",
        activity: { state: "ready" },
        request_waits: false,
      });
    });
    await later(29);
    expect(visibleText()).toContain("Trying … 29 s");
    expect(visibleText()).not.toContain("The model is loading");
    await answer({ output: "Done.", model: "gemma-4-12b", millis: 31000 });
  });

  test("(c) the result stands out and says when it came", async () => {
    const answer = samplesOnCue();
    await renderConnected();
    await press(button("Try it")!);
    await later(9);
    await answer({ output: "Same answer.", model: "m", millis: 9000 });
    const first = sampleBox()?.querySelector("[data-sample-result]");
    expect(first?.hasAttribute("data-fresh")).toBe(true);
    const at = new Date(START.getTime() + 9000);
    expect(visibleText()).toContain(`${clock(at)} · 9.0 s with m`);

    // The same sentence again: a new line, highlighted again, a new time.
    setSystemTime(new Date(START.getTime() + 120_000));
    await press(button("Try it")!);
    await later(128);
    await answer({ output: "Same answer.", model: "m", millis: 8000 });
    const second = sampleBox()?.querySelector("[data-sample-result]");
    expectNotSame(second, first);
    expect(second?.hasAttribute("data-fresh")).toBe(true);
    const then = new Date(START.getTime() + 128_000);
    expect(visibleText()).toContain(`${clock(then)} · 8.0 s with m`);
  });

  test("(c) in German", async () => {
    await switchTestLanguage("de");
    const answer = samplesOnCue();
    await renderConnected();
    await press(button("Ausprobieren")!);
    await later(9);
    await answer({ output: "Erledigt.", model: "m", millis: 9000 });
    const at = new Date(START.getTime() + 9000);
    expect(visibleText()).toContain(`${clock(at, "de")} · 9,0 s mit m`);
  });
});

// DanyWhere: the sample box from the start (user, 2026-12-04, in Dev: "den
// Eindruck, ich muss sprechen … keinen Weg zurück zu dem, wo man die
// Erklärung findet"; variant C of sidecar qa
// 2026-12-04_1830_auftrag-ausprobieren-vorschlaege, chosen 18:26). The box
// shows the text that goes out before anything runs, says in its title that
// no microphone is involved, and keeps both while it runs and afterwards;
// an ⓘ in it explains the rest at any time.
const SAMPLE_INPUT =
  "Sample text: “um so I'll send you that tomorrow comma okay question mark”";
const INFO =
  "You don't need to say or select anything. Try it sends a built-in sample text to";
const INFO_LOCAL =
  "If the model isn't loaded yet, it loads first, which takes about half a minute.";
const infoButton = () => button("What Try it does");
/** Opens an ⓘ as a press does (`Tooltip` shows on pointer down). */
const openInfo = async (info: HTMLElement | null) => {
  expect(info).not.toBeNull();
  await act(async () => {
    fireEvent.pointerDown(info!);
  });
  await settle();
};

describe("The sample box says that nobody has to speak (variant C)", () => {
  test("before the first sample, the box shows the text that goes out and that nobody speaks", async () => {
    samplesOnCue();
    await renderConnected(readyLocal());
    expect(sampleBox()).not.toBeNull();
    const text = visibleText();
    expect(text).toContain("Sample, no microphone");
    expect(text).toContain(SAMPLE_INPUT);
    expect(text).toContain(
      "No need to speak. Try it sends this text to “Gemma 4 12B”; the result shows here.",
    );
    // Nothing that reads as if the sample were spoken.
    expect(text).not.toContain("spoken sample sentence");
    expect(text).not.toContain("Spoken:");
  });

  test("with a provider, the box names the provider the text goes to", async () => {
    samplesOnCue();
    await renderConnected(ready());
    expect(visibleText()).toContain(
      "No need to speak. Try it sends this text to “OpenRouter”; the result shows here.",
    );
  });

  test("title and sample text stay while it runs and after the answer; only the waiting line gives way", async () => {
    const answer = samplesOnCue();
    await renderConnected(readyLocal());
    const idle = "No need to speak. Try it sends this text";
    await press(button("Try it")!);
    let text = visibleText();
    expect(text).toContain("Sample, no microphone");
    expect(text).toContain(SAMPLE_INPUT);
    expect(text).not.toContain(idle);
    expect(text).toContain("Trying … 0 s");

    await answer({ output: "Done.", model: "gemma-4-12b", millis: 9000 });
    text = visibleText();
    expect(text).toContain("Sample, no microphone");
    expect(text).toContain(SAMPLE_INPUT);
    expect(text).toContain("Result: “Done.”");
    expect(text).not.toContain(idle);
    expect(document.querySelectorAll("[data-sample]").length).toBe(1);
  });

  test("the ⓘ explains it before and after a sample, with the model's loading time", async () => {
    const answer = samplesOnCue();
    await renderConnected(readyLocal());
    expect(infoButton()).not.toBeNull();
    await openInfo(infoButton());
    let all = document.body.textContent ?? "";
    expect(all).toContain(`${INFO} “Gemma 4 12B”:`);
    expect(all).toContain("nothing is pasted, and nothing goes into History.");
    expect(all).toContain(INFO_LOCAL);
    expect(rawTextIn()).toEqual([]);

    await press(button("Try it")!);
    await answer({ output: "Done.", model: "gemma-4-12b", millis: 9000 });
    expect(infoButton()).not.toBeNull();
    await openInfo(infoButton());
    all = document.body.textContent ?? "";
    expect(all).toContain(`${INFO} “Gemma 4 12B”:`);
  });

  test("with a provider, the ⓘ names it and leaves out the loading time", async () => {
    samplesOnCue();
    await renderConnected(ready());
    await openInfo(infoButton());
    const all = document.body.textContent ?? "";
    expect(all).toContain(`${INFO} “OpenRouter”:`);
    expect(all).not.toContain(INFO_LOCAL);
  });

  test("Try it points a screen reader at the box, also after a sample", async () => {
    const answer = samplesOnCue();
    await renderConnected(readyLocal());
    const describedText = () => {
      const id = button("Try it")!.getAttribute("aria-describedby");
      return id === null ? null : document.getElementById(id)?.textContent;
    };
    expect(describedText()).toContain("Sample, no microphone");
    expect(describedText()).toContain(SAMPLE_INPUT);
    await press(button("Try it")!);
    await answer({ output: "Done.", model: "gemma-4-12b", millis: 9000 });
    expect(describedText()).toContain("Sample, no microphone");
  });

  test("opened with Change …, the box is there before the first sample too", async () => {
    samplesOnCue();
    await renderConnected(readyLocal());
    await press(button("Change …")!);
    expect(document.querySelectorAll("[data-sample]").length).toBe(1);
    expect(visibleText()).toContain(SAMPLE_INPUT);
    expect(visibleText()).toContain("No need to speak.");
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    samplesOnCue();
    await renderConnected(readyLocal());
    const text = visibleText();
    expect(text).toContain("Probe ohne Mikrofon");
    expect(text).toContain(
      "Beispieltext: „ähm also ich schick dir das morgen komma okay fragezeichen“",
    );
    expect(text).toContain(
      "Du musst nichts sagen. Ausprobieren schickt diesen Text an „Gemma 4 12B“, das Ergebnis erscheint hier.",
    );
    expect(text).not.toContain("Gesprochen:");
    await openInfo(button("Was Ausprobieren tut"));
    expect(document.body.textContent ?? "").toContain(
      "Du musst nichts sagen und nichts markieren. Ausprobieren schickt einen fest eingebauten Beispieltext an „Gemma 4 12B“:",
    );
  });
});
