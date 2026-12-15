// DanyWhere: "Send Context" and "Send Collected Context" of an end, hold or
// instruction shortcut show only where they can have an effect. Context
// goes along only with post-processing, so what a level's mode, the box
// "Post-process" and the level's instruction shortcuts make of a shortcut
// (`contextReach`, the table `context_reach_cases.json` the core's test of
// what a dictation sends reads too) decides: "yes" shows both boxes and the
// row's mark; "only after an instruction" both boxes and a sentence that
// says when they count; "never" no box and no mark. What is stored stays,
// and looking at a page writes nothing.
import { describe, expect, test } from "bun:test";
import { act, cleanup, screen } from "@testing-library/react";
import type { EndKey, PostProcessMode } from "@/bindings";
import { GeneralSettings } from "@/components/settings/general/GeneralSettings";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { useSettingsStore } from "@/stores/settingsStore";
import table from "../../../../src-tauri/crates/danywhere-core/src/context_reach_cases.json";
import { EndKeysSettings } from "./EndKeysSettings";
import { HoldKeysSettings } from "../start-keys/HoldKeysSettings";
import { InstructionKeysSettings } from "../instruction-keys/InstructionKeysSettings";
import { callsOf, commandCalls } from "@/test/bindings-mock";
import {
  endKey,
  holdKey,
  instructionKey,
  settingsWith,
  type SettingsSpec,
} from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import arabic from "@/i18n/locales/ar/translation.json";
import { press, renderPage, withValue } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";

type Kind = "end" | "hold" | "instruction";
type Answer = "yes" | "after_instruction" | "never";
type Case = {
  mode: PostProcessMode;
  kind: Kind;
  post_processes: boolean;
  instruction_shortcut: "none" | "without_keys" | "with_keys";
  expected: Answer;
};

const CASES = table.cases as Case[];

const SEND_CONTEXT = "Send Context";
const SEND_COLLECTED = "Send Collected Context";
const AFTER_INSTRUCTION =
  "Both count only after an instruction shortcut, which asks for post-processing.";
const ONLY_WITH_POST_PROCESSING =
  "Context goes along only when the dictation is post-processed. Tick Post-process to send it.";
const NEVER =
  "Post Processing is set to Never here, so nothing goes to a provider.";

const PROFILE = "profile_1795300000001";
const FIELD: Record<Kind, "end_keys" | "hold_keys" | "instruction_keys"> = {
  end: "end_keys",
  hold: "hold_keys",
  instruction: "instruction_keys",
};

/** The shortcut a case is about: both kinds of context ticked. */
const entryOf = (kind: Kind, postProcesses: boolean): EndKey => {
  const make = { end: endKey, hold: holdKey, instruction: instructionKey }[
    kind
  ];
  return make(
    `${kind}_1795307930035`,
    kind === "instruction" ? "tab" : "ctrl+alt+l",
    {
      send_context: true,
      send_collected_context: true,
      post_processes: postProcesses,
    },
  );
};

/** The level's instruction shortcuts for `which`; an instruction shortcut's
 * own list is itself. */
const instructionsOf = (c: Case): EndKey[] => {
  if (c.kind === "instruction")
    return [entryOf("instruction", c.post_processes)];
  switch (c.instruction_shortcut) {
    case "none":
      return [];
    case "without_keys":
      return [instructionKey("instruction_1795307811111", "")];
    case "with_keys":
      return [instructionKey("instruction_1795307811111", "tab")];
  }
};

/** The level's values of case `c`. */
const valuesOf = (c: Case): Record<string, unknown> => ({
  post_process_mode: c.mode,
  instruction_keys: instructionsOf(c),
  ...(c.kind === "instruction"
    ? {}
    : { [FIELD[c.kind]]: [entryOf(c.kind, c.post_processes)] }),
});

/** Another case's values, each of them different from `c`'s, for the
 * defaults under a profile that overrides them. */
const otherThan = (c: Case): Case => ({
  ...c,
  mode: c.mode === "never" ? "always" : "never",
  post_processes: !c.post_processes,
  instruction_shortcut:
    c.instruction_shortcut === "with_keys" ? "none" : "with_keys",
});

type Level = "defaults" | "inherits" | "overrides";
const LEVELS: Level[] = ["defaults", "inherits", "overrides"];

/** Where the values of `c` are, and the page's scope. */
const levelOf = (
  c: Case,
  level: Level,
): { spec: SettingsSpec; scope: Scope } => {
  if (level === "defaults")
    return { spec: { defaults: valuesOf(c) }, scope: DEFAULTS_SCOPE };
  const scope: Scope = { kind: "profile", id: PROFILE };
  if (level === "inherits")
    return {
      spec: {
        defaults: valuesOf(c),
        profiles: [{ id: PROFILE, name: "Arbeit" }],
      },
      scope,
    };
  const own = valuesOf(c);
  const lists = Object.keys(own).filter((field) => field.endsWith("_keys"));
  return {
    spec: {
      defaults: valuesOf(otherThan(c)),
      profiles: [
        {
          id: PROFILE,
          name: "Arbeit",
          values: own,
          own: ["post_process_mode"],
          ownEntries: Object.fromEntries(
            lists.map((field) => [
              field,
              { own: (own[field] as EndKey[]).map((e) => e.id) },
            ]),
          ),
        },
      ],
    },
    scope,
  };
};

