// DanyWhere: the switch "Live Preview with Any Speech Model" on Advanced,
// under the overlay's style (sidecar
// qa/2026-12-07_0015_auftrag-live-vorschau-ueber-sharplight-einbauen.md). A
// second, streaming model shows a dictation's words in the Live overlay
// beside whatever speech model writes the text. The row belongs to the Live
// overlay, is a profile value, and says why the preview shows no words when
// it can't: a switch that does nothing without a word is worse than none.
import { describe, expect, test } from "bun:test";
import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { PreviewUnavailable } from "@/bindings";
import { AdvancedSettings } from "./advanced/AdvancedSettings";
import { LivePreviewBesideModel } from "./LivePreviewBesideModel";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { callsOf, mockCommand } from "@/test/bindings-mock";
import { settingsWith, type SettingsSpec } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";

const WORK = "profile_1795300000001";

const TITLE = "Live Preview with Any Speech Model";
const ABOUT =
  "Shows your words in the Live overlay while you talk, whatever speech model you chose. A second model, Nemotron Streaming 3.5, listens along for the preview only; the inserted text still comes from your speech model. For dictations in German and English. Uses about 1 GB of memory while you dictate.";
const NEEDS_MODEL =
  "Needs the speech model Nemotron Streaming 3.5: download it under Models.";
const PREPARING =
  "DanyWhere is preparing the preview for this computer. Until it is done, the overlay shows no words.";
const NOT_HERE = "Not possible on this computer.";
const OTHER_LANGUAGE =
  "Not yet for the language chosen here: German and English only so far.";

/** The Advanced page with the Live overlay, unless `spec` says otherwise. */
const renderAdvanced = (
  spec: SettingsSpec = {},
  scope: Scope = DEFAULTS_SCOPE,
) =>
  renderPage(<AdvancedSettings />, {
    settings: settingsWith({
      ...spec,
      defaults: { overlay_style: "live", ...spec.defaults },
    }),
    scope,
    acceptWrites: true,
  });

/** What the backend answers when the row asks why the preview can't run. */
const unavailable = (reason: PreviewUnavailable | null) =>
  mockCommand("getLivePreviewUnavailable", async () => reason);

const theSwitch = () =>
  screen.getByRole("checkbox", { name: TITLE }) as HTMLInputElement;

/** The writes of the setting, as (scope, value). */
const writes = () =>
  callsOf("setProfileValue")
    .filter(([, field]) => field === "live_preview_beside_model")
    .map(([scope, , value]) => [scope, value]);

