// DanyWhere: the question before a change that replaces a workflow the
// person changed in the diagram: at every way that makes a workflow anew
// (when a dictation is post-processed, a reset in a profile, the default
// changed from a profile, the setup of post-processing, the defaults'
// starting picture and diagram), with the layers named; Cancel leaves
// everything as it was, and without such a workflow nothing is asked.
import { describe, expect, setDefaultTimeout, test } from "bun:test";
import { act, cleanup, screen, within } from "@testing-library/react";
import type { PlannedChange } from "@/bindings";
import { ProfileOverview } from "@/components/settings/profiles/ProfileOverview";
import { ProfileScopedPage } from "@/components/settings/profiles/ProfileScopedPage";
import { PostProcessWhen } from "@/components/settings/PostProcessMode";
import { DecoupleBar } from "@/components/settings/profiles/scope/DecoupleBar";
import { changeEntry } from "@/components/settings/profiles/scope/profileWriter";
import { useDecoupleBar } from "@/components/settings/profiles/scope/decoupleBarStore";
import { fieldSaved } from "@/lib/fieldSaves";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { usePostProcessSetupStore } from "@/stores/postProcessSetupStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith, type ProfileSpec } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { WorkflowGuard } from "./WorkflowGuard";

setDefaultTimeout(30_000);

const WORK = "profile_1795300000001";
const IN_WORK: Scope = { kind: "profile", id: WORK };
const UNDO = [{ layer: "default" }];
const ALWAYS_IN_WORK: ProfileSpec = {
  id: WORK,
  name: "Work",
  own: ["post_process_mode"],
  values: { post_process_mode: "always" },
};

/** The backend's answer: `layers` run a workflow the person changed. */
const changedIn = (...layers: string[]) =>
  mockCommand("getWorkflowsReplacedBy", async () => ({ layers, undo: UNDO }));

const render = (
  ui: React.ReactElement,
  scope: Scope = DEFAULTS_SCOPE,
  profile: ProfileSpec = { id: WORK, name: "Work" },
) =>
  renderPage(
    <>
      {ui}
      <WorkflowGuard />
    </>,
    {
      settings: settingsWith({ profiles: [profile] }),
      scope,
      acceptWrites: true,
    },
  );

const asked = (): PlannedChange[][] =>
  callsOf("getWorkflowsReplacedBy").map(([planned]) => planned);
const click = (name: string) =>
  press(screen.getAllByRole("button", { name })[0]);
const answer = (name: "Cancel" | "Replace") =>
  press(within(screen.getByRole("dialog")).getByRole("button", { name }));
const noQuestion = () => screen.queryByRole("dialog") === null;

describe("when a dictation is post-processed", () => {
  const pressed = (name: string) =>
    screen.getAllByRole("button", { name })[0].getAttribute("aria-pressed");

  test("asks before it replaces the defaults' changed workflow, and Cancel leaves all as it was", async () => {
    await render(<PostProcessWhen />);
    changedIn("default");

    await click("Always");
    expect(asked()).toEqual([
      [
        {
          kind: "set_value",
          scope: DEFAULTS_SCOPE,
          field: "post_process_mode",
          value: "always",
        },
      ],
    ]);
    const text = visibleText(screen.getByRole("dialog"));
    expect(text).toContain("Replace the changed workflow?");
    expect(text).toContain("your changes to it are lost");
    expect(text).toContain("Defaults");
    expect(callsOf("setProfileValue")).toEqual([]);

    await answer("Cancel");
    expect(noQuestion()).toBe(true);
    expect(callsOf("setProfileValue")).toEqual([]);
    expect(pressed("On Request")).toBe("true");

    await click("Always");
    await answer("Replace");
    expect(callsOf("setProfileValue")).toEqual([
      [DEFAULTS_SCOPE, "post_process_mode", "always"],
    ]);
    expect(pressed("Always")).toBe("true");
  });

  test("names the profile whose workflow goes with the defaults' choice", async () => {
    await render(<PostProcessWhen />);
    changedIn(WORK);

    await click("Never");
    const text = visibleText(screen.getByRole("dialog"));
    expect(text).toContain("Work");
    expect(text).not.toContain("Defaults");
  });

  test("asks nothing without a changed workflow", async () => {
    await render(<PostProcessWhen />);

    await click("Always");
    expect(noQuestion()).toBe(true);
    expect(callsOf("setProfileValue")).toEqual([
      [DEFAULTS_SCOPE, "post_process_mode", "always"],
    ]);
  });

  test("changes nothing where the question can't be answered by the backend", async () => {
    await render(<PostProcessWhen />);
    mockCommand("getWorkflowsReplacedBy", async () => {
      throw new Error("gone");
    });

    await click("Always");
    expect(callsOf("setProfileValue")).toEqual([]);
    expect(raisedNotices().length).toBe(1);
  });

  test("in German, with no raw keys", async () => {
    await switchTestLanguage("de");
    await render(<PostProcessWhen />);
    changedIn("default");
    await click("Immer");
    const dialog = screen.getByRole("dialog");
    expect(visibleText(dialog)).toContain("Geänderten Workflow ersetzen?");
    expect(visibleText(dialog)).toContain("Grundeinstellungen");
    expect(rawTextIn(dialog)).toEqual([]);
    await switchTestLanguage("en");
  });
});

test("a name for an end goes without a question where the workflow stays", async () => {
  await render(<></>);
  const [end] = (
    settingsWith().default_values as unknown as {
      end_keys: { id: string }[];
    }
  ).end_keys;
  mockCommand("setProfileEntry", async () => ok(null));
  await changeEntry(DEFAULTS_SCOPE, "end_keys", end.id, (entry) => ({
    ...entry,
    name: "Mail",
  }));
  await settle();
  expect(asked().length).toBe(1);
  expect(noQuestion()).toBe(true);
  expect(callsOf("setProfileEntry").length).toBe(1);
});

