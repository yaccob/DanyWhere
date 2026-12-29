// DanyWhere: the workflow's defaults beside the factory's values as the
// backend sends them (`get_default_settings`): a new installation differs
// in nothing on every system, "From the Factory" takes every value back, in
// the defaults and in a profile, and a factory value the page doesn't know
// is no difference and is never written. The answer comes from
// `src-tauri/crates/danywhere-core/src/settings/factory_values_cases.json`,
// which the core's test holds against what the command gives
// (`settings::tests::factory_for_window`).
import { describe, expect, setDefaultTimeout, test } from "bun:test";
import { act, cleanup, screen, within } from "@testing-library/react";
import type {
  AppSettings,
  LLMPrompt,
  WorkflowDefaultsView,
  WorkflowEditing,
} from "@/bindings";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { settingsWith } from "@/test/fixtures";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { setLaptop } from "@/test/laptop";
import { setOsType } from "@/test/tauri-mock";
import { press, renderPage } from "@/test/render";
import { expectSame } from "@/test/same";
import { visibleText } from "@/test/visible";
import { useSettingsStore } from "@/stores/settingsStore";
import cases from "../../../../src-tauri/crates/danywhere-core/src/settings/factory_values_cases.json";
import {
  DEFAULTS_ROWS,
  DEFAULTS_TABS,
  rowsOn,
  type DefaultsTab,
} from "./defaultsTable";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowDefaults } from "./WorkflowDefaults";

setDefaultTimeout(60_000);

const WORK = "profile_1795300000001";
const PROFILE_SCOPE: Scope = { kind: "profile", id: WORK };

type Os = keyof typeof cases.factory;
type Values = Record<string, unknown>;

const SYSTEMS = Object.keys(cases.factory) as Os[];

const TAB_NAMES: Record<DefaultsTab, string> = {
  recording: "Recording",
  recognize: "Recognize",
  postProcess: "Post-Process",
  insert: "Insert",
  pieces: "Pieces",
  time: "Time",
};

const WORKFLOW_FACTORY: WorkflowDefaultsView = {
  earlier_dictations: false,
  pieces: {
    text: { along: true, after: "disabled" },
    context: { along: true, after: "kept" },
  },
};

const WORKFLOW_OTHER: WorkflowDefaultsView = {
  earlier_dictations: true,
  pieces: {
    text: { along: false, after: "removed" },
    context: { along: false, after: "disabled" },
  },
};

const factoryValues = (os: Os) => cases.factory[os].default_values;
const holdMs = (os: Os): number => cases.factory[os].hold_threshold_ms;

/** What `get_default_settings` answers on `os`. */
const factoryAnswer = (os: Os): AppSettings =>
  settingsWith({
    defaults: factoryValues(os),
    app: { hold_threshold_ms: holdMs(os) },
  });

/** The library a new installation comes with. */
const FACTORY_LIBRARY: LLMPrompt[] = factoryValues(
  "macos",
).post_process_prompt_order.map(({ id }) => ({ id, name: id, prompt: id }));
const OWN_PROMPT: LLMPrompt = { id: "own", name: "Own", prompt: "Shorten." };

const edits: WorkflowEdit[] = [];

/** The page on `os` as after a first start, with `other` values and
 * another workflow in `scope` where `changed`, or with `own` values there;
 * `library` holds the prompts, `answer` is what the backend says the
 * factory's settings are. */
