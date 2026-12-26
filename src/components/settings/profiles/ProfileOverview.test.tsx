// DanyWhere: a profile's page "Profile" (qa 2026-11-22_0107 B5, errors 1
// and 2; qa 2026-11-22_2202 "die Profilseite mit ⌃⌥D gehalten"): the own
// values by name with their values, never "{{number}}" or an internal id;
// a row opens its page and jumps to the setting; each row and the whole
// profile reset to the defaults; the "?" opens the manual's chapter on the
// defaults and profiles.
import { describe, expect, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { JumpTarget } from "@/lib/settingJump";
import { ProfileOverview } from "./ProfileOverview";
import { OpenProfilePageProvider } from "./scope/SettingsScope";
import { callsOf } from "@/test/bindings-mock";
import { setLaptop } from "@/test/laptop";
import { setOsType } from "@/test/tauri-mock";
import {
  defaultValues,
  endKey,
  holdKey,
  prompt,
  settingsWith,
  startKey,
  wordList,
} from "@/test/fixtures";
import { press, renderPage } from "@/test/render";
import { useSettingsStore } from "@/stores/settingsStore";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn, visibleText } from "@/test/visible";
import { OpenManualProvider } from "@/hooks/useOpenManual";
import {
  answerLocalModels,
  localModel,
  smallModel,
} from "@/test/postProcessSetupFixtures";

const WORK = "profile_1795300000001";
const PENDE = endKey("end_1795307930035", "ctrl+alt+l", { name: "PEnde" });
const GLISTE = wordList("word_list_1795306966443", "GListe");
const PLISTE = wordList("word_list_1795307006713", "PListe");

const OWN_START = startKey("start_1795307900001", "ctrl+alt+e");
const POLIEREN = holdKey("hold_post", "ctrl+shift+space", {
  name: "Polieren",
  send_context: true,
});

const settings = settingsWith({
  defaults: { word_lists: [GLISTE] },
  app: {
    post_process_prompts: [
      prompt("prompt_1", "Diktat (DE/EN)"),
      prompt("prompt_2", "Improve Transcriptions"),
    ],
  },
  profiles: [
    {
      id: WORK,
      name: "Pruefkopie",
      own: ["post_process_prompt_order", "selected_microphone"],
      ownEntries: {
        start_keys: { own: [OWN_START.id] },
        hold_keys: { own: [POLIEREN.id] },
        end_keys: { own: [PENDE.id] },
        word_lists: { own: [PLISTE.id], off: [GLISTE.id] },
      },
      values: {
        post_process_prompt_order: [
          { id: "prompt_1", active: true },
          { id: "prompt_2", active: false },
        ],
        selected_microphone: "MacBook Pro Microphone",
        start_keys: [...(defaultValues().start_keys as unknown[]), OWN_START],
        hold_keys: [(defaultValues().hold_keys as unknown[])[0], POLIEREN],
        end_keys: [...(defaultValues().end_keys as unknown[]), PENDE],
        word_lists: [PLISTE],
      },
    },
  ],
});

const opened: [string, string, JumpTarget | undefined][] = [];

const renderOverview = () => {
  opened.length = 0;
  return renderPage(
    <OpenProfilePageProvider
      value={(profileId, page, jump) => opened.push([profileId, page, jump])}
    >
      <ProfileOverview profileId={WORK} />
    </OpenProfilePageProvider>,
    { settings },
  );
};

/** The row of an own value, by the text it shows. */
const row = (text: string) => screen.getByRole("button", { name: text });

