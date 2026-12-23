// DanyWhere: a value the backend refuses doesn't stay on screen. Settings
// outside a profile's scope go through the store's `updateSetting`; their
// commands answer a refusal with `{ status: "error" }` and don't throw, and
// a write that does throw must take back only its own key. The page then
// shows the value in effect again and says that saving didn't work, and
// nothing else the user changed meanwhile is overwritten.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import type { AppSettings } from "@/bindings";
import { ShowTrayIcon } from "@/components/settings/ShowTrayIcon";
import { StartHidden } from "@/components/settings/StartHidden";
import { useSettingsStore } from "@/stores/settingsStore";
import { err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import {
  press,
  raisedNotices,
  renderPage,
  setBackendSettings,
  settle,
} from "@/test/render";

const SAVE_FAILED = "Couldn't save the change";

const checkbox = (name: string) =>
  screen.getByRole("checkbox", { name }) as HTMLInputElement;
const startHidden = () => checkbox("Start Hidden");
const trayIcon = () => checkbox("Show Menu Bar Icon");

const page = () => (
  <>
    <StartHidden />
    <ShowTrayIcon />
  </>
);

type Answer = { status: "ok"; data: null } | { status: "error"; error: string };

/** A command's answer that comes when the test gives it. */
const later = () => {
  let answer!: (value: Answer) => void;
  let fail!: (error: Error) => void;
  const promise = new Promise<Answer>((resolve, reject) => {
    answer = resolve;
    fail = reject;
  });
  return { promise, answer, fail };
};

/** The backend's state: what `get_app_settings` answers, changed by the
 * writes it takes. */
const backend = (settings: AppSettings) => {
  let current = settings;
  setBackendSettings(current);
  return (change: Partial<AppSettings>) => {
    current = { ...current, ...change } as AppSettings;
    setBackendSettings(current);
  };
};

const START = settingsWith({
  app: { start_hidden: false, show_tray_icon: true, history_limit: 5 },
});

describe("a setting the backend refuses", () => {
  test("goes back to the value in effect, and a notice says saving didn't work", async () => {
    mockCommand("changeStartHiddenSetting", async () =>
      err("The window must open while the tray icon is hidden"),
    );
    await renderPage(page(), { settings: START });

    await press(startHidden());

    expect(startHidden().checked).toBe(false);
    expect(raisedNotices()).toEqual([
      `${SAVE_FAILED} | The window must open while the tray icon is hidden`,
    ]);
  });

  test("leaves a change the backend took meanwhile", async () => {
    await renderPage(page(), { settings: START });
    const take = backend(START);
    const refusal = later();
    mockCommand("changeStartHiddenSetting", () => refusal.promise);
    mockCommand("changeShowTrayIconSetting", async (value) => {
      take({ show_tray_icon: value });
      return ok(null);
    });

    await press(startHidden());
    await press(trayIcon());
    refusal.answer(err("not now"));
    await settle();

    expect(startHidden().checked).toBe(false);
    expect(trayIcon().checked).toBe(false);
    expect(raisedNotices()).toEqual([`${SAVE_FAILED} | not now`]);
  });

  test("leaves a change the backend took meanwhile when its command throws", async () => {
    await renderPage(page(), { settings: START });
    const take = backend(START);
    const failure = later();
    mockCommand("changeStartHiddenSetting", () => failure.promise);
    mockCommand("changeShowTrayIconSetting", async (value) => {
      take({ show_tray_icon: value });
      return ok(null);
    });

    await press(startHidden());
    await press(trayIcon());
    failure.fail(new Error("the command is gone"));
    await settle();

    expect(startHidden().checked).toBe(false);
    expect(trayIcon().checked).toBe(false);
    expect(raisedNotices()).toEqual([`${SAVE_FAILED} | the command is gone`]);
  });

  test("leaves a change still on its way to the backend", async () => {
    await renderPage(page(), { settings: START });
    const take = backend(START);
    const refusal = later();
    const tray = later();
    mockCommand("changeStartHiddenSetting", () => refusal.promise);
    mockCommand("changeShowTrayIconSetting", () => tray.promise);

    await press(startHidden());
    await press(trayIcon());
    refusal.answer(err("not now"));
    await settle();

    expect(startHidden().checked).toBe(false);
    expect(trayIcon().checked).toBe(false);

    take({ show_tray_icon: false });
    tray.answer(ok(null));
    await settle();

    expect(startHidden().checked).toBe(false);
    expect(trayIcon().checked).toBe(false);
  });

  test("leaves a newer value of the same setting", async () => {
    await renderPage(page(), { settings: START });
    const take = backend(START);
    const refusal = later();
    let call = 0;
    mockCommand("updateHistoryLimit", async (limit) => {
      call += 1;
      if (call === 1) return refusal.promise;
      take({ history_limit: limit });
      return ok(null);
    });
    const { updateSetting } = useSettingsStore.getState();

    const first = updateSetting("history_limit", 10);
    await updateSetting("history_limit", 20);
    refusal.answer(err("not now"));
    await first;
    await settle();

    expect(useSettingsStore.getState().settings?.history_limit).toBe(20);
  });
});

describe("two values of the same setting in a row", () => {
  test("the last one stays, whichever answer comes first", async () => {
    await renderPage(page(), { settings: START });
    const take = backend(START);
    const answers = [later(), later()];
    let call = 0;
    mockCommand("updateHistoryLimit", (limit) => {
      take({ history_limit: limit });
      call += 1;
      return answers[call - 1].promise;
    });
    const { updateSetting } = useSettingsStore.getState();
    const seen: unknown[] = [];

    const written = [
      updateSetting("history_limit", 10),
      updateSetting("history_limit", 20),
    ];
    const stop = useSettingsStore.subscribe((state) =>
      seen.push(state.settings?.history_limit),
    );
    answers[1].answer(ok(null));
    await settle();
    answers[0].answer(ok(null));
    await Promise.all(written);
    await settle();
    stop();

    expect(new Set(seen)).toEqual(new Set([20]));
    expect(useSettingsStore.getState().settings?.history_limit).toBe(20);
  });
});
