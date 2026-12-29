// DanyWhere: a change at one box changes that box and nothing else. Every change
// its field offers (`BoxField`) is made at the boxes of whole workflows, by the
// page's own field, once and there and back again, and after each every other
// entry of the file is as it was, also the other half of a tap, whatever the
// page says of it (`reached`), and all other keys do what they did
// (`testdata/otherWays.ts`). Another key alone goes for the press, the hold time
// and the release, as its button says. Each kind of change (`KINDS`) has to have
// been made in each workflow: a button the test no longer finds turns it red.
// The program's side is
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
import { downAfter, surelyDownAt } from "./possibleHere";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { err, mockCommand } from "@/test/bindings-mock";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { BoxField, type Opened } from "./BoxField";
import { canBeLedTo, phaseOfCircle } from "./circleFacts";
import { boxOf, chosenThere, followPicture } from "./followPicture";
import { mainKeyOf } from "@/lib/keyPress";
import { oneTapOf } from "./landing";
import {
  drawnOf,
  FACTORY,
  pretended,
  withArea,
  type Stored,
} from "./testdata/factoryWorkflows";
import { stepsOf } from "./stepsOfExit";
import {
  isWaiting,
  otherwise,
  pressesBefore,
  type Meant,
  type Otherwise,
} from "./testdata/otherWays";
import {
  editedBy,
  editingOf,
  foreseenBy,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";

setDefaultTimeout(900_000);
afterEach(cleanup);

/** Whether a key is surely down after `one`. */
const staysDown = (editing: WorkflowEditing) => (one: EditableExit) =>
  downAfter(
    surelyDownAt(editing, [one.from]),
    one.on,
    one.keys ?? "",
    stepsOf(one),
  ).length > 0;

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
/** The kinds of question the page put before the change, each answered with
 * its button, which names all it does. */
let answered: string[] = [];

/** Why the page fell over with the last change, if it did, or what the
 * stand-in lacks for it, which begins with `LACKS`. */
const LACKS = "the stand-in";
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
          fell = `${LACKS}: ${String(error).slice(0, 90)}`;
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
      endless={() => false}
      onAddRelease={() => {}}
      onOwnRelease={() => {}}
      onRemoved={() => {}}
      onUndo={null}
    />
  );
};

