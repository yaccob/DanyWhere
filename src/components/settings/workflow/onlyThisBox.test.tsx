// DanyWhere: a change at one box changes that box and nothing else. Every change
// its field offers (`BoxField`) is made at the boxes of whole workflows, by the
// page's own field, once and there and back again, and after each every other
// entry of the file is as it was, whatever the page says of it (`reached`), and
// all other keys do what they did (`testdata/otherWays.ts`). The program's side is
// `pretendCore.ts`; that the program makes exactly the change it is handed its
// own test holds (`page/tests/taking_away/read_again/boxes_changed.rs`).
//
// Run is a sample in a fixed order, each kind of change at each kind of box;
// DANYWHERE_EVERY_BOX=1 runs them all, which isn't finished: the page falls over
// a release led round in a circle, and what is played after it says nothing. DANYWHERE_WORKFLOW=<file> adds the
// workflow of that file, one as the program stores it, and DANYWHERE_CHANGES=<text>
// plays only the changes whose kind has that text in it.
//
// `testdata/everyBox.ts` plays every change at the file's workflow, in several
// processes: with DANYWHERE_LIST=<i>/<n> this file lists the changes of each
// n-th box, with DANYWHERE_PLAY=<file> it plays those of that list, one line
// for each.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import { appendFileSync, readFileSync } from "node:fs";
import { act, cleanup, screen } from "@testing-library/react";
import { Component, useState, type ReactNode } from "react";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { mockCommand } from "@/test/bindings-mock";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { BoxField, type Opened } from "./BoxField";
import { canBeLedTo, phaseOfCircle } from "./circleFacts";
import { boxOf, chosenThere, followPicture } from "./followPicture";
import { oneTapOf } from "./landing";
import {
  drawnOf,
  FACTORY,
  pretended,
  withArea,
  type Stored,
} from "./testdata/factoryWorkflows";
import { otherwise, type Meant, type Otherwise } from "./testdata/otherWays";
import {
  editedBy,
  editingOf,
  foreseenBy,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";

setDefaultTimeout(900_000);
afterEach(cleanup);

const EVERY = process.env.DANYWHERE_EVERY_BOX === "1";
const OWN_FILE = process.env.DANYWHERE_WORKFLOW;
const ONLY = process.env.DANYWHERE_CHANGES ?? "";
const LIST = process.env.DANYWHERE_LIST;
const PLAY = process.env.DANYWHERE_PLAY;

type OSType = Parameters<typeof setOsType>[0];

/** What the page shows, with its field open at `box`. */
interface Shown {
  workflow: Pretended;
  editing: WorkflowEditing;
  drawn: Drawn;
  box: DrawnBox | undefined;
}

let now: Shown;
let made: WorkflowEdit[] = [];
let refused: string[] = [];
/** What the page says once a change is saved, of each made. */
let saved: string[] = [];
let take: ((circle: number) => void) | null = null;

/** Why the page fell over with the last change, if it did. */
let fell: string | null = null;

/** Holds a page that falls over, so that the next box is played all the same. */
class Net extends Component<{ children: ReactNode }, { broken: boolean }> {
  state = { broken: false };
  static getDerivedStateFromError = () => ({ broken: true });
  componentDidCatch(error: unknown) {
    fell = String(error).slice(0, 90);
  }
  render() {
    return this.state.broken ? null : this.props.children;
  }
}

const CLOSED: Opened = {
  steps: [],
  other: [],
  alone: null,
  more: false,
  commands: [],
};

/** The field at a box, on the page as each change makes it. */
const Field = ({ start, os }: { start: Shown; os: OSType }) => {
  const [shown, setShown] = useState(start);
  const [opened, setOpened] = useState(CLOSED);
  now = shown;
  if (!shown.box) return null;
  const { workflow, editing, drawn, box } = shown;
  return (
    <BoxField
      {...{ box, editing, drawn, os, opened }}
      scope={DEFAULTS_SCOPE}
      onEdit={async (edit, says) => {
        let next: Pretended | string;
        try {
          next = editedBy(workflow, edit);
        } catch (error) {
          fell = `the stand-in: ${String(error).slice(0, 90)}`;
          return false;
        }
        if (typeof next === "string") {
          refused.push(next);
          return false;
        }
        made.push(edit);
        saved.push(says ?? "");
        let after: Drawn;
        try {
          after = await drawnOf(next, os);
        } catch {
          // The stand-in has no picture of it (a hold time that comes again):
          // compared it is all the same, without its box.
          setShown({ ...shown, workflow: next, box: undefined });
          return true;
        }
        const renamed =
          edit.op === "rename_key" ? { from: edit.from, to: edit.to } : null;
        const editingNow = editingOf(next);
        const at = { kind: "box", k: box.k } as const;
        const there = chosenThere(at, followPicture(drawn, after, renamed));
        setShown({
          workflow: next,
          editing: editingNow,
          drawn: after,
          box: boxOf(after, there),
        });
        return true;
      }}
      picking
      onPicking={() => {}}
      onTarget={(to) => (take = to)}
      onCapturing={() => {}}
      onClose={() => {}}
      notesOf={() => []}
      prompts={[]}
      onOpened={setOpened}
      onAdd={() => {}}
      onAddRelease={() => {}}
      onAdded={() => {}}
    />
  );
};

const open = async (start: Shown, os: OSType) => {
  cleanup();
  setOsType(os);
  made = [];
  saved = [];
  refused = [];
  fell = null;
  mockCommand("foreseeWorkflowEdit", async (_scope, edit) =>
    foreseenBy(now.workflow, edit as unknown as WorkflowEdit),
  );
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(now.workflow, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
  now = start;
  await renderPage(
    <Net>
      <Field start={start} os={os} />
    </Net>,
  );
};

const all = (css: string): HTMLElement[] => [
  ...document.querySelectorAll<HTMLElement>(css),
];
const button = (name: string, within = "") =>
  all(`${within} button`).find((one) => one.textContent === name);
const list = (name: string) =>
  all("[role=combobox]").find((one) => one.getAttribute("aria-label") === name);
const optionsNow = () =>
  all("[role=option]").map((one) => ({
    label: document.getElementById(`${one.id}-label`)?.textContent ?? "",
    can: one.getAttribute("aria-disabled") !== "true",
    one,
  }));
/** The question that stands open is answered as it proposes, and what can't be
 * as long as the box leads where it does is made with a new state. */
const confirm = async () => {
  await settle();
  const lead = all("[data-testid=action-not-changed] button")[0];
  if (lead?.hasAttribute("disabled")) refused.push("asked: a new state");
  else if (lead) await press(lead);
  const yes = all("[data-testid=action-leads] [data-form-foot] button").find(
    (one) => /^(Add|Change|Remove Action)$/.test(one.textContent ?? ""),
  );
  if (!yes) return;
  if (
    yes.hasAttribute("disabled") ||
    yes.getAttribute("aria-disabled") === "true"
  )
    refused.push(
      `asked: ${document.querySelector("[data-testid=action-leads] [data-form-foot]")?.textContent}`,
    );
  else await press(yes);
};

/** One change the field offers: its kind, what it is, and how it is made. */
interface Change {
  kind: string;
  what: string;
  make: () => Promise<void>;
  /** Known to have the page fall over: not played. */
  falls?: boolean;
  /** Made again in the other direction, once the field shows it. */
  back?: () => Promise<void>;
}

const leadTo = (circle: number) => async () => {
  await act(async () => take?.(circle));
  await settle();
  await confirm();
};
const choose = (name: string, at: number, label: string) => async () => {
  const lists = all("[role=combobox]").filter(
    (one) => one.getAttribute("aria-label") === name,
  );
  if (!lists[at]) return;
  await press(lists[at]);
  const option = optionsNow().find((one) => one.can && one.label === label);
  if (option) await press(option.one);
  await confirm();
};
const rename = (code: string) => async () => {
  await press(button("Change Key")!);
  await pressKeys(code);
};

const EVENT = "Event";
const ADD = "Add an action";
const MOVES = [
  "All Actions Only as It Is Let Go Of",
  "All Actions Already as It Is Pressed",
];

/** Every change the open field offers; with `known` the one the page is known
 * to fall over too. */
const offered = async (known = false): Promise<Change[]> => {
  const { editing, drawn, box } = now;
  const tap = oneTapOf(drawn, box!);
  const [last] = (tap?.release ?? box!).exits;
  const { from, to, on } = editing.exits.find(({ id }) => id === last)!;
  const found: Change[] = canBeLedTo(editing, to)
    // A release led back to where its key is down leaves a state that nothing
    // but itself leads out of, and the page falls over it (`onlyWaits`).
    .filter((circle) => circle !== to && (known || circle !== from))
    // Where something else runs than where it leads now the program turns it
    // down, so a sample leaves that out.
    .filter(
      (circle) =>
        known ||
        EVERY ||
        phaseOfCircle(editing, circle) === phaseOfCircle(editing, to),
    )
    .map((circle) => ({
      kind: circle === 0 ? "leads to rest" : "leads elsewhere",
      what: `leads to ${circle}`,
      make: leadTo(circle),
      back: leadTo(to),
      falls: circle === from && on === "release",
    }));
  const leads = tap ? "Then it leads to" : "Leads to";
  if (list(leads))
    found.push({
      kind: "leads to a new state",
      what: "leads to a new state",
      make: choose(leads, 0, "a new state"),
      back: leadTo(to),
    });
  const events = list(EVENT);
  if (events) {
    const was = events.textContent!;
    await press(events);
    for (const { label, can } of optionsNow())
      if (can && !was.includes(label))
        found.push({
          kind: `event ${label}`,
          what: `event ${label}`,
          make: choose(EVENT, 0, label),
        });
    await press(events);
  }
  const halves = all("[data-testid=box-steps]");
  halves.forEach((half, at) => {
    const which = half.dataset.half ?? "box";
    const removing = [...half.querySelectorAll<HTMLElement>("[data-removes]")];
    removing.forEach((one, step) => {
      if (one.getAttribute("aria-disabled") !== "true")
        found.push({
          kind: `without an action at its ${which}`,
          what: `without action ${step} of its ${which}`,
          make: async () => {
            await press(
              all("[data-testid=box-steps]")[at].querySelectorAll(
                "[data-removes]",
              )[step],
            );
            await confirm();
          },
        });
    });
  });
  const adding = all("[role=combobox]").filter(
    (one) => one.getAttribute("aria-label") === ADD,
  );
  for (const [at, one] of adding.entries()) {
    const which = halves[at]?.dataset.half ?? "box";
    await press(one);
    for (const { label, can } of optionsNow())
      if (can)
        found.push({
          kind: `an action more at its ${which}`,
          what: `"${label}" at its ${which}`,
          make: choose(ADD, at, label),
        });
    await press(one);
  }
  for (const [at, name] of MOVES.entries())
    if (button(name))
      found.push({
        kind: name,
        what: name,
        make: () => press(button(name)!),
        back: async () => {
          const other = button(MOVES[1 - at]);
          if (other) await press(other);
        },
      });
  if (button("Change Key"))
    found.push({
      kind: "another key",
      what: "another key",
      make: rename("F9"),
    });
  const remove = ["Remove Key", "Remove Box", "Remove Actions at the Release"]
    .map((name) => button(name))
    .find(Boolean);
  if (remove)
    found.push({
      kind: "removed",
      what: "removed",
      make: async () => {
        const name = remove.textContent!;
        await press(button(name)!);
      },
    });
  return found;
};

/** What a person means who changes something at `box`: that box, of a tap the
 * key as it is pressed there. */
const meantAt = ({ drawn, box }: Shown): Meant => ({
  exits: new Set((oneTapOf(drawn, box!)?.first ?? box!).exits),
});

/** The entries of the file a change reached that aren't those of the box whose
 * field is open: each stays as it is, also where the page says that it doesn't
 * (user, 2026-12-29: a box is one entry). One that nothing leads to any more
 * goes, and another key is that of the whole way, pressed, held and let go of. */
const reached = (
  { workflow, drawn, box }: Shown,
  after: Pretended,
  kind: string,
): string[] => {
  const tap = oneTapOf(drawn, box!);
  const own = tap ? [...tap.first.exits, ...tap.release.exits] : box!.exits;
  const isKey = kind === "another key";
  const entry = ({ from, on, keys, ms, to, steps, pieces }: EditableExit) =>
    JSON.stringify([from, on, ms, to, pieces, ...(isKey ? [] : [keys, steps])]);
  const now = new Map(after.exits.map((exit) => [exit.id, entry(exit)]));
  return workflow.exits.flatMap((exit) => {
    const is = now.get(exit.id);
    return own.includes(exit.id) || is === undefined || is === entry(exit)
      ? []
      : [`${exit.id} was ${entry(exit)}, is ${is}`];
  });
};

interface Found {
  kind: string;
  told: string;
  dictates: boolean;
}
interface Tally {
  made: Map<string, number>;
  refused: Map<string, number>;
  nothing: Map<string, number>;
  found: Found[];
  /** What the page fell over with. Known, and no matter of the others: a
   * release led into a state that only waits for releases, round in a circle,
   * is walked without an end (`onlyWaits`). */
  fell: string[];
}

const count = (into: Map<string, number>, name: string) =>
  into.set(name, (into.get(name) ?? 0) + 1);

/** How often a sample tries one kind of change at one kind of box until the
 * program takes it. */
const TRIES = 4;

/** Plays every change at every box of `workflow`, or a sample of them. */
const played = async (
  name: string,
  workflow: Pretended,
  os: OSType,
  every = EVERY,
): Promise<Tally> => {
  const tally: Tally = {
    made: new Map(),
    refused: new Map(),
    nothing: new Map(),
    found: [],
    fell: [],
  };
  const editing = editingOf(workflow);
  const drawn = await drawnOf(workflow, os);
  const known = new Set<string>();
  const tried = new Map<string, number>();
  for (const box of drawn.boxes.filter(({ exits }) => exits.length > 0)) {
    const start: Shown = { workflow, editing, drawn, box };
    const tap = oneTapOf(drawn, box);
    const shares =
      !!tap &&
      drawn.boxes.some(
        (one) => one !== tap.first && one.on !== "release" && one.to === box.to,
      );
    const kindOf = [
      box.on,
      tap ? "tap" : "alone",
      shares ? "shared" : "",
      box.recording ?? "",
      box.exits.length > 1 ? "several" : "",
    ].join(" ");
    await open(start, os);
    const changes = await offered();
    for (const change of changes) {
      const sort = `${kindOf} / ${change.kind}`;
      if (!change.kind.includes(ONLY)) continue;
      if (!every && (known.has(sort) || (tried.get(sort) ?? 0) >= TRIES))
        continue;
      count(tried, sort);
      await open(start, os);
      const meant = meantAt(start);
      const tell = (turn: string) => {
        const renamed = made.flatMap((edit) =>
          edit.op === "rename_key" ? [{ from: edit.from, to: edit.to }] : [],
        )[0];
        const changed = now.workflow.exits
          .filter(({ id }) => !meant.exits.has(id))
          .flatMap((exit) => {
            const was = workflow.exits.find(({ id }) => id === exit.id);
            return was && was.to !== exit.to
              ? [
                  `${exit.id} of ${exit.from} leads to ${exit.to}, was ${was.to}`,
                ]
              : [];
          });
        const entries = reached(start, now.workflow, change.kind);
        if (entries.length > 0)
          tally.found.push({
            kind: `${turn}: ${change.kind}, another entry`,
            dictates: true,
            told: `${name}, box "${box.event}" out of ${box.from} [${box.exits}], ${turn}: ${change.what} => ${entries.length} other entries: ${entries[0]}`,
          });
        const others = otherwise(workflow, now.workflow, { ...meant, renamed });
        if (others.length === 0) return;
        const [first] = [...others].sort(
          (a, b) =>
            Number(b.dictates) - Number(a.dictates) ||
            a.way.length - b.way.length,
        );
        tally.found.push({
          kind: `${turn}: ${change.kind}`,
          dictates: others.some(({ dictates }) => dictates),
          told:
            `${name}, box "${box.event}" out of ${box.from} [${box.exits}], ${turn}: ${change.what}` +
            ` => ${others.length} other(s): ${first.way.join(", ")}: ${first.exit} ${first.what}` +
            (changed.length ? `; ${changed.join("; ")}` : ""),
        });
      };
      const falls = () => {
        if (fell === null) return false;
        tally.fell.push(
          `box "${box.event}" out of ${box.from} [${box.exits}]: ${change.what}: ${fell}`,
        );
        return true;
      };
      await change.make();
      if (falls()) continue;
      if (made.length === 0) {
        count(
          refused.length ? tally.refused : tally.nothing,
          refused.length
            ? `${change.kind} (${refused[0].split(":")[0]} ${refused[0].split(":")[1] ?? ""})`
            : change.kind,
        );
        continue;
      }
      known.add(sort);
      count(tally.made, change.kind);
      tell("once");
      if (!change.back || !now.box) continue;
      const before = made.length;
      await change.back();
      if (falls()) continue;
      if (made.length === before) {
        count(
          refused.length ? tally.refused : tally.nothing,
          `back (${refused[refused.length - 1]?.slice(0, 60) ?? ""})`,
        );
        continue;
      }
      count(tally.made, "back");
      tell("there and back");
    }
  }
  return tally;
};

/** One line for `everyBox.ts`, there at once also where the page never comes
 * back from the change that follows. */
const line = (what: string, of: object) =>
  appendFileSync(
    process.env.DANYWHERE_LINES!,
    `EVERY ${what} ${JSON.stringify(of)}\n`,
  );

const text = () => document.body.textContent ?? "";

/** The boxes with a field, and the page with it open at each. */
const boxesOf = async (workflow: Pretended, os: OSType): Promise<Shown[]> => {
  const editing = editingOf(workflow);
  const drawn = await drawnOf(workflow, os);
  return drawn.boxes
    .filter(({ exits }) => exits.length > 0)
    .map((box) => ({ workflow, editing, drawn, box }));
};

/** Lists the changes at each n-th box: what the box is, whether one of its
 * exits begins or ends a recording, and what its field says. */
const listed = async (workflow: Pretended, os: OSType, part: string) => {
  const [mine, of] = part.split("/").map(Number);
  const boxes = await boxesOf(workflow, os);
  for (const [at, start] of boxes.entries()) {
    if (at % of !== mine) continue;
    const began = Date.now();
    const box = start.box!;
    const tap = oneTapOf(start.drawn, box);
    await open(start, os);
    const says = text();
    const changes = await offered(true);
    const ids = tap ? [...tap.first.exits, ...tap.release.exits] : box.exits;
    const own = workflow.exits.filter(({ id }) => ids.includes(id));
    const does = own.flatMap(({ steps }) =>
      (steps as { do: string }[]).map((step) => step.do),
    );
    const froms = workflow.exits
      .filter(({ id }) => box.exits.includes(id))
      .map(({ from }) => from);
    line("box", {
      at,
      on: box.on,
      event: box.event,
      exits: box.exits,
      froms,
      to: box.to,
      tap: tap && [tap.first.exits, tap.release.exits],
      recording: box.recording ?? null,
      does,
      into: workflow.exits
        .filter(({ on, to }) => on !== "release" && froms.includes(to))
        .map(({ id }) => id),
      says,
      ms: Date.now() - began,
      changes: changes.map(({ kind, what, back, falls }) => ({
        kind,
        what,
        back: !!back,
        falls: !!falls,
      })),
    });
  }
};

/** Differences by number, the exits they are at, and the nearest few, those of
 * a dictation first. */
const briefly = (all: Otherwise[]) => ({
  n: all.length,
  dictating: all.filter(({ dictates }) => dictates).length,
  exits: [...new Set(all.map(({ exit }) => exit.split(":")[0]))],
  nearest: [...all]
    .sort(
      (a, b) =>
        Number(b.dictates) - Number(a.dictates) || a.way.length - b.way.length,
    )
    .slice(0, 5),
});

/** Plays the changes of the list, `[box, change]` each, and tells of every one
 * what became of it. */
const playedOf = async (
  workflow: Pretended,
  os: OSType,
  list: [number, number][],
) => {
  const boxes = await boxesOf(workflow, os);
  let here = -1;
  let changes: Change[] = [];
  for (const [at, nr] of list) {
    const start = boxes[at];
    if (at !== here) {
      await open(start, os);
      changes = await offered(true);
      here = at;
    }
    const change = changes[nr];
    const box = start.box!;
    const tap = oneTapOf(start.drawn, box);
    line("start", { at, nr });
    const began = Date.now();
    await open(start, os);
    const meant = meantAt(start);
    const turns: object[] = [];
    const tell = (turn: string) => {
      const renamed = made.flatMap((edit) =>
        edit.op === "rename_key" ? [{ from: edit.from, to: edit.to }] : [],
      )[0];
      const others = otherwise(workflow, now.workflow, { ...meant, renamed });
      const named = others;
      // And of one there and back the box itself.
      const all =
        turn === "back" || (box.on === "release" && !tap)
          ? otherwise(workflow, now.workflow, { exits: new Set(), renamed })
          : [];
      const only = named.filter(
        (one) =>
          !others.some(
            ({ exit, what }) => exit === one.exit && what === one.what,
          ),
      );
      turns.push({
        turn,
        others: briefly(others),
        named: briefly(only),
        all: briefly(all),
        saved,
        says: named.length > 0 ? text() : "",
        edits: named.length > 0 || all.length > 0 ? made : [],
      });
    };
    await change.make();
    let became = "made";
    let why = "";
    if (fell !== null) [became, why] = ["fell", fell];
    else if (made.length === 0)
      [became, why] = refused.length
        ? ["refused", refused[0]]
        : ["nothing", ""];
    else {
      tell("once");
      if (change.back && now.box) {
        const before = made.length;
        await change.back();
        if (fell !== null) [became, why] = ["back fell", fell];
        else if (made.length === before)
          [became, why] = ["no way back", refused[refused.length - 1] ?? ""];
        else tell("back");
      }
    }
    line("done", {
      at,
      nr,
      kind: change.kind,
      what: change.what,
      became,
      why: why.slice(0, 120),
      turns,
      ms: Date.now() - began,
    });
  }
};

/** What was played and found, by kind, each with its shortest example. */
const summary = (name: string, { found, fell, ...counts }: Tally): string => {
  const kinds = new Map<string, Found[]>();
  for (const one of found)
    kinds.set(one.kind, [...(kinds.get(one.kind) ?? []), one]);
  const words = (of: Map<string, number>) =>
    [...of].map(([what, n]) => `${what} ${n}`).join(", ");
  return [
    `${name}: made ${words(counts.made)}`,
    `  refused ${words(counts.refused)}; nothing came of ${words(counts.nothing)}`,
    `  the page fell over ${fell.length} times: ${fell[0] ?? ""}`,
    ...[...kinds].map(([kind, all]) => {
      const dictating = all.filter(({ dictates }) => dictates);
      const [least] = [...(dictating.length ? dictating : all)].sort(
        (a, b) => a.told.length - b.told.length,
      );
      return `  ${all.length} x ${kind}, ${dictating.length} hit a dictation: ${least.told}`;
    }),
  ].join("\n");
};

const holds = async (name: string, workflow: Pretended, os: OSType) => {
  const began = Date.now();
  const tally = await played(name, workflow, os);
  console.info(`${summary(name, tally)}\n  in ${Date.now() - began} ms`);
  expect(tally.made.size).toBeGreaterThan(ONLY ? 0 : 3);
  expect(tally.found.map(({ told }) => told).slice(0, 20)).toEqual([]);
};

const ownWorkflow = () =>
  pretended(JSON.parse(readFileSync(OWN_FILE!, "utf8")) as Stored);

describe.skipIf(!LIST && !PLAY)("for everyBox.ts", () => {
  test.skipIf(!LIST)("list the changes", () =>
    listed(ownWorkflow(), "macos", LIST!),
  );
  test.skipIf(!PLAY)("play the changes", () =>
    playedOf(
      ownWorkflow(),
      "macos",
      JSON.parse(readFileSync(PLAY!, "utf8")) as [number, number][],
    ),
  );
});

describe.skipIf(!!LIST || !!PLAY)(
  "a change at one box leaves every other key as it was",
  () => {
    for (const os of ["macos", "windows", "linux"] as const)
      test(`in the factory's workflow on ${os}`, () =>
        holds(`factory on ${os}`, FACTORY[os], os));

    test("in one with a second area, whose recordings end in it", () =>
      holds("second area", withArea(FACTORY.macos, "ctrl+space"), "macos"));

    test.skipIf(!OWN_FILE)("in the workflow of a file", () =>
      holds("the file's", ownWorkflow(), "macos"),
    );
  },
);
