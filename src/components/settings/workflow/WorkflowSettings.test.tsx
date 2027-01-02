// DanyWhere: the page "Workflow" draws what the program says of a layer's
// keys (`get_workflow_view`), only to look at. The views are the program's
// own (`testdata/views.json`, written by the core's test
// `the_views_the_window_draws_are_the_programs`): the user's keys, the
// factory's keys of each system, a hold key Windows doesn't register, one
// single start key, and every layer of every kept settings file.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import { act, cleanup, screen, waitFor, within } from "@testing-library/react";
import type { WorkflowView } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { BULLET, DARK, LIGHT } from "@/lib/workflowDiagram/draw";
import { drawView } from "@/lib/workflowDiagram/drawView";
import { mergedGraph } from "@/lib/workflowDiagram/draw";
import {
  drawWords,
  graphOf,
  keyNames,
  stepActions,
} from "@/lib/workflowDiagram/fromView";
import { binding, settingsWith } from "@/test/fixtures";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { drawnTexts } from "@/test/drawnTexts";
import { mockCommand, callsOf, err, ok } from "@/test/bindings-mock";
import { ipcCalls, mockIpc, setOsType } from "@/test/tauri-mock";
import { withSizes } from "@/test/layout";
import { press, renderPage } from "@/test/render";
import { switchTestLanguage } from "@/test/i18n";
import i18n from "@/i18n";
import { openPanel } from "@/test/workflowPanels";
import { rawTextIn, visibleText } from "@/test/visible";
import { OpenManualProvider } from "@/hooks/useOpenManual";
import { WorkflowSettings } from "./WorkflowSettings";
import stored from "./testdata/views.json";

type Stored = Record<
  string,
  WorkflowView | { same_as: string; follows_defaults: boolean }
>;
const VIEWS = stored as unknown as Stored;

/** The program's view `name`, as the core's test wrote it. */
const viewOf = (name: string): WorkflowView => {
  const kept = VIEWS[name];
  if ("same_as" in kept)
    return { ...viewOf(kept.same_as), follows_defaults: kept.follows_defaults };
  return structuredClone(kept);
};

/** The settings file of the newest version, `file-<version>`: its name
 * follows the release the settings model last changed in. */
const NEWEST_FILE = Object.keys(VIEWS)
  .filter((name) => name.startsWith("file-") && name.endsWith("-defaults"))
  .map((name) => name.slice("file-".length, -"-defaults".length))
  .sort((a, b) => {
    const [x, y] = [a, b].map((v) => v.split(".").map(Number));
    for (let i = 0; i < Math.max(x.length, y.length); i++)
      if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) - (y[i] ?? 0);
    return 0;
  })
  .map((version) => `file-${version}`)
  .reverse()[0];

// ELK lays a large picture out in a second or two under happy-dom.
setDefaultTimeout(30_000);

const WORK = "profile_1795300000001";
const settings = settingsWith({ profiles: [{ id: WORK, name: "Work" }] });

const show = async (view: WorkflowView | null, scope = DEFAULTS_SCOPE) => {
  cleanup();
  mockCommand("getWorkflowView", async () => ok(view));
  await renderPage(<WorkflowSettings />, { settings, scope });
  if (view)
    await screen.findByTestId("workflow-picture", {}, { timeout: 10_000 });
};

const pictureSvg = () =>
  screen.getByTestId("workflow-picture").querySelector("svg")!;

/** What moves at each box, in words. */
const events = () =>
  [...pictureSvg().querySelectorAll("[data-box]")].map(
    (box) => drawnTexts(box)[0].textContent,
  );

/** Whether some box draws these steps one under the other, each after its
 * bullet, as the drawer draws a box's steps line by line. */
const boxHasLines = (lines: string[]) => {
  const texts = [...pictureSvg().querySelectorAll("[data-box]")].flatMap(
    (box) => drawnTexts(box).map(({ textContent }) => textContent),
  );
  // What an action is done with has no bullet of its own.
  const bulleted = lines.map((line) =>
    /^with(out)? /.test(line) ? line : BULLET + line,
  );
  return texts.some((_, at) =>
    bulleted.every((line, k) => texts[at + k] === line),
  );
};

