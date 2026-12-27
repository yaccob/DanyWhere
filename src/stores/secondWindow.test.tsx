// DanyWhere: a window shows what the backend holds although another window
// changed it, and also where it opened later: the settings with the
// interface's language and palette, the background jobs, a download that
// failed. Every window hears of every change; here one window plays each of
// two in turn, hearing the same event (`asWindow`).
import { describe, expect, test } from "bun:test";
import { mockWindows } from "@tauri-apps/api/mocks";
import { act, fireEvent, screen } from "@testing-library/react";
import i18n from "i18next";
import type { AppSettings, Notice } from "@/bindings";
import { NoticePanel } from "@/components/notices/NoticePanel";
import { AppLanguageSelector } from "@/components/settings/AppLanguageSelector";
import { RecordingBuffer } from "@/components/settings/debug/RecordingBuffer";
import { ThemeSelector } from "@/components/settings/ThemeSelector";
import { followStoredAppearance } from "@/lib/followAppearance";
import { useModelStore } from "@/stores/modelStore";
import { notify, useNoticeStore } from "@/stores/noticeStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { useTranscriptionJobsStore } from "@/stores/transcriptionJobsStore";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import { putBack } from "@/test/putBack";
import {
  press,
  raisedNotices,
  renderPage,
  setBackendSettings,
  settle,
} from "@/test/render";

const MODEL = "whisper-large-v3-turbo";

const app = (values: Partial<AppSettings>) => settingsWith({ app: values });

/** The backend stores `settings`, as another window asked it to, and tells
 * every window. */
const storedElsewhere = async (settings: AppSettings) => {
  setBackendSettings(settings);
  await act(async () => emitEvent("settingsChanged", null));
  await settle();
};

const started = async (settings: AppSettings) => {
  setBackendSettings(settings);
  await act(async () => {
    await useSettingsStore.getState().initialize();
  });
};

/** From here on this is the window labelled `label`, as it starts. */
const asWindow = async (label: string) => {
  await putBack();
  mockWindows(label);
};

describe("the interface's language and palette", () => {
  test("follow a choice made in another window", async () => {
    const stop = followStoredAppearance();
    await started(app({ app_language: "en", theme: "light" }));
    expect(document.documentElement.dataset.theme).toBe("light");

    await storedElsewhere(app({ app_language: "de", theme: "dark" }));

    expect(i18n.language).toBe("de");
    expect(document.documentElement.dataset.theme).toBe("dark");
    await storedElsewhere(app({ app_language: "de", theme: "system" }));
    expect(document.documentElement.dataset.theme).toBeUndefined();
    stop();
  });

  test("follow the window's own choice at once, and go back where it isn't stored", async () => {
    const stop = followStoredAppearance();
    await started(app({ app_language: "en", theme: "light" }));
    await renderPage(
      <>
        <AppLanguageSelector />
        <ThemeSelector />
      </>,
      { settings: app({ app_language: "en", theme: "light" }) },
    );
    let refuse!: () => void;
    mockCommand(
      "changeThemeSetting",
      () =>
        new Promise((resolve) => {
          refuse = () => resolve(err("The disk is full"));
        }),
    );
    await press(screen.getByRole("combobox", { name: "Application Theme" }));
    await press(screen.getByRole("option", { name: "Dark" }));
    expect(document.documentElement.dataset.theme).toBe("dark");

    refuse();
    await settle();

    expect(document.documentElement.dataset.theme).toBe("light");
    stop();
  });
});

