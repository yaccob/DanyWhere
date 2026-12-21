// Every place that uses the dropdown names it for a screen reader by the
// label on the screen beside it: a test here finds each one by its role
// and that label. The last test keeps a place without a test from coming
// in: every `<Dropdown` in `src/` is counted against the table below.
import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import React from "react";
import { screen } from "@testing-library/react";
import { settingsWith, type SettingsSpec } from "@/test/fixtures";
import { press, renderPage } from "@/test/render";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { setOsType } from "@/test/tauri-mock";
import { mockCommand, ok } from "@/test/bindings-mock";
import { AccelerationSelector } from "@/components/settings/AccelerationSelector";
import { AppLanguageSelector } from "@/components/settings/AppLanguageSelector";
import { AutoSubmit } from "@/components/settings/AutoSubmit";
import { ChannelSelector } from "@/components/settings/ChannelSelector";
import { ChineseScriptSetting } from "@/components/settings/ChineseScript";
import { ClamshellMicrophoneSelector } from "@/components/settings/ClamshellMicrophoneSelector";
import { ClipboardHandlingSetting } from "@/components/settings/ClipboardHandling";
import { KeyboardImplementationSelector } from "@/components/settings/debug/KeyboardImplementationSelector";
import { LogLevelSelector } from "@/components/settings/debug/LogLevelSelector";
import { OnboardingPreview } from "@/components/settings/debug/OnboardingPreview";
import { DictationServiceWhenIdleSetting } from "@/components/settings/DictationServiceWhenIdle";
import { ModelUnloadTimeoutSetting } from "@/components/settings/ModelUnloadTimeout";
import { OutputDeviceSelector } from "@/components/settings/OutputDeviceSelector";
import { PasteMethodSetting } from "@/components/settings/PasteMethod";
import { RecordingRetentionPeriodSelector } from "@/components/settings/RecordingRetentionPeriod";
import { RecordingStorageLimitSetting } from "@/components/settings/RecordingStorageLimit";
import {
  OverlayPositionSetting,
  OverlayStyleSetting,
} from "@/components/settings/ShowOverlay";
import { SoundPicker } from "@/components/settings/SoundPicker";
import { ThemeSelector } from "@/components/settings/ThemeSelector";
import { TypingToolSetting } from "@/components/settings/TypingTool";
import { ActiveWordList, WordLists } from "@/components/settings/WordLists";
import { MicrophoneSelector } from "@/components/settings/MicrophoneSelector";
import { ProfileSelector } from "@/components/settings/profiles/ProfileSelector";
import { ProfileApps } from "@/components/settings/profiles/ProfileApps";
import { AppendTextInput } from "@/components/settings/AppendText";
import { DictationContextSettings } from "@/components/settings/dictation-context/DictationContextSettings";
import { MicrophoneDropdown } from "@/components/settings/MicrophoneSelector";
import { PostProcessingSettings } from "@/components/settings/post-processing/PostProcessingSettings";
import {
  answerLocalModels,
  answerStatus,
  localModel,
  notReady,
  setupSettings,
} from "@/test/postProcessSetupFixtures";

/** The field of that name, found as a screen reader finds it. */
const field = (name: string) => screen.getByRole("combobox", { name });

type Row = {
  place: string;
  ui: () => React.ReactElement;
  /** The label on the screen, which names the field. */
  name: string;
  /** What the place needs before it shows its dropdown. */
  given?: () => void;
  settings?: SettingsSpec;
};

const WORD_LISTS = {
  defaults: { word_lists: [{ id: "list_1795300000001", name: "Medicine" }] },
};

