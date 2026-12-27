// DanyWhere: random runs of opening, writing, saving, canceling, deleting,
// taking back and going to another page or profile, held after each step to a
// description of the rule that shares no code with the window: what is begun
// belongs to its prompt, stays until it is saved, canceled or deleted with
// it, comes back with "Undo", and changes nothing that is stored.
import { expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import SettingsWindow from "@/SettingsWindow";
import type { NavLocation } from "@/lib/navigation";
import { openLocation } from "@/stores/navigationRequestStore";
import { usePromptUndoStore } from "@/stores/promptUndoStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { promptBackend, withoutHurry } from "@/test/promptBackend";
import { press, renderPage, settle } from "@/test/render";
import { asWindow } from "@/test/windows";

/** How many runs; more of them with `PROMPT_DRAFT_RUNS=100 bun test …`. */
const RUNS = Number(process.env.PROMPT_DRAFT_RUNS ?? 4);
const STEPS = 40;

const PLACES: NavLocation[] = [
  { kind: "defaults", page: "postprocessing" },
  { kind: "profile", profileId: "profile_1", page: "postprocessing" },
  { kind: "profile", profileId: "profile_2", page: "postprocessing" },
  { kind: "defaults", page: "models" },
  { kind: "about" },
];

interface Written {
  name: string;
  text: string;
}
/** What an "Undo" on offer has to bring back. */
type Back =
  | { what: "prompt"; id: string; was: Written; begun?: Written }
  | { what: "stored"; id: string; was: Written }
  | { what: "begun"; id: string; was: Written };

/** The new prompt's place among what is begun. */
const NEW = "new";

/** Random numbers from a fixed seed. */
const numbers = (seed: number) => (below: number) => {
  seed = (Math.imul(seed, 1_103_515_245) + 12_345) & 0x7fffffff;
  return (seed >>> 8) % below;
};

const named = (name: string | RegExp) =>
  screen.queryAllByRole("button", { name });
const textField = () => document.querySelector("textarea");
const nameField = () =>
  screen.queryByPlaceholderText("Enter prompt name") as HTMLInputElement | null;
const type = (field: HTMLElement, value: string) =>
  act(async () => {
    fireEvent.change(field, { target: { value } });
  });
const pencils = () =>
  [...document.querySelectorAll("[data-edits-prompt]")] as HTMLElement[];
const marked = (button: HTMLElement) => {
  const id = button.getAttribute("aria-describedby");
  return id !== null && document.getElementById(id)?.textContent !== undefined;
};
const notices = () => usePromptUndoStore.getState().notices.map(({ id }) => id);

test("nothing begun goes unasked or into another prompt", async () => {
  const below = numbers(741);
  const stop = withoutHurry();
  const backend = promptBackend(
    [1, 2, 3].map((n) => ({
      id: `prompt_${n}`,
      name: `Prompt ${n}`,
      prompt: `Text ${n}.`,
    })),
    [
      { id: "profile_1", name: "Work" },
      { id: "profile_2", name: "Home" },
    ],
  );
  asWindow("settings");
  await renderPage(<SettingsWindow />, { settings: backend.settings() });
  backend.answer();
  let made = 0;
  mockCommand("addPostProcessPrompt", async (name, prompt) => {
    const added = { id: `prompt_made_${++made}`, name, prompt };
    backend.change((now) => ({
      ...now,
      post_process_prompts: [...(now.post_process_prompts ?? []), added],
    }));
    return ok(added);
  });

  // The rule: what is stored, in order, and what is begun, by prompt.
  let order = ["prompt_1", "prompt_2", "prompt_3"];
  const stored = new Map<string, Written>(
    order.map((id, i) => [
      id,
      { name: `Prompt ${i + 1}`, text: `Text ${i + 1}.` },
    ]),
  );
  const begun = new Map<string, Written>();
  const offered = new Map<number, Back>();
  let open: string | null = null;
  let place = PLACES[0];

  const storedOf = (id: string) => stored.get(id) ?? { name: "", text: "" };
  const shownOf = (id: string) => begun.get(id) ?? storedOf(id);
  const isUnsaved = (id: string) => {
    const [now, then] = [shownOf(id), storedOf(id)];
    return (
      now.name.trim() !== then.name.trim() ||
      now.text.trim() !== then.text.trim()
    );
  };
  const onPage = () => "page" in place && place.page === "postprocessing";
  const openNow = () => {
    const pencil = pencils().find(
      (one) => one.getAttribute("aria-expanded") === "true",
    );
    if (pencil) return pencil.getAttribute("data-edits-prompt");
    return textField() ? NEW : null;
  };

  const done: Record<string, number> = {};
  const said: string[] = [];
  const wrong = () => {
    const found: string[] = [];
    const same = (what: string, is: unknown, should: unknown) => {
      if (JSON.stringify(is) !== JSON.stringify(should))
        found.push(
          `${what}: ${JSON.stringify(is)}, not ${JSON.stringify(should)}`,
        );
    };
    same(
      "stored",
      backend.library().map(({ id, name, prompt }) => [id, name, prompt]),
      order.map((id) => [id, storedOf(id).name, storedOf(id).text]),
    );
    const unsaved = [...order, NEW].filter(isUnsaved);
    same(
      "told to a restart",
      callsOf("noteUnsavedInput").slice(-1)[0]?.[0] ?? false,
      unsaved.length > 0,
    );
    if (!onPage()) return found;
    same("open", openNow(), open);
    if (open !== null)
      same(
        `editor of ${open}`,
        { name: nameField()?.value, text: textField()?.value },
        shownOf(open),
      );
    const create = named("Create New Prompt")[0];
    same(
      "signs",
      [
        ...pencils()
          .filter(marked)
          .map((one) => one.getAttribute("data-edits-prompt")!),
        ...(create && marked(create) ? [NEW] : []),
      ].sort(),
      unsaved.filter((id) => id !== NEW || open !== NEW).sort(),
    );
    return found;
  };

  /** What the new notice offers after a step, if there is one. */
  const offer = (before: number[], back: Back) => {
    const [id, ...more] = notices().filter((one) => !before.includes(one));
    if (id === undefined || more.length > 0)
      throw new Error(`${notices().length} notices after ${said.slice(-1)[0]}`);
    offered.set(id, back);
  };

  const step = async (n: number) => {
    const before = notices();
    const note = (what: string, more = "") => {
      done[what] = (done[what] ?? 0) + 1;
      said.push(`${what} ${more}`);
    };
    const go = async (to: NavLocation) => {
      place = to;
      note("go", JSON.stringify(to));
      await act(async () => openLocation(to));
      await settle();
    };
    const undos = named("Undo");
    const what = below(23);
    if (what < 3) return go(PLACES[below(PLACES.length)]);
    if (what < 6 && undos.length > 0) {
      note("undo");
      await press(undos[below(undos.length)]);
      const [gone] = before.filter((id) => !notices().includes(id));
      const back = offered.get(gone)!;
      offered.delete(gone);
      if (back.what === "prompt") {
        stored.set(back.id, back.was);
        // Its place is the backend's; Rust tests hold it.
        order = backend.library().map(({ id }) => id);
        if (back.begun) begun.set(back.id, back.begun);
      } else if (back.what === "stored") stored.set(back.id, back.was);
      else {
        const now = begun.get(back.id);
        if (now)
          offer(
            before.filter((id) => id !== gone),
            { what: "begun", id: back.id, was: now },
          );
        begun.set(back.id, back.was);
      }
      if (back.what !== "stored") forgetSame(back.id);
      // Which editor shows then is no part of the rule.
      if (onPage()) open = openNow();
      else await go(PLACES[0]).then(() => (open = openNow()));
      return;
    }
    if (!onPage()) return go(PLACES[below(3)]);
    const create = named("Create New Prompt")[0];
    if (what < 8 && create) {
      note("create");
      await press(create);
      open = NEW;
      return;
    }
    if (open === null || what < 11) {
      const pencil = pencils()[below(pencils().length)];
      const id = pencil.getAttribute("data-edits-prompt")!;
      note("pencil", id);
      await press(pencil);
      open = open === id ? null : id;
      return;
    }
    if (what < 16) {
      const was = shownOf(open);
      const kind = below(8);
      const next: Written =
        kind === 0
          ? { ...was, text: storedOf(open).text }
          : kind === 1
            ? { ...was, text: `${storedOf(open).text} ` }
            : kind === 2
              ? { ...was, name: `Name ${n}` }
              : { ...was, text: `Written ${n}` };
      note("write", `${open} ${JSON.stringify(next)}`);
      await type(nameField()!, next.name);
      await type(textField()!, next.text);
      if (JSON.stringify(next) === JSON.stringify(was)) return;
      begun.set(open, next);
      forgetSame(open);
      return;
    }
    if (what < 18) {
      const button = named(/^(Update|Create) Prompt$/)[0] as HTMLButtonElement;
      const next = shownOf(open);
      const can =
        next.name.trim() !== "" && next.text.trim() !== "" && isUnsaved(open);
      note(can ? "save" : "can't save", open);
      expect(button.disabled).toBe(!can);
      if (!can) return;
      await press(button);
      const now = { name: next.name.trim(), text: next.text.trim() };
      if (open === NEW) {
        const id = `prompt_made_${made}`;
        order.push(id);
        stored.set(id, now);
      } else {
        offer(before, { what: "stored", id: open, was: storedOf(open) });
        stored.set(open, now);
      }
      begun.delete(open);
      open = null;
      return;
    }
    if (what === 18) {
      note("cancel", open);
      await press(named("Cancel")[0]);
      const was = begun.get(open);
      if (was) offer(before, { what: "begun", id: open, was });
      begun.delete(open);
      open = null;
      return;
    }
    if (open === NEW || order.length < 2) return;
    note("delete", open);
    await press(named("Delete Prompt")[0]);
    offer(before, {
      what: "prompt",
      id: open,
      was: storedOf(open),
      begun: begun.get(open),
    });
    order = order.filter((id) => id !== open);
    stored.delete(open);
    begun.delete(open);
    open = null;
  };
  /** Written back to what is stored, nothing is begun; what an "Undo"
   * stores for a while stays begun. */
  const forgetSame = (id: string) => {
    if (JSON.stringify(begun.get(id)) === JSON.stringify(storedOf(id)))
      begun.delete(id);
  };

  await act(async () => openLocation(place));
  await settle();
  for (let n = 0; n < RUNS * STEPS; n += 1) {
    await step(n);
    const found = wrong();
    if (found.length > 0)
      throw new Error(
        `step ${n}: ${found.join("\n")}\nafter ${said.slice(-15).join("\n  ")}`,
      );
  }
  stop();
  // Every kind of step came up, or the run says nothing about it.
  for (const what of [
    "go",
    "undo",
    "pencil",
    "create",
    "write",
    "save",
    "cancel",
    "delete",
  ])
    expect(done[what] ?? 0).toBeGreaterThan(0);
  if (RUNS > 20) console.log(JSON.stringify(done));
}, 1_200_000);
