// DanyWhere: a word is added while the one before it is still being stored:
// the field takes text all the time and keeps the cursor, every word is
// stored in the order it was entered, and a failed one touches nothing that
// is being typed.
import { describe, expect, test } from "bun:test";
import { act, cleanup, fireEvent, screen } from "@testing-library/react";
import type { AppSettings, Result, WordList } from "@/bindings";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith, wordList } from "@/test/fixtures";
import {
  press,
  raisedNotices,
  renderPage,
  setBackendSettings,
  settle,
  withValue,
} from "@/test/render";
import { CustomWords, ProfileWords } from "./CustomWords";
import { ProfileOverview } from "./profiles/ProfileOverview";
import { WordLists } from "./WordLists";

const WORK = "profile_1795300000001";
const work: Scope = { kind: "profile", id: WORK };
const LIST = "word_list_1795306966443";

/** A backend that takes a while: each write waits until it is let go, and
 * only then is stored. A write that fails stores nothing. */
const slowBackend = () => {
  let stored = settingsWith({
    defaults: { word_lists: [wordList(LIST, "Names")] },
    profiles: [{ id: WORK, name: "Work" }],
    activeProfileId: WORK,
  });
  const waiting: ((stores: boolean) => void)[] = [];
  const write = (change: (now: AppSettings) => AppSettings) =>
    new Promise<Result<null, string>>((answer) =>
      waiting.push((stores) => {
        if (!stores) return answer(err("the disk is full"));
        stored = change(stored);
        setBackendSettings(stored);
        answer(ok(null));
      }),
    );
  const values = () =>
    stored.profiles![0].values as unknown as Record<string, unknown>;
  const mock = () => {
    mockCommand("setProfileValue", (scope, field, value) =>
      write((now) => withValue(now, scope, field, value)),
    );
    mockCommand("setProfileEntry", (scope, field, id, entry) =>
      write((now) => {
        const lists = (
          now.profiles![0].values as unknown as Record<string, WordList[]>
        )[field];
        return withValue(
          now,
          scope,
          field,
          lists.map((list) =>
            list.id === id ? (entry as unknown as WordList) : list,
          ),
        );
      }),
    );
    mockCommand("setProfileApps", (id, apps) =>
      write((now) => ({
        ...now,
        profiles: now.profiles?.map((p) => (p.id === id ? { ...p, apps } : p)),
      })),
    );
  };
  return {
    settings: stored,
    mock,
    values,
    apps: () => stored.profiles![0].apps,
    waiting: () => waiting.length,
    /** The write that waits longest is answered. */
    answer: async (stores = true) => {
      await act(async () => waiting.shift()!(stores));
      await settle();
    },
  };
};

const field = () =>
  screen.getByPlaceholderText(/^Add a word$|\.exe|com\./i) as HTMLInputElement;

/** Types letter by letter, as a person does: a field that takes no text now
 * loses the letter. */
const type = async (text: string) => {
  for (const letter of text) {
    await act(async () => {
      if (field().disabled) return;
      if (document.activeElement !== field()) field().focus();
      fireEvent.change(field(), { target: { value: field().value + letter } });
    });
  }
};
const enter = () =>
  act(async () => {
    if (!field().disabled) fireEvent.keyDown(field(), { key: "Enter" });
  });

const PLACES = [
  {
    name: "the word list",
    ui: <CustomWords />,
    words: (backend: ReturnType<typeof slowBackend>) =>
      backend.values().custom_words,
  },
  {
    name: "a profile's additional words",
    ui: <ProfileWords />,
    words: (backend: ReturnType<typeof slowBackend>) =>
      backend.values().profile_words,
  },
  {
    name: "an additional list",
    ui: <WordLists />,
    words: (backend: ReturnType<typeof slowBackend>) =>
      (backend.values().word_lists as WordList[])[0].words,
  },
];

