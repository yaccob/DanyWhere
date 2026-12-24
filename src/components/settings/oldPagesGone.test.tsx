// DanyWhere: the keys and the behaviour of a dictation are set on the page
// Workflow only (its picture, the field of its defaults and of a box's
// steps). The pages before it no longer show the four lists of keys, the
// post-processing mode, the hold time, nor any of the workflow's defaults
// that a component of its own set there and nothing else; what the field
// of the defaults changes on its page (a list, a value per provider, the
// prompts, the channel) and what lies outside the workflow (Cancel, the
// keys and providers, the excluded apps, "Always-On Microphone") stays where
// it was. Each value has exactly one place.
import { openPanel } from "@/test/workflowPanels";
import { describe, expect, test } from "bun:test";
import en from "@/i18n/locales/en/translation.json";
import { GeneralSettings } from "./general/GeneralSettings";
import { AdvancedSettings } from "./advanced/AdvancedSettings";
import { PostProcessingSettings } from "./post-processing/PostProcessingSettings";
import { DebugSettings } from "./debug/DebugSettings";
import { WorkflowSettings } from "./workflow/WorkflowSettings";
import { mockCommand, ok } from "@/test/bindings-mock";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { pageOfValue } from "@/lib/profileFields";
import { settingsWith } from "@/test/fixtures";
import { renderPage } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { readableTexts } from "@/test/visible";

/** The English text of `key`. */
const text = (key: string): string => {
  const found = key
    .split(".")
    .reduce<unknown>(
      (at, part) =>
        at && typeof at === "object"
          ? (at as Record<string, unknown>)[part]
          : undefined,
      en,
    );
  if (typeof found !== "string") throw new Error(`no text ${key}`);
  return found;
};

const WORK = "profile_1795300000001";
const settings = settingsWith({
  profiles: [{ id: WORK, name: "Work" }],
  app: { debug_mode: true },
});

const shown = async (
  page: React.ReactElement,
  scope: Scope,
): Promise<string[]> => {
  await renderPage(page, { settings, scope });
  return readableTexts(document.body);
};

const SCOPES: [string, Scope][] = [
  ["the defaults", DEFAULTS_SCOPE],
  ["a profile", { kind: "profile", id: WORK }],
];

/** The names of the settings that went to the page Workflow, by the page
 * that showed them. */
const GONE = {
  general: [
    "settings.general.startShortcuts",
    "settings.holdKeys.title",
    "settings.instructionKeys.title",
    "settings.endKeys.title",
    "settings.sound.microphone.title",
    "settings.debug.muteWhileRecording.label",
    "settings.sound.raiseMicrophoneLevel.label",
    "settings.sound.audioFeedback.label",
    "settings.sound.doneSound.label",
    "settings.sound.outputDevice.title",
    "settings.sound.volume.title",
  ],
  advanced: [
    "settings.advanced.overlay.style.title",
    "settings.advanced.overlay.position.title",
    "settings.advanced.overlay.livePreview.title",
    "settings.advanced.pasteMethod.title",
    "settings.advanced.clipboardHandling.title",
    "settings.advanced.clipboardNotice.title",
    "settings.advanced.voiceActivityDetection.title",
    "settings.advanced.longFormChunking.title",
    "settings.advanced.fillerWordRemoval.title",
    "settings.advanced.wordLists.activeTitle",
    "settings.advanced.languageDetection.title",
    "settings.debug.languageDetectionWindow.title",
    "settings.debug.soundTheme.label",
    "settings.debug.clamshellMicrophone.title",
  ],
  postprocessing: [
    "settings.postProcessing.sections.when",
    "settings.advanced.llmTimeouts.postProcessTitle",
  ],
} as const;

/** What stays on its page. */
const KEPT = {
  general: ["settings.general.preferredLanguages.title"],
  advanced: [
    "settings.advanced.wordLists.groupTitle",
    "settings.debug.alwaysOnMicrophone.label",
  ],
  postprocessing: ["settings.postProcessing.context.scope.title"],
} as const;

const PAGES = {
  general: () => <GeneralSettings />,
  advanced: () => <AdvancedSettings />,
  postprocessing: () => <PostProcessingSettings />,
} as const;

