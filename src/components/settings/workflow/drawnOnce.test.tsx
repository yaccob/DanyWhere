// DanyWhere: the page "Workflow" lays its picture out and draws it once.
// With many start keys that takes long, so nothing is made twice: not as the
// page opens, not as it opens again, not for a setting the picture doesn't
// show. Counted, never timed (`made` in `src/lib/workflowDiagram/drawView.ts`);
// how long each step takes prints `src/lib/workflowDiagram/measure.ts`.
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  setDefaultTimeout,
  test,
} from "bun:test";
import { act, cleanup, screen, waitFor } from "@testing-library/react";
import type { WorkflowView } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { made } from "@/lib/workflowDiagram/drawView";
import { layOutHere, layOutWith } from "@/lib/workflowDiagram/layouter";
import { useSettingsStore } from "@/stores/settingsStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { renderPage } from "@/test/render";
import { openPanel } from "@/test/workflowPanels";
import many from "@/lib/workflowDiagram/testdata/manyKeys.json";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(60_000);

const VIEWS = many as unknown as Record<string, WorkflowView>;

/** The view with three keys more, one of whose boxes says more than any
 * other test's, so that each test begins with a picture nobody drew. */
let fresh = 0;
const freshView = (): WorkflowView => {
  const view = structuredClone(VIEWS["3"]);
  fresh += 1;
  const { steps } = view.diagram.transitions[0];
  steps.push({
    ...steps[0],
    action: "type_text",
    text: "fresh ".repeat(10 + fresh),
  });
  return view;
};

const open = async (view: WorkflowView) => {
  cleanup();
  mockCommand("getWorkflowView", async () => ok(structuredClone(view)));
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await pictured();
};

/** The picture is there, and nothing more is on its way. */
const pictured = async () => {
  await screen.findByTestId("workflow-picture", {}, { timeout: 30_000 });
  await act(() => new Promise((done) => setTimeout(done, 100)));
};

/** Another setting is stored: the page asks for its workflow again. */
const storeSetting = async (pasteDelay: number) => {
  const asked = callsOf("getWorkflowView").length;
  act(() =>
    useSettingsStore.setState((state) => ({
      settings: { ...state.settings!, paste_delay_ms: pasteDelay },
    })),
  );
  await waitFor(() =>
    expect(callsOf("getWorkflowView").length > asked).toBe(true),
  );
  await pictured();
};

let before = { ...made };
beforeEach(() => {
  before = { ...made };
});
const sinceThen = () => ({
  layouts: made.layouts - before.layouts,
  pictures: made.pictures - before.pictures,
});

describe("while the picture is laid out", () => {
  afterEach(() => layOutWith());

  test("the page says so, and what stands above it opens", async () => {
    let go = () => {};
    const held = new Promise<void>((done) => (go = done));
    layOutWith(async (work) => {
      await held;
      return layOutHere(work);
    });
    mockCommand("getWorkflowView", async () => ok(freshView()));
    await renderPage(<WorkflowSettings />, {
      settings: settingsWith({}),
      scope: DEFAULTS_SCOPE,
    });
    await screen.findByText("Drawing the diagram …");
    expect(screen.queryByTestId("workflow-picture") === null).toBe(true);
    await openPanel("defaults");
    expect(screen.queryByRole("dialog") !== null).toBe(true);
    expect(screen.queryByTestId("workflow-picture") === null).toBe(true);
    go();
    await pictured();
    expect(screen.queryByText("Drawing the diagram …") === null).toBe(true);
  });
});

describe("the picture is made once", () => {
  test("as the page opens and as it opens again", async () => {
    const view = freshView();
    await open(view);
    expect(sinceThen()).toEqual({ layouts: 1, pictures: 1 });
    const shown = screen.getByTestId("workflow-picture").innerHTML;
    await open(view);
    await open(view);
    expect(sinceThen()).toEqual({ layouts: 1, pictures: 1 });
    expect(
      screen.getByTestId("workflow-picture").innerHTML.length === shown.length,
    ).toBe(true);
  });

  test("and stays for a setting it doesn't show", async () => {
    await open(freshView());
    await storeSetting(70);
    await storeSetting(80);
    expect(sinceThen()).toEqual({ layouts: 1, pictures: 1 });
  });

  test("dark and light share the layout, and light comes back as it was", async () => {
    await open(freshView());
    for (const theme of ["dark", "light"]) {
      document.documentElement.dataset.theme = theme;
      await pictured();
    }
    expect(sinceThen()).toEqual({ layouts: 1, pictures: 2 });
    delete document.documentElement.dataset.theme;
  });

  test("another workflow is laid out and drawn, the one before comes back at once", async () => {
    const [first, second] = [freshView(), freshView()];
    await open(first);
    await open(second);
    expect(sinceThen()).toEqual({ layouts: 2, pictures: 2 });
    await open(first);
    expect(sinceThen()).toEqual({ layouts: 2, pictures: 2 });
  });
});
