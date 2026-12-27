// DanyWhere: prompts deleted and changed, word lists deleted and words typed
// for them in one window, at random, with the search of the settings and
// other pages in between: each "Undo" brings back what its notice names and
// nothing else, and once all are pressed nothing is missing, not even a word
// that was typed and not added.
import { expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import type { DeletedWordList, WordList } from "@/bindings";
import SettingsWindow from "@/SettingsWindow";
import type { NavLocation } from "@/lib/navigation";
import { openLocation } from "@/stores/navigationRequestStore";
import { useScopedDrafts } from "@/stores/scopedDraftStore";
import { usePromptUndoStore } from "@/stores/promptUndoStore";
import { useWordListUndoStore } from "@/stores/wordListUndoStore";
import { mockCommand, ok } from "@/test/bindings-mock";
import { wordList } from "@/test/fixtures";
import { promptBackend, withoutHurry } from "@/test/promptBackend";
import { press, renderPage, settle, withValue } from "@/test/render";
import { DEFAULTS_SCOPE, scopeValues } from "@/lib/profileScope";
import { rawTextIn } from "@/test/visible";
import { asWindow } from "@/test/windows";

const LIBRARY = [1, 2, 3].map((n) => ({
  id: `prompt_${n}`,
  name: `Prompt ${n}`,
  prompt: `Text ${n}.`,
}));
const LISTS = [1, 2, 3].map((n) => ({
  ...wordList(`word_list_${n}`, `List ${n}`),
  words: [`word ${n}`],
}));
const PROMPTS: NavLocation = { kind: "defaults", page: "postprocessing" };
const WORDS: NavLocation = { kind: "defaults", page: "advanced" };
const ELSEWHERE: NavLocation = { kind: "about" };

/** Random numbers from a fixed seed. */
const numbers = (seed: number) => (below: number) => {
  seed = (Math.imul(seed, 1_103_515_245) + 12_345) & 0x7fffffff;
  return (seed >>> 8) % below;
};

const show = async (place: NavLocation) => {
  await act(async () => openLocation(place));
  await settle();
};
const named = (name: string | RegExp) =>
  screen.queryAllByRole("button", { name });
const search = () =>
  screen.getByRole<HTMLInputElement>("combobox", { name: "Search" });
const listField = () =>
  within(
    document.querySelector<HTMLElement>("[data-word-lists]")!,
  ).queryByPlaceholderText<HTMLInputElement>("Add a word");
const type = (field: HTMLElement, value: string) =>
  act(async () => {
    fireEvent.change(field, { target: { value } });
  });
const noTime = <T extends { expiresAt: number }>(notices: T[]) => {
  const later = Date.now() + 600_000;
  return notices.map((notice, at) => ({ ...notice, expiresAt: later + at }));
};

test("whatever is taken back in one window, nothing else changes and nothing is lost", async () => {
  const below = numbers(719);
  const backend = promptBackend(LIBRARY, [{ id: "profile_1", name: "Work" }]);
  backend.change((s) => withValue(s, DEFAULTS_SCOPE, "word_lists", LISTS));
  const lists = () =>
    (scopeValues(backend.settings() as never, DEFAULTS_SCOPE)?.word_lists ??
      []) as WordList[];
  const store = (next: WordList[]) =>
    backend.change((s) => withValue(s, DEFAULTS_SCOPE, "word_lists", next));
  asWindow("settings");
  await renderPage(<SettingsWindow />, { settings: backend.settings() });
  backend.answer();
  mockCommand("deleteWordList", async (scope, id) => {
    const list = lists().find((one) => one.id === id)!;
    store(lists().filter((one) => one !== list));
    const deleted: DeletedWordList = {
      scope,
      list,
      order: [],
      followed: false,
      active: false,
      active_own: false,
      off_in: [],
    };
    return ok(deleted);
  });
  mockCommand("restoreWordList", async ({ list }) => {
    const back = [...lists(), list];
    store(back.sort((a, b) => a.id.localeCompare(b.id)));
    return ok(null);
  });
  const stop = withoutHurry();
  /** The word typed last for each list. */
  let typed: Record<string, string> = {};
  const wrong: string[] = [];
  let [undone, searched] = [0, 0];

  const names = () => [
    ...backend.library().map(({ id, prompt }) => `${id}: ${prompt}`),
    ...lists().map(({ id }) => id),
  ];
  const undo = async (said: string[]) => {
    const all = named("Undo");
    const button = all[below(all.length)];
    const notice = button.closest('[role="status"]')!.textContent!;
    said.push(`undo ${notice}`);
    const before = names();
    const searchedFor = search().value;
    await press(button);
    undone += 1;
    const now = names();
    const changed = [
      ...now.filter((one) => !before.includes(one)),
      ...before.filter((one) => !now.includes(one)),
    ];
    const what = /(Prompt|List) (\d)/.exec(notice)!;
    const id = `${what[1] === "List" ? "word_list" : "prompt"}_${what[2]}`;
    if (!changed.length || changed.some((one) => one.split(":")[0] !== id))
      wrong.push(`${said.join("; ")}: ${changed.join(", ")}`);
    if (search().value !== searchedFor)
      wrong.push(`${said.join("; ")}: the search is another`);
  };

  for (let run = 0; run < 2; run += 1) {
    const said: string[] = [];
    typed = {};
    for (let step = 0; step < 14; step += 1) {
      const what = below(8);
      if (what === 0) await show([PROMPTS, WORDS, ELSEWHERE][below(3)]);
      else if (what === 1) {
        await act(async () => {
          fireEvent.keyDown(window, { key: "f", code: "KeyF", ctrlKey: true });
        });
        await type(search(), ["", "sound", "zzz"][below(3)]);
        searched += 1;
      } else if (what <= 3 && backend.library().length > 1) {
        await show(PROMPTS);
        const pencils = named(/^Edit “/);
        const pencil = pencils[below(pencils.length)];
        if (pencil.getAttribute("aria-expanded") !== "true")
          await press(pencil);
        if (what === 2) await press(named("Delete Prompt")[0]);
        else {
          await type(
            document.querySelector("textarea")!,
            `Run ${run}, step ${step}.`,
          );
          await press(named("Update Prompt")[0]);
        }
        said.push(what === 2 ? "delete a prompt" : "change a prompt");
      } else if (what <= 5 && lists().length > 0) {
        await show(WORDS);
        if (what === 4) {
          const word = `typed ${run} ${step}`;
          await type(listField()!, word);
          const name = screen.getByRole("combobox", {
            name: "Additional Lists",
          }).textContent!;
          typed[name.replace("List ", "word_list_")] = word;
          said.push(`type for ${name}`);
        } else {
          await press(named("Delete List")[0]);
          said.push("delete a list");
        }
      } else if (named("Undo").length > 0) await undo(said);
      useWordListUndoStore.setState(({ notices }) => ({
        notices: noTime(notices),
      }));
    }
    expect(rawTextIn()).toEqual([]);
    while (named("Undo").length > 0) await undo(said);
    const [got, want] = [
      [backend.library(), lists()],
      [LIBRARY, LISTS],
    ].map((one) => JSON.stringify(one));
    if (got !== want) wrong.push(`${said.join("; ")}\n  ${got}`);
    const drafts = useScopedDrafts.getState().drafts.defaults ?? {};
    for (const [id, word] of Object.entries(typed))
      if (drafts[`word_lists/word/${id}`]?.value !== word)
        wrong.push(`${said.join("; ")}: “${word}” of ${id} is gone`);
    useScopedDrafts.setState({ drafts: {} });
    usePromptUndoStore.setState({ notices: [] });
  }
  stop();
  expect(wrong).toEqual([]);
  expect(undone).toBeGreaterThan(8);
  expect(searched).toBeGreaterThan(0);
}, 120_000);