describe("the pages before the page Workflow", () => {
  for (const [name, scope] of SCOPES) {
    for (const page of Object.keys(PAGES) as (keyof typeof PAGES)[]) {
      test(`${page}, in ${name}: shows none of the workflow's settings`, async () => {
        setOsType("macos");
        const texts = await shown(PAGES[page](), scope);
        const still = GONE[page].filter((key) => texts.includes(text(key)));
        expect(still).toEqual([]);
      });

      test(`${page}, in ${name}: keeps what is changed on it`, async () => {
        setOsType("macos");
        const texts = await shown(PAGES[page](), scope);
        const missing = KEPT[page].filter((key) => !texts.includes(text(key)));
        expect(missing).toEqual([]);
      });
    }
  }

  test("General keeps Cancel, which is no exit of the workflow", async () => {
    setOsType("macos");
    const texts = await shown(<GeneralSettings />, DEFAULTS_SCOPE);
    expect(
      texts.includes(text("settings.general.shortcut.bindings.cancel.name")),
    ).toBe(true);
  });

  test("Debug no longer shows the hold time, which the workflow has", async () => {
    mockCommand("getAvailableAccelerators", async () => ({
      transcribe: [],
    }));
    await renderPage(
      <DebugSettings
        onPreviewOnboarding={() => {}}
        onRunOnboarding={() => {}}
        onRunModelMigration={() => {}}
      />,
      {
        settings,
        scope: DEFAULTS_SCOPE,
      },
    );
    const texts = readableTexts(document.body);
    expect(texts.includes(text("settings.debug.holdThreshold.title"))).toBe(
      false,
    );
  });
});

describe("the page Workflow", () => {
  for (const [name, scope] of SCOPES) {
    test(`sets when a dictation is post-processed, in ${name}`, async () => {
      mockCommand("getWorkflowView", async () => ok(null));
      await shown(<WorkflowSettings />, scope);
      await openPanel("postProcess");
      const texts = readableTexts(document.body);
      expect(
        texts.includes(text("settings.postProcessing.mode.options.always")),
      ).toBe(true);
    });
  }
});

describe("where a profile's value is changed", () => {
  test("the workflow's settings are on the page Workflow", () => {
    const moved = [
      "start_keys",
      "hold_keys",
      "instruction_keys",
      "end_keys",
      "post_process_mode",
      "selected_microphone",
      "mute_while_recording",
      "raise_microphone_level",
      "audio_feedback",
      "done_sound",
      "selected_output_device",
      "audio_feedback_volume",
      "chinese_script",
      "selected_language",
      "translate_to_english",
      "overlay_style",
      "overlay_position",
      "live_preview_beside_model",
      "paste_method",
      "external_script_path",
      "typing_tool",
      "clipboard_handling",
      "clipboard_notice_ms",
      "vad_enabled",
      "long_form_chunking",
      "filler_word_removal_enabled",
      "custom_filler_words",
      "active_word_list_id",
      "language_detection",
      "language_detection_window_secs",
      "sound_theme",
      "clamshell_microphone",
      "airpods_mode",
      "post_process_timeout_secs",
    ];
    expect(moved.filter((field) => pageOfValue(field) !== "workflow")).toEqual(
      [],
    );
  });

  test("what the field of the defaults changes on its page stays there", () => {
    const stay: [string, string][] = [
      ["spoken_languages", "general"],
      ["selected_channel", "general"],
      ["selected_model", "models"],
      ["custom_words", "advanced"],
      ["profile_words", "advanced"],
      ["word_lists", "advanced"],
      ["post_process_models", "postprocessing"],
      ["post_process_efforts", "postprocessing"],
      ["post_process_prompt_order", "postprocessing"],
      ["post_process_provider_id", "postprocessing"],
      ["context_excluded_apps", "postprocessing"],
      ["always_on_microphone", "advanced"],
      ["word_list_llm_check", "advanced"],
      ["bindings", "general"],
    ];
    expect(stay.filter(([field, page]) => pageOfValue(field) !== page)).toEqual(
      [],
    );
  });
});