describe("the preview beside any speech model, on Advanced", () => {
  test("is a switch under the Live overlay, off as it comes", async () => {
    await renderAdvanced();
    expect(visibleText()).toContain(TITLE);
    expect(theSwitch().checked).toBe(false);
    // Its description, behind the row's info button, says what it costs
    // and what it is for.
    const row = screen.getByText(TITLE).closest<HTMLElement>(".px-4");
    const info = within(row!).getByRole("button", {
      name: "More information",
    });
    await act(async () => {
      fireEvent.pointerDown(info);
    });
    expect(screen.getByRole("tooltip").textContent).toContain(ABOUT);
    expect(rawTextIn()).toEqual([]);
  });

  test("is not there with another overlay: no one would see its words", async () => {
    for (const style of ["minimal", "none"] as const) {
      const page = await renderAdvanced({ defaults: { overlay_style: style } });
      expect(visibleText().includes(TITLE)).toBe(false);
      page.unmount();
    }
  });

  test("switches the page's scope, the defaults or a profile", async () => {
    const page = await renderAdvanced();
    await press(theSwitch());
    expect(writes()).toEqual([[DEFAULTS_SCOPE, true]]);
    expect(theSwitch().checked).toBe(true);
    page.unmount();

    await renderAdvanced(
      { profiles: [{ id: WORK, name: "Work" }] },
      { kind: "profile", id: WORK },
    );
    await press(theSwitch());
    const written = writes();
    expect(written[written.length - 1]).toEqual([
      { kind: "profile", id: WORK },
      true,
    ]);
  });

  test("asks about the languages of its page, not the ones in use", async () => {
    unavailable(null);
    await renderAdvanced({
      defaults: { selected_language: "auto", spoken_languages: ["de", "en"] },
    });
    const asked = callsOf("getLivePreviewUnavailable");
    expect(asked[asked.length - 1]).toEqual(["auto", ["de", "en"]]);
  });

  test("says that the model is missing, and stays switchable", async () => {
    unavailable("no_model");
    await renderAdvanced();
    expect(visibleText()).toContain(NEEDS_MODEL);
    // It works once the model is there: switching it on now is fine.
    expect(theSwitch().disabled).toBe(false);
  });

  test("says that it is being prepared, once it is switched on", async () => {
    unavailable("not_prepared");
    await renderAdvanced({ defaults: { live_preview_beside_model: true } });
    expect(visibleText()).toContain(PREPARING);
    expect(theSwitch().disabled).toBe(false);
  });

  test("says nothing about preparing while it is off: nothing is prepared then", async () => {
    unavailable("not_prepared");
    await renderAdvanced();
    expect(visibleText().includes(PREPARING)).toBe(false);
    expect(theSwitch().disabled).toBe(false);
  });

  test("asks again until the preparation is done", async () => {
    let asked = 0;
    mockCommand("getLivePreviewUnavailable", async () => {
      asked += 1;
      return asked < 3 ? "not_prepared" : null;
    });
    await renderPage(
      <LivePreviewBesideModel descriptionMode="inline" recheckMs={10} />,
      {
        settings: settingsWith({
          defaults: { overlay_style: "live", live_preview_beside_model: true },
        }),
        scope: DEFAULTS_SCOPE,
        acceptWrites: true,
      },
    );
    expect(visibleText()).toContain(PREPARING);
    await waitFor(() => expect(visibleText().includes(PREPARING)).toBe(false));
    expect(visibleText()).toContain(ABOUT);
    // Done: it stops asking.
    const afterwards = asked;
    await new Promise((resolve) => setTimeout(resolve, 60));
    expect(asked).toBe(afterwards);
  });

  test("says that the page's language gets no preview yet", async () => {
    unavailable("other_language");
    await renderAdvanced({ defaults: { selected_language: "es" } });
    expect(visibleText()).toContain(OTHER_LANGUAGE);
    expect(theSwitch().disabled).toBe(false);
  });

  test("can't be switched on where the computer or the build has no helper", async () => {
    for (const reason of [
      "not_this_computer",
      "no_helper",
      "failing",
    ] as const) {
      unavailable(reason);
      const page = await renderAdvanced();
      expect(visibleText()).toContain(NOT_HERE);
      expect(theSwitch().disabled).toBe(true);
      page.unmount();
    }
  });

  test("can always be switched off", async () => {
    unavailable("no_helper");
    await renderAdvanced({ defaults: { live_preview_beside_model: true } });
    expect(theSwitch().checked).toBe(true);
    expect(theSwitch().disabled).toBe(false);
    await press(theSwitch());
    expect(writes()).toEqual([[DEFAULTS_SCOPE, false]]);
  });

  test("shows no reason while the preview can run", async () => {
    unavailable(null);
    await renderAdvanced({ defaults: { live_preview_beside_model: true } });
    for (const reason of [NEEDS_MODEL, PREPARING, NOT_HERE, OTHER_LANGUAGE]) {
      expect(visibleText().includes(reason)).toBe(false);
    }
  });

  test("reads in German", async () => {
    await switchTestLanguage("de");
    unavailable("other_language");
    await renderAdvanced();
    expect(visibleText()).toContain("Live-Vorschau mit jedem Sprachmodell");
    expect(visibleText()).toContain(
      "Für die hier gewählte Sprache noch nicht: bisher nur Deutsch und Englisch.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});
