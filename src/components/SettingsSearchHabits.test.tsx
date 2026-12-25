// DanyWhere: the search in the settings as one goes on using it: the hit
// chosen stays the chosen one, and an input method keeps its Escape.
import { afterEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import SettingsWindow from "@/SettingsWindow";
import { useKeyLabelsStore } from "@/stores/keyLabelsStore";
import { settingsWith } from "@/test/fixtures";
import { renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { asWindow, playBackend, type Backend } from "@/test/windows";

let backend: Backend;
afterEach(() => backend.stop());

const start = async (profiles: { id: string; name: string }[] = []) => {
  asWindow("settings");
  setOsType("linux");
  backend = await playBackend();
  await renderPage(<SettingsWindow />, {
    settings: settingsWith({ profiles }),
  });
  await settle();
};
const field = () =>
  screen.getByRole("combobox", { name: "Search" }) as HTMLInputElement;
const type = async (value: string) => {
  await act(async () => {
    field().focus();
    fireEvent.change(field(), { target: { value } });
  });
  await settle();
};
const key = async (init: KeyboardEventInit) => {
  await act(async () => {
    fireEvent.keyDown(field(), init);
  });
  await settle();
};
const chosen = () =>
  screen
    .queryAllByRole("option")
    .filter((one) => one.getAttribute("aria-selected") === "true")
    .map((one) => one.getAttribute("data-hit"));

describe("the search in the settings, used further", () => {
  test("the profile chosen stays chosen, whose settings now show", async () => {
    await start([{ id: "work", name: "Profile Work" }]);
    await type("profile");
    for (let i = 0; i < 40 && chosen()[0] !== "profile:work"; i++)
      await key({ key: "ArrowDown" });
    expect(chosen()).toEqual(["profile:work"]);
    await key({ key: "Enter" });
    expect(chosen()).toEqual(["profile:work"]);
  });

  test("its key goes by the letter, whatever another key is called here", async () => {
    useKeyLabelsStore.setState({ labels: { f: "U" } });
    try {
      await start();
      expect(document.querySelectorAll('[title="Search (Ctrl+F)"]').length).toBe(
        1,
      );
    } finally {
      useKeyLabelsStore.setState({ labels: {} });
    }
  });

  test("Escape that ends an input method's word leaves what is typed", async () => {
    await start();
    await type("theme");
    await key({ key: "Escape", isComposing: true });
    expect(field().value).toBe("theme");
    await key({ key: "Escape", keyCode: 229 });
    expect(field().value).toBe("theme");
    await key({ key: "Escape" });
    expect(field().value).toBe("");
  });
});
