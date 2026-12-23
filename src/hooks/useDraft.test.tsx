// DanyWhere: a field being typed in keeps its text and its caret while the
// stored value changes elsewhere (another window, the tray, the backend
// itself); left alone, it shows what is stored (`useDraft`).
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import { PostProcessTimeout } from "@/components/settings/PostProcessTimeouts";
import { ApiKeyField } from "@/components/settings/PostProcessingSettingsApi/ApiKeyField";
import { SettingsScopeProvider } from "@/components/settings/profiles/scope/SettingsScope";
import { WordLists } from "@/components/settings/WordLists";
import { useSettingsStore } from "@/stores/settingsStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith, wordList } from "@/test/fixtures";
import { press, renderPage, setBackendSettings, settle } from "@/test/render";
import { expectSame } from "@/test/same";

const LIST = "word_list_1795306966443";

const withSeconds = (seconds: number) =>
  settingsWith({ app: { post_process_timeout_secs: seconds } });
const withList = (name: string) =>
  settingsWith({ defaults: { word_lists: [wordList(LIST, name)] } });

/** The settings change elsewhere, and this window reads them again. */
const changedElsewhere = async (settings: ReturnType<typeof settingsWith>) => {
  setBackendSettings(settings);
  await act(async () => {
    await useSettingsStore.getState().refreshSettings();
  });
};

const field = () => screen.getByRole("textbox") as HTMLInputElement;

const type = (value: string) =>
  act(async () => {
    field().focus();
    fireEvent.change(field(), { target: { value } });
  });

describe("a field that stores when it is left", () => {
  test("keeps what is being typed, and its caret, when its value changes elsewhere", async () => {
    await renderPage(<PostProcessTimeout />, { settings: withSeconds(60) });
    const input = field();
    await type("125");
    input.setSelectionRange(2, 2);

    await changedElsewhere(withSeconds(90));

    expect(field().value).toBe("125");
    expect(field().selectionStart).toBe(2);
    expectSame(document.activeElement, input);
    // What was typed counts once the field is left.
    await act(async () => fireEvent.blur(input));
    await settle();
    expect(callsOf("changePostProcessTimeoutSetting")).toEqual([[125]]);
  });

  test("shows a value changed elsewhere while nobody types in it", async () => {
    await renderPage(<PostProcessTimeout />, { settings: withSeconds(60) });
    await changedElsewhere(withSeconds(90));
    expect(field().value).toBe("90");
  });

  test("follows again once it was left", async () => {
    await renderPage(<PostProcessTimeout />, { settings: withSeconds(60) });
    await type("60");
    await act(async () => fireEvent.blur(field()));
    await changedElsewhere(withSeconds(90));
    expect(field().value).toBe("90");
  });
});

describe("a word list's name", () => {
  const name = () => screen.getByDisplayValue(/Namen/) as HTMLInputElement;

  test("stays as typed when the list gets another name elsewhere", async () => {
    await renderPage(<WordLists />, { settings: withList("Namen") });
    await act(async () => {
      fireEvent.change(name(), { target: { value: "Namen der Kunden" } });
    });
    await changedElsewhere(withList("Namen alt"));
    expect(name().value).toBe("Namen der Kunden");
  });

  test("follows a name given elsewhere while nobody types one", async () => {
    await renderPage(<WordLists />, { settings: withList("Namen") });
    await changedElsewhere(withList("Namen neu"));
    expect(name().value).toBe("Namen neu");
  });

  test("shows the name as stored after a rename, and follows again", async () => {
    await renderPage(<WordLists />, { settings: withList("Namen") });
    mockCommand("renameWordList", async (_id, name) => {
      setBackendSettings(withList(name));
      return ok(null);
    });
    const input = name();
    await act(async () => {
      fireEvent.change(input, { target: { value: "Kunden " } });
    });
    await press(screen.getByRole("button", { name: "Rename" }));
    expect(input.value).toBe("Kunden");
    await changedElsewhere(withList("Firmen"));
    expect(input.value).toBe("Firmen");
  });
});

test("an API key typed on one profile's page never shows on another's", async () => {
  const given: [string, string][] = [];
  const page = (id: string) => (
    <SettingsScopeProvider scope={{ kind: "profile", id }}>
      <ApiKeyField
        value=""
        onBlur={(value) => given.push([id, value])}
        disabled={false}
      />
    </SettingsScopeProvider>
  );
  const { rerender } = await renderPage(page("work"), {
    settings: settingsWith({}),
  });
  const key = () => document.querySelector("input")!;
  const leave = () => act(async () => key().blur());
  await act(async () => {
    key().focus();
    fireEvent.change(key(), { target: { value: "sk-work" } });
  });
  await leave();
  // The settings don't say yet that the first profile has a key.
  await act(async () => rerender(page("home")));
  expect(key().value).toBe("");
  await act(async () => key().focus());
  await leave();
  expect(given).toEqual([
    ["work", "sk-work"],
    ["home", ""],
  ]);
});