const ROWS: Row[] = [
  {
    place: "AccelerationSelector",
    ui: () => <AccelerationSelector />,
    name: "Hardware Acceleration",
    given: () =>
      mockCommand("getAvailableAccelerators", async () => ({
        transcribe: ["auto", "cpu"],
      })),
  },
  {
    place: "AppLanguageSelector",
    ui: () => <AppLanguageSelector />,
    name: "Application Language",
  },
  { place: "AutoSubmit", ui: () => <AutoSubmit />, name: "Auto Submit" },
  {
    place: "ChannelSelector",
    ui: () => <ChannelSelector />,
    name: "Input Channel",
    given: () => mockCommand("getMicrophoneChannels", async () => ok(2)),
  },
  {
    place: "ChineseScript",
    ui: () => <ChineseScriptSetting />,
    name: "Chinese Script",
  },
  {
    place: "ClamshellMicrophoneSelector",
    ui: () => <ClamshellMicrophoneSelector />,
    name: "Clamshell Microphone",
    given: () => mockCommand("isLaptop", async () => ok(true)),
  },
  {
    place: "ClipboardHandling",
    ui: () => <ClipboardHandlingSetting />,
    name: "Clipboard Handling",
  },
  {
    place: "KeyboardImplementationSelector",
    ui: () => <KeyboardImplementationSelector />,
    name: "Keyboard Implementation",
  },
  {
    place: "LogLevelSelector",
    ui: () => <LogLevelSelector />,
    name: "Log Level",
  },
  {
    place: "OnboardingPreview",
    ui: () => <OnboardingPreview onPreview={() => {}} />,
    name: "Preview Onboarding",
  },
  {
    place: "DictationServiceWhenIdle",
    ui: () => <DictationServiceWhenIdleSetting />,
    name: "When Nothing Is Being Recorded",
  },
  {
    place: "ModelUnloadTimeout",
    ui: () => <ModelUnloadTimeoutSetting />,
    name: "Unload Model",
  },
  {
    place: "OutputDeviceSelector",
    ui: () => <OutputDeviceSelector />,
    name: "Output Device",
  },
  {
    place: "PasteMethod",
    ui: () => <PasteMethodSetting />,
    name: "Paste Method",
  },
  {
    place: "RecordingRetentionPeriod",
    ui: () => <RecordingRetentionPeriodSelector />,
    name: "Auto-Delete Recordings",
  },
  {
    place: "RecordingStorageLimit",
    ui: () => <RecordingStorageLimitSetting />,
    name: "Storage for Recordings",
  },
  {
    place: "ShowOverlay: style",
    ui: () => <OverlayStyleSetting />,
    name: "Overlay",
  },
  {
    place: "ShowOverlay: position",
    ui: () => <OverlayPositionSetting />,
    name: "Overlay Position",
  },
  {
    place: "SoundPicker",
    ui: () => <SoundPicker label="Sound Theme" description="" />,
    name: "Sound Theme",
  },
  {
    place: "ThemeSelector",
    ui: () => <ThemeSelector />,
    name: "Application Theme",
  },
  {
    place: "TypingTool",
    ui: () => <TypingToolSetting />,
    name: "Typing Tool",
    settings: { defaults: { paste_method: "direct" } },
  },
  {
    place: "WordLists: active",
    ui: () => <ActiveWordList />,
    name: "Active Additional List",
    settings: WORD_LISTS,
  },
  {
    place: "WordLists: editing",
    ui: () => <WordLists />,
    name: "Additional Lists",
    settings: WORD_LISTS,
  },
  {
    place: "MicrophoneSelector",
    ui: () => <MicrophoneSelector />,
    name: "Microphone",
  },
  { place: "ProfileSelector", ui: () => <ProfileSelector />, name: "In Use" },
  {
    place: "ProfileApps",
    ui: () => {
      const [work] =
        settingsWith({
          profiles: [{ id: "profile_1795300000001", name: "Work" }],
        }).profiles ?? [];
      return (
        <ProfileApps
          profile={work}
          profiles={[work]}
          applications={[{ id: "Code.exe", name: "Code", running: true }]}
          displayName={(profile) => profile.name}
          busy={false}
          onChange={() => {}}
        />
      );
    },
    name: "Add application…",
  },
  {
    place: "AppendText",
    ui: () => <AppendTextInput value="" onChange={() => {}} />,
    name: "Then a key press…",
  },
  {
    place: "DictationContextSettings",
    ui: () => <DictationContextSettings />,
    name: "Earlier Dictations From",
  },
  {
    // Try it's silent microphone offers the same dropdown, with the
    // microphone row's title as its name.
    place: "TryIt",
    ui: () => (
      <MicrophoneDropdown
        ariaLabel="Microphone"
        placement="above"
        tone="neutral"
      />
    ),
    name: "Microphone",
  },
];