const open = async (start: Shown, os: OSType) => {
  cleanup();
  setOsType(os);
  made = [];
  saved = [];
  refused = [];
  answered = [];
  fell = null;
  // What the stand-in can't do it turns down here, and says so once it is asked
  // to make it (`onEdit`).
  mockCommand("foreseeWorkflowEdit", async (_scope, edit) => {
    try {
      return foreseenBy(now.workflow, edit as unknown as WorkflowEdit);
    } catch {
      return err(LACKS);
    }
  });
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    try {
      const next = editedBy(now.workflow, edit as unknown as WorkflowEdit);
      return typeof next === "string" ? next : null;
    } catch {
      return LACKS;
    }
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
/** What the page asks before it changes more than the box, by its test id. */
const QUESTIONS = {
  "action-not-changed": "an action asked first",
  "box-asked-first": "a target or an event asked first",
};
/** The question that stands open is answered with its button. */
const confirm = async () => {
  await settle();
  for (const [id, kind] of Object.entries(QUESTIONS)) {
    const [yes] = all(`[data-testid=${id}] button`);
    if (!yes) {
      if (all(`[data-testid=${id}]`).length > 0)
        refused.push(`${kind}: nothing would do`);
    } else if (yes.hasAttribute("disabled")) refused.push(`${kind}: grey`);
    else {
      answered.push(kind);
      await press(yes);
      await settle();
    }
  }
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
const CHANGE_KEY = "Change Key";
const REMOVE = "Delete Box";
const EVENT = "Event";
const LEADS = "Leads to";
const ADD = "Add an action";
const ANOTHER_KEY = "another key";
/** The one pressed for it, which no workflow here has. */
const NEW_KEY = "f9";
/** The kinds of change a box can have, by what they begin with: each has to be
 * made in every workflow, and each question answered. */
const KINDS = [
  "leads to rest",
  "leads elsewhere",
  "leads to a new state",
  "another event",
  "without an action",
  "an action more",
  ANOTHER_KEY,
  "removed",
  ...Object.values(QUESTIONS),
];

/** Every change the open field offers; with `known` the one the page is known
 * to fall over too. */
const offered = async (known = false): Promise<Change[]> => {
  const { editing, box } = now;
  const exits = editing.exits.filter(({ id }) => box!.exits.includes(id));
  const { from, to, on } = exits[0];
  const found: Change[] = canBeLedTo(editing, to)
    // A release led back to where its key is down leaves a state that nothing
    // but itself leads out of, and the page falls over it (`onlyWaits`).
    .filter((circle) => circle !== to && (known || circle !== from))
    // To rest with its key down the box wouldn't run.
    .filter((circle) => circle !== 0 || !exits.some(staysDown(editing)))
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
  if (list(LEADS))
    found.push({
      kind: "leads to a new state",
      what: "leads to a new state",
      make: choose(LEADS, 0, "a new state"),
      back: leadTo(to),
    });
  const events = list(EVENT);
  if (events) {
    const was = events.textContent!;
    await press(events);
    for (const { label, can } of optionsNow())
      if (can && !was.includes(label))
        found.push({
          kind: `another event: ${label}`,
          what: `event ${label}`,
          make: choose(EVENT, 0, label),
        });
    await press(events);
  }
  for (const [step, one] of all(
    "[data-testid=box-steps] [data-removes]",
  ).entries())
    if (one.getAttribute("aria-disabled") !== "true")
      found.push({
        kind: "without an action",
        what: `without action ${step}`,
        make: async () => {
          await press(all("[data-testid=box-steps] [data-removes]")[step]);
          await confirm();
        },
      });
  const adding = list(ADD);
  if (adding) {
    await press(adding);
    for (const { label, can } of optionsNow())
      if (can)
        found.push({
          kind: "an action more",
          what: `"${label}" added`,
          make: choose(ADD, 0, label),
        });
    await press(adding);
  }
  if (button(CHANGE_KEY))
    found.push({
      kind: ANOTHER_KEY,
      what: ANOTHER_KEY,
      make: async () => {
        await press(button(CHANGE_KEY)!);
        await pressKeys(NEW_KEY.toUpperCase());
        await confirm();
      },
    });
  if (button(REMOVE))
    found.push({
      kind: "removed",
      what: "removed",
      make: async () => {
        await press(button(REMOVE)!);
        await settle();
      },
    });
  return found;
};

/** The entries another key at `box` is meant for: the box, and the presses its
 * hold time or release belongs to. */
const ofItsKey = ({ workflow, box }: Shown): string[] => {
  const presses = pressesBefore(workflow);
  return box!.exits.flatMap((id) => [id, ...(presses.get(id) ?? [])]);
};

/** What a person means who makes a change of that kind at `box`: that box, and
 * with another key the press it belongs to. */
const meantAt = (shown: Shown, kind: string): Meant => ({
  exits: new Set(kind === ANOTHER_KEY ? ofItsKey(shown) : shown.box!.exits),
});

/** `exit` once the box `of` is on the key pressed here. */
const onNewKey = (exit: EditableExit, of: EditableExit): EditableExit => {
  const isIts = (keys: unknown) =>
    typeof keys === "string" && mainKeyOf(keys) === mainKeyOf(of.keys ?? "");
  return {
    ...exit,
    keys: exit.on !== "command" && isIts(exit.keys) ? NEW_KEY : exit.keys,
    steps: stepsOf(exit).map((step) =>
      step.do === "pass_key" && isIts(step.key)
        ? { ...step, key: NEW_KEY }
        : step,
    ) as EditableExit["steps"],
  };
};

/** The entries of the file a change reached that aren't those of the box whose
 * field is open, the other half of its tap among them: each stays as it is, also
 * where the page says that it doesn't (user, 2026-12-29: a box is one entry),
 * and none is added. One goes only with a box removed, whose button says so
 * before, or once the page has `asked`. No other entry is one that is there
 * again under another number once the box itself was led to rest (`toRest`): the
 * same event of the same key, which does the same and leads to the same state,
 * in the state that waits for that key before rest. How many those are is
 * `again`. With another key what waits for the box's key may be on the new one,
 * and beside one that stays another may stand that does the same for the new
 * key: how many those are is `beside`. That it is where it has to be, and
 * nowhere else, `otherwise` and the stand-in's own test hold. */
const reached = (
  shown: Shown,
  after: Pretended,
  kind: string,
  asked: boolean,
  toRest: boolean,
): { entries: string[]; again: number; beside: number } => {
  const { workflow, box } = shown;
  const isKey = kind === ANOTHER_KEY;
  const mine = isKey ? ofItsKey(shown) : box!.exits;
  const own = workflow.exits.find(({ id }) => mine.includes(id))!;
  const entry = ({ from, on, keys, ms, to, steps, pieces }: EditableExit) =>
    JSON.stringify([from, on, ms, to, pieces, steps, keys]);
  /** Whether `exit` is there as it was, or as another key for the box has it. */
  const isAsMeant = (exit: EditableExit, is: EditableExit): boolean => {
    const onNew = isKey && entry(is) === entry(onNewKey(exit, own));
    if (isKey && mine.includes(exit.id)) return onNew;
    const isPressOfIts =
      exit.on === "press" &&
      mainKeyOf(exit.keys ?? "") === mainKeyOf(own.keys ?? "");
    return entry(is) === entry(exit) || (onNew && !isPressOfIts);
  };
  const now = new Map(after.exits.map((exit) => [exit.id, exit]));
  /** Whether `one`, which is new, does for the new key what an entry beside it
   * does for the one the box was on. */
  const isBeside = (one: EditableExit): boolean =>
    isKey &&
    workflow.exits.some((exit) => {
      const is = now.get(exit.id);
      return (
        isWaiting(exit) &&
        is !== undefined &&
        entry(is) === entry(exit) &&
        entry(exit) !== entry(one) &&
        entry(onNewKey(exit, own)) === entry(one)
      );
    });
  const was = new Set(workflow.exits.map(({ id }) => id));
  // A box that leaves the end it shared is a new entry in its own place.
  const inPlace = (exit: EditableExit) =>
    workflow.exits.some(
      (one) =>
        box!.exits.includes(one.id) &&
        !now.has(one.id) &&
        [one.from, one.on, one.keys].join() ===
          [exit.from, exit.on, exit.keys].join(),
    );
  const added = after.exits.filter((one) => !was.has(one.id) && !inPlace(one));
  const same = ({ on, keys, ms, to, steps, pieces }: EditableExit) =>
    JSON.stringify([on, keys, ms, to, steps, pieces]);
  /** The states the box leads to in which nothing is but keys let go of. */
  const waiting = after.exits
    .filter((one) => mine.includes(one.id) || inPlace(one))
    .map(({ to }) => to)
    .filter((state) =>
      after.exits.every(({ from, on }) => from !== state || on === "release"),
    );
  /** Each entry that went, with the one it is again. */
  const again = new Map<string, string>();
  if (toRest)
    for (const exit of workflow.exits) {
      if (now.has(exit.id) || mine.includes(exit.id)) continue;
      const is = added.find(
        (one) =>
          waiting.includes(one.from) &&
          same(one) === same(exit) &&
          ![...again.values()].includes(one.id),
      );
      if (is) again.set(exit.id, is.id);
    }
  const entries = [
    ...workflow.exits.flatMap((exit) => {
      if (!isKey && mine.includes(exit.id)) return [];
      const is = now.get(exit.id);
      if (!is)
        return asked || kind === "removed" || again.has(exit.id)
          ? []
          : [`${exit.id} went unasked, was ${entry(exit)}`];
      return isAsMeant(exit, is)
        ? []
        : [`${exit.id} was ${entry(exit)}, is ${entry(is)}`];
    }),
    ...added
      .filter((one) => ![...again.values()].includes(one.id) && !isBeside(one))
      .map((exit) => `${exit.id} is new: ${entry(exit)}`),
  ];
  return { entries, again: again.size, beside: added.filter(isBeside).length };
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
  /** The changes the stand-in can't make: not played, and no kind counts as
   * made by them. */
  lacks: Map<string, number>;
  /** The entries that are there again under another number (`reached`). */
  again: number;
  /** Those a new key has of its own beside another's (`reached`). */
  beside: number;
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
    lacks: new Map(),
    again: 0,
    beside: 0,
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
      // Whether another box is on the same key where one leads differs from box
      // to box, so another key is given to each.
      if (
        !every &&
        change.kind !== ANOTHER_KEY &&
        (known.has(sort) || (tried.get(sort) ?? 0) >= TRIES)
      )
        continue;
      count(tried, sort);
      await open(start, os);
      const meant = meantAt(start, change.kind);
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
        const { entries, again, beside } = reached(
          start,
          now.workflow,
          change.kind,
          answered.length > 0,
          turn === "once" && change.kind === "leads to rest",
        );
        tally.again += again;
        tally.beside += beside;
        if (entries.length > 0)
          tally.found.push({
            kind: `${turn}: ${change.kind}, another entry`,
            dictates: true,
            told: `${name}, box "${box.event}" out of ${box.from} [${box.exits}], ${turn}: ${change.what} => ${entries.length} other entries: ${entries.slice(0, 8).join("; ")}`,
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
        if (fell.startsWith(LACKS)) count(tally.lacks, change.kind);
        else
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
      for (const kind of answered) count(tally.made, kind);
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
    const own = workflow.exits.filter(({ id }) => box.exits.includes(id));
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
    const meant = meantAt(start, change.kind);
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
    `  not played, since the stand-in can't: ${words(counts.lacks)}`,
    `  led to rest, an entry under another number: ${counts.again}`,
    `  another key, an entry of its own beside theirs: ${counts.beside}`,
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

/** `none`: the kinds of change no box of `workflow` can have. */
const holds = async (
  name: string,
  workflow: Pretended,
  os: OSType,
  none: string[] = [],
) => {
  const began = Date.now();
  const tally = await played(name, workflow, os);
  console.info(`${summary(name, tally)}\n  in ${Date.now() - began} ms`);
  const names = [...tally.made.keys()];
  const never = KINDS.filter(
    (kind) => kind.includes(ONLY) && !names.some((one) => one.startsWith(kind)),
  );
  expect([name, "never made", never]).toEqual([
    name,
    "never made",
    none.filter((kind) => kind.includes(ONLY)),
  ]);
  expect([name, "not played", ...tally.lacks]).toEqual([name, "not played"]);
  // Of the boxes given another key some lead where others are on the same key;
  // a release that belongs to several presses offers none.
  if (ANOTHER_KEY.includes(ONLY))
    expect([name, tally.beside > 0]).toEqual([name, true]);
  // Every box played there is finds what the head says of it.
  if (!EVERY) expect(tally.fell).toEqual([]);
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
        // What leads elsewhere there than to rest leaves its key down.
        holds(`factory on ${os}`, FACTORY[os], os, ["leads to rest"]));

    test("in one with a second area, whose recordings end in it", () =>
      holds("second area", withArea(FACTORY.macos, "ctrl+space"), "macos"));

    test.skipIf(!OWN_FILE)("in the workflow of a file", () =>
      holds("the file's", ownWorkflow(), "macos"),
    );
  },
);
