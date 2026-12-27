// DanyWhere: what is begun in a prompt's editor while the backend is slow or
// changes the settings by itself: no text a person wrote may be nowhere
// afterwards, or at another prompt. Steps that wait for their answer are in
// `PromptDraftSequences.test.tsx`.
import { afterEach, describe, expect, test } from "bun:test";
import { act, fireEvent } from "@testing-library/react";
import SettingsWindow from "@/SettingsWindow";
import type { LLMPrompt } from "@/bindings";
import type { NavLocation } from "@/lib/navigation";
import { openLocation } from "@/stores/navigationRequestStore";
import { usePromptUndoStore } from "@/stores/promptUndoStore";
import { draftsOf, NO_PLACE } from "@/stores/scopedDraftStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { promptBackend, withoutHurry } from "@/test/promptBackend";
import { renderPage, settle } from "@/test/render";
import { asWindow } from "@/test/windows";
import { draftName } from "./promptUndo";

/** How many random steps; more of them with `PROMPT_HURRY_STEPS=4000`. */
const STEPS = Number(process.env.PROMPT_HURRY_STEPS ?? 200);

const defaults: NavLocation = { kind: "defaults", page: "postprocessing" };
const NEW = "new";
const FACTORY: LLMPrompt[] = [
  { id: "prompt_1", name: "Tidy", prompt: "Tidy it up." },
  { id: "prompt_2", name: "Mail", prompt: "Make an email of it." },
  { id: "prompt_3", name: "List", prompt: "Make a list of it." },
];

const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));
let stop = () => {};
afterEach(() => stop());

const start = async () => {
  stop();
  stop = withoutHurry();
  const backend = promptBackend(FACTORY, [
    { id: "profile_1", name: "Work" },
    { id: "profile_2", name: "Home" },
  ]);
  asWindow("settings");
  await renderPage(<SettingsWindow />, { settings: backend.settings() });
  backend.answer();
  await go(defaults);
  return backend;
};

const go = async (to: NavLocation) => {
  await act(async () => openLocation(to));
  await settle();
};
const buttons = (name: string) =>
  [...document.querySelectorAll("button")].filter(
    (one) => one.textContent === name && !one.disabled,
  );
const pencil = (id: string) =>
  document.querySelector(`[data-edits-prompt="${id}"]`) as HTMLButtonElement;
const textField = () => document.querySelector("textarea");
const nameField = () =>
  document.querySelector(
    'input[placeholder="Enter prompt name"]',
  ) as HTMLInputElement | null;
const click = async (of: HTMLElement | undefined, wait = 0) => {
  await act(async () => {
    of?.click();
    await sleep(wait);
  });
};
const write = (field: HTMLElement | null, value: string) =>
  act(async () => {
    fireEvent.change(field!, { target: { value } });
  });
/** Whose editor is open. */
const openNow = (): string | null => {
  const row = document.querySelector(
    '[data-edits-prompt][aria-expanded="true"]',
  );
  if (row) return row.getAttribute("data-edits-prompt");
  return textField() ? NEW : null;
};
const begunFor = (id: string | null) =>
  draftsOf(NO_PLACE)[draftName(id)]?.value as
    | { name: string; text: string }
    | undefined;
const signAt = (of: HTMLElement) => of.hasAttribute("aria-describedby");
/** The backend changed the settings by itself, and the window read them. */
const changed = async () => {
  await act(async () => useSettingsStore.getState().refreshSettings());
  await settle();
};