describe("each dropdown is found by its role and the label beside it", () => {
  for (const { place, ui, name, given, settings } of ROWS) {
    test(`${place}: “${name}”`, async () => {
      setOsType("linux");
      mockCommand("getAvailableMicrophones", async () =>
        ok([{ index: "0", name: "Default", is_default: true }]),
      );
      mockCommand("getAvailableOutputDevices", async () =>
        ok([{ index: "0", name: "Default", is_default: true }]),
      );
      given?.();
      await renderPage(ui(), { settings: settingsWith(settings ?? {}) });
      expect(field(name)).toBeTruthy();
    });
  }
});

describe("the page Post Process names its dropdowns by their rows", () => {
  const renderWith = async (provider: string) => {
    answerStatus(notReady());
    answerLocalModels([localModel({ downloaded: true })]);
    await renderPage(<PostProcessingSettings />, {
      settings: setupSettings(null, {
        defaults: { post_process_provider_id: provider },
      }),
      scope: DEFAULTS_SCOPE,
    });
    await press(screen.getByRole("button", { name: "All providers …" }));
  };

  test("a provider of one's own: Provider, API Format and Effort", async () => {
    await renderWith("custom");
    expect(field("Provider").textContent).toContain("Custom");
    expect(field("API Format")).toBeTruthy();
    expect(field("Effort")).toBeTruthy();
  });

  test("a provider's model list, which isn't this dropdown, is named Model too", async () => {
    await renderWith("openai");
    expect(field("Model")).toBeTruthy();
  });

  test("the model on this computer: Model", async () => {
    await renderWith("local");
    expect(field("Provider")).toBeTruthy();
    expect(field("Model").textContent).toBe("Gemma 4 12B");
  });
});

/** Every file that draws a `<Dropdown`, how many it draws, and where each
 * is found by its name: here, or in the file's own tests. */
const PLACES: Record<string, { count: number; tested: string }> = {
  "components/settings/AccelerationSelector.tsx": { count: 1, tested: "here" },
  "components/settings/AppLanguageSelector.tsx": { count: 1, tested: "here" },
  "components/settings/AppendText.tsx": { count: 1, tested: "here" },
  "components/settings/AutoSubmit.tsx": { count: 1, tested: "here" },
  "components/settings/ChannelSelector.tsx": { count: 1, tested: "here" },
  "components/settings/ChineseScript.tsx": { count: 1, tested: "here" },
  "components/settings/ClamshellMicrophoneSelector.tsx": {
    count: 1,
    tested: "here",
  },
  "components/settings/ClipboardHandling.tsx": { count: 1, tested: "here" },
  "components/settings/DictationServiceWhenIdle.tsx": {
    count: 1,
    tested: "here",
  },
  "components/settings/MicrophoneSelector.tsx": { count: 1, tested: "here" },
  "components/settings/ModelUnloadTimeout.tsx": { count: 1, tested: "here" },
  "components/settings/OutputDeviceSelector.tsx": { count: 1, tested: "here" },
  "components/settings/PasteMethod.tsx": { count: 1, tested: "here" },
  "components/settings/RecordingRetentionPeriod.tsx": {
    count: 1,
    tested: "here",
  },
  "components/settings/RecordingStorageLimit.tsx": { count: 1, tested: "here" },
  "components/settings/UpdateChecksChoice.tsx": {
    count: 1,
    tested: "components/settings/application/UpdatesSettings.test.tsx",
  },
  "components/settings/ServerPostProcessing.tsx": {
    count: 2,
    tested: "components/settings/ServerPostProcessing.test.tsx",
  },
  "components/settings/ShowOverlay.tsx": { count: 2, tested: "here" },
  "components/settings/SoundPicker.tsx": { count: 1, tested: "here" },
  "components/settings/ThemeSelector.tsx": { count: 1, tested: "here" },
  "components/settings/TypingTool.tsx": { count: 1, tested: "here" },
  "components/settings/WordLists.tsx": { count: 2, tested: "here" },
  "components/settings/history/HistorySearchBar.tsx": {
    count: 1,
    tested: "components/settings/history/HistoryProfileFilter.test.tsx",
  },
  "components/settings/application/ServerSettings.tsx": {
    count: 1,
    tested: "components/settings/application/ServerSettings.test.tsx",
  },
  "components/settings/debug/KeyboardImplementationSelector.tsx": {
    count: 1,
    tested: "here",
  },
  "components/settings/debug/LogLevelSelector.tsx": {
    count: 1,
    tested: "here",
  },
  "components/settings/debug/OnboardingPreview.tsx": {
    count: 1,
    tested: "here",
  },
  "components/settings/dictation-context/DictationContextSettings.tsx": {
    count: 1,
    tested: "here",
  },
  "components/settings/end-keys/EndKeysEditor.tsx": {
    count: 1,
    tested: "components/settings/end-keys/EndKeysSettings.test.tsx",
  },
  "components/settings/post-processing/PostProcessingSettings.tsx": {
    count: 1,
    tested: "here",
  },
  "components/settings/PostProcessingSettingsApi/EffortSetting.tsx": {
    count: 1,
    tested: "here",
  },
  "components/settings/PostProcessingSettingsApi/LocalModelSelect.tsx": {
    count: 1,
    tested: "here",
  },
  "components/settings/PostProcessingSettingsApi/ProviderSelect.tsx": {
    count: 1,
    tested: "here",
  },
  "components/settings/profiles/ProfileApps.tsx": { count: 1, tested: "here" },
  "components/settings/workflow/BoxSteps.tsx": {
    count: 3,
    tested: "components/settings/workflow/BoxSteps.test.tsx",
  },
  "components/settings/workflow/WorkflowDefaults.tsx": {
    count: 1,
    tested: "components/settings/workflow/WorkflowDefaults.test.tsx",
  },
  "components/settings/workflow/WorkflowEditor.tsx": {
    count: 9,
    tested: "components/settings/workflow/WorkflowEditor.test.tsx",
  },
  "components/settings/profiles/ProfileSelector.tsx": {
    count: 1,
    tested: "here",
  },
};

