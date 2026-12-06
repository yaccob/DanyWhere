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
import { act, fireEvent, screen, within } from "@testing-library/react";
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
      name: "More information",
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
    expect(
      screen.queryByRole("heading", { level: 3, name: "Post Processing" }),
    ).toBeNull();
    expect(visibleText()).not.toContain("Post-Processing Time Limit");
    expect(visibleText()).not.toContain("On Request");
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
