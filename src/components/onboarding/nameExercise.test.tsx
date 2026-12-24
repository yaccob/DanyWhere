// DanyWhere: the names exercise of Try it (decided by the user on
// 2026-12-15). After holding and tapping, the person
// says their name, sees what the model wrote, and corrects it; more terms
// go in as chips. What it promises is the backend's answer
// (`get_first_terms_way`); the terms reach the word list through
// `save_first_terms`, which these tests answer as the backend's
// `first_terms::save` does.
import { beforeEach, describe, expect, spyOn, test } from "bun:test";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import type { TermsWay } from "@/bindings";
import { OnboardingFlow } from "./OnboardingFlow";
import { useOnboardingStore, type OnboardingStep } from "./onboardingStore";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { mockIpc, setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import { askedOfTheOther } from "@/test/windows";
import { askForLessMotion } from "@/test/postProcessSetupFixtures";
import {
  freshNames,
  insertedText,
  MAX_SETUP_TERMS,
  termsIn,
  withTerms,
} from "./firstTerms";

const CHECK_ACCESSIBILITY =
  "plugin:macos-permissions|check_accessibility_permission";
const CHECK_MICROPHONE = "plugin:macos-permissions|check_microphone_permission";

const RECOGNITION: TermsWay = { help: "recognition", second_try: true };
const CHECK: TermsWay = { help: "check", second_try: false };
const NOTHING: TermsWay = { help: "nothing", second_try: false };

const SAY = /Now say your name/;
const PROMISE_RECOGNITION = "From now on DanyWhere spells them right.";
const PROMISE_CHECK = "DanyWhere spells them right when it checks your text.";
const PRIVACY =
  "The terms stay on this computer. When a server or provider writes or improves your dictation, it gets them too.";

/** The word list as the backend keeps it, and its answer to a save
 * (`first_terms::save`). */
let list: string[] = [];
const backend = () => {
  mockCommand("saveFirstTerms", async (ours, terms) => {
    list = list.filter((word) => terms.includes(word) || !ours.includes(word));
    const now: string[] = [];
    for (const term of terms) {
      if (!list.includes(term)) {
        list.push(term);
        now.push(term);
      } else if (ours.includes(term)) now.push(term);
    }
    return ok(now);
  });
};

const renderAt = async (
  at: OnboardingStep,
  way: TermsWay | null,
  { account = "Sayuri Okonkwo" }: { account?: string | null } = {},
) => {
  setOsType("macos");
  mockIpc(CHECK_ACCESSIBILITY, () => true);
  mockIpc(CHECK_MICROPHONE, () => true);
  mockCommand("getFirstTermsWay", async () => way as TermsWay);
  mockCommand("getAccountNameSuggestion", async () => account);
  backend();
  useOnboardingStore.getState().set({ step: at });
  const page = await renderPage(<OnboardingFlow onComplete={() => {}} />, {
    settings: settingsWith({ app: { onboarding_completed: false } }),
  });
  await settle();
  return page;
};

/** Both ways done before, as after the second take. */
const bothDone = () =>
  useOnboardingStore.getState().set({ lessons: { hold: true, tap: true } });

const note = () =>
  screen.getByRole("textbox", { name: "Note" }) as HTMLTextAreaElement;

/** A take that puts `text` into the note. */
const take = async (text: string) => {
  const field = note();
  field.focus();
  await act(async () => {
    emitEvent("recordingStateEvent", { phase: "started" });
    emitEvent("recordingStateEvent", { phase: "locked" });
    emitEvent("recordingStateEvent", { phase: "stopped" });
  });
  field.value = `${field.value}${text}`;
  await act(async () => {
    emitEvent("transcriptionCompleteEvent", {
      outcome: "typed",
      audio_seconds: 2,
      wait_seconds: 0.3,
    });
  });
  await settle();
};

/** A take whose text reaches the note only after the event that ends
 * the dictation: the paste returns once its keys are out, and the window
 * handles them after that. */
const takeLate = async (text: string) => {
  const field = note();
  field.focus();
  // The step waits for a late text only so long by `performance.now`: it
  // stands still, so that a slow computer can't use that time up.
  const clock = spyOn(performance, "now").mockReturnValue(performance.now());
  try {
    await act(async () => {
      emitEvent("recordingStateEvent", { phase: "started" });
      emitEvent("recordingStateEvent", { phase: "locked" });
      emitEvent("recordingStateEvent", { phase: "stopped" });
    });
    await act(async () => {
      emitEvent("transcriptionCompleteEvent", {
        outcome: "typed",
        audio_seconds: 2,
        wait_seconds: 0.3,
      });
    });
    await act(async () => {
      await new Promise((done) => setTimeout(done, 120));
    });
    await act(async () => {
      fireEvent.input(field, { target: { value: `${field.value}${text}` } });
    });
    await settle();
  } finally {
    clock.mockRestore();
  }
};

/** A take that ends with `outcome` and no text. */
const takeWithout = async (outcome: "silent" | "empty") => {
  note().focus();
  await act(async () => {
    emitEvent("recordingStateEvent", { phase: "started" });
    emitEvent("recordingStateEvent", { phase: "stopped" });
  });
  await act(async () => {
    emitEvent("transcriptionCompleteEvent", {
      outcome,
      audio_seconds: 2,
      wait_seconds: 0.3,
    });
  });
  await settle();
};

const NAME_RIGHT =
  "Good. Are there other names or terms DanyWhere should know?";

const focused = () => document.activeElement;

const button = (name: string | RegExp) => screen.getByRole("button", { name });
const noButton = (name: string | RegExp) =>
  expect(screen.queryAllByRole("button", { name }).length).toBe(0);

/** Types `text` into the field labelled `label` and presses Enter. */
const enter = async (label: string | RegExp, text: string) => {
  const field = screen.getByRole("textbox", { name: label });
  await act(async () => {
    fireEvent.change(field, { target: { value: text } });
  });
  await act(async () => {
    fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  });
  await settle();
};

const savedTerms = () => callsOf("saveFirstTerms").map(([, terms]) => terms);
const chips = () =>
  screen
    .queryAllByRole("listitem")
    .filter((item) => item.querySelector("button[aria-label^='Remove']"))
    .map((item) => item.textContent ?? "");

/** To the field for the right spelling, after a take that wrote it wrong. */
const toFix = async () => {
  await take("My name is Sayuri Okonquo.");
  await press(button("No, it's spelled:"));
};

beforeEach(() => {
  localStorage.clear();
  list = [];
  useOnboardingStore.getState().reset(false);
});

describe("the parts", () => {
  test("a take's text is what it put into the note", () => {
    expect(insertedText("", "My name is Okonkwo.")).toBe("My name is Okonkwo.");
    expect(insertedText("Hello. ", "Hello. My name is Okonkwo.")).toBe(
      "My name is Okonkwo.",
    );
    expect(insertedText("Ab", "AMy name isb")).toBe("My name is");
    expect(insertedText("same", "same")).toBe("");
  });

  test("pasted text is divided at commas and lines", () => {
    expect(termsIn("Brehmer GmbH, Sharplight\nEilert\r\nMyokard,, ")).toEqual([
      "Brehmer GmbH",
      "Sharplight",
      "Eilert",
      "Myokard",
    ]);
    expect(termsIn(`"Okonkwo" <x>`)).toEqual(["Okonkwo x"]);
  });

  test("at most ten, each once", () => {
    const many = Array.from({ length: 14 }, (_, n) => `Term${n}`).join(",");
    expect(withTerms([], many).length).toBe(MAX_SETUP_TERMS);
    expect(withTerms(["Okonkwo"], "Okonkwo, Eilert")).toEqual([
      "Okonkwo",
      "Eilert",
    ]);
  });
});

describe("each way says what it does", () => {
  test("recognition with the word list promises it and offers a second try", async () => {
    bothDone();
    await renderAt("try", RECOGNITION);
    expect(visibleText()).toMatch(SAY);

    await toFix();
    await enter("No, it's spelled:", "Okonkwo");

    expect(visibleText()).toContain(PROMISE_RECOGNITION);
    expect(visibleText()).toContain(PRIVACY);
    expect(visibleText()).not.toContain(PROMISE_CHECK);
    button("Say it again");
  });

  test("the second try shows the name right", async () => {
    bothDone();
    await renderAt("try", RECOGNITION);
    await toFix();
    await enter("No, it's spelled:", "Okonkwo");

    await press(button("Say it again"));
    expect(visibleText()).toMatch(/Once more/);
    await take(" My name is Sayuri Okonkwo.");

    expect(visibleText()).toContain("Now your name is right.");
    noButton("Say it again");
  });

  test("the check promises it when it checks, without a second try", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await toFix();
    await enter("No, it's spelled:", "Okonkwo");

    expect(visibleText()).toContain(PROMISE_CHECK);
    expect(visibleText()).toContain(PRIVACY);
    expect(visibleText()).not.toContain(PROMISE_RECOGNITION);
    noButton("Say it again");
  });

  for (const [name, way] of [
    ["nothing helps", NOTHING],
    ["the backend hasn't said", null],
  ] as const) {
    test(`where ${name}, the step ends after the second take`, async () => {
      useOnboardingStore
        .getState()
        .set({ lessons: { hold: true, tap: false } });
      await renderAt("try", way);
      await take("Hello there.");

      expect(visibleText()).not.toMatch(SAY);
      noButton("Skip");
      expect(callsOf("getAccountNameSuggestion").length).toBe(0);
    });
  }

  test("with a way that helps, the second take leads to the name", async () => {
    useOnboardingStore.getState().set({ lessons: { hold: true, tap: false } });
    await renderAt("try", CHECK);
    await take("Hello there.");

    expect(visibleText()).toMatch(SAY);
  });
});

