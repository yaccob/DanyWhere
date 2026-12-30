// DanyWhere: the question before a change that replaces a workflow the
// person changed in the diagram: at every way that makes a workflow anew
// (when a dictation is post-processed, a reset in a profile, the default
// changed from a profile, the setup of post-processing, the defaults'
// starting picture and diagram), with the layers named; Cancel leaves
// everything as it was, and without such a workflow nothing is asked. And
// before one that leaves a profile without a workflow of its own, with what
// comes from the defaults' then.
import { describe, expect, setDefaultTimeout, test } from "bun:test";
import { act, cleanup, screen, within } from "@testing-library/react";
import type {
  FollowsNow,
  PlannedChange,
  PostProcessMode,
  ReplacedWorkflows,
} from "@/bindings";
import { commands } from "@/bindings";
import { ProfileOverview } from "@/components/settings/profiles/ProfileOverview";
import { ProfileScopedPage } from "@/components/settings/profiles/ProfileScopedPage";
import { PostProcessWhen } from "@/components/settings/PostProcessMode";
import { DecoupleBar } from "@/components/settings/profiles/scope/DecoupleBar";
import {
  changeEntry,
  plannedReset,
  runCoupling,
  writeValue,
} from "@/components/settings/profiles/scope/profileWriter";
import { useDecoupleBar } from "@/components/settings/profiles/scope/decoupleBarStore";
import { fieldSaved } from "@/lib/fieldSaves";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { usePostProcessSetupStore } from "@/stores/postProcessSetupStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith, type ProfileSpec } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";
import { useWorkflowGuard } from "@/stores/workflowGuardStore";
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
  mockCommand("getWorkflowsReplacedBy", async () => ({
    layers,
    follows: [],
    undo: UNDO,
  }));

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
const answer = (
  name: "Cancel" | "Replace" | "Follow the Defaults" | "Change There Too",
) => press(within(screen.getByRole("dialog")).getByRole("button", { name }));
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

describe("a change of a workflow the person changed themselves", () => {
  const answers = (more: Partial<ReplacedWorkflows>) =>
    mockCommand("getWorkflowsReplacedBy", async () => ({
      layers: [],
      follows: [],
      undo: UNDO,
      ...more,
    }));

  test("that goes into it and changes no box isn't asked about, and leaves what takes it back", async () => {
    await render(<PostProcessWhen />);
    answers({ carried: ["default"] });
    await click("Always");
    expect(noQuestion()).toBe(true);
    expect(callsOf("setProfileValue").length).toBe(1);
    expect(raisedNotices()).toEqual([]);
    expect(useWorkflowGuard.getState().replaced?.undo).toEqual(UNDO);
  });

  test("that changes boxes of it is asked about first, with how many", async () => {
    await render(<PostProcessWhen />);
    answers({
      carried: ["default"],
      boxes: [{ layer: "default", changed: 8, added: 0, gone: 1 }],
    });
    await click("Always");
    expect(noQuestion()).toBe(false);
    expect(callsOf("setProfileValue")).toEqual([]);
    const dialog = screen.getByRole("dialog");
    const button = (name: string) =>
      within(dialog).getByRole("button", { name });
    expect(visibleText(dialog)).toContain(
      "Change transitions in your workflow too?",
    );
    expect(visibleText(dialog)).toMatch(
      /Defaults\s+changed: 8 transitions, removed: 1 transition(?!s)/,
    );
    expect(visibleText(dialog)).not.toContain("new:");
    expect(rawTextIn(dialog)).toEqual([]);
    await press(button("Cancel"));
    expect(noQuestion()).toBe(true);
    expect(callsOf("setProfileValue")).toEqual([]);
    await click("Always");
    await press(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Change",
      }),
    );
    expect(noQuestion()).toBe(true);
    expect(callsOf("setProfileValue").length).toBe(1);
    expect(useWorkflowGuard.getState().replaced?.undo).toEqual(UNDO);
  });

  test("that doesn't fit isn't made, and the notice says where it is made", async () => {
    await render(<PostProcessWhen />);
    answers({ blocked: ["default"] });
    await click("Never");
    expect(noQuestion()).toBe(true);
    expect(callsOf("setProfileValue")).toEqual([]);
    expect(raisedNotices()).toEqual([
      "Change This in the Workflow | This change doesn't fit into a workflow you changed yourself, so nothing was changed. Change it there, at the transition it is about. Affected: Defaults.",
    ]);
  });

  test("turned down by the program itself says the same", async () => {
    await render(<PostProcessWhen />);
    mockCommand("setProfileValue", async () => ({
      status: "error",
      error: `workflow-stays:default:${WORK}`,
    }));
    await click("Always");
    expect(raisedNotices()).toEqual([
      "Change This in the Workflow | This change doesn't fit into a workflow you changed yourself, so nothing was changed. Change it there, at the transition it is about. Affected: Defaults and Work.",
    ]);
  });

  test("of the defaults that a profile's own doesn't take says so in one sentence", async () => {
    await render(<PostProcessWhen />);
    answers({ holds: [WORK] });
    await click("Never");
    expect(noQuestion()).toBe(true);
    expect(callsOf("setProfileValue").length).toBe(1);
    const [told, ...others] = raisedNotices();
    expect(others).toEqual([]);
    expect(told).toContain("Unchanged");
    expect(told).toContain("Work");
    expect(useWorkflowGuard.getState().replaced?.undo).toEqual(UNDO);
  });

  test("isn't offered where it doesn't fit, with a sentence where it is made", async () => {
    mockCommand("getPostProcessModesNotFitting", async () =>
      ok<PostProcessMode[]>(["never"]),
    );
    await render(<PostProcessWhen />);
    const button = (name: string) =>
      screen.getAllByRole("button", { name })[0] as HTMLButtonElement;
    expect(button("Never").disabled).toBe(true);
    expect(button("Always").disabled).toBe(false);
    expect(visibleText(document.body)).toContain(
      "Never isn't available: the workflow you changed goes on to a spoken instruction",
    );
    await click("Never");
    expect(callsOf("setProfileValue")).toEqual([]);
    expect(callsOf("getPostProcessModesNotFitting")[0]).toEqual([
      DEFAULTS_SCOPE,
    ]);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("offers every choice where all fit", async () => {
    await render(<PostProcessWhen />);
    expect(visibleText(document.body)).not.toContain("available");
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
      [WORK, ["post_process_mode"], []],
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
    expect(callsOf("resetProfileValues")).toEqual([[WORK, ["workflow"], []]]);

    // The whole profile's names it and asks after that.
    await click("Whole Profile to Defaults");
    expect(visibleText(screen.getByRole("dialog"))).toContain(
      "Workflow of Its Own",
    );
    await press(
      within(screen.getByRole("dialog")).getByRole("button", { name: "Reset" }),
    );
    await answer("Replace");
    expect(callsOf("resetWholeProfile")).toEqual([[WORK, []]]);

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
      [WORK, ["workflow"], []],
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
    expect(callsOf("resetProfileValues")).toEqual([[WORK, ["done_sound"], []]]);
  });
});

