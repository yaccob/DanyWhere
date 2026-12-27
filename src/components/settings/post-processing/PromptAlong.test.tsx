// The prompt editor names below the text field what DanyWhere sends along
// with the prompt, in one sentence whose parts open their words: which
// parts and their words come from the backend (`get_prompt_along`), asked
// for the page's profile with placeholders in the person's language.
import { describe, expect, test } from "bun:test";
import React from "react";
import { act, screen } from "@testing-library/react";
import type {
  Along,
  AlongKind,
  AlongPart,
  LLMPrompt,
  PromptOrderEntry,
} from "@/bindings";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { isVisible, rawTextIn, visibleText } from "@/test/visible";
import { PromptLibraryList } from "./PromptLibraryList";

const PROMPTS: LLMPrompt[] = [
  { id: "prompt_1795300000001", name: "Dictation", prompt: "Fix it." },
  {
    id: "prompt_1795300000002",
    name: "Old Style",
    prompt: "Improve this: ${output}",
  },
];
const ORDER: PromptOrderEntry[] = [
  { id: "prompt_1795300000001", active: true },
  { id: "prompt_1795300000002", active: false },
];
const PROFILE = { kind: "profile" as const, id: "profile_1795300000001" };

const along = (parts: Along["parts"], more: Partial<Along> = {}): Along => ({
  post_processes: true,
  command_only: false,
  own_form: false,
  parts,
  ...more,
});

const partOf = (
  kind: AlongKind,
  words: string,
  more: Partial<AlongPart> = {},
): AlongPart => ({
  kind,
  count: null,
  names: [],
  words,
  only_by_command: false,
  ...more,
});

const EVERYTHING: Along = along([
  partOf("introduction", "You process a text…"),
  partOf("terms", '<section name="known_terms">…', { count: 12 }),
  partOf("piece_names", "a name of a piece as a term"),
  partOf("earlier_dictations", '<earlier number="1">'),
  partOf("dictation", '<part number="1">'),
  partOf("pieces", '<piece number="1">'),
  partOf("step_prompts", "Translate it.", { names: ["English", "Formal"] }),
  partOf("instruction", "spoken_instruction words"),
]);

const openEditor = async (
  name: string,
  answer: Along,
  scope: Scope | null = PROFILE,
) => {
  mockCommand("getPromptAlong", async () => ok(answer));
  await renderPage(
    <PromptLibraryList
      prompts={PROMPTS}
      order={ORDER}
      onOrderChange={() => {}}
      onSave={async () => true}
      onCreate={async () => true}
      onDelete={async () => {}}
    />,
    { scope },
  );
  await press(screen.getByRole("button", { name: `Edit “${name}”` }));
};

const part = (name: string) => screen.getByRole("button", { name });

/** The sentence below the text field as it reads, or "" without one. */
const sentence = (): string =>
  Array.from(document.querySelectorAll("p"))
    .map((p) => (p.textContent ?? "").replace(/\s+/g, " ").trim())
    .find((text) => text.includes("sends along")) ?? "";