describe("skip", () => {
  const skipped = () => {
    expect(useOnboardingStore.getState().names.stage).toBe("skipped");
    expect(visibleText()).not.toMatch(SAY);
    noButton("Skip");
  };

  test("before the take", async () => {
    bothDone();
    await renderAt("try", RECOGNITION);
    await press(button("Skip"));

    skipped();
    expect(savedTerms()).toEqual([]);
  });

  test("when asked whether it's right", async () => {
    bothDone();
    await renderAt("try", RECOGNITION);
    await take("My name is Sayuri Okonquo.");
    await press(button("Skip"));

    skipped();
    expect(savedTerms()).toEqual([]);
  });

  test("with a spelling typed and not added", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await toFix();
    await act(async () => {
      fireEvent.change(
        screen.getByRole("textbox", { name: "No, it's spelled:" }),
        { target: { value: "Okonkwo" } },
      );
    });
    await press(button("Skip"));

    skipped();
    expect(savedTerms()).toEqual([]);
    expect(list).toEqual([]);
  });

  test("at the second try: the correction stays", async () => {
    bothDone();
    await renderAt("try", RECOGNITION);
    await toFix();
    await enter("No, it's spelled:", "Okonkwo");
    await press(button("Say it again"));
    await press(button("Skip"));

    skipped();
    expect(list).toEqual(["Okonkwo"]);
  });

  test("nothing comes back, after Back and after a relaunch", async () => {
    bothDone();
    const page = await renderAt("try", CHECK);
    await press(button("Skip"));
    page.unmount();

    useOnboardingStore.getState().reset(false);
    expect(useOnboardingStore.getState().names.stage).toBe("skipped");
    useOnboardingStore.getState().set({ step: "try" });
    await renderAt("try", CHECK);
    expect(visibleText()).not.toMatch(SAY);
  });
});

