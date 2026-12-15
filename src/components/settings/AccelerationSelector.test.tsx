// DanyWhere: Debug › Hardware Acceleration. Since the user's 358 b the row
// offers only "Auto" and "CPU": a particular graphics card can no longer be
// chosen, for the transcription worker and the Sharplight helper alike. A
// card chosen before is read as "Auto" by the backend
// (`danywhere_core::settings`), so the page never meets one.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import type { TranscribeAcceleratorSetting } from "@/bindings";
import { AccelerationSelector } from "./AccelerationSelector";
import { callsOf, commandCalls, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
import { rawTextIn } from "@/test/visible";

const AUTO = "Auto";
const CPU = "CPU";

const renderRow = (
  accelerator: TranscribeAcceleratorSetting,
  offered: string[] = ["auto", "cpu"],
) => {
  mockCommand("getAvailableAccelerators", async () => ({
    transcribe: offered,
  }));
  mockCommand("changeTranscribeAcceleratorSetting", async () => ok(null));
  return renderPage(<AccelerationSelector />, {
    settings: settingsWith({ app: { transcribe_accelerator: accelerator } }),
  });
};

/** The dropdown's button, which shows the chosen value. */
const trigger = () =>
  screen
    .getAllByRole("button")
    .find((button) => button.hasAttribute("aria-expanded"))!;

/** The names in the open list. */
const optionNames = () =>
  screen
    .getAllByRole("button")
    .filter((button) => !button.hasAttribute("aria-expanded"))
    .map((button) => button.textContent?.trim())
    .filter(Boolean);

describe("Hardware Acceleration: only Auto and CPU", () => {
  test("the list offers Auto and CPU, nothing else", async () => {
    await renderRow("auto");
    expect(trigger().textContent).toContain(AUTO);
    await press(trigger());
    expect(optionNames()).toEqual([AUTO, CPU]);
    expect(rawTextIn()).toEqual([]);
  });

  test("CPU stored shows CPU", async () => {
    await renderRow("cpu");
    expect(trigger().textContent).toContain(CPU);
  });

  test("where the GPU can't be used, only CPU is offered", async () => {
    await renderRow("cpu", ["cpu"]);
    await press(trigger());
    expect(optionNames()).toEqual([CPU]);
  });

  test("choosing CPU sends the accelerator and nothing about a card", async () => {
    await renderRow("auto");
    await press(trigger());
    await press(screen.getByRole("button", { name: CPU }));
    expect(callsOf("changeTranscribeAcceleratorSetting")).toEqual([["cpu"]]);
    expect(
      commandCalls()
        .map((call) => call.command)
        .filter((name) => /gpu/i.test(name)),
    ).toEqual([]);
  });

  test("choosing Auto again sends auto", async () => {
    await renderRow("cpu");
    await press(trigger());
    await press(screen.getByRole("button", { name: AUTO }));
    expect(callsOf("changeTranscribeAcceleratorSetting")).toEqual([["auto"]]);
  });

  test("Auto follows the app's language", async () => {
    await switchTestLanguage("de");
    await renderRow("auto");
    await press(trigger());
    expect(optionNames()).toEqual(["Automatisch", CPU]);
  });
});