const CARD = {
  end: EndKeysSettings,
  hold: HoldKeysSettings,
  instruction: InstructionKeysSettings,
};

const renderCase = async (c: Case, level: Level, acceptWrites = false) => {
  const { spec, scope } = levelOf(c, level);
  const Card = CARD[c.kind];
  const settings = settingsWith(spec);
  await renderPage(<Card />, { settings, scope, acceptWrites });
  return settings;
};

const rowButton = () =>
  document.querySelector<HTMLElement>("li button[aria-expanded]")!;
const contextMark = () => document.querySelector('[data-mark="context"]');
const box = (name: string) =>
  screen.queryByRole("checkbox", { name }) as HTMLInputElement | null;

/** The writes a page may make: none of them while one only looks. */
const writes = () =>
  commandCalls().filter((call) =>
    /^(set|change|reset|update|remove|add|delete)/.test(call.command),
  );

/** What the open editor and the closed row show, as an answer. */
const shownAnswer = () => {
  const boxes = [box(SEND_CONTEXT), box(SEND_COLLECTED)];
  expect(boxes[0] === null).toBe(boxes[1] === null);
  if (boxes[0] === null) return "never";
  return visibleText().includes(AFTER_INSTRUCTION)
    ? "after_instruction"
    : "yes";
};

describe("each line of the table, for each kind and level", () => {
  for (const level of LEVELS) {
    test(`${level}: the mark, the boxes and the sentences`, async () => {
      for (const c of CASES) {
        const name = `${JSON.stringify(c)} ${level}`;
        await renderCase(c, level);
        // The closed row: the mark only with "yes".
        expect(contextMark() !== null, name).toBe(c.expected === "yes");
        await press(rowButton());
        expect(shownAnswer(), name).toBe(c.expected);
        if (c.expected !== "never") {
          expect(box(SEND_CONTEXT)!.checked, name).toBe(true);
          expect(box(SEND_COLLECTED)!.checked, name).toBe(true);
        }
        const onlyWith =
          c.expected === "never" && c.mode === "with_instruction_key";
        expect(visibleText().includes(ONLY_WITH_POST_PROCESSING), name).toBe(
          onlyWith,
        );
        if (c.mode === "never" && c.kind !== "instruction") {
          // The one sentence about post-processing that stands there.
          expect(visibleText(), name).toContain(NEVER);
        }
        // Looking writes nothing.
        expect(writes(), name).toEqual([]);
        expect(rawTextIn(), name).toEqual([]);
        cleanup();
      }
    });
  }
});

describe("the boxes come and go, their values stay", () => {
  const onRequest = (
    instruction_shortcut: Case["instruction_shortcut"],
  ): Case => ({
    mode: "with_instruction_key",
    kind: "end",
    post_processes: true,
    instruction_shortcut,
    expected: "yes",
  });

  for (const level of LEVELS) {
    test(`${level}: unticking Post-process without an instruction shortcut hides them, ticking it shows them ticked`, async () => {
      await renderCase(onRequest("none"), level, true);
      await press(rowButton());
      expect(box(SEND_CONTEXT)!.checked).toBe(true);

      await press(screen.getByRole("checkbox", { name: "Post-process" }));
      expect(box(SEND_CONTEXT) === null).toBe(true);
      expect(box(SEND_COLLECTED) === null).toBe(true);
      expect(visibleText()).toContain(ONLY_WITH_POST_PROCESSING);
      expect(contextMark() === null).toBe(true);
      const calls = callsOf("setProfileValue");
      const stored = calls[calls.length - 1];
      expect(stored[1]).toBe("end_keys");
      expect((stored[2] as unknown as EndKey[])[0]).toMatchObject({
        post_processes: false,
        send_context: true,
        send_collected_context: true,
      });

      await press(screen.getByRole("checkbox", { name: "Post-process" }));
      expect(box(SEND_CONTEXT)!.checked).toBe(true);
      expect(box(SEND_COLLECTED)!.checked).toBe(true);
      expect(visibleText()).not.toContain(ONLY_WITH_POST_PROCESSING);
      expect(contextMark() === null).toBe(false);
    });
  }

  test("with an instruction shortcut, unticking keeps the boxes and says when they count", async () => {
    await renderCase(onRequest("with_keys"), "defaults", true);
    await press(rowButton());
    expect(visibleText()).not.toContain(AFTER_INSTRUCTION);
    await press(screen.getByRole("checkbox", { name: "Post-process" }));
    expect(box(SEND_CONTEXT)!.checked).toBe(true);
    expect(box(SEND_COLLECTED)!.checked).toBe(true);
    expect(visibleText()).toContain(AFTER_INSTRUCTION);
    expect(contextMark() === null).toBe(true);
  });
});