describe("the word list", () => {
  test("a name that came out right adds nothing", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await take("My name is Sayuri Okonkwo.");
    expect(visibleText()).toContain("Is your name spelled right?");
    expect(visibleText()).toContain(
      "DanyWhere wrote: “My name is Sayuri Okonkwo.”",
    );
    await press(button("Yes, that's right"));
    await press(button("Done"));

    expect(savedTerms()).toEqual([]);
    expect(list).toEqual([]);
    expect(useOnboardingStore.getState().names.stage).toBe("done");
  });

  test("a corrected name stands in the list", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await toFix();
    await enter("No, it's spelled:", "Okonkwo");

    expect(list).toEqual(["Okonkwo"]);
    expect(chips()).toEqual(["Okonkwo"]);
    button("Remove Okonkwo");
  });

  test("the account's name counts only once pressed", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await toFix();
    // In grey beside the field: not in the list.
    button("Add Sayuri Okonkwo");
    expect(list).toEqual([]);
    await enter("No, it's spelled:", "Okonkwo");
    button("Add Sayuri Okonkwo");
    await press(button("Done"));

    expect(list).toEqual(["Okonkwo"]);
    expect(savedTerms().flat()).not.toContain("Sayuri Okonkwo");
  });

  test("the account's name pressed goes in", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await toFix();
    await press(button("Add Sayuri Okonkwo"));

    expect(list).toEqual(["Sayuri Okonkwo"]);
    noButton("Add Sayuri Okonkwo");
  });

  test("the account's name isn't asked for before the exercise", async () => {
    await renderAt("try", CHECK);
    expect(callsOf("getAccountNameSuggestion").length).toBe(0);
  });

  test("without an account's name nothing is offered", async () => {
    bothDone();
    await renderAt("try", CHECK, { account: null });
    await toFix();
    noButton(/^Add /);
  });

  test("more terms: Enter makes a chip, a paste is divided, at most ten", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await take("My name is Sayuri Okonkwo.");
    await press(button("Yes, that's right"));

    await enter("More names and terms", "Brehmer GmbH");
    expect(chips()).toEqual(["Brehmer GmbH"]);
    const field = screen.getByRole("textbox", { name: "More names and terms" });
    await act(async () => {
      fireEvent.paste(field, {
        clipboardData: {
          getData: () => "Sharplight, Eilert\nMyokard",
        },
      });
    });
    await settle();
    expect(chips()).toEqual([
      "Brehmer GmbH",
      "Sharplight",
      "Eilert",
      "Myokard",
    ]);
    expect(list).toEqual(["Brehmer GmbH", "Sharplight", "Eilert", "Myokard"]);

    await enter(
      "More names and terms",
      Array.from({ length: 9 }, (_, n) => `Term${n}`).join(","),
    );
    expect(chips().length).toBe(MAX_SETUP_TERMS);
    expect(list.length).toBe(MAX_SETUP_TERMS);
    expect(visibleText()).toContain("That's 10.");
  });

  test("a chip taken away leaves the list", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await toFix();
    await enter("No, it's spelled:", "Okonkwo");
    await enter("More names and terms", "Eilert, Myokard");
    await press(button("Remove Eilert"));

    expect(list).toEqual(["Okonkwo", "Myokard"]);
    expect(chips()).toEqual(["Okonkwo", "Myokard"]);
  });

  test("quitting in the middle and going on loses nothing and adds nothing twice", async () => {
    bothDone();
    const page = await renderAt("try", CHECK);
    await toFix();
    await enter("No, it's spelled:", "Okonkwo");
    await enter("More names and terms", "Eilert");
    page.unmount();

    // A relaunch: the progress comes back from its saved copy.
    useOnboardingStore.getState().reset(false);
    await renderAt("try", CHECK);
    expect(chips()).toEqual(["Okonkwo", "Eilert"]);
    expect(visibleText()).toContain(PROMISE_CHECK);

    await enter("More names and terms", "Okonkwo, Myokard");
    expect(list).toEqual(["Okonkwo", "Eilert", "Myokard"]);
    const [ours, terms] =
      callsOf("saveFirstTerms")[callsOf("saveFirstTerms").length - 1];
    expect(ours).toEqual(["Okonkwo", "Eilert"]);
    expect(terms).toEqual(["Okonkwo", "Eilert", "Myokard"]);
  });

  test("back to the step before and forth again keeps where it was", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await toFix();
    await enter("No, it's spelled:", "Okonkwo");
    await press(button("Back"));
    expect(useOnboardingStore.getState().step).not.toBe("try");

    // Demo's Continue comes after its film: forth to Try it again.
    await act(async () => {
      useOnboardingStore.getState().set({ step: "try" });
    });
    await settle();
    expect(chips()).toEqual(["Okonkwo"]);
    expect(visibleText()).toContain(PROMISE_CHECK);
    expect(list).toEqual(["Okonkwo"]);
  });
});

