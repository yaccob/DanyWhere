// The applications a profile is used for: DanyWhere itself is offered on
// every system, and where the system lists no others (Windows, Linux) their
// ids can still be typed in.
import { describe, expect, test } from "bun:test";
import type { ApplicationInfo } from "@/bindings";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { ProfileApps } from "./ProfileApps";

const MAIL = "profile_1795300000001";
const NOTES = "profile_1795300000002";

const danywhere: ApplicationInfo = {
  id: "com.yaccob.danywhere",
  name: "DanyWhere",
  running: true,
};
const textEdit: ApplicationInfo = {
  id: "com.apple.TextEdit",
  name: "TextEdit",
  running: false,
};

const show = async (applications: ApplicationInfo[], assigned: string[]) => {
  const settings = settingsWith({
    profiles: [
      { id: MAIL, name: "Mail", apps: assigned },
      { id: NOTES, name: "Notes" },
    ],
  });
  let apps = assigned;
  await renderPage(
    <ProfileApps
      profile={settings.profiles!.find((profile) => profile.id === MAIL)!}
      profiles={settings.profiles!}
      applications={applications}
      displayName={(profile) => profile.name}
      busy={false}
      onChange={(change) => {
        apps = change(apps);
      }}
    />,
    { settings },
  );
  return () => apps;
};

const list = () => document.querySelector<HTMLElement>('[role="combobox"]');
const typing = () => document.querySelectorAll("input").length;

describe("the applications of a profile", () => {
  test("DanyWhere can be chosen where the system lists no other application", async () => {
    const apps = await show([danywhere], []);
    expect(list()).not.toBeNull();
    // The other programs' names are typed in beside it.
    expect(typing()).toBe(1);
    await press(list()!);
    const option = [
      ...document.querySelectorAll<HTMLElement>('[role="option"]'),
    ].find((entry) => entry.textContent?.includes("DanyWhere"));
    expect(option).toBeDefined();
    await press(option!);
    expect(apps()).toEqual(["com.yaccob.danywhere"]);
    expect(rawTextIn()).toEqual([]);
  });

  test("assigned, it goes by its name", async () => {
    await show([danywhere], [danywhere.id]);
    expect(visibleText()).toContain("DanyWhere");
    expect(visibleText()).not.toContain("com.yaccob.danywhere");
  });

  test("where the system lists the applications nothing is typed in", async () => {
    await show([danywhere, textEdit], []);
    expect(list()).not.toBeNull();
    expect(typing()).toBe(0);
  });
});