describe("what is begun stays", () => {
  test("when it is what is stored for a while, between two “Undo”s", async () => {
    await start();
    for (const text of ["First text", "Second text"]) {
      await click(pencil("prompt_2"));
      await write(textField(), text);
      await click(buttons("Update Prompt")[0]);
      await settle();
    }
    await click(pencil("prompt_2"));
    await write(textField(), "First text");
    await click(pencil("prompt_1"));
    await click(buttons("Undo").slice(-1)[0]);
    await settle();
    expect(signAt(pencil("prompt_2"))).toBe(false);
    await click(buttons("Undo").slice(-1)[0]);
    await settle();
    if (openNow() !== "prompt_2") await click(pencil("prompt_2"));
    expect(textField()?.value).toBe("First text");
    expect(signAt(pencil("prompt_2"))).toBe(true);
  });

  test("when saving is refused, and isn't when it worked", async () => {
    await start();
    await click(pencil("prompt_2"));
    await write(textField(), "Make a letter");
    mockCommand("updatePostProcessPrompt", async () => err("disk full"));
    await click(buttons("Update Prompt")[0]);
    await settle();
    expect(textField()?.value).toBe("Make a letter");
    await click(pencil("prompt_1"));
    expect(signAt(pencil("prompt_2"))).toBe(true);
  });

  test("when a profile goes, one with prompts comes, or a prompt's text is set back", async () => {
    const backend = await start();
    await click(buttons("Create New Prompt")[0]);
    await write(nameField(), "Rhyme");
    await write(textField(), "Rhyme it.");
    await click(pencil("prompt_2"));
    await write(textField(), "Make a letter");
    await act(async () =>
      openLocation({
        kind: "profile",
        profileId: "profile_1",
        page: "postprocessing",
      }),
    );
    await settle();
    backend.change((now) => ({
      ...now,
      profiles: now.profiles?.filter(({ id }) => id !== "profile_1"),
      post_process_prompts: [
        { id: "prompt_1", name: "Tidy", prompt: "Another." },
        { id: "prompt_2", name: "Letter", prompt: "Another." },
        { id: "prompt_9", name: "Rhyme", prompt: "Imported." },
      ],
    }));
    await changed();
    await go(defaults);
    expect(begunFor("prompt_2")).toEqual({
      name: "Mail",
      text: "Make a letter",
    });
    expect(begunFor(null)).toEqual({ name: "Rhyme", text: "Rhyme it." });
    expect(signAt(pencil("prompt_2"))).toBe(true);
    expect(signAt(pencil("prompt_9"))).toBe(false);
  });

  test("when it was discarded, then its prompt deleted, and both are taken back", async () => {
    await start();
    await click(pencil("prompt_2"));
    await write(textField(), "Make a letter");
    await click(buttons("Cancel")[0]);
    await click(buttons("Create New Prompt")[0]);
    await write(textField(), "Rhyme it.");
    await click(pencil("prompt_2"));
    await click(buttons("Delete Prompt")[0]);
    await settle();
    while (buttons("Undo").length > 0) {
      await click(buttons("Undo").slice(-1)[0]);
      await settle();
    }
    expect(begunFor("prompt_2")?.text).toBe("Make a letter");
    expect(begunFor(null)?.text).toBe("Rhyme it.");
  });
});

/** Random numbers from a fixed seed. */
const numbers = (seed: number) => (below: number) => {
  seed = (Math.imul(seed, 1_103_515_245) + 12_345) & 0x7fffffff;
  return (seed >>> 8) % below;
};