describe("All set", () => {
  test("a line says how many names and terms, and opens their page", async () => {
    useOnboardingStore.getState().set({
      lessons: { hold: true, tap: true },
      names: { ...freshNames(), stage: "done" },
      terms: ["Okonkwo", "Eilert", "Myokard"],
      termsOurs: ["Okonkwo", "Eilert", "Myokard"],
    });
    await renderAt("done", CHECK);

    await press(
      button(
        "Names and terms: 3, corrected when your text is checked. Finish and open the word lists",
      ),
    );

    expect(callsOf("completeOnboarding").length).toBe(1);
    expect(askedOfTheOther()).toEqual(["defaults/advanced"]);
  });

  test("without terms there is no line", async () => {
    bothDone();
    await renderAt("done", CHECK);
    noButton(/Names and terms/);
  });

  test("who reaches All set again is asked nothing", async () => {
    bothDone();
    await renderAt("done", CHECK);
    expect(visibleText()).not.toMatch(SAY);
  });
});

describe("words and keys", () => {
  test("every text is filled in, in English and German", async () => {
    bothDone();
    await renderAt("try", RECOGNITION);
    await toFix();
    await enter("No, it's spelled:", "Okonkwo");
    expect(rawTextIn()).toEqual([]);

    await switchTestLanguage("de");
    await settle();
    expect(rawTextIn()).toEqual([]);
    expect(visibleText()).toContain("Ab jetzt schreibt DanyWhere sie richtig.");
  });

  test("the field for the spelling takes the keyboard's focus", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await toFix();
    expect(document.activeElement?.getAttribute("type")).toBe("text");
    expect(
      (document.activeElement as HTMLElement).id ===
        screen.getByRole("textbox", { name: "No, it's spelled:" }).id,
    ).toBe(true);
  });

  test("the line is read out, the controls are not", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await take("My name is Sayuri Okonquo.");
    const status = screen.getByRole("status", {
      name: "",
    });
    expect(status.textContent).toContain("Is your name spelled right?");
    expect(status.querySelectorAll("button").length).toBe(0);
  });
});