describe("the answer follows the defaults a profile takes", () => {
  const PLAIN: Case = {
    mode: "with_instruction_key",
    kind: "end",
    post_processes: false,
    instruction_shortcut: "with_keys",
    expected: "after_instruction",
  };

  const changeDefaults = async (field: string, value: unknown) => {
    const settings = useSettingsStore.getState().settings!;
    const next = withValue(settings, DEFAULTS_SCOPE, field, value);
    await act(async () => {
      useSettingsStore.setState({ settings: next, defaultSettings: next });
    });
  };

  test("the mode: Always, then Never", async () => {
    await renderCase(PLAIN, "inherits");
    await press(rowButton());
    expect(shownAnswer()).toBe("after_instruction");
    await changeDefaults("post_process_mode", "always");
    expect(shownAnswer()).toBe("yes");
    expect(contextMark() === null).toBe(false);
    await changeDefaults("post_process_mode", "never");
    expect(shownAnswer()).toBe("never");
    expect(contextMark() === null).toBe(true);
    expect(writes()).toEqual([]);
  });

  test("the instruction shortcuts: gone, then back without keys, then with", async () => {
    await renderCase(PLAIN, "inherits");
    await press(rowButton());
    await changeDefaults("instruction_keys", []);
    expect(shownAnswer()).toBe("never");
    expect(visibleText()).toContain(ONLY_WITH_POST_PROCESSING);
    await changeDefaults("instruction_keys", [
      instructionKey("instruction_1795307811111", ""),
    ]);
    expect(shownAnswer()).toBe("never");
    await changeDefaults("instruction_keys", [
      instructionKey("instruction_1795307811111", "ctrl+i"),
    ]);
    expect(shownAnswer()).toBe("after_instruction");
    expect(writes()).toEqual([]);
  });

  test("the box Post-process of the defaults' end", async () => {
    await renderCase({ ...PLAIN, instruction_shortcut: "none" }, "inherits");
    await press(rowButton());
    expect(shownAnswer()).toBe("never");
    await changeDefaults("end_keys", [entryOf("end", true)]);
    expect(shownAnswer()).toBe("yes");
    expect(contextMark() === null).toBe(false);
  });
});

describe("read and spoken", () => {
  test("right to left: the sentences are the language's and the sides logical", async () => {
    await switchTestLanguage("ar");
    const words = arabic.settings.endKeys;
    for (const [instruction_shortcut, boxes, sentence] of [
      ["none", false, words.contextOnlyWithPostProcessing],
      ["with_keys", true, words.contextAfterInstruction],
    ] as const) {
      await renderCase(
        {
          mode: "with_instruction_key",
          kind: "hold",
          post_processes: false,
          instruction_shortcut,
          expected: boxes ? "after_instruction" : "never",
        },
        "defaults",
      );
      await press(rowButton());
      expect(rawTextIn()).toEqual([]);
      const editor = document.querySelector<HTMLElement>('[role="group"]')!;
      const lines = [...editor.querySelectorAll("p")].map((p) => p.textContent);
      expect(lines).toContain(sentence);
      for (const name of [words.sendContext, words.sendCollectedContext]) {
        expect(box(name) !== null, name).toBe(boxes);
      }
      expect(visibleText()).not.toContain(ONLY_WITH_POST_PROCESSING);
      expect(visibleText()).not.toContain(AFTER_INSTRUCTION);
      for (const element of editor.querySelectorAll<HTMLElement>("*")) {
        expect(element.className).not.toMatch(
          /\b(text-left|text-right|ml-|mr-|pl-|pr-|left-|right-)/,
        );
      }
      cleanup();
    }
  });

  test("a screen reader finds no label without its box", async () => {
    for (const c of CASES) {
      await renderCase(c, "defaults");
      await press(rowButton());
      for (const label of document.querySelectorAll("label")) {
        const input =
          label.querySelector("input") ??
          (label.htmlFor ? document.getElementById(label.htmlFor) : null);
        expect(
          input,
          `${JSON.stringify(c)}: ${label.textContent}`,
        ).not.toBeNull();
      }
      for (const name of [SEND_CONTEXT, SEND_COLLECTED]) {
        const found = screen.queryAllByText(name);
        expect(found.length, JSON.stringify(c)).toBe(
          c.expected === "never" ? 0 : 1,
        );
      }
      cleanup();
    }
  });
});

describe("the settings stay as they are", () => {
  test("opening General and every editor on it writes nothing", async () => {
    for (const level of LEVELS) {
      for (const c of CASES) {
        const { spec, scope } = levelOf(c, level);
        await renderPage(<GeneralSettings />, {
          settings: settingsWith(spec),
          scope,
        });
        for (const button of document.querySelectorAll<HTMLElement>(
          "li button[aria-expanded]",
        )) {
          await press(button);
          await press(button);
        }
        expect(writes(), `${JSON.stringify(c)} ${level}`).toEqual([]);
        cleanup();
      }
    }
  }, 300_000);
});