test("nothing written is lost or at another prompt where steps don't wait for the backend", async () => {
  const below = numbers(2741);
  const backend = await start();
  let made = 0;
  /** Every command and every reading takes its time; a reading answers what
   * was stored when it began. */
  const slowReading = () =>
    mockCommand("getAppSettings", async () => {
      const then = structuredClone(backend.settings());
      await sleep(below(6));
      return ok(then);
    });
  const store = (next: (now: LLMPrompt[]) => LLMPrompt[]) => {
    backend.change((now) => ({
      ...now,
      post_process_prompts: next(now.post_process_prompts ?? []),
    }));
    slowReading();
    emitEvent("settingsChanged", null);
  };
  const find = (id: string) => backend.library().find((one) => one.id === id);
  /** What was written last for each prompt and nobody asked away. */
  const last = new Map<string, string>();
  const ownerOf = new Map<string, string>();

  slowReading();
  mockCommand("profilesUsingPrompt", async () => (await sleep(below(4)), []));
  mockCommand("addPostProcessPrompt", async (name, prompt) => {
    await sleep(below(6));
    const added = { id: `made_${++made}`, name, prompt };
    store((now) => [...now, added]);
    // From here on it is that prompt's.
    if (last.get(NEW) === prompt) last.delete(NEW);
    last.set(added.id, prompt);
    await sleep(below(6));
    return ok(added);
  });
  mockCommand("updatePostProcessPrompt", async (id, name, prompt) => {
    await sleep(below(6));
    const before = find(id);
    if (!before) return err("prompt_not_found");
    const after = { id, name, prompt };
    store((now) => now.map((one) => (one.id === id ? after : one)));
    await sleep(below(6));
    return ok({ before, after });
  });
  mockCommand("takeBackPromptUpdate", async ({ before }) => {
    await sleep(below(6));
    store((now) => now.map((one) => (one.id === before.id ? before : one)));
    await sleep(below(6));
    return ok(null);
  });
  mockCommand("deletePostProcessPrompt", async (id) => {
    await sleep(below(6));
    const prompt = find(id);
    if (!prompt) return err("prompt_not_found");
    store((now) => now.filter((one) => one.id !== id));
    await sleep(below(6));
    return ok({
      prompt,
      before: { library: [], defaults: [], profiles: {} },
    });
  });
  mockCommand("restorePostProcessPrompt", async ({ prompt }) => {
    await sleep(below(6));
    store((now) => [...now, prompt]);
    await sleep(below(6));
    return ok(null);
  });

  const said: string[] = [];
  const count: Record<string, number> = {};
  const note = (what: string, more = "") => {
    count[what] = (count[what] ?? 0) + 1;
    said.push(`${what} ${more}`);
  };

  const check = (n: number) => {
    const wrong: string[] = [];
    const notices = usePromptUndoStore.getState().notices;
    const held = (id: string | null): (string | undefined)[] => [
      begunFor(id)?.text,
      ...notices.flatMap(({ undo }) =>
        undo.kind === "discarded"
          ? undo.id === id
            ? [undo.draft.text]
            : []
          : undo.kind === "deleted"
            ? undo.deleted.prompt.id === id
              ? [undo.draft?.text, undo.deleted.prompt.prompt]
              : []
            : undo.updated.before.id === id
              ? [undo.updated.before.prompt, undo.updated.after.prompt]
              : [],
      ),
    ];
    for (const [id, text] of last) {
      const found =
        id === NEW
          ? [...held(null), ...backend.library().map((one) => one.prompt)]
          : [...held(id), find(id)?.prompt];
      if (!found.includes(text)) wrong.push(`“${text}” of ${id} is nowhere`);
    }
    const at = (id: string, text: string | undefined) => {
      const owner = text === undefined ? undefined : ownerOf.get(text);
      if (owner && owner !== id && !(owner === NEW && id.startsWith("made_")))
        wrong.push(`“${text}” of ${owner} is at ${id}`);
    };
    at(NEW, begunFor(null)?.text);
    for (const one of backend.library()) {
      at(one.id, one.prompt);
      at(one.id, begunFor(one.id)?.text);
    }
    if (wrong.length > 0)
      throw new Error(
        `step ${n}: ${wrong.join("\n")}\nafter ${said.slice(-25).join("\n  ")}`,
      );
  };

  for (let n = 0; n < STEPS; n += 1) {
    const what = below(20);
    const open = openNow();
    const wait = below(5);
    if (what < 2) {
      note("go");
      await act(async () => {
        openLocation(what === 0 ? { kind: "about" } : defaults);
        await sleep(wait);
      });
    } else if (what < 4) {
      const undos = buttons("Undo");
      const before = usePromptUndoStore.getState().notices;
      await click(undos[below(Math.max(1, undos.length))], wait);
      const now = usePromptUndoStore.getState().notices;
      for (const { id, undo, undoing } of before) {
        const here = now.find((one) => one.id === id);
        if (undoing || (here && !here.undoing)) continue;
        note("undo", undo.kind);
        // Taking an update back is asking its text away.
        if (undo.kind === "updated") {
          const { after } = undo.updated;
          for (const [of, text] of last)
            if (text === after.prompt) last.delete(of);
        }
      }
    } else if (what < 5) {
      note("create");
      await click(buttons("Create New Prompt")[0], wait);
    } else if (what < 8) {
      const all = [...document.querySelectorAll("[data-edits-prompt]")];
      const one = all[below(Math.max(1, all.length))] as HTMLElement;
      note("pencil", one?.getAttribute("data-edits-prompt") ?? "");
      await click(one, wait);
    } else if (what < 14) {
      if (open === null || !textField()) continue;
      const text = `Written ${n}`;
      note("write", `${open} ${text}`);
      if (open === NEW) await write(nameField(), `Name ${n}`);
      if (openNow() !== open) continue;
      await write(textField(), text);
      last.set(open, text);
      ownerOf.set(text, open);
    } else if (what < 17) {
      const save = [...buttons("Update Prompt"), ...buttons("Create Prompt")];
      if (save[0]) note("save", open ?? "");
      await click(save[0], wait);
    } else if (what < 18) {
      if (buttons("Cancel")[0]) note("cancel", open ?? "");
      await click(buttons("Cancel")[0], wait);
    } else if (backend.library().length > 2) {
      if (buttons("Delete Prompt")[0]) note("delete", open ?? "");
      await click(buttons("Delete Prompt")[0], wait);
      // Nobody types into the editor of a prompt just being deleted.
      await act(async () => sleep(45));
    }
    if (n % 7 === 6) {
      await act(async () => sleep(45));
      await settle();
      check(n);
    }
  }
  for (const kind of ["undo", "write", "save", "cancel", "delete", "create"])
    expect(count[kind] ?? 0).toBeGreaterThan(0);
  if (STEPS > 1000) console.log(JSON.stringify(count));
}, 1_200_000);