describe("what the setup promises", () => {
  test("after “Yes, that's right” nothing is promised for an empty list", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await take("My name is Sayuri Okonkwo.");
    await press(button("Yes, that's right"));

    expect(visibleText()).toContain(NAME_RIGHT);
    expect(visibleText()).not.toContain(PROMISE_CHECK);
    expect(visibleText()).not.toContain(PROMISE_RECOGNITION);

    await enter("More names and terms", "Eilert");
    expect(visibleText()).toContain(PROMISE_CHECK);
  });

  test("with recognition, too", async () => {
    bothDone();
    await renderAt("try", RECOGNITION);
    await take("My name is Sayuri Okonkwo.");
    await press(button("Yes, that's right"));
    expect(visibleText()).not.toContain(PROMISE_RECOGNITION);
  });

  test("a term the check can't find is named", async () => {
    bothDone();
    mockCommand("getFirstTermsNotFound", async (terms) =>
      terms.filter((term) => /\p{Script=Han}/u.test(term)),
    );
    await renderAt("try", CHECK);
    await toFix();
    await enter("No, it's spelled:", "Okonkwo");
    expect(visibleText()).not.toContain("can't look for");

    await enter("More names and terms", "王伟");
    expect(visibleText()).toContain("DanyWhere can't look for 王伟:");
    expect(visibleText()).toContain(PROMISE_CHECK);
  });
});

describe("the take's text", () => {
  test("text that reaches the note after the dictation's end is read", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await takeLate("My name is Sayuri Okonquo.");

    expect(visibleText()).toContain("Is your name spelled right?");
    expect(visibleText()).toContain(
      "DanyWhere wrote: “My name is Sayuri Okonquo.”",
    );
  });
});