describe("what goes along with a prompt", () => {
  test("is one sentence naming each part the backend names, with real numbers", async () => {
    await openEditor("Dictation", EVERYTHING);
    expect(sentence()).toBe(
      "DanyWhere sends along: a short introduction, your 12 terms, names from your pieces, your last dictations, your dictation, your pieces, “English, Formal” from the workflow, and what you say with an instruction shortcut.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("names nothing the backend leaves out", async () => {
    await openEditor("Dictation", {
      ...EVERYTHING,
      parts: EVERYTHING.parts.filter(
        (p) => p.kind === "introduction" || p.kind === "dictation",
      ),
    });
    expect(sentence()).toBe(
      "DanyWhere sends along: a short introduction and your dictation.",
    );
    const shown = visibleText();
    expect(shown.includes("terms")).toBe(false);
    expect(shown.includes("last dictations")).toBe(false);
    expect(shown.includes("pieces")).toBe(false);
    expect(shown.includes("instruction shortcut")).toBe(false);
  });

  test("one term is a term", async () => {
    await openEditor("Dictation", {
      ...EVERYTHING,
      parts: [partOf("terms", "x", { count: 1 })],
    });
    expect(sentence()).toBe("DanyWhere sends along: your 1 term.");
  });

  test("a part opens its words below with what it is for, and closes again", async () => {
    await openEditor("Dictation", EVERYTHING);
    const terms = part("your 12 terms");
    expect(terms.getAttribute("aria-expanded")).toBe("false");
    expect(visibleText().includes('<section name="known_terms">…')).toBe(false);
    await press(terms);
    expect(terms.getAttribute("aria-expanded")).toBe("true");
    const region = screen.getByRole("region", { name: "your 12 terms" });
    expectSame(
      document.getElementById(terms.getAttribute("aria-controls") ?? ""),
      region,
    );
    expect(isVisible(region)).toBe(true);
    const shown = visibleText();
    expect(shown.includes('<section name="known_terms">…')).toBe(true);
    expect(
      shown.includes(
        "So that names and terms from your word lists are written as you entered them.",
      ),
    ).toBe(true);
    expect(
      shown.includes(
        "What DanyWhere itself adds is in English, which the models follow best.",
      ),
    ).toBe(true);

    await press(terms);
    expect(terms.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryAllByRole("region")).toHaveLength(0);
  });

  test("a dictation isn't said to go out in English", async () => {
    await openEditor("Dictation", EVERYTHING);
    await press(part("your dictation"));
    const shown = visibleText();
    expect(shown.includes("What the speech recognition wrote")).toBe(true);
    expect(shown.includes("It goes out in English")).toBe(false);
  });

  test("what only a command from another program sends is named behind the rest", async () => {
    await openEditor("Dictation", {
      ...EVERYTHING,
      parts: EVERYTHING.parts
        .filter((p) => p.kind !== "step_prompts" && p.kind !== "instruction")
        .map((p) =>
          p.kind === "earlier_dictations" || p.kind === "pieces"
            ? { ...p, only_by_command: true }
            : p,
        ),
    });
    expect(sentence()).toBe(
      "DanyWhere sends along: a short introduction, your 12 terms, names from your pieces, and your dictation. A command from another program also sends: your last dictations and your pieces.",
    );
    await press(part("your last dictations"));
    expect(visibleText().includes('<earlier number="1">')).toBe(true);
  });

  test("opening another part closes the first", async () => {
    await openEditor("Dictation", EVERYTHING);
    await press(part("your 12 terms"));
    await press(part("your dictation"));
    expect(part("your 12 terms").getAttribute("aria-expanded")).toBe("false");
    expect(part("your dictation").getAttribute("aria-expanded")).toBe("true");
    const regions = screen.queryAllByRole("region");
    expect(regions).toHaveLength(1);
    const shown = visibleText();
    expect(shown.includes('<part number="1">')).toBe(true);
    expect(shown.includes('<section name="known_terms">…')).toBe(false);
  });

  test("every part is a button a keyboard reaches", async () => {
    await openEditor("Dictation", EVERYTHING);
    for (const name of [
      "a short introduction",
      "your 12 terms",
      "names from your pieces",
      "your last dictations",
      "your dictation",
      "your pieces",
      "“English, Formal” from the workflow",
      "what you say with an instruction shortcut",
    ]) {
      const button = part(name);
      expect(button.tagName).toBe("BUTTON");
      expect(button.getAttribute("tabindex")).toBe(null);
      expect(button.hasAttribute("disabled")).toBe(false);
    }
  });

  test("is asked for the page's profile, with the prompt and placeholders in the person's language", async () => {
    await openEditor("Dictation", EVERYTHING);
    await switchTestLanguage("de");
    await settle();
    const calls = callsOf("getPromptAlong");
    expect(calls.length > 0).toBe(true);
    const [scope, prompt, placeholders] = calls[calls.length - 1];
    expect(scope).toEqual(PROFILE);
    expect(prompt).toBe("Fix it.");
    expect(placeholders.dictation).toBe("[Hier steht dein Diktat]");
    expect(placeholders.app).toBe("[Die App, aus der er kommt]");
    for (const placeholder of Object.values(placeholders)) {
      expect(placeholder.startsWith("[")).toBe(true);
      expect(placeholder.endsWith("]")).toBe(true);
    }
  });

  test("a prompt with ${output} keeps its warning and says what goes along then", async () => {
    await openEditor(
      "Old Style",
      along(
        [
          partOf("terms", "<known_terms>", { count: 3 }),
          partOf("dictation", "[x]"),
        ],
        { own_form: true },
      ),
    );
    const shown = visibleText();
    expect(
      shown.includes(
        "DanyWhere now sends the dictation by itself, in a fixed form of its own",
      ),
    ).toBe(true);
    expect(sentence()).toBe(
      "With ${output}, this prompt goes alone, in its own form, and DanyWhere sends along: your 3 terms and your dictation.",
    );
    expect(shown.includes("a short introduction")).toBe(false);
  });

  // The word lists' check of names may still ask a language model there
  // (`word_list_check`), so the sentence speaks of the prompt alone.
  test("a profile that never post-processes says that the prompt isn't sent", async () => {
    await openEditor("Dictation", along([], { post_processes: false }));
    const shown = visibleText();
    expect(
      shown.includes(
        "This profile never post-processes, so this prompt isn't sent.",
      ),
    ).toBe(true);
    expect(shown.includes("nothing goes to a language model")).toBe(false);
    expect(shown.includes("DanyWhere sends along")).toBe(false);
  });

  test("where only a command from another program post-processes, it says so first", async () => {
    await openEditor("Dictation", { ...EVERYTHING, command_only: true });
    expect(
      visibleText()
        .replace(/\s+/g, " ")
        .includes(
          "No shortcut of this profile post-processes a dictation, only a command from another program does. DanyWhere sends along:",
        ),
    ).toBe(true);
  });

  test("under the defaults a prompt that isn't sent speaks of the defaults, not of a profile", async () => {
    await openEditor(
      "Dictation",
      along([], { post_processes: false }),
      DEFAULTS_SCOPE,
    );
    expect(visibleText()).toContain(
      "Post-processing is off in the defaults, so this prompt isn't sent.",
    );
    expect(/this profile/i.test(visibleText())).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  test("under the defaults, so does the sentence of a command alone", async () => {
    await openEditor(
      "Dictation",
      { ...EVERYTHING, command_only: true },
      DEFAULTS_SCOPE,
    );
    expect(visibleText().replace(/\s+/g, " ")).toContain(
      "No shortcut of the defaults post-processes a dictation, only a command from another program does. DanyWhere sends along:",
    );
    expect(/this profile/i.test(visibleText())).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  test("a piece collected or removed meanwhile asks again", async () => {
    await openEditor("Dictation", EVERYTHING);
    const before = callsOf("getPromptAlong").length;
    mockCommand("getPromptAlong", async () =>
      ok(along([partOf("dictation", '<part number="1">')])),
    );
    await act(async () => {
      emitEvent("collectedContextChanged", {
        text: { pieces: 0, chars: 0 },
        context: { pieces: 0, chars: 0 },
      });
    });
    await settle();
    expect(callsOf("getPromptAlong").length).toBe(before + 1);
    expect(sentence()).toBe("DanyWhere sends along: your dictation.");
  });

  test("the frame that went is no longer shown", async () => {
    await openEditor("Dictation", EVERYTHING);
    const shown = visibleText();
    expect(shown.includes("in a fixed form of its own: an opening")).toBe(
      false,
    );
    expect(shown.includes("system prompt")).toBe(false);
    expect(shown.includes("schema")).toBe(false);
  });
});