test("a Quit doesn't wait for a person to answer the question, and nothing is changed", async () => {
  await render(<PostProcessWhen />);
  changedIn("default");
  await click("Always");
  expect(noQuestion()).toBe(false);
  let saved = false;
  await act(async () => {
    void fieldSaved().then(() => (saved = true));
  });
  await settle();
  expect(saved).toBe(true);
  expect(callsOf("setProfileValue")).toEqual([]);
  await answer("Cancel");
});

describe("back to the defaults in a profile", () => {
  test("the choice's own reset asks", async () => {
    await render(<PostProcessWhen />, IN_WORK, ALWAYS_IN_WORK);
    changedIn(WORK);

    await click("Reset");
    expect(asked()).toEqual([
      [{ kind: "reset_values", id: WORK, fields: ["post_process_mode"] }],
    ]);
    await answer("Cancel");
    expect(callsOf("resetProfileValues")).toEqual([]);

    await click("Reset");
    await answer("Replace");
    expect(callsOf("resetProfileValues")).toEqual([
      [WORK, ["post_process_mode"]],
    ]);
  });

  test("the whole profile's reset asks after its own question", async () => {
    await render(<ProfileOverview profileId={WORK} />, IN_WORK, {
      ...ALWAYS_IN_WORK,
      own: ["post_process_mode", "done_sound"],
    });
    changedIn(WORK);

    await click("Whole Profile to Defaults");
    await press(
      within(screen.getByRole("dialog")).getByRole("button", { name: "Reset" }),
    );
    expect(asked()).toEqual([[{ kind: "reset_profile", id: WORK }]]);
    expect(visibleText(screen.getByRole("dialog"))).toContain(
      "Replace the changed workflow?",
    );
    await answer("Cancel");
    expect(callsOf("resetWholeProfile")).toEqual([]);
  });

  test("a workflow changed in the diagram is named among the own values, also as the only one, and each reset of it asks", async () => {
    const OWN_WORKFLOW: ProfileSpec = {
      id: WORK,
      name: "Work",
      own: ["workflow"],
    };
    const planned = [
      { kind: "reset_values", id: WORK, fields: ["workflow"] },
    ] as PlannedChange[];
    await render(<ProfileOverview profileId={WORK} />, IN_WORK, OWN_WORKFLOW);
    changedIn(WORK);
    expect(visibleText()).toContain("Own Values (1)");
    expect(visibleText()).toContain("Workflow Workflow of Its Own");
    expect(rawTextIn()).toEqual([]);

    // The row's reset.
    await click("Reset Workflow of Its Own");
    expect(asked()).toEqual([planned]);
    await answer("Cancel");
    expect(callsOf("resetProfileValues")).toEqual([]);
    await click("Reset Workflow of Its Own");
    await answer("Replace");
    expect(callsOf("resetProfileValues")).toEqual([[WORK, ["workflow"]]]);

    // The whole profile's names it and asks after that.
    await click("Whole Profile to Defaults");
    expect(visibleText(screen.getByRole("dialog"))).toContain(
      "Workflow of Its Own",
    );
    await press(
      within(screen.getByRole("dialog")).getByRole("button", { name: "Reset" }),
    );
    await answer("Replace");
    expect(callsOf("resetWholeProfile")).toEqual([[WORK]]);

    // And the page's.
    cleanup();
    await render(
      <ProfileScopedPage profileId={WORK} page="workflow">
        <div />
      </ProfileScopedPage>,
      IN_WORK,
      OWN_WORKFLOW,
    );
    const before = callsOf("resetProfileValues").length;
    await click("Page to Defaults");
    expect(noQuestion()).toBe(false);
    await answer("Replace");
    expect(callsOf("resetProfileValues").slice(before)).toEqual([
      [WORK, ["workflow"]],
    ]);
  });

  test("a value no workflow is made from is reset without asking the backend", async () => {
    await render(<ProfileOverview profileId={WORK} />, IN_WORK, {
      id: WORK,
      name: "Work",
      own: ["done_sound"],
      values: { done_sound: false },
    });
    changedIn(WORK);

    await press(screen.getAllByRole("button", { name: /^Reset/ })[0]);
    expect(asked()).toEqual([]);
    expect(noQuestion()).toBe(true);
    expect(callsOf("resetProfileValues")).toEqual([[WORK, ["done_sound"]]]);
  });
});

test("Change the Default Instead asks, naming the defaults", async () => {
  await render(<DecoupleBar profileId={WORK} />, IN_WORK, ALWAYS_IN_WORK);
  changedIn("default");
  useDecoupleBar
    .getState()
    .show({ profileId: WORK, field: "post_process_mode" });
  await settle();

  await click("Change the Default Instead");
  expect(asked()).toEqual([
    [{ kind: "use_as_default", id: WORK, field: "post_process_mode" }],
  ]);
  await answer("Cancel");
  expect(callsOf("useProfileValueAsDefault")).toEqual([]);
});

test("the setup of post-processing asks before a sign-in begins", async () => {
  await render(<></>);
  changedIn("default");

  const begun = usePostProcessSetupStore.getState().startSignIn("openrouter");
  await settle();
  expect(asked()).toEqual([[{ kind: "set_up_post_processing" }]]);
  await answer("Cancel");
  await begun;
  expect(callsOf("startPostProcessSignIn")).toEqual([]);
  expect(usePostProcessSetupStore.getState().signIn).toBe(null);
});
