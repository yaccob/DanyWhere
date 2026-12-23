// DanyWhere: what the window shows follows what the backend stored, also
// where the backend changed more than the window asked for, or changed it by
// itself: a server's address brings that server's own choice of who
// post-processes, a deleted model is chosen no more, another profile brings
// its model. Before, such a value stayed as the window had it until
// something else made it read the settings again.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import type { AppSettings, ServerState } from "@/bindings";
import { ServerSettings } from "@/components/settings/application/ServerSettings";
import { PreferredLanguages } from "@/components/settings/PreferredLanguages";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { useModelStore } from "@/stores/modelStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith, type SettingsSpec } from "@/test/fixtures";
import {
  renderPage,
  setBackendSettings,
  settle,
  withValue,
} from "@/test/render";
import { visibleText } from "@/test/visible";

const WORK = "profile_1795300000001";
const TURBO = "whisper-large-v3-turbo";
const ULTRA = "parakeet-ultra";

/** The window with `settings` read and its listeners on, as after its
 * start. */
const started = async (settings: AppSettings) => {
  setBackendSettings(settings);
  await act(async () => {
    await useSettingsStore.getState().initialize();
    await useModelStore.getState().initialize();
  });
};

/** The backend stores `settings`; the window isn't told by this. */
const stores = (settings: AppSettings) => setBackendSettings(settings);

const shown = () => useSettingsStore.getState().settings;

describe("a change that brings another one along", () => {
  const CONNECTED: ServerState = {
    status: "connected",
    server: "Studio",
    version: "0.12.0",
    live_models: [],
    text_models: [],
    post_process_models: [],
    post_process_forwards: ["openrouter"],
  } as unknown as ServerState;
  const app = (address: string, kind: "forward" | "off"): SettingsSpec => ({
    app: { server_address: address, server_post_processing: { kind } },
  });
  const who = () =>
    screen.getByRole("combobox", { name: "Post-processed by" }).textContent;

  test("another server's address: the choice of who post-processes is that server's at once", async () => {
    mockCommand("getServerState", async () => CONNECTED);
    await renderPage(<ServerSettings />, {
      settings: settingsWith(app("wss://studio.example:8443", "forward")),
    });
    expect(who()).toContain("through the server");

    // Handing on belongs to the server it was chosen for: the other one
    // gets none (`server_post_process_choice::follow_server`).
    mockCommand("changeServerAddressSetting", async (address) => {
      stores(settingsWith(app(address, "off")));
      return ok(null);
    });
    const address = screen.getByLabelText("Address") as HTMLInputElement;
    await act(async () => {
      fireEvent.change(address, {
        target: { value: "wss://other.example:8443" },
      });
    });
    await act(async () => {
      fireEvent.blur(address);
    });
    await settle();

    expect(address.value).toBe("wss://other.example:8443");
    expect(who()).not.toContain("through the server");
  });

  test("a value the setup stores shows on the defaults' page", async () => {
    const before = settingsWith({ defaults: { spoken_languages: ["en"] } });
    await renderPage(<PreferredLanguages />, {
      settings: before,
      scope: DEFAULTS_SCOPE,
    });
    expect(visibleText()).toContain("English");
    mockCommand("changeSpokenLanguagesSetting", async (languages) => {
      stores(withValue(before, DEFAULTS_SCOPE, "spoken_languages", languages));
      return ok(null);
    });

    // As the setup stores it: outside a page's scope.
    await act(async () => {
      await useSettingsStore
        .getState()
        .updateSetting("spoken_languages", ["de"]);
    });
    await settle();

    expect(visibleText()).toContain("Deutsch");
    expect(visibleText()).not.toContain("English");
  });

  test("a value on its way isn't put back by a read that began before it", async () => {
    const at = (secs: number) =>
      settingsWith({ app: { extra_recording_buffer_ms: secs } });
    await started(at(100));
    // A read that takes its value now and answers late.
    let answer!: () => void;
    mockCommand(
      "getAppSettings",
      () =>
        new Promise((resolve) => {
          const now = at(100);
          answer = () => resolve(ok(now));
        }),
    );
    void useSettingsStore.getState().refreshSettings();
    await settle();
    mockCommand("changeExtraRecordingBufferSetting", async (ms) => {
      stores(at(ms));
      return ok(null);
    });
    const written = useSettingsStore
      .getState()
      .updateSetting("extra_recording_buffer_ms", 300);
    await settle();
    const seen: unknown[] = [];
    const stop = useSettingsStore.subscribe((state) =>
      seen.push(state.settings?.extra_recording_buffer_ms),
    );
    await act(async () => {
      answer();
      await written;
    });
    await settle();
    stop();

    expect(seen).not.toContain(100);
    expect(shown()?.extra_recording_buffer_ms).toBe(300);
  });
});

describe("a change the window didn't ask for", () => {
  test("a deleted model is chosen no more", async () => {
    await started(settingsWith({ defaults: { selected_model: TURBO } }));
    expect(shown()?.default_values?.selected_model).toBe(TURBO);

    // The choice is emptied before the files go (`model_removal`).
    stores(settingsWith({ defaults: { selected_model: "" } }));
    await act(async () => emitEvent("modelDeleted", TURBO));
    await settle();

    expect(shown()?.default_values?.selected_model).toBe("");
  });

  test("a new look at the models' folder that chooses one shows it as chosen", async () => {
    await started(settingsWith({ defaults: { selected_model: "" } }));

    stores(settingsWith({ defaults: { selected_model: ULTRA } }));
    await act(async () => emitEvent("modelsUpdated", null));
    await settle();

    expect(shown()?.default_values?.selected_model).toBe(ULTRA);
  });

  test("the tray puts a profile without a model in use: the footer names the defaults' model no more", async () => {
    const spec: SettingsSpec = {
      defaults: { selected_model: TURBO },
      profiles: [
        {
          id: WORK,
          name: "Arbeit",
          own: ["selected_model"],
          values: { selected_model: "" },
        },
      ],
    };
    mockCommand("getCurrentModel", async () => ok(TURBO));
    await started(settingsWith(spec));
    expect(useModelStore.getState().currentModel).toBe(TURBO);

    // Nothing loads, so no model's state changes; the switch is told as a
    // change of the settings.
    mockCommand("getCurrentModel", async () => ok(""));
    stores(settingsWith({ ...spec, app: { active_profile_id: WORK } }));
    await act(async () =>
      emitEvent("settingsChanged", { setting: "profiles" }),
    );
    await settle();

    expect(useModelStore.getState().currentModel).toBe("");
  });
});
