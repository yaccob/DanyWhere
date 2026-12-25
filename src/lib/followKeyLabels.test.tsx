// DanyWhere: on a German keyboard every place that shows a stored combination
// calls the key at the place of the English Y "Z", as it is printed there,
// also in a window that is open while the person switches to another layout.
// The windows' own keys, which go by the letter, keep it.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import { act, render, screen, waitFor } from "@testing-library/react";
import type { KeyLock, SecureInputStatus, WorkflowView } from "@/bindings";
import ManualButton from "@/components/footer/ManualButton";
import SecureInputWarning from "@/components/SecureInputWarning";
import { ShortcutInput } from "@/components/settings/ShortcutInput";
import { WorkflowSettings } from "@/components/settings/workflow/WorkflowSettings";
import {
  findEntries,
  narrowed,
} from "@/components/settings/workflow/findEntries";
import { OpenManualProvider } from "@/hooks/useOpenManual";
import { followKeyLabels } from "@/lib/followKeyLabels";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { drawView } from "@/lib/workflowDiagram/drawView";
import RecordingOverlay from "@/overlay/RecordingOverlay";
import i18n from "@/i18n";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { binding, settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import stored from "@/components/settings/workflow/testdata/views.json";
import table from "../../src-tauri/crates/danywhere-core/src/key_combo/key_labels_cases.json";

setDefaultTimeout(30_000);

const labelsOf = (layout: string) =>
  table.cases.find(
    ({ way, layouts }) => way === "macos" && layouts[0] === layout,
  )!.labels as Record<string, string>;
const GERMAN = labelsOf("German (Mac)");
const FRENCH = labelsOf("French (Mac)");

let stop: (() => void) | undefined;
afterEach(() => {
  stop?.();
  stop = undefined;
});

/** Follows the keyboard, whose labels are `labels` from the start. */
const on = async (labels: Record<string, string>) => {
  mockCommand("getKeyLabels", async () => labels);
  stop = followKeyLabels();
  await settle();
};

/** The person switches to a layout with `labels`. */
const switchTo = async (labels: Record<string, string>) => {
  mockCommand("getKeyLabels", async () => labels);
  await act(async () => emitEvent("keyLabelsChanged", null));
  await settle();
};

const cancelOn = (keys: string) =>
  renderPage(<ShortcutInput shortcutId="cancel" />, {
    settings: settingsWith({
      defaults: { bindings: { cancel: binding("cancel", keys) } },
    }),
    scope: DEFAULTS_SCOPE,
  });

const text = () => document.body.textContent ?? "";

describe("a shortcut's field", () => {
  test("shows the letter printed on the key", async () => {
    await on(GERMAN);
    await cancelOn("ctrl+shift+y");
    expect(text()).toContain("⌃⇧Z");
    expect(text()).not.toContain("⌃⇧Y");
  });

  test("follows a switch of the layout while it is open, and back", async () => {
    await on({});
    await cancelOn("ctrl+shift+;");
    expect(text()).toContain("⌃⇧;");
    await switchTo(GERMAN);
    expect(text()).toContain("⌃⇧Ö");
    await switchTo(FRENCH);
    expect(text()).toContain("⌃⇧M");
    await switchTo({});
    expect(text()).toContain("⌃⇧;");
    // Nothing is stored for it.
    expect(callsOf("setProfileEntry")).toEqual([]);
  });

  test("shows the key while it is being pressed", async () => {
    await on(GERMAN);
    await cancelOn("ctrl+shift+v");
    await press(screen.getByText("⌃⇧V"));
    await act(async () => {
      for (const [code, key] of [
        ["ControlLeft", "Control"],
        ["KeyY", "z"],
      ])
        window.dispatchEvent(
          new KeyboardEvent("keydown", { code, key, bubbles: true }),
        );
    });
    expect(text()).toContain("⌃Z");
  });

  // Which key a stored name means depends on the library in use.
  test("asks again after a change of the settings", async () => {
    await on({});
    await cancelOn("ctrl+shift+y");
    mockCommand("getKeyLabels", async () => GERMAN);
    await act(async () => emitEvent("settingsChanged", null));
    await settle();
    expect(text()).toContain("⌃⇧Z");
  });
});

test("an answer that comes late doesn't undo a later one", async () => {
  await on({});
  await cancelOn("ctrl+shift+y");
  let answer: (labels: Record<string, string>) => void = () => {};
  mockCommand(
    "getKeyLabels",
    () => new Promise((resolve) => (answer = resolve)),
  );
  await act(async () => emitEvent("keyLabelsChanged", null));
  await switchTo(FRENCH);
  await act(async () => answer(GERMAN));
  await settle();
  expect(text()).toContain("⌃⇧Y");
});

test("a window that can't ask keeps the names it has", async () => {
  mockCommand("getKeyLabels", async () => {
    throw new Error("no backend");
  });
  stop = followKeyLabels();
  await settle();
  await cancelOn("ctrl+shift+y");
  expect(text()).toContain("⌃⇧Y");
});

describe("the page Workflow", () => {
  const view = JSON.parse(
    JSON.stringify(
      (stored as unknown as Record<string, WorkflowView>)["factory-macos"],
    )
      .split('"ctrl+space"')
      .join('"ctrl+option+y"'),
  ) as WorkflowView;

  test("draws its picture with the printed key, anew after a switch", async () => {
    await on(GERMAN);
    mockCommand("getWorkflowView", async () => ok(view));
    await renderPage(<WorkflowSettings />, { settings: settingsWith({}) });
    const picture = () =>
      screen.queryByTestId("workflow-picture")?.querySelector("svg")
        ?.textContent ?? "";
    await waitFor(() => expect(picture()).toContain("press ⌥⌃Z"), {
      timeout: 10_000,
    });
    expect(picture()).not.toContain("⌥⌃Y");
    await switchTo({});
    await waitFor(() => expect(picture()).toContain("press ⌥⌃Y"), {
      timeout: 10_000,
    });
  });

  test("finds the key by what is printed on it alone", async () => {
    await on(GERMAN);
    const t = i18n.getFixedT("en") as never;
    const drawn = await drawView(view, "macos", t, undefined, true);
    const entries = findEntries(drawn, view, "", "macos", t);
    expect(narrowed(entries, "⌥⌃Z", t).length > 0).toBe(true);
    expect(narrowed(entries, "ctrl+option+z", t).length > 0).toBe(true);
    expect(narrowed(entries, "ctrl+option+y", t)).toEqual([]);
  });
});

const LOCK: KeyLock = {
  holder: "Google Chrome",
  remedy: "text_field",
  ends: [],
  holds: [],
  others: ["option+y", "option+;"],
  end_with: "ctrl+option+y",
};

test("the bar of Secure Input names the keys as printed", async () => {
  const status: SecureInputStatus = {
    enabled: true,
    sustained: true,
    culprit_pid: 1,
    culprit_name: "Google Chrome",
    fallback_active: true,
    covered_bindings: [],
    degraded_bindings: [],
    uncovered_bindings: ["transcribe"],
    recorder_blocked: false,
  };
  await on(GERMAN);
  mockCommand("getSecureInputStatus", async () => status);
  mockCommand("getKeyLock", async () => LOCK);
  await renderPage(<SecureInputWarning />);
  expect(text()).toContain("Affected: ⌥Z, ⌥Ö");
});

test("the overlay names the keys another app holds as printed", async () => {
  await on(GERMAN);
  render(<RecordingOverlay />);
  await settle();
  await act(async () => emitEvent("showOverlay", "recording"));
  await settle();
  await act(async () =>
    emitEvent("keyLockHintChanged", {
      hint: { ...LOCK, kind: "ends", ends: ["ctrl+-"] },
    }),
  );
  await settle();
  expect(text()).toContain("⌃ß");
  expect(text()).toContain("⌥⌃Z");
});

test("a window's own keys keep their letters", async () => {
  await on(FRENCH);
  await renderPage(
    <OpenManualProvider value={() => {}}>
      <ManualButton />
    </OpenManualProvider>,
  );
  expect(document.body.innerHTML).toContain("(⌘2)");
});
