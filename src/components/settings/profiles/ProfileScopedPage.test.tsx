// DanyWhere: "Page to Defaults" on a profile's Workflow page skips values
// that are hidden on this computer (such as clamshell_microphone off a
// laptop Mac) so the button never points at an invisible row or wipes a
// setting kept for another machine.
import { describe, expect, test } from "bun:test";
import { act, cleanup, screen } from "@testing-library/react";
import { ProfileScopedPage } from "./ProfileScopedPage";
import { callsOf } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { setLaptop } from "@/test/laptop";
import { press, renderPage } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";

const WORK = "profile_1795300000001";

describe("Page to Defaults with a hidden clamshell microphone", () => {
  test("disabled when clamshell_microphone is the only own value off a laptop Mac", async () => {
    for (const os of ["windows", "linux", "macos"] as const) {
      cleanup();
      setOsType(os);
      setLaptop(false);
      await renderPage(
        <ProfileScopedPage profileId={WORK} page="workflow">
          <div />
        </ProfileScopedPage>,
        {
          settings: settingsWith({
            profiles: [
              {
                id: WORK,
                name: "Work",
                own: ["clamshell_microphone"],
                values: { clamshell_microphone: "Desk Mic" },
              },
            ],
          }),
        },
      );
      await act(async () => {});
      const reset = screen.getByRole("button", {
        name: "Page to Defaults",
      }) as HTMLButtonElement;
      expect(reset.disabled).toBe(true);
    }
  });

  test("resets only visible own values and leaves clamshell_microphone untouched", async () => {
    setOsType("windows");
    await renderPage(
      <ProfileScopedPage profileId={WORK} page="workflow">
        <div />
      </ProfileScopedPage>,
      {
        settings: settingsWith({
          profiles: [
            {
              id: WORK,
              name: "Work",
              own: ["clamshell_microphone", "paste_method"],
              values: {
                clamshell_microphone: "Desk Mic",
                paste_method: "none",
              },
            },
          ],
        }),
      },
    );
    await press(screen.getByRole("button", { name: "Page to Defaults" }));
    expect(callsOf("resetProfileValues")).toEqual([
      [WORK, ["paste_method"], []],
    ]);
  });

  test("enabled and resets clamshell_microphone on a laptop Mac", async () => {
    setOsType("macos");
    setLaptop(true);
    await renderPage(
      <ProfileScopedPage profileId={WORK} page="workflow">
        <div />
      </ProfileScopedPage>,
      {
        settings: settingsWith({
          profiles: [
            {
              id: WORK,
              name: "Work",
              own: ["clamshell_microphone"],
              values: { clamshell_microphone: "Desk Mic" },
            },
          ],
        }),
      },
    );
    await act(async () => {});
    const reset = screen.getByRole("button", {
      name: "Page to Defaults",
    }) as HTMLButtonElement;
    expect(reset.disabled).toBe(false);
    await press(reset);
    expect(callsOf("resetProfileValues")).toEqual([
      [WORK, ["clamshell_microphone"], []],
    ]);
  });
});