describe("the page Profile", () => {
  test("counts the own values in its title", async () => {
    await renderOverview();
    expect(screen.getByText("Own Values (7)")).toBeTruthy();
  });

  test("names each own value and shows its value in words", async () => {
    await renderOverview();

    const text = visibleText();
    for (const expected of [
      "Post Process Active Prompts: Diktat (DE/EN)",
      "Workflow Start Shortcuts: ⌥⌃E",
      "Workflow Hold Shortcuts: Polieren",
      "Workflow Microphone: MacBook Pro Microphone",
      "Workflow End Shortcuts: PEnde",
      "Advanced Additional Lists: PListe",
      "Advanced Additional Lists: GListe (off)",
    ]) {
      expect(text).toContain(expected);
    }
  });

  test("shows no placeholder, key or internal id, also not in tooltips and labels", async () => {
    await renderOverview();
    expect(rawTextIn()).toEqual([]);
  });

  test("a row opens the value's page and jumps to its setting", async () => {
    await renderOverview();

    await press(row("Workflow End Shortcuts: PEnde"));
    await press(row("Advanced Additional Lists: GListe (off)"));
    await press(row("Post Process Active Prompts: Diktat (DE/EN)"));

    expect(opened).toEqual([
      [
        WORK,
        "workflow",
        { profileId: WORK, field: "end_keys", entry: PENDE.id },
      ],
      [
        WORK,
        "advanced",
        { profileId: WORK, field: "word_lists", entry: GLISTE.id },
      ],
      [
        WORK,
        "postprocessing",
        { profileId: WORK, field: "post_process_prompt_order" },
      ],
    ]);
  });

  test("a row's reset couples that value or entry again", async () => {
    await renderOverview();

    await press(
      screen.getByRole("button", { name: "Reset End Shortcuts: PEnde" }),
    );
    await press(
      screen.getByRole("button", { name: "Reset Hold Shortcuts: Polieren" }),
    );
    await press(
      screen.getByRole("button", { name: "Reset Start Shortcuts: ⌥⌃E" }),
    );

    expect(callsOf("resetProfileEntry")).toEqual([
      [WORK, "end_keys", PENDE.id, []],
      [WORK, "hold_keys", POLIEREN.id, []],
      [WORK, "start_keys", OWN_START.id, []],
    ]);
    expect(callsOf("resetProfileValues")).toEqual([]);
  });

  test("the whole profile's reset asks first, naming the values", async () => {
    await renderOverview();

    await press(
      screen.getByRole("button", { name: "Whole Profile to Defaults" }),
    );
    const dialog = screen.getByRole("dialog");
    const text = visibleText(dialog);
    expect(text).toContain("Reset “Pruefkopie” completely to the defaults?");
    for (const name of [
      "Active Prompts",
      "Start Shortcuts: ⌥⌃E",
      "Hold Shortcuts: Polieren",
      "Microphone",
      "End Shortcuts: PEnde",
      "Additional Lists: PListe",
      "Additional Lists: GListe",
    ]) {
      expect(text).toContain(name);
    }
    expect(text).toContain("The profile's name and applications stay.");
    expect(rawTextIn(dialog)).toEqual([]);
    expect(callsOf("resetWholeProfile")).toEqual([]);

    await press(within(dialog).getByRole("button", { name: "Reset" }));
    expect(callsOf("resetWholeProfile")).toEqual([[WORK, []]]);
  });

  test("a profile that follows the defaults says so", async () => {
    await renderPage(<ProfileOverview profileId="profile_1795300000009" />, {
      settings: settingsWith({
        profiles: [{ id: "profile_1795300000009", name: "Neutest" }],
      }),
    });

    expect(screen.getByText("Own Values (0)")).toBeTruthy();
    expect(
      screen.getByText("This profile follows the defaults in everything."),
    ).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: the "?" next to the page's title opens the manual's chapter on
// the defaults and profiles, in the manual's window
// (`OpenManualProvider`; what that page shows: ManualPage.test.tsx).
describe("the manual's chapter from the page Profile", () => {
  const CHAPTER = "how-it-works/defaults-and-profiles/";
  const NAME = "Open the manual: Defaults and Profiles";
  const chapters: (string | undefined)[] = [];
  const renderWithManual = () => {
    chapters.length = 0;
    return renderPage(
      <OpenManualProvider value={(page) => chapters.push(page)}>
        <ProfileOverview profileId={WORK} />
      </OpenManualProvider>,
      { settings },
    );
  };
  const helpButton = (name = NAME) => screen.getByRole("button", { name });

  test("a button next to the title opens the chapter", async () => {
    await renderWithManual();

    const title = screen.getByRole("heading", { name: "Own Values (7)" });
    expect(title.parentElement?.contains(helpButton())).toBe(true);

    await press(helpButton());

    expect(chapters).toEqual([CHAPTER]);
    expect(callsOf("resetWholeProfile")).toEqual([]);
    expect(callsOf("resetProfileValues")).toEqual([]);
  });

  test("shows a question mark icon and a tooltip", async () => {
    await renderWithManual();

    const icon = helpButton().querySelector("svg");
    expect(icon?.getAttribute("class")).toContain(
      "lucide-circle-question-mark",
    );
    expect(icon?.getAttribute("aria-hidden")).toBe("true");
    expect(helpButton().textContent).toBe("");
    expect(helpButton().getAttribute("title")).toBe(NAME);
    expect(rawTextIn()).toEqual([]);
  });

  test("names the chapter in French", async () => {
    await switchTestLanguage("fr");
    await renderWithManual();

    await press(helpButton("Ouvrir le manuel : Paramètres de base et profils"));

    expect(chapters).toEqual([CHAPTER]);
    expect(rawTextIn()).toEqual([]);
  });

  test("outside the settings window there is no button that does nothing", async () => {
    await renderOverview();

    expect(screen.getByText("Own Values (7)")).toBeTruthy();
    expect(screen.queryByRole("button", { name: NAME }) === null).toBe(true);
  });
});

// A model on this computer by its name, as its menu shows it (sidecar qa
// 2026-12-04_1255): the profile's row read "gemma-4-4b". An id the catalog
// doesn't know shows as stored.
describe("the page Profile: a model on this computer", () => {
  const withLocalModel = (stored: string) =>
    settingsWith({
      defaults: {
        post_process_provider_id: "local",
        post_process_models: { local: "gemma-4-12b" },
      },
      profiles: [
        {
          id: WORK,
          name: "Pruefkopie",
          ownEntries: { post_process_models: { own: ["local"] } },
          values: { post_process_models: { local: stored } },
        },
      ],
    });
  const renderLocal = (stored: string) => {
    answerLocalModels([localModel(), smallModel()]);
    return renderPage(
      <OpenProfilePageProvider value={() => {}}>
        <ProfileOverview profileId={WORK} />
      </OpenProfilePageProvider>,
      { settings: withLocalModel(stored) },
    );
  };

  test("its row names the model, not its id", async () => {
    await renderLocal("gemma-4-4b");
    expect(visibleText()).toContain("Model: DanyWhere (local): Gemma 4 4B");
    expect(visibleText()).not.toContain("gemma-4-4b");
    expect(rawTextIn()).toEqual([]);
  });

  test("an id the catalog doesn't know shows as stored", async () => {
    await renderLocal("gemma-3-12b-old");
    expect(visibleText()).toContain(
      "Model: DanyWhere (local): gemma-3-12b-old",
    );
  });
});

describe("a profile's new name being typed", () => {
  test("survives the settings being read again", async () => {
    await renderPage(<ProfileOverview profileId={WORK} />, { settings });
    await press(screen.getByRole("button", { name: "Rename" }));
    const field = () =>
      screen.getByPlaceholderText("e.g. Work") as HTMLInputElement;
    await act(async () => {
      fireEvent.change(field(), { target: { value: "Pruefkopie zwei" } });
    });

    // Read again, as after each change made elsewhere: the tray, a model
    // that unloads, another window.
    await act(async () => {
      await useSettingsStore.getState().refreshSettings();
    });

    expect(field().value).toBe("Pruefkopie zwei");
  });
});

describe("clamshell microphone in a profile overview", () => {
  test("not counted and left untouched on Windows, Linux, and a desktop Mac", async () => {
    for (const os of ["windows", "linux", "macos"] as const) {
      cleanup();
      setOsType(os);
      setLaptop(false);
      await renderPage(<ProfileOverview profileId={WORK} />, {
        settings: settingsWith({
          profiles: [
            {
              id: WORK,
              name: "Work",
              own: ["clamshell_microphone"],
              values: { clamshell_microphone: "Desk Mic" },
            },
          ],
        }),
      });
      await act(async () => {});
      expect(screen.getByText("Own Values (0)")).toBeTruthy();
      expect(visibleText()).not.toContain("Clamshell Microphone");
      const reset = screen.getByRole("button", {
        name: "Whole Profile to Defaults",
      }) as HTMLButtonElement;
      expect(reset.disabled).toBe(true);
    }

    // With another own value beside it, Whole Profile to Defaults resets only
    // the visible value and keeps the stored clamshell microphone intact.
    cleanup();
    setOsType("linux");
    await renderPage(<ProfileOverview profileId={WORK} />, {
      settings: settingsWith({
        profiles: [
          {
            id: WORK,
            name: "Work",
            own: ["clamshell_microphone", "paste_method"],
            values: {
              clamshell_microphone: "Desk Mic",
              paste_method: "none",
            },
          },
        ],
      }),
    });
    expect(screen.getByText("Own Values (1)")).toBeTruthy();
    expect(visibleText()).not.toContain("Clamshell Microphone");
    await press(
      screen.getByRole("button", { name: "Whole Profile to Defaults" }),
    );
    const dialog = screen.getByRole("dialog");
    expect(visibleText(dialog)).toContain("Paste Method");
    expect(visibleText(dialog)).not.toContain("Clamshell Microphone");
    await press(within(dialog).getByRole("button", { name: "Reset" }));
    expect(callsOf("resetWholeProfile")).toEqual([]);
    expect(callsOf("resetProfileValues")).toEqual([
      [WORK, ["paste_method"], []],
    ]);

    // On a laptop Mac it is listed and counted normally.
    cleanup();
    setOsType("macos");
    setLaptop(true);
    await renderPage(<ProfileOverview profileId={WORK} />, {
      settings: settingsWith({
        profiles: [
          {
            id: WORK,
            name: "Work",
            own: ["clamshell_microphone"],
            values: { clamshell_microphone: "Desk Mic" },
          },
        ],
      }),
    });
    await act(async () => {});
    expect(screen.getByText("Own Values (1)")).toBeTruthy();
    expect(visibleText()).toContain("Workflow Clamshell Microphone: Desk Mic");
    const reset = screen.getByRole("button", {
      name: "Whole Profile to Defaults",
    }) as HTMLButtonElement;
    expect(reset.disabled).toBe(false);
  });

  // Entry by entry, a shortcut given back alone may meet one of the
  // profile's that still stands, and a failure would leave half of it.
  test("beside a hidden value the whole profile goes back in one change, its lists too", async () => {
    setOsType("windows");
    await renderPage(<ProfileOverview profileId={WORK} />, {
      settings: settingsWith({
        defaults: { word_lists: [GLISTE] },
        profiles: [
          {
            id: WORK,
            name: "Work",
            own: ["clamshell_microphone", "airpods_mode", "paste_method"],
            ownEntries: {
              hold_keys: { own: [POLIEREN.id] },
              end_keys: { own: [PENDE.id] },
              word_lists: { own: [PLISTE.id], off: [GLISTE.id] },
            },
            values: {
              clamshell_microphone: "Default",
              paste_method: "none",
              hold_keys: [POLIEREN],
              end_keys: [PENDE],
              word_lists: [PLISTE],
            },
          },
        ],
      }),
    });
    expect(screen.getByText("Own Values (5)")).toBeTruthy();
    await press(
      screen.getByRole("button", { name: "Whole Profile to Defaults" }),
    );
    await press(
      within(screen.getByRole("dialog")).getByRole("button", { name: "Reset" }),
    );
    expect(callsOf("resetWholeProfile")).toEqual([]);
    expect(callsOf("resetProfileEntry")).toEqual([]);
    expect(
      callsOf("resetProfileValues").map(([id, fields]) => [
        id,
        [...fields].sort(),
      ]),
    ).toEqual([
      [WORK, ["end_keys", "hold_keys", "paste_method", "word_lists"]],
    ]);
  });
});
