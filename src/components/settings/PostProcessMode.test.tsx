// DanyWhere: the switch "Post Processing" became a choice per profile
// (sidecar qa 2026-11-26_1841, decision: variant b; 2026-11-26_1810,
// "Schnittstelle Phase 2"): Never (nothing goes to a provider, instruction
// shortcuts aren't taken), On Request (out of the box: a dictation in
// which one was pressed, or that ends with a shortcut whose box
// "Post-process" is set; named With Instruction Shortcut until 2026-12-06)
// and Always (every dictation; an
// instruction shortcut adds an instruction). Since sidecar qa
// 2026-12-02_2350 (V4) it is the section "When" at the top of the Post
// Process page, three buttons with a sentence on the chosen one, and the
// time limit is the section "Limits" at its end; Advanced has neither.
import { describe, expect, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { AdvancedSettings } from "./advanced/AdvancedSettings";
import { PostProcessingSettings } from "./post-processing/PostProcessingSettings";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { callsOf } from "@/test/bindings-mock";
import { settingsWith, type SettingsSpec } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import {
  isVisible,
  rawTextIn,
  readableTexts,
  visibleText,
} from "@/test/visible";
import { expectSame } from "@/test/same";

const WORK = "profile_1795300000001";

const HINT_NEVER =
  "Nothing goes to a provider, and instruction shortcuts aren't taken.";
const HINT_WITH_KEY =
  "A dictation goes to the provider when you press an instruction shortcut in it, or end it with a shortcut that has Post-process ticked.";
const HINT_ALWAYS =
  "Every dictation goes to the provider; an instruction shortcut adds an instruction.";

const renderPostProcess = (
  spec: SettingsSpec = {},
  scope: Scope = DEFAULTS_SCOPE,
) =>
  renderPage(<PostProcessingSettings />, {
    settings: settingsWith(spec),
    scope,
    acceptWrites: true,
  });

/** The writes of `post_process_mode`, as (scope, value). */
const modeWrites = () =>
  callsOf("setProfileValue")
    .filter(([, field]) => field === "post_process_mode")
    .map(([scope, , value]) => [scope, value]);

/** The mode's buttons, the page's own (a deviating profile's under the
 * defaults would come after them). */
const modeButton = (name: string) => screen.getAllByRole("button", { name })[0];
const pressed = (name: string) => modeButton(name).getAttribute("aria-pressed");

/** What the info behind a section's title says once its button is pressed:
 * the text of the tooltip the button then names as its description. */
const infoBehind = async (
  title: string,
  label = `More information ${title}`,
) => {
  const heading = screen.getByRole("heading", { level: 2, name: title });
  const info = within(heading.parentElement!).getByRole("button", {
    name: label,
  });
  await act(async () => {
    fireEvent.pointerDown(info);
  });
  await settle();
  const tip = document.getElementById(
    info.getAttribute("aria-describedby") ?? "",
  );
  return tip?.textContent ?? "";
};

describe("When: three buttons at the top of Post Process", () => {
  test("out of the box: On Request, with its sentence", async () => {
    await renderPostProcess();

    const group = screen.getByRole("group", { name: "Post Processing" });
    const names = within(group)
      .getAllByRole("button")
      .map((button) => button.textContent);
    expect(names).toEqual(["Never", "On Request", "Always"]);
    expect(pressed("On Request")).toBe("true");
    expect(pressed("Never")).toBe("false");
    expect(pressed("Always")).toBe("false");
    const text = visibleText();
    expect(text).toContain(HINT_WITH_KEY);
    expect(text).not.toContain(HINT_NEVER);
    expect(text).not.toContain(HINT_ALWAYS);
    expect(rawTextIn()).toEqual([]);
  });

  test("it is the first section, called When", async () => {
    await renderPostProcess();
    const titles = screen
      .getAllByRole("heading", { level: 2 })
      .map((heading) => heading.textContent);
    expect(titles[0]).toBe("When");
  });

  test("its info names what each choice does", async () => {
    await renderPostProcess();
    const heading = screen.getByRole("heading", { level: 2, name: "When" });
    const info = within(heading.parentElement!).getByRole("button", {
      name: "More information When",
    });
    await act(async () => {
      fireEvent.pointerDown(info);
    });
    await settle();
    expect(readableTexts().join(" ")).toContain(
      "Never: nothing goes to a provider, and instruction shortcuts aren't taken.",
    );
  });

  test("choosing Never writes it into the defaults, and its sentence shows", async () => {
    await renderPostProcess();

    await press(modeButton("Never"));

    expect(modeWrites()).toEqual([[DEFAULTS_SCOPE, "never"]]);
    expect(pressed("Never")).toBe("true");
    expect(visibleText()).toContain(HINT_NEVER);
  });

  test("Always has its own sentence", async () => {
    await renderPostProcess({ defaults: { post_process_mode: "always" } });
    expect(pressed("Always")).toBe("true");
    expect(visibleText()).toContain(HINT_ALWAYS);
  });

  test("choosing Always in a profile writes it into the profile", async () => {
    const scope: Scope = { kind: "profile", id: WORK };
    await renderPostProcess({ profiles: [{ id: WORK, name: "Work" }] }, scope);

    await press(modeButton("Always"));

    expect(modeWrites()).toEqual([[scope, "always"]]);
  });

  test("a profile's own mode shows, with the default's value under it", async () => {
    await renderPostProcess(
      {
        profiles: [
          {
            id: WORK,
            name: "Work",
            own: ["post_process_mode"],
            values: { post_process_mode: "never" },
          },
        ],
      },
      { kind: "profile", id: WORK },
    );

    expect(pressed("Never")).toBe("true");
    expect(visibleText()).toContain("Default: On Request");
    expect(rawTextIn()).toEqual([]);
  });
});

// With Never the page stays, its sections below "When" dimmed but usable.
describe("the sections below When while post-processing is Never", () => {
  const dimmed = () =>
    screen
      .getByRole("heading", { level: 2, name: "Prompts" })
      .closest("[data-dimmed]")
      ?.getAttribute("data-dimmed");

  test("dimmed with Never", async () => {
    await renderPostProcess({ defaults: { post_process_mode: "never" } });
    expect(dimmed()).toBe("true");
    // Still there to change.
    expect(
      screen.getByRole("button", { name: "Create New Prompt" }),
    ).toBeTruthy();
  });

  test("not dimmed otherwise", async () => {
    await renderPostProcess({ defaults: { post_process_mode: "always" } });
    expect(dimmed()).toBe("false");
  });

  test("a profile's own Never dims its page", async () => {
    await renderPostProcess(
      {
        profiles: [
          {
            id: WORK,
            name: "Work",
            own: ["post_process_mode"],
            values: { post_process_mode: "never" },
          },
        ],
      },
      { kind: "profile", id: WORK },
    );
    expect(dimmed()).toBe("true");
  });
});

// The time limit only counted while something could be post-processed; on
// Post Process it is the last section, folded away with its value shown.
describe("Limits: the post-processing time limit", () => {
  const limits = () => screen.getByRole("button", { name: "Limits" });

  test("the last section, folded, with the limit beside its title", async () => {
    await renderPostProcess();

    const titles = screen
      .getAllByRole("heading", { level: 2 })
      .map((heading) => heading.textContent);
    expect(titles[titles.length - 1]).toBe("Limits");
    expect(limits().getAttribute("aria-expanded")).toBe("false");
    expect(visibleText()).not.toContain("Post-Processing Time Limit");
    expect(visibleText()).toContain("30 s");

    await press(limits());
    expect(limits().getAttribute("aria-expanded")).toBe("true");
    expect(visibleText()).toContain("Post-Processing Time Limit");
    expect(screen.getByDisplayValue("30")).toBeTruthy();
  });

  test("shown with Never too, since the page stays", async () => {
    await renderPostProcess({ defaults: { post_process_mode: "never" } });
    await press(limits());
    expect(visibleText()).toContain("Post-Processing Time Limit");
  });

  test("a profile's own time limit opens the section by itself", async () => {
    await renderPostProcess(
      {
        profiles: [
          {
            id: WORK,
            name: "Work",
            own: ["post_process_timeout_secs"],
            values: { post_process_timeout_secs: 90 },
          },
        ],
      },
      { kind: "profile", id: WORK },
    );
    expect(limits().getAttribute("aria-expanded")).toBe("true");
    const field = screen.getByDisplayValue("90");
    expect(isVisible(field)).toBe(true);
  });
});

describe("Advanced without them", () => {
  test("no post-processing mode and no time limit any more", async () => {
    await renderPage(<AdvancedSettings />, {
      settings: settingsWith({ defaults: { post_process_mode: "always" } }),
      scope: DEFAULTS_SCOPE,
    });
    expectSame(
      screen.queryByRole("heading", { level: 3, name: "Post Processing" }),
      null,
    );
    expect(visibleText()).not.toContain("Post-Processing Time Limit");
    expect(visibleText()).not.toContain("On Request");
  });
});

// DanyWhere (user, 2026-12-08, "93: a"): while a model of a DanyWhere
// server's own post-processes (`serverModelInUse`: a server in use and the
// setting naming a model of its own), the sentence under the buttons names
// the server where it named the provider, under the defaults and in a
// profile. Without such a model it reads as before.
describe("When, with a model of the DanyWhere server's own", () => {
  const SERVER = {
    server_address: "wss://server.example:8443",
    server_enabled: true,
  };
  const SERVER_MODEL = {
    ...SERVER,
    server_post_processing: { kind: "model" as const, id: "gemma-4-12b" },
  };
  const SERVER_NEVER =
    "The server post-processes no dictation, and instruction shortcuts aren't taken.";
  const SERVER_WITH_KEY =
    "The server post-processes a dictation when you press an instruction shortcut in it, or end it with a shortcut that has Post-process ticked.";
  const SERVER_ALWAYS =
    "The server post-processes every dictation; an instruction shortcut adds an instruction.";

  test("each choice's sentence names the server", async () => {
    const choices = [
      ["with_instruction_key", SERVER_WITH_KEY, HINT_WITH_KEY],
      ["always", SERVER_ALWAYS, HINT_ALWAYS],
      ["never", SERVER_NEVER, HINT_NEVER],
    ] as const;
    for (const [mode, withServer, before] of choices) {
      await renderPostProcess({
        defaults: { post_process_mode: mode },
        app: SERVER_MODEL,
      });
      const text = visibleText();
      expect(text).toContain(withServer);
      expect(text).not.toContain(before);
      expect(rawTextIn()).toEqual([]);
      cleanup();
    }
  });

  test("choosing another mode changes the sentence", async () => {
    await renderPostProcess({ app: SERVER_MODEL });
    expect(visibleText()).toContain(SERVER_WITH_KEY);

    await press(modeButton("Always"));

    expect(visibleText()).toContain(SERVER_ALWAYS);
    expect(visibleText()).not.toContain(SERVER_WITH_KEY);
  });

  test("on a profile's page too", async () => {
    await renderPostProcess(
      {
        profiles: [
          {
            id: WORK,
            name: "Work",
            own: ["post_process_mode"],
            values: { post_process_mode: "always" },
          },
        ],
        app: SERVER_MODEL,
      },
      { kind: "profile", id: WORK },
    );
    const text = visibleText();
    expect(text).toContain(SERVER_ALWAYS);
    expect(text).not.toContain(HINT_ALWAYS);
    expect(rawTextIn()).toEqual([]);
  });

  test("without a model of the server's in use, the sentences are as before", async () => {
    const others = [
      { ...SERVER, server_post_processing: { kind: "off" as const } },
      { ...SERVER, server_post_processing: { kind: "forward" as const } },
      { ...SERVER_MODEL, server_enabled: false },
      { ...SERVER_MODEL, server_address: "" },
    ];
    for (const app of others) {
      await renderPostProcess({ app });
      expect(visibleText()).toContain(HINT_WITH_KEY);
      expect(visibleText()).not.toContain("The server post-processes");
      cleanup();
      // In a profile as well.
      await renderPostProcess(
        { profiles: [{ id: WORK, name: "Work" }], app },
        { kind: "profile", id: WORK },
      );
      expect(visibleText()).toContain(HINT_WITH_KEY);
      expect(visibleText()).not.toContain("The server post-processes");
      cleanup();
    }
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await renderPostProcess({ app: SERVER_MODEL });
    expect(visibleText()).toContain(
      "Der Server bearbeitet ein Diktat nach, wenn du darin eine Anweisungstaste drückst oder es mit einer Taste beendest, bei der „Nachbearbeiten“ angehakt ist.",
    );
    expect(visibleText()).not.toContain("Ein Diktat geht an den Anbieter");
    expect(rawTextIn()).toEqual([]);
  });

  // DanyWhere (user, 2026-12-08, "108: a"): the info behind the title
  // "When" has a version of its own for the same case. It names the server
  // that post-processes where the other names the provider a dictation goes
  // to, in the words of the sentences under the buttons; what it says of
  // the instruction shortcuts and of the box "Post-process" is the same.
  // Without a model of the server's in use the info is the one from before.
  const INFO =
    "When a dictation goes to the post-processing provider. Never: nothing goes to a provider, and instruction shortcuts aren't taken. On Request: a dictation in which an instruction shortcut was pressed, or that ends with an end or hold shortcut that has Post-process ticked. Always: every dictation; an instruction shortcut adds an instruction.";
  const SERVER_INFO =
    "When the server post-processes a dictation. Never: no dictation, and instruction shortcuts aren't taken. On Request: a dictation in which an instruction shortcut was pressed, or that ends with an end or hold shortcut that has Post-process ticked. Always: every dictation; an instruction shortcut adds an instruction.";

  test("the info behind the title names the server, not the provider", async () => {
    await renderPostProcess({ app: SERVER_MODEL });

    expect(await infoBehind("When")).toBe(SERVER_INFO);
    expect(rawTextIn()).toEqual([]);
  });

  test("the info names the server in every mode", async () => {
    for (const mode of ["never", "with_instruction_key", "always"] as const) {
      await renderPostProcess({
        defaults: { post_process_mode: mode },
        app: SERVER_MODEL,
      });
      expect(await infoBehind("When")).toBe(SERVER_INFO);
      cleanup();
      await settle();
    }
  });

  test("the info on a profile's page names the server too", async () => {
    await renderPostProcess(
      { profiles: [{ id: WORK, name: "Work" }], app: SERVER_MODEL },
      { kind: "profile", id: WORK },
    );

    expect(await infoBehind("When")).toBe(SERVER_INFO);
    expect(rawTextIn()).toEqual([]);
  });

  test("without a model of the server's in use, the info is as before", async () => {
    const others = [
      { ...SERVER, server_post_processing: { kind: "off" as const } },
      { ...SERVER, server_post_processing: { kind: "forward" as const } },
      // The switch off, or no address, counts as no server.
      { ...SERVER_MODEL, server_enabled: false },
      { ...SERVER_MODEL, server_address: "" },
      { ...SERVER_MODEL, server_address: "   " },
    ];
    for (const app of others) {
      await renderPostProcess({ app });
      expect(await infoBehind("When")).toBe(INFO);
      cleanup();
      await settle();
      // In a profile as well.
      await renderPostProcess(
        { profiles: [{ id: WORK, name: "Work" }], app },
        { kind: "profile", id: WORK },
      );
      expect(await infoBehind("When")).toBe(INFO);
      cleanup();
      await settle();
    }
  });

  test("without a server at all, the info is as before", async () => {
    await renderPostProcess();

    expect(await infoBehind("When")).toBe(INFO);
  });

  // A Sharplight server post-processes the same way: in use at its own
  // address, as it comes DanyWhere's own, with the switch on.
  test("with a model of a Sharplight server's own, the sentence and the info name the server too", async () => {
    const sharplight = {
      server_kind: "sharplight" as const,
      sharplight_address: "https://api.danywhere.net/v1",
      server_enabled: true,
      server_post_processing: { kind: "model" as const, id: "gemma-4-12b" },
    };
    await renderPostProcess({ app: sharplight });
    expect(visibleText()).toContain(SERVER_WITH_KEY);
    expect(visibleText()).not.toContain(HINT_WITH_KEY);
    expect(await infoBehind("When")).toBe(SERVER_INFO);
    cleanup();
    await settle();

    // Switched off, it is no server in use.
    await renderPostProcess({ app: { ...sharplight, server_enabled: false } });
    expect(visibleText()).toContain(HINT_WITH_KEY);
    expect(visibleText()).not.toContain("The server post-processes");
  });

  test("the info in German", async () => {
    await switchTestLanguage("de");
    await renderPostProcess({ app: SERVER_MODEL });

    expect(await infoBehind("Wann", "Weitere Informationen Wann")).toBe(
      "Wann der Server ein Diktat nachbearbeitet. Nie: kein Diktat, Anweisungstasten sind nicht belegt. Auf Wunsch: ein Diktat, in dem eine Anweisungstaste gedrückt wurde oder das mit einer End- oder Haltetaste endet, bei der „Nachbearbeiten“ angehakt ist. Immer: jedes Diktat; eine Anweisungstaste fügt eine Anweisung hinzu.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  // DanyWhere (user, 2026-12-08, "109: a"): the sentence of the server's
  // card under "With What" holds beside each choice's sentence, Never
  // included: it says who post-processes when a dictation is
  // post-processed, not that every dictation is.
  test("the server's card contradicts no choice's sentence", async () => {
    const choices = [
      ["never", SERVER_NEVER],
      ["with_instruction_key", SERVER_WITH_KEY],
      ["always", SERVER_ALWAYS],
    ] as const;
    for (const [mode, sentence] of choices) {
      await renderPostProcess({
        defaults: { post_process_mode: mode },
        app: SERVER_MODEL,
      });
      const text = visibleText();
      expect(text).toContain(sentence);
      expect(text).toContain(
        "When a dictation is post-processed, the server does it with this model, in every profile.",
      );
      expect(text).not.toContain("the dictations of every profile");
      cleanup();
      await settle();
    }
  });
});

describe("When in German", () => {
  test("Wann with Nie, Auf Wunsch and Immer", async () => {
    await switchTestLanguage("de");
    await renderPostProcess();

    const titles = screen
      .getAllByRole("heading", { level: 2 })
      .map((heading) => heading.textContent);
    expect(titles[0]).toBe("Wann");
    expect(titles).toContain("Womit");
    expect(titles[titles.length - 1]).toBe("Grenzen");
    const group = screen.getByRole("group", { name: "Nachbearbeitung" });
    expect(
      within(group)
        .getAllByRole("button")
        .map((button) => button.textContent),
    ).toEqual(["Nie", "Auf Wunsch", "Immer"]);
    expect(visibleText()).toContain(
      "Ein Diktat geht an den Anbieter, wenn du darin eine Anweisungstaste drückst oder es mit einer Taste beendest, bei der „Nachbearbeiten“ angehakt ist.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});
