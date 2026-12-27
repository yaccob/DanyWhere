// DanyWhere: a deleted prompt that comes back is active only where it would
// be without the deleting, whichever profile took the defaults' prompts and
// whose the defaults took meanwhile. The backend's side of "Undo" is tested in
// `prompt_library/taken_back/tests.rs`.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import type {
  AppSettings,
  DeletedPrompt,
  Held,
  PlannedChange,
  PromptOrderEntry,
  Scope,
  TakenItem,
  TakenValues,
} from "@/bindings";
import { commands } from "@/bindings";
import { runCoupling } from "@/components/settings/profiles/scope/profileWriter";
import { err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { setBackendSettings } from "@/test/render";
import {
  changeDefaultInstead,
  resetValue,
  takeBackValues,
} from "@/components/settings/profiles/scope/valueUndo";
import { promptOrdersReplaced } from "./promptOrderCoupling";
import { usePromptUndoStore } from "./promptUndoStore";
import { useSettingsStore } from "./settingsStore";
import { useValueUndoStore } from "./valueUndoStore";

const ORDER = "post_process_prompt_order";
const NOTHING: TakenValues = { items: [], orders: [], workflows: [] };
const NAMES = ["work", "home", "notes"];

/** Who has the prompt active: the defaults, and each profile with prompts of
 * its own. */
interface Uses {
  defaults: boolean;
  own: Record<string, boolean>;
}

const settingsOf = ({ own }: Uses): AppSettings =>
  settingsWith({
    profiles: NAMES.map((id) => ({
      id,
      name: id,
      own: id in own ? [ORDER] : [],
    })),
  });

/** The backend holds `uses`, and the window has read it. */
const stored = (uses: Uses) => {
  setBackendSettings(settingsOf(uses));
  useSettingsStore.setState({ settings: settingsOf(uses) });
};

/** What the backend answers to deleting the prompt "p". */
const deletedFrom = ({ defaults, own }: Uses): DeletedPrompt => ({
  prompt: { id: "p", name: "Mail", prompt: "Write a mail." },
  before: {
    library: ["p"],
    defaults: [{ id: "p", active: defaults }],
    profiles: Object.fromEntries(
      NAMES.map((id) => [id, [{ id: "p", active: own[id] ?? defaults }]]),
    ),
  },
});

/** Where `restore` (`taken_back.rs`) makes the prompt active: in the
 * defaults, and in a profile by its own order or, following, by theirs. */
const back = ({ own }: Uses): Uses => {
  const { undo } = usePromptUndoStore.getState().notices[0];
  if (undo.kind !== "deleted") throw new Error("no deleted prompt");
  const { defaults, profiles } = undo.deleted.before;
  const active = (order = defaults) => order.some((entry) => entry.active);
  return {
    defaults: active(),
    own: Object.fromEntries(
      Object.keys(own).map((id) => [id, active(profiles[id] ?? [])]),
    ),
  };
};

const couple = (change: PlannedChange) => {
  const run = () =>
    change.kind === "use_as_default"
      ? commands.useProfileValueAsDefault(change.id, change.field, null, [])
      : change.kind === "reset_profile"
        ? commands.resetWholeProfile(change.id, [])
        : commands.resetProfileValues("work", [], []);
  return runCoupling(run, [change]);
};

beforeEach(() => {
  mockCommand("useProfileValueAsDefault", async () => ok(NOTHING));
  mockCommand("resetWholeProfile", async () => ok(NOTHING));
  mockCommand("resetProfileValues", async () => ok(NOTHING));
  mockCommand("getWorkflowsReplacedBy", async () => ({
    layers: [],
    follows: [],
    undo: [],
  }));
});

afterEach(() => {
  usePromptUndoStore.setState({ notices: [] });
});

const reset = (id: string): PlannedChange => ({
  kind: "reset_values",
  id,
  fields: [ORDER],
});
const adopt = (id: string): PlannedChange => ({
  kind: "use_as_default",
  id,
  field: ORDER,
});

const deleting = (uses: Uses) => {
  stored(uses);
  usePromptUndoStore
    .getState()
    .show({ kind: "deleted", deleted: deletedFrom(uses), draft: null });
};

describe("a deleted prompt that comes back", () => {
  test("is inactive in a profile that took the defaults' prompts and then its own again", async () => {
    deleting({ defaults: false, own: { work: true } });
    expect(await couple(reset("work"))).toBe(true);
    expect(back({ defaults: false, own: { work: true } })).toEqual({
      defaults: false,
      own: { work: false },
    });
  });

  test("is inactive where the defaults took the prompts of a profile without it", async () => {
    deleting({ defaults: true, own: { work: false } });
    expect(await couple(adopt("work"))).toBe(true);
    // "home" followed the defaults and has prompts of its own since.
    expect(back({ defaults: false, own: { home: true } })).toEqual({
      defaults: false,
      own: { home: false },
    });
  });

  test("is where it was after a coupling that failed or of another value", async () => {
    const uses = { defaults: false, own: { work: true } };
    deleting(uses);
    await couple({ kind: "reset_values", id: "work", fields: ["app_theme"] });
    mockCommand("resetProfileValues", async () => ({
      status: "error" as const,
      error: { reason: "no", value: null },
    }));
    expect(await couple(reset("work"))).toBe(false);
    expect(back(uses)).toEqual(uses);
  });

  test("is active nowhere after every setting was reset", () => {
    deleting({ defaults: true, own: { work: true } });
    promptOrdersReplaced();
    expect(back({ defaults: true, own: { work: true } })).toEqual({
      defaults: false,
      own: { work: false },
    });
  });

  test("is active where it would be without the deleting, in random sequences", async () => {
    let seed = 691;
    const below = (n: number) => {
      seed = (seed * 48271) % 2147483647;
      return seed % n;
    };
    const wrong: string[] = [];
    for (let round = 0; round < 200; round++) {
      // `uses` goes on as if the prompt were there all the time.
      const uses: Uses = { defaults: below(2) === 0, own: {} };
      for (const id of NAMES) if (below(2) === 0) uses.own[id] = below(2) === 0;
      usePromptUndoStore.setState({ notices: [] });
      deleting(uses);
      const steps: string[] = [JSON.stringify(uses)];
      for (let step = 0; step < 6; step++) {
        const id = NAMES[below(NAMES.length)];
        const isOwn = id in uses.own;
        const kind = below(3);
        if (!isOwn) {
          // Its first change of its own makes a copy of the defaults'.
          uses.own[id] = uses.defaults;
          steps.push(`own ${id}`);
        } else if (kind === 0) {
          await couple(adopt(id));
          uses.defaults = uses.own[id];
          delete uses.own[id];
          steps.push(`adopt ${id}`);
        } else {
          await couple(kind === 1 ? reset(id) : { kind: "reset_profile", id });
          delete uses.own[id];
          steps.push(`reset ${id}`);
        }
        stored(uses);
      }
      const now = back(uses);
      if (JSON.stringify(now) !== JSON.stringify(uses))
        wrong.push(`${steps.join(", ")}: ${JSON.stringify(now)}`);
    }
    expect(wrong.length).toBe(0);
  });

  test("is active where it would be without the deleting, also where a change of the order was taken back, in random sequences", async () => {
    let seed = 695;
    const below = (n: number) => {
      seed = (seed * 48271) % 2147483647;
      return seed % n;
    };
    const wrong: string[] = [];
    for (let round = 0; round < 200; round++) {
      // `uses` goes on as if the prompt were there all the time.
      const uses: Uses = { defaults: below(2) === 0, own: {} };
      for (const id of NAMES) if (below(2) === 0) uses.own[id] = below(2) === 0;
      usePromptUndoStore.setState({ notices: [] });
      stored(uses);
      const deleteAt = below(4);
      const steps: string[] = [JSON.stringify(uses)];
      for (let step = 0; step < 4; step++) {
        if (step === deleteAt) {
          deleting(uses);
          steps.push("delete");
        }
        const id = NAMES[below(NAMES.length)];
        if (!(id in uses.own)) continue;
        const adopts = below(2) === 0;
        const before = structuredClone(uses);
        const gone = step >= deleteAt;
        const order = (active: boolean): Held => ({
          kind: "value",
          value: (gone ? [] : [{ id: "p", active }]) as PromptOrderEntry[],
        });
        const scope: Scope = { kind: "profile", id };
        const item = { field: ORDER, entry: null, checked: true };
        const items: TakenItem[] = [
          {
            ...item,
            scope,
            before: order(uses.own[id]),
            after: { kind: "nothing" },
          },
        ];
        if (adopts && uses.defaults !== uses.own[id])
          items.unshift({
            ...item,
            scope: { kind: "defaults" },
            before: order(uses.defaults),
            after: order(uses.own[id]),
          });
        const answer = ok({ items, orders: [], workflows: [] });
        const after = structuredClone(uses);
        if (adopts) after.defaults = after.own[id];
        delete after.own[id];
        const change = async () => {
          setBackendSettings(settingsOf(after));
          return answer;
        };
        mockCommand("resetProfileValues", change);
        mockCommand("useProfileValueAsDefault", change);
        mockCommand("takeBackProfileValues", async () => {
          setBackendSettings(settingsOf(before));
          return ok(null);
        });
        await (adopts
          ? changeDefaultInstead(id, ORDER, undefined, [adopt(id)])
          : resetValue(id, [ORDER]));
        steps.push(`${adopts ? "adopt" : "reset"} ${id}`);
        // The prompt may go between the change and its "Undo".
        if (step + 1 === deleteAt && below(2) === 0) {
          deleting(after);
          steps.push("delete between");
          step = 4;
        }
        await takeBackValues(useValueUndoStore.getState().notices[0]);
        steps.push("back");
      }
      if (usePromptUndoStore.getState().notices.length === 0) continue;
      const now = back(uses);
      if (JSON.stringify(now) !== JSON.stringify(uses))
        wrong.push(`${steps.join(", ")}: ${JSON.stringify(now)}`);
    }
    expect(wrong).toEqual([]);
  });
});