for (const { name, ui, words } of PLACES) {
  describe(`${name}, while a word is being stored`, () => {
    test("takes every letter, and keeps the cursor", async () => {
      const backend = slowBackend();
      await renderPage(ui, { settings: backend.settings, scope: work });
      backend.mock();
      await type("Eins");
      const input = field();
      await enter();
      expect(backend.waiting()).toBe(1);
      await type("Zwei");
      expect(field().value).toBe("Zwei");
      await backend.answer();
      expect(field().value).toBe("Zwei");
      expect(field() === input && document.activeElement === input).toBe(true);
      expect(words(backend)).toEqual(["Eins"]);
    });

    test("words entered one right after the other are all stored, in their order", async () => {
      const backend = slowBackend();
      await renderPage(ui, { settings: backend.settings, scope: work });
      backend.mock();
      for (const word of ["Eins", "Zwei", "Drei"]) {
        await type(word);
        await enter();
      }
      // One at a time: the backend could finish them in another order.
      expect(backend.waiting()).toBe(1);
      await backend.answer();
      await backend.answer();
      await backend.answer();
      expect(backend.waiting()).toBe(0);
      expect(words(backend)).toEqual(["Eins", "Zwei", "Drei"]);
      expect(raisedNotices()).toEqual([]);
    });

    test("a word that can't be stored leaves what is being typed, and the next one is stored", async () => {
      const backend = slowBackend();
      await renderPage(ui, { settings: backend.settings, scope: work });
      backend.mock();
      await type("Eins");
      await enter();
      await type("Zwe");
      await backend.answer(false);
      expect(raisedNotices().length).toBe(1);
      expect(field().value).toBe("Zwe");
      await type("i");
      await enter();
      await backend.answer();
      expect(words(backend)).toEqual(["Zwei"]);
    });
  });
}

test("the same word entered twice at once is stored once", async () => {
  for (const { ui, words } of PLACES) {
    const backend = slowBackend();
    const { unmount } = await renderPage(ui, {
      settings: backend.settings,
      scope: work,
    });
    backend.mock();
    await type("Eins");
    await enter();
    await type("Eins");
    await enter();
    while (backend.waiting() > 0) await backend.answer();
    expect(words(backend)).toEqual(["Eins"]);
    await act(async () => {
      fireEvent.change(field(), { target: { value: "" } });
    });
    unmount();
  }
});

test("a list renamed while a word is being stored keeps the word", async () => {
  const backend = slowBackend();
  await renderPage(<WordLists />, { settings: backend.settings, scope: work });
  backend.mock();
  await act(async () => {
    fireEvent.change(screen.getByDisplayValue("Names"), {
      target: { value: "Clients" },
    });
  });
  await type("Eins");
  await enter();
  const rename = screen.getByRole("button", { name: "Rename" });
  // Its button waits; whatever comes through builds on what is stored.
  if (!(rename as HTMLButtonElement).disabled) await press(rename);
  while (backend.waiting() > 0) await backend.answer();
  await press(screen.getByRole("button", { name: "Rename" }));
  while (backend.waiting() > 0) await backend.answer();
  expect(backend.values().word_lists).toEqual([
    { id: LIST, name: "Clients", words: ["Eins"] },
  ]);
});

test("a new list's name: letters typed while it is being stored stay, and Enter twice makes one list", async () => {
  const backend = slowBackend();
  await renderPage(<WordLists />, { settings: backend.settings, scope: work });
  backend.mock();
  await press(screen.getByRole("button", { name: "New List" }));
  const name = () =>
    screen.getByPlaceholderText(/list name/i) as HTMLInputElement;
  const typeName = (value: string) =>
    act(async () => {
      fireEvent.change(name(), { target: { value } });
    });
  const enterName = () =>
    act(async () => {
      fireEvent.keyDown(name(), { key: "Enter" });
    });
  await typeName("Clients");
  await enterName();
  await enterName();
  expect(callsOf("setProfileEntry").length).toBe(1);
  await typeName("Clients and");
  await backend.answer(false);
  expect(name().value).toBe("Clients and");
  // Nor does the form close over them once the list is there.
  await enterName();
  await typeName("Clients and more");
  await backend.answer();
  expect(name().value).toBe("Clients and more");
});

test("applications by their ids: the field takes text while one is being stored, and both are kept", async () => {
  mockCommand("listApplications", async () => []);
  const backend = slowBackend();
  await renderPage(<ProfileOverview profileId={WORK} />, {
    settings: backend.settings,
  });
  backend.mock();
  const add = () => press(screen.getByRole("button", { name: "Add" }));
  await type("com.example.one");
  await add();
  await type("com.example.two");
  expect(field().value).toBe("com.example.two");
  await add();
  while (backend.waiting() > 0) await backend.answer();
  expect(backend.apps()).toEqual(["com.example.one", "com.example.two"]);
});

test("the named lists are the defaults' on the defaults' page and the profile's on a profile's", async () => {
  const { settings } = slowBackend();
  await renderPage(<WordLists />, { settings, scope: DEFAULTS_SCOPE });
  expect(document.body.textContent).toContain(
    "Named lists of the defaults to switch on in addition, e.g. one per topic. One at a time.",
  );
  expect(document.body.textContent).not.toContain("this profile");
  cleanup();
  await renderPage(<WordLists />, { settings, scope: work });
  expect(document.body.textContent).toContain("Named lists of this profile");
});