describe("keyboard and screen reader", () => {
  test("after the spelling's Enter the field for more terms has the focus", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await toFix();
    await enter("No, it's spelled:", "Okonkwo");
    expect(
      focused() ===
        screen.getByRole("textbox", { name: "More names and terms" }),
    ).toBe(true);
  });

  test("after “Yes, that's right” the field for more terms has the focus", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await take("My name is Sayuri Okonkwo.");
    await press(button("Yes, that's right"));
    expect(
      focused() ===
        screen.getByRole("textbox", { name: "More names and terms" }),
    ).toBe(true);
  });

  test("after a chip is removed the next one's button has the focus", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await toFix();
    await enter("No, it's spelled:", "Okonkwo");
    await enter("More names and terms", "Eilert, Myokard");
    await press(button("Remove Eilert"));
    expect(focused() === button("Remove Myokard")).toBe(true);
    await press(button("Remove Myokard"));
    expect(focused() === button("Remove Okonkwo")).toBe(true);
    await press(button("Remove Okonkwo"));
    expect(
      focused() ===
        screen.getByRole("textbox", { name: "More names and terms" }),
    ).toBe(true);
  });
});

describe("the focus goes on to what comes next", () => {
  test("at the tenth term, from the field that goes, to Done", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await take("My name is Sayuri Okonkwo.");
    await press(button("Yes, that's right"));
    await enter(
      "More names and terms",
      "Ada, Ben, Cleo, Dov, Ema, Finn, Gus, Hal, Ida",
    );
    expect(chips().length).toBe(9);
    await enter("More names and terms", "Jun");

    expect(chips().length).toBe(MAX_SETUP_TERMS);
    expect(visibleText()).toContain("That's 10.");
    expect(focused() === button("Done")).toBe(true);
  });

  test("ten terms as the first entry, while the bubble changes, go on to Done", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await take("My name is Sayuri Okonkwo.");
    await press(button("Yes, that's right"));
    await enter(
      "More names and terms",
      "Ada, Ben, Cleo, Dov, Ema, Finn, Gus, Hal, Ida, Jun",
    );

    expect(chips().length).toBe(MAX_SETUP_TERMS);
    expect(focused() === button("Done")).toBe(true);
  });

  test("the grey name taken under “More names” hands it to Done", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await take("My name is Sayuri Okonkwo.");
    await press(button("Yes, that's right"));
    await enter("More names and terms", "Eilert");
    const grey = button("Add Sayuri Okonkwo");
    grey.focus();
    await press(grey);

    expect(chips()).toEqual(["Eilert", "Sayuri Okonkwo"]);
    noButton("Add Sayuri Okonkwo");
    expect(focused() === button("Done")).toBe(true);
  });

  test("with a second try offered, the grey name hands it to “Say it again”", async () => {
    bothDone();
    await renderAt("try", RECOGNITION);
    await toFix();
    await enter("No, it's spelled:", "Okonkwo");
    const grey = button("Add Sayuri Okonkwo");
    grey.focus();
    await press(grey);

    noButton("Add Sayuri Okonkwo");
    expect(focused() === button("Say it again")).toBe(true);
  });

  test("a term that isn't the tenth leaves it in the field", async () => {
    bothDone();
    await renderAt("try", CHECK);
    await take("My name is Sayuri Okonkwo.");
    await press(button("Yes, that's right"));
    await enter("More names and terms", "Eilert");
    expect(
      focused() ===
        screen.getByRole("textbox", { name: "More names and terms" }),
    ).toBe(true);
  });
});

describe("skip and go on", () => {
  for (const outcome of ["silent", "empty"] as const) {
    test(`Skip is there after a take that was ${outcome}`, async () => {
      bothDone();
      await renderAt("try", CHECK);
      await takeWithout(outcome);
      await press(button("Skip"));
      expect(useOnboardingStore.getState().names.stage).toBe("skipped");
    });
  }

  test("going on by the glove counts as done", async () => {
    bothDone();
    const page = await renderAt("try", CHECK);
    expect(visibleText()).toMatch(SAY);
    await press(screen.getAllByRole("button", { name: "High five" })[0]);
    expect(useOnboardingStore.getState().names.stage).toBe("done");
    page.unmount();

    // Back from All set: the exercise doesn't come again.
    await renderAt("try", CHECK);
    expect(visibleText()).not.toMatch(SAY);
  });
});