const SRC = join(import.meta.dir, "..", "..");

const sourceFiles = (dir: string): string[] =>
  readdirSync(dir).flatMap((entry) => {
    const path = join(dir, entry);
    if (statSync(path).isDirectory()) return sourceFiles(path);
    return /\.tsx?$/.test(entry) && !/\.test\.tsx?$/.test(entry) ? [path] : [];
  });

/** Each `<Dropdown …>` tag of a source, its attributes included (an
 * arrow function's `=>` doesn't end it). */
const dropdownTags = (source: string): string[] =>
  Array.from(
    source.matchAll(/<Dropdown\b(?:=>|[^>])*?\/?>/gs),
    (found) => found[0],
  );

describe("no dropdown comes in without a name and a test", () => {
  const found = Object.fromEntries(
    sourceFiles(SRC)
      .filter((path) => !path.endsWith(join("ui", "Dropdown.tsx")))
      .map((path) => [
        relative(SRC, path).split("\\").join("/"),
        dropdownTags(readFileSync(path, "utf8")),
      ])
      .filter(([, tags]) => tags.length > 0),
  ) as Record<string, string[]>;

  test("every place is in the table, with as many dropdowns as it draws", () => {
    expect(
      Object.fromEntries(
        Object.entries(found).map(([path, tags]) => [path, tags.length]),
      ),
    ).toEqual(
      Object.fromEntries(
        Object.entries(PLACES).map(([path, { count }]) => [path, count]),
      ),
    );
  });

  test("every place gives its dropdown a name", () => {
    const nameless = Object.entries(found).flatMap(([path, tags]) =>
      tags
        .filter((tag) => !/\baria(Label|LabelledBy)=\{/.test(tag))
        .map(() => path),
    );
    expect(nameless).toEqual([]);
  });

  test("a place tested elsewhere is tested there by its name", () => {
    for (const { tested } of Object.values(PLACES)) {
      if (tested === "here") continue;
      expect(readFileSync(join(SRC, tested), "utf8")).toContain(
        'getByRole("combobox", { name',
      );
    }
  });
});