describe("the settings", () => {
  test("a change stored while the window starts isn't missed", async () => {
    // The page asks for the shortcuts while it reads the settings, and the
    // backend falls back to another way: told before the first read ended.
    let answer!: () => void;
    mockCommand(
      "getDefaultSettings",
      () =>
        new Promise((resolve) => {
          answer = () => resolve(ok(app({})));
        }),
    );
    mockCommand("getAppSettings", async () => ok(app({ start_hidden: false })));
    const starting = useSettingsStore.getState().initialize();
    await settle();
    mockCommand("getAppSettings", async () => ok(app({ start_hidden: true })));
    await act(async () => emitEvent("settingsChanged", null));
    answer();
    await act(async () => {
      await starting;
    });
    await settle();
    expect(useSettingsStore.getState().settings?.start_hidden).toBe(true);
  });

  test("one change is read once, however many parts of the page asked for the settings", async () => {
    mockCommand("getAppSettings", async () => ok(app({})));
    await act(async () => {
      const { initialize } = useSettingsStore.getState();
      await Promise.all([initialize(), initialize(), initialize()]);
    });
    const before = callsOf("getAppSettings").length;
    expect(before).toBe(1);
    await storedElsewhere(app({ start_hidden: true }));
    expect(callsOf("getAppSettings").length).toBe(before + 1);
  });

  test("a microphone forgotten since it is gone: the list of microphones is read again", async () => {
    await started(app({ selected_microphone: "USB Microphone" }));
    await act(async () => {
      await useSettingsStore.getState().refreshAudioDevices();
    });
    const before = callsOf("getAvailableMicrophones").length;
    await storedElsewhere(app({ start_hidden: true }));
    await storedElsewhere(
      app({ selected_microphone: "USB Microphone", start_hidden: true }),
    );
    expect(callsOf("getAvailableMicrophones").length).toBe(before + 1);
    await storedElsewhere(app({ selected_microphone: null }));
    expect(callsOf("getAvailableMicrophones").length).toBe(before + 2);
  });

  test("a window that hasn't asked for microphones yet doesn't by itself", async () => {
    // macOS would ask for the permission.
    await started(app({ selected_microphone: "USB Microphone" }));
    await storedElsewhere(app({ selected_microphone: null }));
    expect(callsOf("getAvailableMicrophones")).toEqual([]);
  });

  test("a slider being dragged never jumps back", async () => {
    const at = (ms: number) => app({ extra_recording_buffer_ms: ms });
    await started(at(0));
    await renderPage(<RecordingBuffer />, { settings: at(0) });
    // Each step is stored and told, as the backend does, and every answer
    // takes its time.
    let stored = at(0);
    const later = () => new Promise((resolve) => setTimeout(resolve, 2));
    mockCommand("getAppSettings", async () => {
      const now = structuredClone(stored);
      await later();
      return ok(now);
    });
    mockCommand("changeExtraRecordingBufferSetting", async (ms) => {
      stored = at(ms);
      emitEvent("settingsChanged", null);
      await later();
      return ok(null);
    });
    const slider = () => screen.getByRole("slider") as HTMLInputElement;
    const seen: number[] = [];
    const stop = useSettingsStore.subscribe((state) => {
      seen.push(state.settings?.extra_recording_buffer_ms ?? -1);
    });
    const steps = Array.from({ length: 30 }, (_, i) => (i + 1) * 50);
    for (const step of steps) {
      await act(async () => {
        fireEvent.change(slider(), { target: { value: String(step) } });
        await later();
      });
      expect(slider().value).toBe(String(step));
    }
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50));
    });
    stop();
    expect(slider().value).toBe("1500");
    expect(seen).toEqual([...seen].sort((a, b) => a - b));
  });
});

describe("the background jobs", () => {
  const start = () =>
    act(async () => {
      await useTranscriptionJobsStore.getState().initialize();
    });
  const jobs = () => useTranscriptionJobsStore.getState().jobs;

  test("a window opened later knows those under way", async () => {
    mockCommand("getTranscriptionJobs", async () => [
      { entry_id: 7, status: { state: "running", percent: 40 } },
      { entry_id: 9, status: { state: "queued" } },
    ]);
    await start();
    expect(jobs()).toEqual({
      7: { state: "running", percent: 40 },
      9: { state: "queued" },
    });
    await act(async () =>
      emitEvent("transcriptionJob", {
        entry_id: 7,
        status: { state: "finished" },
      }),
    );
    expect(jobs()).toEqual({ 9: { state: "queued" } });
  });

  test("one that ended or went on while the window asked stays as told last", async () => {
    mockCommand("getTranscriptionJobs", async () => {
      emitEvent("transcriptionJob", {
        entry_id: 7,
        status: { state: "finished" },
      });
      emitEvent("transcriptionJob", {
        entry_id: 9,
        status: { state: "running", percent: 0 },
      });
      return [
        { entry_id: 7, status: { state: "running", percent: 90 } },
        { entry_id: 9, status: { state: "queued" } },
      ];
    });
    await start();
    expect(jobs()).toEqual({ 9: { state: "running", percent: 0 } });
  });

  test("what became of ✨ without a new version is said once, in the window with History", async () => {
    for (const [label, state, said] of [
      ["main", "unchanged", 1],
      ["settings", "unchanged", 0],
      ["main", "version_gone", 1],
      ["settings", "version_gone", 0],
    ] as const) {
      await asWindow(label);
      await start();
      await act(async () =>
        emitEvent("transcriptionJob", {
          entry_id: 7,
          status: { state },
        }),
      );
      expect(useNoticeStore.getState().local.length).toBe(said);
    }
  });
});

