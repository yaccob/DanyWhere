// DanyWhere: a field typed in while the window turns to another profile's
// page, or to another page, without the field being left (the tray, a
// notice): what was typed is stored in the profile it was typed for, and
// the other profile's field shows, and keeps, its own value.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import type { AppSettings, WorkflowView } from "@/bindings";
import SettingsWindow from "./SettingsWindow";
import views from "./components/settings/workflow/testdata/views.json";
import i18n from "@/i18n";
import type { NavLocation } from "@/lib/navigation";
import {
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import { openLocation } from "@/stores/navigationRequestStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import {
  renderPage,
  setBackendSettings,
  settle,
  withValue,
} from "@/test/render";
import { mockIpc, setOsType } from "@/test/tauri-mock";
import { asWindow } from "@/test/windows";

const WORK = "profile_1795300000001";
const HOME = "profile_1795300000002";
const work: Scope = { kind: "profile", id: WORK };
const home: Scope = { kind: "profile", id: HOME };
const ENTRIES = "context_max_entries";
const KEYS = "post_process_api_keys";

const postProcess = (profileId: string): NavLocation => ({
  kind: "profile",
  profileId,
  page: "postprocessing",
});

/** The window's setup is long done; both profiles hold the same values. */
const start = async () => {
  setOsType("macos");
  for (const permission of ["accessibility", "microphone"]) {
    mockIpc(
      `plugin:macos-permissions|check_${permission}_permission`,
      () => true,
    );
  }
  mockCommand("getHistoryEntries", async () =>
    ok({ entries: [], has_more: false }),
  );
  let stored = settingsWith({
    app: { onboarding_completed: true },
    defaults: {
      [ENTRIES]: 3,
      [KEYS]: { openai: "" },
      post_process_enabled: true,
      post_process_provider_id: "openai",
      post_process_providers: [
        {
          id: "openai",
          label: "OpenAI",
          base_url: "https://api.openai.com/v1",
        },
      ],
    },
    profiles: [
      { id: WORK, name: "Work" },
      { id: HOME, name: "Home" },
    ],
    activeProfileId: WORK,
  });
  const store = (next: AppSettings) => {
    stored = next;
    setBackendSettings(next);
    return ok(null);
  };
  asWindow("settings");
  await renderPage(<SettingsWindow />, { settings: stored });
  mockCommand("setProfileValue", async (scope, field, value) =>
    store(withValue(stored, scope, field, value)),
  );
  return {
    stored: (scope: Scope, field: string) =>
      scopeValues(stored as unknown as LayeredSettings, scope)?.[field],
  };
};

const show = async (location: NavLocation) => {
  await act(async () => openLocation(location));
  await settle();
};

/** The field for how many earlier dictations go along. */
const entries = () =>
  document.querySelectorAll<HTMLInputElement>("[data-context-limits] input")[1];

const type = async (field: HTMLInputElement, value: string) => {
  await act(async () => {
    field.focus();
    fireEvent.change(field, { target: { value } });
  });
  expect(document.activeElement === field).toBe(true);
};

const leave = async (field: HTMLInputElement) => {
  await act(async () => {
    field.focus();
    field.blur();
  });
  await settle();
};

describe("a field typed in while another page is asked for", () => {
  test("of another profile: the value lands in the one it was typed for", async () => {
    const backend = await start();
    await show(postProcess(WORK));
    await type(entries(), "5");
    await show(postProcess(HOME));

    expect(callsOf("setProfileValue")).toEqual([[work, ENTRIES, 5]]);
    expect(entries().value).toBe("3");
    // Leaving the other profile's field stores nothing there.
    await leave(entries());
    expect(callsOf("setProfileValue").length).toBe(1);
    expect(backend.stored(work, ENTRIES)).toBe(5);
    expect(backend.stored(home, ENTRIES)).toBe(3);

    await show(postProcess(WORK));
    expect(entries().value).toBe("5");
  });

  test("of another profile, in the workflow: its hold time stays its own", async () => {
    await start();
    const defaults = {
      earlier_dictations: false,
      pieces: {
        text: { along: true, after: "disabled" },
        context: { along: true, after: "kept" },
      },
    };
    mockCommand("getWorkflowView", async () =>
      ok(structuredClone(views["factory-macos"]) as unknown as WorkflowView),
    );
    mockCommand("getWorkflowEditing", async () => ({
      editable: true,
      runs: true,
      changed: false,
      hold_ms: 300,
      own_entries: 0,
      circles: [0],
      exits: [],
      defaults,
      factory: defaults,
      parameters: [],
    }));
    mockCommand("editWorkflow", async () =>
      ok({ told: { kind: "changed" as const }, undo: null }),
    );
    const workflow = (profileId: string): NavLocation => ({
      kind: "profile",
      profileId,
      page: "workflow",
    });
    const hold = async () =>
      (await screen.findByLabelText(
        i18n.t("settings.workflow.edit.holdMs"),
        {},
        { timeout: 10_000 },
      )) as HTMLInputElement;

    await show(workflow(WORK));
    await type(await hold(), "450");
    await show(workflow(HOME));
    expect(callsOf("editWorkflow")).toEqual([
      [work, { op: "set_hold_ms", ms: 450 }],
    ]);
    expect((await hold()).value).toBe("300");
    await leave(await hold());
    expect(callsOf("editWorkflow").length).toBe(1);
  }, 30_000);

  test("of the application: the value is stored before the field goes", async () => {
    const backend = await start();
    await show(postProcess(WORK));
    await type(entries(), "5");
    await show({ kind: "about" });
    expect(backend.stored(work, ENTRIES)).toBe(5);
  });
});