const show = async (
  os: Os,
  scope: Scope,
  {
    changed = false,
    own = changed ? cases.other : {},
    library = FACTORY_LIBRARY,
    answer = factoryAnswer(os),
    laptop = os === "macos",
  }: {
    changed?: boolean;
    own?: Values;
    library?: LLMPrompt[];
    answer?: AppSettings;
    laptop?: boolean;
  } = {},
) => {
  cleanup();
  edits.length = 0;
  setOsType(os);
  if (os === "macos") setLaptop(laptop);
  const inProfile = scope.kind === "profile";
  const editing: WorkflowEditing = {
    editable: true,
    runs: true,
    changed: false,
    hold_ms: changed ? 700 : holdMs(os),
    own_entries: 0,
    circles: [0],
    circle_names: [],
    keys_at: [],
    others_unheard: null,
    exits: [],
    defaults: changed ? WORKFLOW_OTHER : WORKFLOW_FACTORY,
    factory: WORKFLOW_FACTORY,
    parameters: [],
  };
  await renderPage(
    <WorkflowDefaults
      scope={scope}
      editing={editing}
      os={os}
      onEdit={async (edit) => {
        edits.push(edit);
        return true;
      }}
    />,
    {
      settings: settingsWith({
        defaults: { ...factoryValues(os), ...(inProfile ? {} : own) },
        profiles: [
          {
            id: WORK,
            name: "Work",
            values: inProfile ? own : {},
            own: inProfile ? Object.keys(own) : [],
          },
        ],
        app: {
          hold_threshold_ms: holdMs(os),
          post_process_prompts: library,
        },
      }),
      scope,
      acceptWrites: true,
    },
  );
  mockCommand("getDefaultSettings", () => ok(answer));
  await act(() => useSettingsStore.getState().loadDefaultSettings());
};

const field = () => screen.getByTestId("workflow-defaults");
const panel = () => within(field()).getByRole("tabpanel");
const tabs = () => within(field()).getAllByRole("tab");
const openTab = (tab: DefaultsTab) => press(tabs()[DEFAULTS_TABS.indexOf(tab)]);
const tabTexts = () => tabs().map((tab) => tab.textContent);
const PLAIN_TABS = DEFAULTS_TABS.map((tab) => TAB_NAMES[tab]);

describe("the workflow's defaults beside the backend's factory values", () => {
  test("the page compares exactly the values the core's test checks", () => {
    const compared = DEFAULTS_ROWS.filter((row) => !row.workflow).map(
      (row) => row.field,
    );
    for (const os of SYSTEMS)
      expect(Object.keys(factoryValues(os)).sort()).toEqual(
        [...compared].sort(),
      );
    expect(Object.keys(cases.other).sort()).toEqual([...compared].sort());
  });

  for (const os of SYSTEMS)
    for (const scope of [DEFAULTS_SCOPE, PROFILE_SCOPE])
      test(`a new installation on ${os} differs in nothing (${scope.kind})`, async () => {
        await show(os, scope);
        expect(tabTexts()).toEqual(PLAIN_TABS);
        for (const tab of DEFAULTS_TABS) {
          await openTab(tab);
          const text = visibleText(panel());
          expect(text).toContain(
            "Nothing. Everything is as it comes from the factory.",
          );
          expect(text).toContain(", 0 different from the factory");
          expect(text).not.toContain("from the factory: ");
        }
      });

  for (const [os, scope] of [
    ["macos", DEFAULTS_SCOPE],
    ["windows", PROFILE_SCOPE],
    ["linux", DEFAULTS_SCOPE],
    ["linux", PROFILE_SCOPE],
  ] as const)
    test(`"From the Factory" takes every value back on ${os} (${scope.kind})`, async () => {
      await show(os, scope, { changed: true });
      for (const tab of DEFAULTS_TABS) {
        await openTab(tab);
        for (const row of rowsOn(os, os === "macos").filter(
          (r) => r.tab === tab,
        )) {
          const id = `defaults-row-${row.field}`;
          const writesBefore = callsOf("setProfileValue").length;
          await press(
            within(within(panel()).getByTestId(id)).getByRole("button", {
              name: /: from the factory$/,
            }),
          );
          const writes = callsOf("setProfileValue").slice(writesBefore);
          if (row.workflow) {
            expect(writes).toEqual([]);
            continue;
          }
          expect(writes).toEqual([
            [
              scope,
              row.field,
              (factoryValues(os) as Values)[row.field],
            ] as never,
          ]);
          expectSame(within(panel()).queryByTestId(id), null);
        }
      }
      expect(tabTexts()).toEqual([
        "Recording",
        "Recognize",
        "Post-Process (1)",
        "Insert",
        "Pieces (4)",
        "Time (1)",
      ]);
      const { text, context } = WORKFLOW_FACTORY.pieces;
      const other = WORKFLOW_OTHER.pieces;
      const pieces = (
        one: Partial<WorkflowDefaultsView["pieces"]>,
      ): WorkflowEdit => ({
        op: "set_default_pieces",
        pieces: { ...other, ...one },
      });
      expect(edits).toEqual([
        { op: "set_earlier_dictations", value: false },
        pieces({ text: { ...other.text, along: text.along } }),
        pieces({ text: { ...other.text, after: text.after } }),
        pieces({ context: { ...other.context, along: context.along } }),
        pieces({ context: { ...other.context, after: context.after } }),
        { op: "set_hold_ms", ms: holdMs(os) },
      ]);
    });

  for (const scope of [DEFAULTS_SCOPE, PROFILE_SCOPE])
    test(`the factory's order of the prompts holds the person's own, off (${scope.kind})`, async () => {
      const library = [...FACTORY_LIBRARY, OWN_PROMPT];
      const order = (ownActive: boolean) => [
        ...factoryValues("macos").post_process_prompt_order,
        { id: OWN_PROMPT.id, active: ownActive },
      ];
      await show("macos", scope, {
        library,
        own: { post_process_prompt_order: order(false) },
      });
      expect(tabTexts()).toEqual(PLAIN_TABS);

      await show("macos", scope, {
        library,
        own: { post_process_prompt_order: order(true) },
      });
      await openTab("postProcess");
      expect(tabTexts()[2]).toBe("Post-Process (1)");
      const id = "defaults-row-post_process_prompt_order";
      await press(
        within(within(panel()).getByTestId(id)).getByRole("button", {
          name: /: from the factory$/,
        }),
      );
      expect(callsOf("setProfileValue")).toEqual([
        [scope, "post_process_prompt_order", order(false)] as never,
      ]);
      expect(tabTexts()).toEqual(PLAIN_TABS);
    });

  for (const scope of [DEFAULTS_SCOPE, PROFILE_SCOPE])
    test(`factory values the page doesn't know are no difference and are never written (${scope.kind})`, async () => {
      await show("macos", scope, {
        changed: true,
        answer: { ...factoryAnswer("macos"), default_values: null },
      });
      for (const tab of ["recording", "recognize", "insert"] as const) {
        await openTab(tab);
        const text = visibleText(panel());
        expect(text).not.toContain("different from the factory");
        expect(text).not.toContain("Everything is as it comes");
        expect(
          within(panel()).queryAllByRole("button", {
            name: /: from the factory$/,
          }).length,
        ).toBe(0);
        for (const row of rowsOn("macos", true).filter((r) => r.tab === tab))
          within(panel()).getByTestId(`defaults-row-${row.field}`);
      }
      expect(tabTexts().slice(0, 2)).toEqual(["Recording", "Recognize"]);
      expect(callsOf("setProfileValue").length).toBe(0);
    });
});