describe("the end of the setup", () => {
  test("Done on All set settles the check for the setup's terms", async () => {
    useOnboardingStore.getState().set({
      lessons: { hold: true, tap: true },
      names: { ...freshNames(), stage: "done" },
      terms: ["Okonkwo"],
      termsOurs: ["Okonkwo"],
    });
    await renderAt("done", CHECK);
    await press(button("Done"));
    expect(callsOf("settleFirstTerms")).toEqual([[["Okonkwo"]]]);
  });

  test("the line on All set says what will happen to the terms", async () => {
    for (const [way, said] of [
      [RECOGNITION, "spelled right by the speech model"],
      [CHECK, "corrected when your text is checked"],
      [NOTHING, "no help with this speech model"],
    ] as const) {
      localStorage.clear();
      useOnboardingStore.getState().reset(false);
      useOnboardingStore.getState().set({
        lessons: { hold: true, tap: true },
        names: { ...freshNames(), stage: "done" },
        terms: ["Okonkwo", "Eilert", "Myokard"],
        termsOurs: ["Okonkwo", "Eilert", "Myokard"],
      });
      const page = await renderAt("done", way);
      button(`Names and terms: 3, ${said}. Finish and open the word lists`);
      expect(visibleText()).toContain(`3, ${said}`);
      page.unmount();
    }
  });

  test("where a provider is set up only after Try it, the question comes after it, once", async () => {
    // At Try it nothing helped: the exercise wasn't shown.
    useOnboardingStore.getState().set({ lessons: { hold: true, tap: true } });
    await renderAt("postProcessSetup", CHECK);
    await press(button("Later"));

    expect(useOnboardingStore.getState().step).toBe("try");
    expect(visibleText()).toMatch(SAY);

    const restore = askForLessMotion();
    try {
      await press(button("Skip"));
    } finally {
      restore();
    }
    expect(useOnboardingStore.getState().step).toBe("done");
  });

  /** All set as a person sees it: its title, the overview and Back. */
  const allSetShows = () => {
    const seen = visibleText();
    expect(seen).toContain("You're all set");
    expect(seen).not.toContain("Give it a try!");
    expect(seen).not.toMatch(SAY);
    for (const line of [
      "Languages",
      "Speech model",
      "Start DanyWhere when I log in",
    ])
      expect(seen).toContain(line);
    button("Back");
    button("Done");
  };

  for (const [end, lessMotion] of [
    ["Skip", true],
    ["Skip", false],
    ["Done", true],
    ["Done", false],
  ] as const) {
    test(`after the late question's ${end}${lessMotion ? ", with less motion," : ""} All set shows its overview`, async () => {
      useOnboardingStore.getState().set({ lessons: { hold: true, tap: true } });
      await renderAt("postProcessSetup", CHECK);
      await press(button("Later"));
      expect(visibleText()).toMatch(SAY);
      if (end === "Done") {
        await take("My name is Sayuri Okonkwo.");
        await press(button("Yes, that's right"));
      }

      const restore = lessMotion ? askForLessMotion() : () => {};
      try {
        await press(button(end));
        // The glove's flight into the tray, where motion is wanted: All
        // set shows once it has landed, on a slow computer later.
        await waitFor(allSetShows, { timeout: 4000 });
      } finally {
        restore();
      }
    });
  }

  test("an exercise that is over doesn't come again after the provider's step", async () => {
    useOnboardingStore.getState().set({
      lessons: { hold: true, tap: true },
      names: { ...freshNames(), stage: "skipped" },
    });
    await renderAt("postProcessSetup", CHECK);
    await press(button("Later"));
    expect(useOnboardingStore.getState().step).toBe("done");
  });

  test("where nothing helps after the provider's step either, All set comes", async () => {
    useOnboardingStore.getState().set({ lessons: { hold: true, tap: true } });
    await renderAt("postProcessSetup", NOTHING);
    await press(button("Later"));
    expect(useOnboardingStore.getState().step).toBe("done");
  });
});
