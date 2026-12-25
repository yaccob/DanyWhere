// DanyWhere: how long the "Undo" of a prompt is offered, and random runs of
// deleting, updating, beginning, discarding, going elsewhere and taking back
// in the settings window: once everything is taken back, the library is what
// it was, whatever the order.
import { expect, test } from "bun:test";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import SettingsWindow from "@/SettingsWindow";
import type { NavLocation } from "@/lib/navigation";
import { openLocation } from "@/stores/navigationRequestStore";
import { usePromptUndoStore } from "@/stores/promptUndoStore";
import { promptBackend, withoutHurry } from "@/test/promptBackend";
import { err, mockCommand } from "@/test/bindings-mock";
import { press, renderPage, settle } from "@/test/render";
import { asWindow } from "@/test/windows";

const PLACES: NavLocation[] = [
  { kind: "defaults", page: "postprocessing" },
  { kind: "profile", profileId: "profile_1", page: "postprocessing" },
  { kind: "about" },
];
const LIBRARY = [1, 2, 3, 4].map((n) => ({
  id: `prompt_${n}`,
  name: `Prompt ${n}`,
  prompt: `Text ${n}.`,
}));

const show = async (place: NavLocation) => {
  await act(async () => openLocation(place));
  await settle();
};
const start = async () => {
  const backend = promptBackend(LIBRARY, [{ id: "profile_1", name: "Work" }]);
  asWindow("settings");
  await renderPage(<SettingsWindow />, { settings: backend.settings() });
  backend.answer();
  await show(PLACES[0]);
  return backend;
};
const named = (name: string | RegExp) =>
  screen.queryAllByRole("button", { name });
const undos = () => named("Undo");
const text = () => document.querySelector("textarea");
const type = (value: string) =>
  act(async () => {
    fireEvent.change(text()!, { target: { value } });
  });
const open = async (at: number) => {
  const pencil = named(/^Edit “/)[at];
  if (pencil.getAttribute("aria-expanded") !== "true") await press(pencil);
};
const remove = async (at: number) => {
  await open(at);
  await press(named("Delete Prompt")[0]);
};

test("each is offered for ten seconds, from its own deleting", async () => {
  await start();
  const before = Date.now();
  await remove(0);
  await remove(0);
  const { notices } = usePromptUndoStore.getState();
  for (const { expiresAt } of notices) {
    expect(expiresAt).toBeGreaterThanOrEqual(before + 10_000);
    expect(expiresAt).toBeLessThanOrEqual(Date.now() + 10_000);
  }
  await act(async () =>
    usePromptUndoStore.setState({
      notices: [{ ...notices[0], expiresAt: Date.now() }, notices[1]],
    }),
  );
  await waitFor(() => expect(undos()).toHaveLength(1));
});

test("one that failed keeps the time it had", async () => {
  await start();
  await remove(0);
  const [{ expiresAt }] = usePromptUndoStore.getState().notices;
  mockCommand("restorePostProcessPrompt", async () => err("disk full"));
  await press(undos()[0]);
  expect(undos()).toHaveLength(1);
  expect(usePromptUndoStore.getState().notices[0].expiresAt).toBe(expiresAt);
});

/** Random numbers from a fixed seed. */
const numbers = (seed: number) => (below: number) => {
  seed = (Math.imul(seed, 1_103_515_245) + 12_345) & 0x7fffffff;
  return (seed >>> 8) % below;
};

test("random runs end with the library as it was", async () => {
  const below = numbers(691);
  const stop = withoutHurry();
  const backend = await start();
  const wrong: string[] = [];
  let undone = 0;
  const undo = async (said: string[]) => {
    const all = undos();
    const at = below(all.length);
    said.push(`undo ${at} of ${all.length}`);
    undone += 1;
    await press(all[at]);
  };
  for (let run = 0; run < 6; run += 1) {
    const said: string[] = [];
    for (let step = 0; step < 14; step += 1) {
      const edits = named(/^Edit “/);
      const what = below(8);
      if (what === 0 || edits.length === 0) {
        const place = PLACES[below(PLACES.length)];
        said.push(`go to ${JSON.stringify(place)}`);
        await show(place);
      } else if (what <= 2 && backend.library().length > 1) {
        said.push("delete");
        await remove(below(edits.length));
      } else if (what <= 4) {
        const at = below(edits.length);
        said.push(`update ${at}`);
        await open(at);
        await type(`Run ${run}, step ${step}.`);
        await press(named("Update Prompt")[0]);
      } else if (what === 5) {
        const at = below(edits.length);
        said.push(`begin ${at} and cancel`);
        await open(at);
        await type(`Begun in ${run}, ${step}.`);
        await press(named("Cancel")[0]);
      } else if (undos().length > 0) await undo(said);
    }
    for (let more = 0; undos().length > 0 && more < 60; more += 1) {
      // A draft that gives way to another is offered in turn: enough of it.
      const { notices } = usePromptUndoStore.getState();
      if (notices.every(({ undo: { kind } }) => kind === "discarded")) break;
      await undo(said);
    }
    const now = JSON.stringify(backend.library());
    if (now !== JSON.stringify(LIBRARY))
      wrong.push(`${run}: ${said.join("; ")}\n  ${now}`);
    usePromptUndoStore.setState({ notices: [] });
    backend.change((s) => ({ ...s, post_process_prompts: LIBRARY }));
    await show(PLACES[0]);
  }
  stop();
  expect(wrong).toEqual([]);
  expect(undone).toBeGreaterThan(20);
}, 120_000);