describe("additional words belong to a profile", () => {
  const ROW = "defaults-row-profile_words";
  const rows = () => within(panel()).queryAllByTestId(ROW).length;
  /** Every row, also those that are as from the factory. */
  const showAll = () =>
    press(within(field()).getByRole("radio", { name: "everything at once" }));

  test("the defaults offer none and speak of no profile", async () => {
    await show("macos", DEFAULTS_SCOPE);
    await showAll();
    for (const tab of DEFAULTS_TABS) {
      await openTab(tab);
      expect(within(panel()).getAllByRole("listitem").length).toBe(
        rowsOn("macos", true).filter(
          (row) => row.tab === tab && row.field !== "profile_words",
        ).length,
      );
      expect(rows()).toBe(0);
      expect(visibleText(panel())).not.toMatch(/this profile/i);
    }
  });

  test("words the defaults still hold show, to be taken back", async () => {
    await show("macos", DEFAULTS_SCOPE, { changed: true });
    await openTab("recognize");
    expect(rows()).toBe(1);
    expect(visibleText(panel())).not.toMatch(/this profile/i);
    // The page they are changed on has no such list in the defaults.
    expect(
      within(panel())
        .getByRole("button", { name: "Change Additional Words" })
        .hasAttribute("disabled"),
    ).toBe(true);
    await press(
      within(within(panel()).getByTestId(ROW)).getByRole("button", {
        name: /: from the factory$/,
      }),
    );
    await showAll();
    expect(rows()).toBe(0);
  });

  test("a profile's page offers them and says whose they are", async () => {
    await show("macos", PROFILE_SCOPE);
    await showAll();
    await openTab("recognize");
    expect(rows()).toBe(1);
    expect(visibleText(panel())).toContain("Words only this profile adds");
  });
});
