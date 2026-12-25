// DanyWhere: a prompt deleted or updated, and a draft of one discarded, come
// back with "Undo" for ten seconds, on every page of the settings window; a
// draft that wasn't discarded stays, on every profile's page, as the library
// is every profile's. What
// comes back is the backend's (`prompt_library/taken_back.rs`, tested
// there); here: what the window asks it for, and what it keeps itself.
import { afterEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import SettingsWindow from "@/SettingsWindow";
import type { NavLocation } from "@/lib/navigation";
import { openLocation } from "@/stores/navigationRequestStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { promptBackend, withoutHurry } from "@/test/promptBackend";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { expectNotSame, expectSame } from "@/test/same";
import { mockIpc } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import { asWindow } from "@/test/windows";

const WORK = "profile_1795300000001";
const HOME = "profile_1795300000002";
const [TIDY, MAIL, SHORT] = [1, 2, 3].map((n) => `prompt_179530000000${n}`);

const defaults: NavLocation = { kind: "defaults", page: "postprocessing" };
const profile = (profileId: string): NavLocation => ({
  kind: "profile",
  profileId,
  page: "postprocessing",
});

const show = async (location: NavLocation) => {
  await act(async () => openLocation(location));
  await settle();
};

let stop = () => {};
afterEach(() => stop());

const start = async (location: NavLocation = defaults) => {
  stop();
  stop = withoutHurry();
  const backend = promptBackend(
    [
      { id: TIDY, name: "Tidy", prompt: "Tidy it up." },
      { id: MAIL, name: "Mail", prompt: "Make an email of it." },
      { id: SHORT, name: "Short", prompt: "Shorten it." },
    ],
    [
      { id: WORK, name: "Work" },
      { id: HOME, name: "Home" },
    ],
  );
  asWindow("settings");
  await renderPage(<SettingsWindow />, { settings: backend.settings() });
  backend.answer();
  await show(location);
  return backend;
};

const button = (name: string) => screen.getByRole("button", { name });
const edit = (name: string) => press(button(`Edit “${name}”`));
const nameField = () =>
  screen.queryByPlaceholderText("Enter prompt name") as HTMLInputElement | null;
const textField = () => document.querySelector("textarea");
const type = (field: HTMLElement | null, value: string) =>
  act(async () => {
    fireEvent.change(field!, { target: { value } });
  });
const undoOf = (words: string) => {
  const notice = screen
    .queryAllByRole("status")
    .find((status) => status.textContent?.includes(words));
  return notice ? within(notice).queryByRole("button", { name: "Undo" }) : null;
};
const undo = async (words: string) => {
  const found = undoOf(words);
  expectNotSame(found, null);
  await press(found!);
};
const rows = () =>
  screen
    .queryAllByRole("button", { name: /^Edit “/ })
    .map((row) => /“(.*)”/.exec(row.getAttribute("aria-label")!)![1]);
const told = () => callsOf("noteUnsavedInput").slice(-1)[0]?.[0];

describe("a deleted prompt", () => {
  test("goes at once, and Undo brings it back to its place", async () => {
    const backend = await start();
    await edit("Mail");
    await press(button("Delete Prompt"));
    expect(rows()).toEqual(["Tidy", "Short"]);
    expect(visibleText()).toContain("Prompt “Mail” deleted.");
    expect(rawTextIn()).toEqual([]);

    await undo("Mail");
    expect(rows()).toEqual(["Tidy", "Mail", "Short"]);
    expect(backend.texts()).toEqual([
      "Tidy it up.",
      "Make an email of it.",
      "Shorten it.",
    ]);
    expectSame(undoOf("Mail"), null);
    // The keyboard goes on from the prompt.
    expectSame(document.activeElement, button("Edit “Mail”"));
  });

  test("that a profile uses is asked about once, as before, and comes back too", async () => {
    await start();
    mockCommand("profilesUsingPrompt", async () => ["Work"]);
    let asked = 0;
    let answer = false;
    mockIpc("plugin:dialog|ask", () => {
      asked += 1;
      return answer;
    });
    await edit("Mail");
    await press(button("Delete Prompt"));
    expect([asked, rows().length]).toEqual([1, 3]);
    expectSame(undoOf("Mail"), null);

    answer = true;
    await press(button("Delete Prompt"));
    expect([asked, rows().length]).toEqual([2, 2]);
    await undo("Mail");
    expect([asked, rows().length]).toEqual([2, 3]);
  });

  for (const [where, elsewhere] of [
    ["another profile", profile(HOME)],
    ["another page", { kind: "defaults", page: "models" }],
    ["a page of the app", { kind: "about" }],
  ] as const)
    test(`comes back from ${where}`, async () => {
      await start(profile(WORK));
      await edit("Tidy");
      await press(button("Delete Prompt"));
      await show(elsewhere);
      await undo("Tidy");
      await show(profile(WORK));
      expect(rows()).toEqual(["Tidy", "Mail", "Short"]);
    });

  test("brings back what was begun for it", async () => {
    await start(profile(WORK));
    await edit("Mail");
    await type(textField(), "A long letter");
    await press(button("Delete Prompt"));
    // Nothing holds a restart up for a prompt that is gone.
    expect(told()).toBe(false);
    await undo("Mail");
    expect(textField()?.value).toBe("A long letter");
    expect(told()).toBe(true);
  });

  test("brings back what was typed on while it was being deleted", async () => {
    const backend = await start();
    await edit("Mail");
    await type(textField(), "A long");
    let answer = () => {};
    mockCommand(
      "deletePostProcessPrompt",
      () =>
        new Promise((done) => {
          answer = () => {
            const [prompt] = backend.library().filter(({ id }) => id === MAIL);
            const library = backend.library().map(({ id }) => id);
            const before = { library, defaults: [], profiles: {} };
            backend.change((now) => ({
              ...now,
              post_process_prompts: now.post_process_prompts?.filter(
                (one) => one !== prompt,
              ),
            }));
            done({ status: "ok", data: { prompt, before } });
          };
        }),
    );
    await press(button("Delete Prompt"));
    await type(textField(), "A long letter");
    await act(async () => answer());
    await settle();
    expect(rows()).toEqual(["Tidy", "Short"]);
    await undo("Mail");
    expect(textField()?.value).toBe("A long letter");
  });

  test("whose settings can't be read again leaves the new prompt's draft alone", async () => {
    await start();
    await press(button("Create New Prompt"));
    await type(textField(), "Rhyme it.");
    await edit("Mail");
    await type(textField(), "A long letter");
    await press(button("Delete Prompt"));
    // Stored, but the window doesn't get to read it.
    mockCommand("restorePostProcessPrompt", async () => ok(null));
    await undo("Mail");
    await press(button("Create New Prompt"));
    expect(textField()?.value).toBe("Rhyme it.");
  });

  test("two of them each have their Undo, and the second knows the first's place", async () => {
    await start();
    for (const name of ["Mail", "Tidy"]) {
      await edit(name);
      await press(button("Delete Prompt"));
    }
    const [[, none], [, earlier]] = callsOf("deletePostProcessPrompt");
    expect(none).toBe(null);
    expect(earlier?.library).toEqual([TIDY, MAIL, SHORT]);
    await undo("Mail");
    await undo("Tidy");
    expect(rows()).toEqual(["Tidy", "Mail", "Short"]);
  });

  test("that couldn't be put back can still be, until its ten seconds are over", async () => {
    const backend = await start();
    await edit("Mail");
    await press(button("Delete Prompt"));
    mockCommand("restorePostProcessPrompt", async () => err("disk full"));
    await undo("Mail");
    expect(raisedNotices()).toHaveLength(1);
    expect(rows()).toEqual(["Tidy", "Short"]);
    backend.answer();
    await undo("Mail");
    expect(rows()).toEqual(["Tidy", "Mail", "Short"]);
  });

  test("that couldn't be deleted is still there, without an Undo", async () => {
    await start();
    mockCommand("deletePostProcessPrompt", async () => err("disk full"));
    await edit("Mail");
    await type(textField(), "A long letter");
    await press(button("Delete Prompt"));
    expect(rows()).toHaveLength(3);
    expect(textField()?.value).toBe("A long letter");
    expectSame(undoOf("Mail"), null);
    expect(raisedNotices()).toHaveLength(1);
  });
});

describe("an updated prompt", () => {
  const update = async (name: string, next: string, text: string) => {
    await edit(name);
    await type(nameField(), next);
    await type(textField(), text);
    await press(button("Update Prompt"));
  };

  test("gets its name and text back, also from another page", async () => {
    const backend = await start();
    await update("Mail", "Letter", "Make a letter of it.");
    expect(rows()).toEqual(["Tidy", "Letter", "Short"]);
    expectSame(textField(), null);
    expect(visibleText()).toContain("Prompt “Letter” updated.");
    await show({ kind: "about" });
    await undo("Letter");
    await show(defaults);
    expect(rows()).toEqual(["Tidy", "Mail", "Short"]);
    expect(backend.texts()[1]).toBe("Make an email of it.");
  });

  test("twice goes back one step at a time", async () => {
    const backend = await start();
    await update("Mail", "Letter", "Make a letter of it.");
    await update("Letter", "Fax", "Make a fax of it.");
    expectSame(undoOf("“Letter” updated"), null);
    await undo("“Fax” updated");
    expect(backend.texts()[1]).toBe("Make a letter of it.");
    await undo("“Letter” updated");
    expect(backend.texts()[1]).toBe("Make an email of it.");
  });

  test("and then deleted comes back whole", async () => {
    const backend = await start();
    await update("Mail", "Letter", "Make a letter of it.");
    await edit("Letter");
    await press(button("Delete Prompt"));
    expectSame(undoOf("updated"), null);
    await undo("“Letter” deleted");
    await undo("“Letter” updated");
    expect(backend.texts()[1]).toBe("Make an email of it.");
    expect(rows()).toEqual(["Tidy", "Mail", "Short"]);
  });

  test("whose Undo failed offers it again", async () => {
    const backend = await start();
    await update("Mail", "Letter", "Make a letter of it.");
    mockCommand("takeBackPromptUpdate", async () => err("disk full"));
    await undo("updated");
    expect(raisedNotices()).toHaveLength(1);
    backend.answer();
    await undo("updated");
    expect(backend.texts()[1]).toBe("Make an email of it.");
  });
});

describe("what is begun in the prompt editor", () => {
  test("stays while another prompt's editor shows", async () => {
    await start();
    await edit("Mail");
    await type(nameField(), "Letter");
    await type(textField(), "Make a letter");
    await edit("Short");
    expect(textField()?.value).toBe("Shorten it.");
    expect(told()).toBe(true);
    await edit("Mail");
    expect(nameField()?.value).toBe("Letter");
    expect(textField()?.value).toBe("Make a letter");
  });

  test("is there again after another page, and on every profile's", async () => {
    await start(profile(WORK));
    await edit("Mail");
    await type(textField(), "Make a letter");
    await show(profile(HOME));
    expect(textField()?.value).toBe("Make a letter");
    await show({ kind: "about" });
    expect(told()).toBe(true);
    await show(defaults);
    expect(textField()?.value).toBe("Make a letter");
  });

  test("for a new prompt stays too", async () => {
    await start();
    await press(button("Create New Prompt"));
    await type(textField(), "Rhyme it.");
    await edit("Mail");
    await show({ kind: "about" });
    await show(defaults);
    await press(button("Create New Prompt"));
    expect(textField()?.value).toBe("Rhyme it.");
  });

  test("is discarded by Cancel, with Undo", async () => {
    await start(profile(WORK));
    await edit("Mail");
    await type(textField(), "Make a letter");
    await press(button("Cancel"));
    expectSame(textField(), null);
    expect(told()).toBe(false);
    expect(visibleText()).toContain("Unsaved changes to prompt “Mail”");
    await show({ kind: "about" });
    await undo("Unsaved changes");
    await show(profile(HOME));
    expect(textField()?.value).toBe("Make a letter");
    expect(callsOf("updatePostProcessPrompt")).toEqual([]);
  });

  test("of a new prompt comes back after Cancel as well", async () => {
    await start();
    await press(button("Create New Prompt"));
    await type(nameField(), "Rhyme");
    await press(button("Cancel"));
    expect(rawTextIn()).toEqual([]);
    await undo("Draft of the new prompt");
    expect(nameField()?.value).toBe("Rhyme");
  });

  test("Cancel with nothing begun only closes the editor", async () => {
    await start();
    await edit("Mail");
    await press(button("Cancel"));
    expectSame(textField(), null);
    expectSame(screen.queryByRole("button", { name: "Undo" }), null);
  });

  test("gives way to the discarded one, and comes back the same way", async () => {
    await start();
    await edit("Mail");
    await type(textField(), "First");
    await press(button("Cancel"));
    await edit("Mail");
    await type(textField(), "Second");
    await undo("Unsaved changes");
    expect(textField()?.value).toBe("First");
    await undo("Unsaved changes");
    expect(textField()?.value).toBe("Second");
  });

  test("that was discarded offers no Undo once its prompt is gone for good", async () => {
    const backend = await start();
    await edit("Mail");
    await type(textField(), "Make a letter");
    await press(button("Cancel"));
    backend.change((now) => ({
      ...now,
      post_process_prompts: now.post_process_prompts?.slice(0, 1),
    }));
    await act(async () => useSettingsStore.getState().refreshSettings());
    await settle();
    expectSame(undoOf("Unsaved changes"), null);
  });

  test("what is typed on while it is being saved stays", async () => {
    await start();
    await edit("Mail");
    await type(textField(), "One");
    let answer = () => {};
    mockCommand(
      "updatePostProcessPrompt",
      (id, name, text) =>
        new Promise((done) => {
          const before = { id, name: "Mail", prompt: "Make an email of it." };
          const after = { id, name, prompt: text };
          answer = () => done({ status: "ok", data: { before, after } });
        }),
    );
    await press(button("Update Prompt"));
    await type(textField(), "One and two");
    await act(async () => answer());
    await settle();
    expect(textField()?.value).toBe("One and two");
  });
});

test("the notices speak the interface's language", async () => {
  await start();
  await switchTestLanguage("de");
  await press(document.querySelector(`[data-edits-prompt="${MAIL}"]`)!);
  await type(textField(), "Brief");
  await press(button("Abbrechen"));
  expect(visibleText()).toContain(
    "Ungespeicherte Änderungen am Prompt „Mail“ verworfen.",
  );
  expect(rawTextIn()).toEqual([]);
});