test("a box's new key that a profile's own workflow gets too: the question names that profile", async () => {
  await render(<PostProcessWhen />);
  mockCommand("getWorkflowsReplacedBy", async () => ({
    layers: [],
    follows: [],
    keys: [WORK],
    undo: UNDO,
  }));
  await click("Always");
  const dialog = screen.getByRole("dialog");
  expect(visibleText(dialog)).toContain("Change it in these profiles too?");
  expect(
    within(dialog)
      .getAllByRole("listitem")
      .map((one) => one.textContent),
  ).toEqual(["Work"]);
  // Nothing of theirs is lost, and none follows the defaults.
  expect(visibleText(dialog)).not.toMatch(/lost|follow/);
  expect(rawTextIn(dialog)).toEqual([]);
  await answer("Change There Too");
  expect(noQuestion()).toBe(true);
});

describe("the last thing of its own given back in a profile", () => {
  const FOLLOWS: FollowsNow = {
    profile: WORK,
    hold_ms: 300,
    changes: {
      keys: [],
      commands: false,
      hold_ms: 600,
      defaults: false,
      mode: null,
      follows_again: false,
      names: [],
      otherwise: false,
    },
  };
  const followsWith = (
    changes: Partial<FollowsNow["changes"]> = {},
    layers: string[] = [],
  ) =>
    mockCommand("getWorkflowsReplacedBy", async () => ({
      layers,
      follows: [{ ...FOLLOWS, changes: { ...FOLLOWS.changes, ...changes } }],
      undo: UNDO,
    }));
  const dialogText = () => visibleText(screen.getByRole("dialog"));

  test("asks with the hold time that comes from the defaults, and Cancel leaves all as it was", async () => {
    await render(<PostProcessWhen />, IN_WORK, ALWAYS_IN_WORK);
    followsWith();

    await click("Reset");
    expect(dialogText()).toContain("Follow the workflow of the defaults?");
    expect(dialogText()).toContain("the profile “Work”");
    expect(dialogText()).toContain("The hold time: 600 ms instead of 300 ms.");
    // No workflow changed by hand goes.
    expect(dialogText()).not.toContain("Replace");
    expect(rawTextIn(screen.getByRole("dialog"))).toEqual([]);
    await answer("Cancel");
    expect(noQuestion()).toBe(true);
    expect(callsOf("resetProfileValues")).toEqual([]);

    await click("Reset");
    await answer("Follow the Defaults");
    expect(callsOf("resetProfileValues")).toEqual([
      [WORK, ["post_process_mode"], []],
    ]);
  });

  test("names everything else that comes from there", async () => {
    await render(<PostProcessWhen />, IN_WORK, ALWAYS_IN_WORK);
    followsWith({
      hold_ms: null,
      keys: ["f6", "f7"],
      commands: true,
      defaults: true,
      otherwise: true,
    });

    await click("Reset");
    expect(dialogText()).not.toContain("hold time");
    expect(dialogText()).toContain("What these keys do: F6 and F7.");
    expect(dialogText()).toContain("What the commands from outside do.");
    expect(dialogText()).toContain("The rules for pieces");
    expect(dialogText()).toContain("Something else in the workflow");
    await answer("Cancel");
  });

  test("a workflow changed by hand is named as replaced, with what comes instead", async () => {
    await render(<PostProcessWhen />, IN_WORK, ALWAYS_IN_WORK);
    followsWith({}, [WORK]);

    await click("Reset");
    expect(dialogText()).toContain("Replace the changed workflow?");
    expect(dialogText()).toContain("your changes to it are lost");
    expect(dialogText()).toContain("600 ms instead of 300 ms");
    await answer("Replace");
    expect(callsOf("resetProfileValues").length).toBe(1);
  });

  test("the switch of the names' check is asked about too, set or given back", async () => {
    await render(<></>, IN_WORK);
    followsWith();
    let made: Promise<boolean> = writeValue(
      IN_WORK,
      "word_list_llm_check",
      false,
    );
    await settle();
    expect(asked()).toEqual([
      [
        {
          kind: "set_value",
          scope: IN_WORK,
          field: "word_list_llm_check",
          value: false,
        },
      ],
    ]);
    await answer("Cancel");
    expect(await made).toBe(false);
    expect(callsOf("setProfileValue")).toEqual([]);

    const planned = plannedReset(WORK, ["word_list_llm_check"], undefined);
    made = runCoupling(
      () => commands.resetProfileValues(WORK, ["word_list_llm_check"], []),
      [planned],
    );
    await settle();
    expect(asked().slice(1)).toEqual([[planned]]);
    await answer("Cancel");
    expect(await made).toBe(false);
    expect(callsOf("resetProfileValues")).toEqual([]);
  });

  test("the button that led to the question has the keyboard again after a no", async () => {
    await render(
      <ProfileScopedPage profileId={WORK} page="workflow">
        <div />
      </ProfileScopedPage>,
      IN_WORK,
      ALWAYS_IN_WORK,
    );
    followsWith();
    const button = screen.getByRole("button", { name: "Page to Defaults" });
    for (const no of ["Cancel", "Escape"]) {
      button.focus();
      await press(button);
      // One switched off would lose the keyboard to the page.
      expect(button.hasAttribute("disabled")).toBe(false);
      if (no === "Escape")
        await act(async () => {
          document.dispatchEvent(
            new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
          );
        });
      else await answer("Cancel");
      await settle();
      expect(noQuestion()).toBe(true);
      expectSame(document.activeElement, button);
    }
    expect(callsOf("resetProfileValues")).toEqual([]);
  });

  test("a second press while the backend is still asked begins nothing more", async () => {
    await render(
      <ProfileScopedPage profileId={WORK} page="workflow">
        <div />
      </ProfileScopedPage>,
      IN_WORK,
      ALWAYS_IN_WORK,
    );
    let answered = () => {};
    mockCommand("getWorkflowsReplacedBy", async () => {
      await new Promise<void>((resolve) => (answered = resolve));
      return { layers: [], follows: [], undo: [] };
    });
    await click("Page to Defaults");
    await click("Page to Defaults");
    expect(asked().length).toBe(1);
    answered();
    await settle();
    expect(callsOf("resetProfileValues").length).toBe(1);
  });

  test("what another window changed while the question stood is asked about anew", async () => {
    await render(<PostProcessWhen />, IN_WORK, ALWAYS_IN_WORK);
    followsWith();
    await click("Reset");
    expect(dialogText()).toContain("600 ms instead of 300 ms");
    followsWith({ hold_ms: 900 });
    await answer("Follow the Defaults");
    expect(callsOf("resetProfileValues")).toEqual([]);
    expect(dialogText()).toContain("900 ms instead of 300 ms");
    await answer("Cancel");
    expect(callsOf("resetProfileValues")).toEqual([]);

    await click("Reset");
    await answer("Follow the Defaults");
    expect(noQuestion()).toBe(true);
    expect(callsOf("resetProfileValues").length).toBe(1);
  });

  test("a change that couldn't be stored leaves nothing to undo", async () => {
    await render(<PostProcessWhen />, IN_WORK, ALWAYS_IN_WORK);
    followsWith();
    const before = useWorkflowGuard.getState().replaced;
    mockCommand("resetProfileValues", async () => ({
      status: "error" as const,
      error: { reason: "disk full", value: null },
    }));
    await click("Reset");
    await answer("Follow the Defaults");
    expect(noQuestion()).toBe(true);
    expect(useWorkflowGuard.getState().replaced).toBe(before);
    expect(raisedNotices().length).toBe(1);
  });

  test("in German, with no raw keys", async () => {
    await switchTestLanguage("de");
    await render(<PostProcessWhen />, IN_WORK, ALWAYS_IN_WORK);
    followsWith();
    await click("Zurücksetzen");
    expect(dialogText()).toContain("Die Haltezeit: 600 ms statt 300 ms.");
    expect(rawTextIn(screen.getByRole("dialog"))).toEqual([]);
    await switchTestLanguage("en");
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