describe("a notice", () => {
  const NOTICE: Notice = {
    code: "PasteFailed",
    level: "error",
    source: "dictation",
    detail: null,
    cause: "person",
  };
  const raised = (tell_in: string) =>
    act(async () =>
      emitEvent("noticesChanged", {
        notices: [NOTICE],
        raised: NOTICE,
        tell_in,
      }),
    );
  const shown = () => document.querySelectorAll("[data-notice-row]").length;

  for (const front of ["main", "settings"]) {
    test(`pops up in the window ${front} alone where that is in front`, async () => {
      const popped: string[] = [];
      for (const label of ["main", "settings"]) {
        await asWindow(label);
        await act(async () => {
          await useNoticeStore.getState().initialize();
        });
        await renderPage(<NoticePanel />);
        await raised(front);
        if (shown() > 0) popped.push(label);
      }
      expect(popped).toEqual([front]);
    });
  }

  test("the settings list only what they said themselves, and the main window everything", async () => {
    for (const [label, rows] of [
      ["main", 2],
      ["settings", 1],
    ] as const) {
      await asWindow(label);
      await act(async () => {
        await useNoticeStore.getState().initialize();
      });
      await renderPage(<NoticePanel />);
      await raised("neither");
      await act(async () => {
        notify({ title: "No space left", key: "download", cause: "person" });
        useNoticeStore.getState().hide();
        useNoticeStore.getState().openPanel();
      });
      expect(shown()).toBe(rows);
      // One raised while the settings' list is open shows there all the same.
      await raised(label);
      expect(shown()).toBe(2);
    }
  });
});

describe("a download under way", () => {
  test("shows in a window opened meanwhile, and goes on there", async () => {
    await asWindow("settings");
    mockCommand("getAvailableModels", async () =>
      ok([
        modelInfo(MODEL, "Whisper", {
          is_downloaded: false,
          is_downloading: true,
        }),
      ]),
    );
    await act(async () => {
      await useModelStore.getState().initialize();
    });
    expect(useModelStore.getState().downloadingModels).toEqual({
      [MODEL]: true,
    });
    await act(async () =>
      emitEvent("modelDownloadProgress", {
        model_id: MODEL,
        downloaded: 400,
        total: 1000,
        percentage: 40,
        bytes_per_sec: 100,
      }),
    );
    expect(useModelStore.getState().downloadProgress[MODEL]?.percentage).toBe(
      40,
    );
  });
});

describe("a download that failed", () => {
  test("is told once, in the window the backend names, and is over in both", async () => {
    const told: string[] = [];
    for (const label of ["main", "settings"]) {
      await asWindow(label);
      await act(async () => {
        await useModelStore.getState().initialize();
      });
      useModelStore.setState({ downloadingModels: { [MODEL]: true } });
      await act(async () =>
        emitEvent("modelDownloadFailed", {
          model_id: MODEL,
          error: "no space",
          tell_in: "settings",
        }),
      );
      expect(useModelStore.getState().downloadingModels).toEqual({});
      told.push(...raisedNotices().map(() => label));
    }
    expect(told).toEqual(["settings"]);
  });

  // The new try may begin in the settings while the main window told of the
  // one before.
  for (const [end, tell] of [
    ["came", () => emitEvent("modelDownloadComplete", MODEL)],
    ["was stopped", () => emitEvent("modelDownloadCancelled", MODEL)],
    [
      "failed and another window tells it",
      () =>
        emitEvent("modelDownloadFailed", {
          model_id: MODEL,
          error: "no space",
          tell_in: "settings",
        }),
    ],
  ] as const)
    test(`is no longer told once a new try in another window ${end}`, async () => {
      await asWindow("main");
      await act(async () => {
        await useModelStore.getState().initialize();
      });
      await act(async () =>
        emitEvent("modelDownloadFailed", {
          model_id: MODEL,
          error: "no space",
          tell_in: "main",
        }),
      );
      expect(raisedNotices().length).toBe(1);
      await act(async () => tell());
      await settle();
      expect(raisedNotices()).toEqual([]);
    });
});
