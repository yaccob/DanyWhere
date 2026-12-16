// DanyWhere: the switch that raises the microphone's input level while a
// dictation records (`raise_microphone_level`), beside "Mute While
// Recording" in the card Sound of the page General, a profile value as that
// one is.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import { GeneralSettings } from "./general/GeneralSettings";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { callsOf } from "@/test/bindings-mock";
import { settingsWith, type SettingsSpec } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
import { rawTextIn, visibleTexts } from "@/test/visible";

const WORK = "profile_1795300000001";
const TITLE = "Raise Microphone Level";
const MUTE = "Mute While Recording";
const DESCRIPTION =
  "When a dictation starts, raises the input level of its microphone to 75 % where it is lower and can be set, and puts it back afterwards. Other programs hear the change too, such as the other side of a call.";

const renderGeneral = (
  spec: SettingsSpec = {},
  scope: Scope = DEFAULTS_SCOPE,
) =>
  renderPage(<GeneralSettings />, {
    settings: settingsWith(spec),
    scope,
    acceptWrites: true,
  });

const theSwitch = () =>
  screen.getByRole("checkbox", { name: TITLE }) as HTMLInputElement;

/** The writes of the setting, as (scope, value). */
const writes = () =>
  callsOf("setProfileValue")
    .filter(([, field]) => field === "raise_microphone_level")
    .map(([scope, , value]) => [scope, value]);

describe("the switch that raises the microphone's level", () => {
  test("stands right after Mute While Recording, off out of the box", async () => {
    await renderGeneral();
    const texts = visibleTexts();
    expect(texts.indexOf(TITLE)).toBe(texts.indexOf(MUTE) + 1);
    expect(theSwitch().checked).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  test("says that other programs hear the change too", async () => {
    await renderGeneral();
    const row = screen.getByText(TITLE).parentElement as HTMLElement;
    await act(async () => {
      fireEvent.pointerDown(
        within(row).getByRole("button", { name: `More information ${TITLE}` }),
      );
    });
    expect(screen.getByRole("tooltip").textContent).toContain(DESCRIPTION);
  });

  test("writes the defaults' value, or the profile's own", async () => {
    await renderGeneral();
    await press(theSwitch());
    expect(writes()).toEqual([[DEFAULTS_SCOPE, true]]);
  });

  test("a profile with its own value shows and writes that one", async () => {
    await renderGeneral(
      {
        profiles: [
          {
            id: WORK,
            name: "Work",
            values: { raise_microphone_level: true },
            own: ["raise_microphone_level"],
          },
        ],
      },
      { kind: "profile", id: WORK },
    );
    expect(theSwitch().checked).toBe(true);
    await press(theSwitch());
    expect(writes()).toEqual([[{ kind: "profile", id: WORK }, false]]);
  });

  test("speaks German in German", async () => {
    switchTestLanguage("de");
    await renderGeneral();
    expect(
      screen.getByRole("checkbox", { name: "Mikrofonpegel anheben" }),
    ).toBeDefined();
    expect(rawTextIn()).toEqual([]);
  });
});