/** What is said above the diagram, the notes behind their number too. */
const notes = async () => {
  const several = screen
    .queryByTestId("workflow-notes")
    ?.querySelector('[aria-expanded="false"]');
  if (several) await press(several as HTMLElement);
  return screen.getByTestId("workflow-messages").textContent ?? "";
};

afterEach(() => {
  delete document.documentElement.dataset.theme;
});

describe("the page Workflow", () => {
  test("asks the program for its layer's view and draws it", async () => {
    await show(viewOf("factory-macos"), { kind: "profile", id: WORK });
    expect(callsOf("getWorkflowView")).toEqual([
      [{ kind: "profile", id: WORK }],
    ]);
    const svg = pictureSvg();
    expect(svg.querySelectorAll("circle").length > 3).toBe(true);
    expect(svg.textContent).toContain("Workflow");
    expect(events()).toContain("press ⌃ Space");
    expect(rawTextIn()).toEqual([]);
  });

  test("of a workflow it can't change, the button Defaults … says what becomes of the pieces", async () => {
    await show(viewOf("factory-macos"));
    await openPanel("defaults");
    const pieces = screen.getByTestId("workflow-pieces").textContent;
    expect(pieces).toContain(
      "Take text pieces along: yes · Text pieces afterwards: disable",
    );
    expect(pieces).toContain(
      "Take context along: yes · Context afterwards: leave active",
    );
    // No box speaks of the pieces where no key differs.
    expect(pictureSvg().textContent).not.toContain("text pieces");
  });

  test("in a box says only where its key differs from the workflow's pieces", async () => {
    const view = viewOf("factory-macos");
    const ending = view.diagram.transitions.find((t) =>
      t.steps.some((s) => s.action === "insert"),
    )!;
    view.exit_pieces = [
      {
        exit: ending.exit!,
        pieces: {
          text: { along: false, after: "disabled" },
          context: { along: true, after: "kept" },
        },
      },
    ];
    await show(view);
    expect(
      // Two lines where one would make the box wide.
      boxHasLines([
        "post-process",
        "with earlier dictations,",
        "without text pieces",
        "insert",
        "space",
      ]),
    ).toBe(true);
  });

  test("a box names only what happens, as the approved drawing does", async () => {
    await show(viewOf("users-keys"));
    const text = pictureSvg().textContent ?? "";
    expect(
      boxHasLines([
        "finish instruction recording",
        "post-process",
        "with the instruction",
        "insert",
        "press a key: ↩",
      ]),
    ).toBe(true);
    expect(
      boxHasLines(["finish text recording", "start instruction recording"]),
    ).toBe(true);
    expect(text).toContain("start text recording ahead");
    for (const step of ["recognize", "history", "stop"])
      expect(text).not.toContain(step);
  });

  test("a box says where a step differs from the workflow's defaults", async () => {
    const view = viewOf("users-keys");
    const insert = view.diagram.transitions
      .flatMap((transition) => transition.steps)
      .find((step) => step.action === "insert")!;
    insert.values = [{ name: "paste_method", json: '"none"' }];
    await show(view);
    expect(pictureSvg().textContent ?? "").toContain("Paste Method: None");
  });

  test('a hold time names the keys pressed and "hold", in every language\'s words', async () => {
    await switchTestLanguage("de");
    await show(viewOf("users-keys"));
    const german = events();
    expect(german).toContain("⌃ Leertaste festhalten");
    expect(german).toContain("⇥ festhalten");
    expect(german.join()).not.toContain("abgelaufen");
    await switchTestLanguage("en");
    await show(viewOf("users-keys"));
    expect(events()).toContain("hold ⌃ Space");
  });

  test("a profile that follows the defaults says so and shows theirs", async () => {
    await show(viewOf("following-profile"), {
      kind: "profile",
      id: WORK,
    });
    expect(visibleText(screen.getByTestId("workflow-follows"))).toBe(
      "This profile follows the workflow of the defaults; the diagram shows theirs.",
    );
    await show(viewOf(`${NEWEST_FILE}-profile_1795300000001`), {
      kind: "profile",
      id: WORK,
    });
    expect(visibleText(screen.getByTestId("workflow-follows"))).toBe(
      "This profile has a workflow of its own; the diagram shows it.",
    );
    await show(viewOf(`${NEWEST_FILE}-defaults`));
    expect(screen.queryByTestId("workflow-follows") === null).toBe(true);
  });

  test("a key this computer doesn't register is grey and dashed, and said", async () => {
    const view = viewOf("windows-unregistered-f8");
    expect(view.unregistered.length > 0).toBe(true);
    await show(view);
    expect(pictureSvg().innerHTML).toContain('stroke-dasharray="4 3"');
    expect(await notes()).toContain("Grey and dashed");
    await press(screen.getByText("As a List"));
    const list = screen.getByTestId("workflow-list");
    expect(within(list).getAllByText("(doesn't work here)").length > 0).toBe(
      true,
    );
  });

  test("what no key leads to is grey too, though its own keys are registered", async () => {
    const view = viewOf("factory-macos");
    await show(view);
    expect(await notes()).not.toContain("Grey and dashed");
    const state = view.diagram.states.findIndex((s) => s.held.length > 0);
    view.unreached_states = [state];
    // As the program says it of every way out of such a state.
    const { circle, held: down, phase } = view.diagram.states[state];
    view.not_running = view.diagram.transitions
      .filter(({ from }) => from === state)
      .map(({ exit }) => {
        const lacks = [{ kind: "nobody-comes" as const }];
        return { id: exit!, state: circle, down, phase, lacks };
      });
    expect(view.unregistered).toEqual([]);
    await show(view);
    expect(await notes()).toContain("Grey and dashed: no key leads there");
    expect(pictureSvg().innerHTML).toContain('stroke-dasharray="4 3"');
    await press(screen.getByText("As a List"));
    expect(
      within(screen.getByTestId("workflow-list")).getAllByText(
        "(doesn’t run yet)",
      ).length > 0,
    ).toBe(true);
  });

  test("where no key is heard it says why", async () => {
    const view = viewOf("factory-linux");
    view.keys_unheard = "desktop";
    await show(view);
    expect(await notes()).toContain(
      "On Wayland the desktop hands out the shortcuts",
    );
    expect(await notes()).not.toContain("Grey and dashed");
    view.keys_unheard = "no_library";
    await show(view);
    expect(await notes()).toContain("Keyboard Implementation is set to None");
  });

  test("what the lists leave out and the checks' hints stand above the picture, behind their number", async () => {
    const view = viewOf("factory-macos");
    view.left_out = [
      { kind: "twice", list: "end", keys: "shift+return" },
      { kind: "unreadable", list: "hold", keys: "ctrl+nonsense" },
      { kind: "overlap", first: "ctrl+space", keys: "ctrl_left+space" },
    ];
    view.hints = [
      {
        code: "unknown-prompt",
        error: false,
        exit: "x3",
        keys: "ctrl+return",
        command: null,
      },
    ];
    await show(view);
    const shut = screen.getByTestId("workflow-messages").textContent;
    expect(shut).toContain("4 notices");
    expect(shut).not.toContain("End shortcut");
    expect(await notes()).toContain(
      "End shortcut ⇧↩ is there twice; only the first counts.",
    );
    expect(await notes()).toContain(
      "Hold shortcut “ctrl+nonsense” can't be read and is left out.",
    );
    expect(await notes()).toContain(
      "Left ⌃ Space is pressed together with ⌃ Space, which came first",
    );
    expect(await notes()).toContain(
      "⌃↩ names a prompt that's no longer there; the dictation post-processes without it.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("an instruction without post-processing: the defaults' page names the defaults, a profile's the profile", async () => {
    const view = viewOf("factory-macos");
    view.hints = [
      {
        code: "instruction-as-dictation",
        error: false,
        exit: "x3",
        keys: "ctrl+return",
        command: null,
      },
    ];
    await show(view);
    expect(screen.getByTestId("workflow-notes").textContent).toBe(
      "⌃↩ starts a spoken instruction, but post-processing is off in the defaults: it records an ordinary dictation.",
    );
    await show(view, { kind: "profile", id: WORK });
    expect(screen.getByTestId("workflow-notes").textContent).toContain(
      "but this profile never post-processes",
    );
  });

  test("one hint alone stands there itself", async () => {
    const view = viewOf("factory-macos");
    view.left_out = [{ kind: "twice", list: "end", keys: "shift+return" }];
    await show(view);
    expect(screen.getByTestId("workflow-notes").textContent).toBe(
      "End shortcut ⇧↩ is there twice; only the first counts.",
    );
    expect(
      within(screen.getByTestId("workflow-notes")).queryAllByRole("button")
        .length,
    ).toBe(0);
  });

  test("a command's hint names the command as typed, never its id", async () => {
    const view = viewOf("factory-macos");
    view.hints = [
      {
        code: "unknown-prompt",
        error: false,
        exit: "x5",
        keys: null,
        command: "toggle_post_process",
      },
      {
        code: "unknown-prompt",
        error: false,
        exit: "x6",
        keys: null,
        command: "toggle",
      },
    ];
    await show(view);
    expect(await notes()).toContain(
      "--toggle-post-process names a prompt that's no longer there",
    );
    expect(await notes()).toContain(
      "--toggle-transcription names a prompt that's no longer there",
    );
    expect((await notes()).toLowerCase().includes("toggle_post_process")).toBe(
      false,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("the same content as a list: circle, key, what happens, where it leads", async () => {
    await show(viewOf("factory-macos"));
    await press(screen.getByText("As a List"));
    const rows = within(screen.getByTestId("workflow-list")).getAllByRole(
      "row",
    );
    expect(rows.length > 2).toBe(true);
    const first = rows[1].textContent ?? "";
    expect(first).toContain("Rest (0)");
    expect(first).toContain("start text recording");
    expect(first).toContain("state 1");
    expect(
      rows.some((row) => (row.textContent ?? "").includes("back to rest")),
    ).toBe(true);
    expect(
      screen.getByTestId("workflow-picture").getAttribute("aria-label"),
    ).toBe("Diagram of the workflow. The same content follows as a list.");
  });

  test("a profile that isn't there any more says so", async () => {
    mockCommand("getWorkflowView", async () => ok(null));
    await renderPage(<WorkflowSettings />, {
      settings,
      scope: { kind: "profile", id: WORK },
    });
    await screen.findByText("This profile isn't there any more.");
  });

  test("a view the program couldn't work out says so, never that the profile is gone", async () => {
    mockCommand("getWorkflowView", async () =>
      err("the task working it out was cancelled"),
    );
    await renderPage(<WorkflowSettings />, {
      settings,
      scope: { kind: "profile", id: WORK },
    });
    await screen.findByText("The workflow couldn't be worked out.");
    expect(visibleText()).not.toContain("isn't there any more");
    expect(visibleText()).not.toContain("cancelled");
  });

  test("draws in the colours workflow-colors.json names, read again for each picture", async () => {
    // Colours the light side never has by itself.
    let background = DARK.background;
    mockIpc("plugin:fs|exists", () => true);
    mockIpc("plugin:fs|read_text_file", () =>
      Array.from(
        new TextEncoder().encode(JSON.stringify({ light: { background } })),
      ),
    );
    await show(viewOf("one-start-key"));
    expect(pictureSvg().outerHTML).toContain(`fill="${background}"`);
    const read = ipcCalls().filter(
      (call) => call.cmd === "plugin:fs|read_text_file",
    );
    expect(JSON.stringify(read[0].args)).toContain("workflow-colors.json");
    background = DARK.circleFill;
    await show(viewOf("one-start-key"));
    expect(pictureSvg().outerHTML).toContain(`fill="${background}"`);
  });

  test("without workflow-colors.json the approved colours stay", async () => {
    await show(viewOf("one-start-key"));
    expect(pictureSvg().outerHTML).toContain(`fill="${LIGHT.background}"`);
  });

  test("dark draws the same picture in the dark colours", async () => {
    document.documentElement.dataset.theme = "dark";
    await show(viewOf("one-start-key"));
    const html = pictureSvg().outerHTML;
    expect(html).toContain(`fill="${DARK.background}"`);
    expect(html).not.toContain(`fill="${LIGHT.circleFill}"`);
  });

  test("German and Hebrew words come from the locale files", async () => {
    await switchTestLanguage("de");
    await show(viewOf("factory-macos"));
    const german = pictureSvg().textContent ?? "";
    expect(events()).toContain("⌃ Leertaste drücken");
    expect(german).toContain("Textaufnahme starten");
    await switchTestLanguage("he");
    await show(viewOf("factory-macos"));
    const hebrew = pictureSvg().textContent ?? "";
    expect(hebrew).toContain(i18n.t("settings.workflow.steps.startText"));
    // The drawing reads from left to right in every language: from right to
    // left its words would start at the wrong end and leave their boxes.
    expect(screen.getByTestId("workflow-picture").dir).toBe("ltr");
    expect(i18n.t("settings.workflow.steps.startText")).not.toBe(
      "start text recording",
    );
  });
});

/** The boxes of `name`'s picture with their lines, in `lang`'s words. */
const linedBoxes = (name: string, lang = "en", os: "macos" = "macos") => {
  const t = i18n.getFixedT(lang);
  const view = viewOf(name);
  const merged = mergedGraph(
    graphOf(view, os, t),
    keyNames(os, t),
    drawWords(view, os, t),
  );
  return merged.boxes.map((box) => {
    const lines = (box as { steps?: string[] }).steps;
    return {
      on: box.on,
      to: box.to,
      actions: (JSON.parse(box.sig) as { action: string }[][])[0].map(
        (step) => step.action,
      ),
      lines: lines ?? [],
      text: box.text,
    };
  });
};

describe("the words of a box: text recording and instruction recording", () => {
  test("a box gives every step a line of its own and swallows none", () => {
    // The circles where a tap-through hold key is down and the recording
    // runs ahead: another of rest's keys discards it, lets the held key
    // through and does what it does at rest: three for each of the five
    // circles in the user's keys.
    const boxes = linedBoxes("users-keys").filter(
      (box) =>
        box.actions.includes("discard_recording") &&
        (box.actions.includes("start_recording") ||
          box.actions.includes("start_secret")),
    );
    expect(boxes.length).toBe(15);
    for (const box of boxes) {
      const start = box.actions.includes("start_secret")
        ? "start text recording ahead"
        : "start text recording";
      expect(box.lines).toEqual([
        "discard text recording",
        "let the key through",
        start,
      ]);
      expect(box.text).toBe(
        `discard text recording, let the key through, ${start}`,
      );
    }
  });

  test("the way to the instruction finishes the text recording and starts the instruction recording", () => {
    const boxes = linedBoxes("users-keys").filter((box) =>
      box.actions.includes("start_instruction"),
    );
    expect(boxes.length > 0).toBe(true);
    for (const box of boxes)
      expect(box.lines).toEqual([
        "finish text recording",
        "start instruction recording",
      ]);
  });

  test("every end finishes its recording first, the text's or the instruction's", () => {
    for (const name of ["users-keys", "factory-macos", "factory-linux"]) {
      const ends = linedBoxes(name).filter(
        (box) => box.to === null && box.actions.includes("stop_recording"),
      );
      expect([name, ends.length > 0]).toEqual([name, true]);
      for (const box of ends) {
        const instruction = box.actions.includes(
          "post_process_with_instruction",
        );
        expect([
          name,
          ["finish text recording", "finish instruction recording"].includes(
            box.lines[0],
          ),
        ]).toEqual([name, true]);
        if (instruction) {
          const [first, second] = box.lines;
          expect(first).toBe("finish instruction recording");
          expect(second).toStartWith("post-process (with the instruction");
        }
      }
    }
    const users = linedBoxes("users-keys").filter((box) => box.to === null);
    expect(
      users.some((box) => box.lines[0] === "finish instruction recording"),
    ).toBe(true);
    expect(users.some((box) => box.lines[0] === "finish text recording")).toBe(
      true,
    );
    // Recognizing and History happen at every end and stand in no box.
    for (const box of users)
      expect(box.lines.join(" ")).not.toMatch(/recogni|history/i);
  });

  test("a key that ends nothing has its title alone: a recording that runs on is nothing done", () => {
    for (const name of ["users-keys", "factory-macos"]) {
      const idle = linedBoxes(name).filter((box) => !box.actions.length);
      expect(idle.some((box) => box.on === "release")).toBe(true);
      expect(idle.some((box) => box.on === "time")).toBe(true);
      for (const box of idle)
        expect([box.lines, box.text]).toEqual([
          [],
          // A press that stays says what becomes of its key.
          box.on === "press" ? "no action, key is caught" : "",
        ]);
    }
  });

  test("one action per bullet: what it is done with stands below it, set in", () => {
    const t = i18n.getFixedT("de");
    const steps = [
      "stop_recording",
      "recognize",
      "post_process_with_instruction",
      "history",
      "insert",
    ].map((action) => ({
      action,
      prompt_id: action.startsWith("post") ? "gone" : null,
      earlier_dictations: action.startsWith("post") ? true : null,
      text: null,
      key: null,
      values:
        action === "recognize" ? [{ name: "selected_model", json: '"x"' }] : [],
    }));
    expect(
      stepActions(
        steps as never,
        "instruction",
        { prompts: [] },
        "macos",
        t as never,
      ),
    ).toEqual([
      { does: "Anweisungsaufnahme abschließen", with: [] },
      // It stands in the box for what it is done with.
      { does: "Sprache erkennen", with: ['selected_model: "x"'] },
      {
        does: "nachbearbeiten",
        with: ["mit Anweisung", "mit „gone“", "mit früheren Diktaten"],
      },
      { does: "einfügen", with: [] },
    ]);
  });

  test("the start ahead and its showing, a discard alone", () => {
    const users = linedBoxes("users-keys");
    const ahead = users.filter((box) => box.actions.join() === "start_secret");
    expect(ahead.length > 0).toBe(true);
    for (const box of ahead)
      expect(box.lines).toEqual(["start text recording ahead"]);
    const shown = users.filter(
      (box) => box.actions.join() === "reveal_recording",
    );
    expect(shown.length > 0).toBe(true);
    for (const box of shown) expect(box.lines).toEqual(["show text recording"]);
    const both = users.filter(
      (box) => box.actions.join() === "discard_recording,pass_key,pass_key",
    );
    expect(both.length > 0).toBe(true);
    for (const box of both)
      expect(box.lines).toEqual([
        "discard text recording",
        "let both keys through",
      ]);
  });

  test("German says Textaufnahme and Anweisungsaufnahme, never Mikrofon", () => {
    const lines = linedBoxes("users-keys", "de").flatMap((box) => box.lines);
    for (const word of [
      "Textaufnahme starten",
      "Textaufnahme vorab starten",
      "Textaufnahme zeigen",
      "Textaufnahme verwerfen",
      "Textaufnahme abschließen",
      "Anweisungsaufnahme starten",
      "Anweisungsaufnahme abschließen",
      "nachbearbeiten (mit Anweisung)",
    ])
      expect([word, lines.includes(word)]).toEqual([word, true]);
    expect(lines.some((line) => line.includes("Mikrofon"))).toBe(false);
  });
});

describe("the picture in a small window", () => {
  test("fits the width at first, grows and shrinks with its buttons and keys", async () => {
    withSizes({
      '[data-testid="workflow-picture"]': { clientWidth: 700, width: 700 },
    });
    await show(viewOf("users-keys"));
    const frame = screen.getByTestId("workflow-picture");
    const inner = frame.firstElementChild as HTMLElement;
    const width = () => parseFloat(inner.style.width);
    const first = width();
    await press(screen.getByRole("button", { name: "Larger" }));
    expect(width() > first).toBe(true);
    await press(screen.getByRole("button", { name: "Smaller" }));
    await press(screen.getByRole("button", { name: "Smaller" }));
    expect(width() < first).toBe(true);
    await act(async () => {
      frame.focus();
      frame.dispatchEvent(
        new KeyboardEvent("keydown", { key: "0", bubbles: true }),
      );
    });
    expect(width()).toBe(first);
    await act(async () => {
      frame.dispatchEvent(
        new KeyboardEvent("keydown", { key: "+", bubbles: true }),
      );
    });
    expect(width() > first).toBe(true);
    // It stays a picture of lines and letters, sharp at every size.
    expect(inner.querySelector("svg")?.getAttribute("viewBox")).toBeTruthy();
  });
});

// The page in a wide window: the diagram takes the width beside the
// sidebar and the height down to the window's bottom (no column of a fixed
// width, no share of the window's height).
describe("the page in a wide window", () => {
  /** Lays the page out as a window of `width` × `height` would: the area
   * that scrolls the page is `height` high, the frame `width` wide and its
   * top `top` below that area's top. happy-dom lays nothing out itself. */
  const layOut = (width: number, height: number, top: number) => {
    const frame = screen.getByTestId("workflow-picture");
    let area: HTMLElement | null = frame.parentElement;
    while (area && area.dataset.scrollsPage === undefined)
      area = area.parentElement;
    if (!area) throw new Error("no area that scrolls the page");
    Object.defineProperty(area, "clientHeight", {
      configurable: true,
      value: height,
    });
    area.getBoundingClientRect = () => new DOMRect(0, 0, width, height);
    frame.getBoundingClientRect = () => new DOMRect(200, top, width, 0);
    Object.defineProperty(frame, "clientWidth", {
      configurable: true,
      value: width,
    });
    return { frame, area };
  };

  const showScrolling = async () => {
    cleanup();
    mockCommand("getWorkflowView", async () => ok(viewOf("users-keys")));
    await renderPage(
      <div data-scrolls-page="" style={{ overflowY: "auto" }}>
        <WorkflowSettings />
      </div>,
      { settings },
    );
    await screen.findByTestId("workflow-picture", {}, { timeout: 10_000 });
  };

  test("the page sets itself no column narrower than the window", async () => {
    await show(viewOf("users-keys"));
    const narrowing: string[] = [];
    for (
      let element: HTMLElement | null = screen.getByTestId("workflow-picture");
      element && element !== document.body;
      element = element.parentElement
    )
      for (const name of element.classList)
        if (/^max-w-/.test(name) || /^max-h-/.test(name)) narrowing.push(name);
    expect(narrowing).toEqual([]);
  });

  test("the diagram reaches down to the window's bottom and grows with it", async () => {
    await showScrolling();
    const { frame } = layOut(2200, 1200, 300);
    await act(async () => {
      window.dispatchEvent(new Event("resize"));
    });
    const tall = parseFloat(frame.style.maxHeight);
    expect(tall > 1200 * 0.7).toBe(true);
    expect(tall <= 1200 - 300).toBe(true);
    layOut(2200, 1600, 300);
    await act(async () => {
      window.dispatchEvent(new Event("resize"));
    });
    expect(parseFloat(frame.style.maxHeight) > tall).toBe(true);
  });

  test("a short window still shows the diagram, never cut to nothing", async () => {
    await showScrolling();
    const { frame } = layOut(700, 500, 450);
    await act(async () => {
      window.dispatchEvent(new Event("resize"));
    });
    const high = parseFloat(frame.style.maxHeight);
    expect(high >= 240).toBe(true);
    expect(high <= 500).toBe(true);
  });

  test("the diagram is 440 pixels high at least, and what opens stands above it over the page, so it has the room", async () => {
    await showScrolling();
    const { frame } = layOut(660, 640, 263);
    await act(async () => {
      window.dispatchEvent(new Event("resize"));
    });
    expect(parseFloat(frame.style.maxHeight)).toBe(440);
    await openPanel("postProcess");
    await act(async () => {
      window.dispatchEvent(new Event("resize"));
    });
    expect(parseFloat(frame.style.maxHeight)).toBe(440);
  });

  test("fits the full width at first, and again as the window widens", async () => {
    await showScrolling();
    const frame = screen.getByTestId("workflow-picture");
    const inner = frame.firstElementChild as HTMLElement;
    layOut(900, 1000, 200);
    await press(screen.getByRole("button", { name: "Fit Width" }));
    const narrow = parseFloat(inner.style.width);
    expect(Math.round(narrow)).toBe(900);
    layOut(2200, 1000, 200);
    await act(async () => {
      window.dispatchEvent(new Event("resize"));
    });
    expect(Math.round(parseFloat(inner.style.width))).toBe(2200);
  });
});

describe("every layer of every kept settings file", () => {
  test("draws without a problem", async () => {
    const t = i18n.getFixedT("en");
    const names = Object.keys(VIEWS).filter((name) => name.startsWith("file-"));
    expect(names.length >= 27).toBe(true);
    for (const name of names) {
      const view = viewOf(name);
      const drawn = await drawView(view, "macos", t);
      expect([name, drawn.problems]).toEqual([name, []]);
      expect([name, drawn.boxes.length > 0]).toEqual([name, true]);
      expect([name, view.hints.filter((h) => h.error)]).toEqual([name, []]);
    }
  }, 120_000);

  test("no two boxes of one circle look the same: their caps and the word beside them", async () => {
    const t = i18n.getFixedT("en");
    for (const name of Object.keys(VIEWS))
      for (const os of ["macos", "windows"] as const) {
        const { boxes } = await drawView(viewOf(name), os, t);
        const alike: string[] = [];
        const seen = new Map<string, string>();
        for (const box of boxes) {
          const caps = box.caps.map(({ label }) => label).join(" ");
          const looks = `${box.from}: ${box.on} ${caps}`;
          if (seen.has(looks) && seen.get(looks) !== box.key)
            alike.push(`${looks} (${seen.get(looks)} / ${box.key})`);
          seen.set(looks, box.key);
          // The words of the title, the list and "Find" are the same keys.
          expect(box.event).toContain(formatKeyCombination(box.key, os, t));
        }
        expect([name, os, alike]).toEqual([name, os, []]);
      }
  }, 240_000);

  test("waits for the drawing", async () => {
    await show(viewOf("factory-windows"));
    await waitFor(() => expect(pictureSvg()).toBeTruthy());
  });
});

// DanyWhere: the "?" next to the title Workflow opens the manual's chapter
// on the page, in the manual's window
// (`OpenManualProvider`), as the "?" of the page History does.
describe("the manual's chapter from Workflow", () => {
  const NAME = "Open the manual: Workflow";
  const opened: (string | undefined)[] = [];

  const showInSettingsWindow = async () => {
    opened.length = 0;
    cleanup();
    mockCommand("getWorkflowView", async () => ok(viewOf("factory-macos")));
    await renderPage(
      <OpenManualProvider value={(page) => opened.push(page)}>
        <WorkflowSettings />
      </OpenManualProvider>,
      { settings },
    );
  };

  test("a button next to the title opens the chapter", async () => {
    await showInSettingsWindow();

    const title = screen.getByRole("heading", { name: "Workflow" });
    const help = screen.getByRole("button", { name: NAME });
    expect(title.parentElement?.contains(help)).toBe(true);
    expect(help.getAttribute("title")).toBe(NAME);

    await press(help);

    expect(opened).toEqual(["how-it-works/workflow/"]);
    expect(rawTextIn()).toEqual([]);
  });

  test("names the chapter in German", async () => {
    await switchTestLanguage("de");
    await showInSettingsWindow();

    await press(
      screen.getByRole("button", { name: "Handbuch öffnen: Workflow" }),
    );

    expect(opened).toEqual(["how-it-works/workflow/"]);
    expect(rawTextIn()).toEqual([]);
  });

  test("outside the settings window there is no button that does nothing", async () => {
    await show(viewOf("factory-macos"));

    expect(screen.getByRole("heading", { name: "Workflow" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: NAME }) === null).toBe(true);
  });
});

test("the picture's help names the key to hold at the wheel as this system does", async () => {
  const help = () =>
    visibleText(document.querySelector<HTMLElement>("[data-help]")!);
  for (const [os, language, says] of [
    ["macos", "en", "; ⌃ and the wheel,"],
    ["windows", "en", "; Ctrl and the wheel,"],
    ["macos", "de", "; ⌃ und Mausrad,"],
    ["windows", "de", "; Strg und Mausrad,"],
    ["linux", "de", "; Strg und Mausrad,"],
  ] as const) {
    setOsType(os);
    await switchTestLanguage(language);
    await show(viewOf(NEWEST_FILE + "-defaults"));
    expect(help()).toContain(says);
  }
  await switchTestLanguage("en");
});
