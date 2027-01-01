import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type WorkflowEditing, type WorkflowView } from "@/bindings";
import { namesDrawn, noteDrawn } from "@/lib/circleNumbers";
import { placeOfScope, type Scope } from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import { workflowColours } from "@/lib/workflowDiagram/appColours";
import type { Drawn, DrawnAt, DrawnBox } from "@/lib/workflowDiagram/draw";
import { drawView } from "@/lib/workflowDiagram/drawView";
import type { ValueWords } from "@/lib/workflowDiagram/fromView";
import {
  atOf,
  boxOf,
  changedBoxes,
  circleOf,
  chosenThere,
  followPicture,
  renumbered,
  type Chosen,
  type Followed,
  type Renamed,
} from "./followPicture";
import { endDrafts, holdsBegun, renumberDrafts } from "./newExitDrafts";
import { partName, type BegunField } from "./useBegunFields";
import type { AddedExit } from "./NewCommandField";
import { addedBranch, opensNext, type AddedBranch } from "./addedBranch";
import { atRest, standThere, type Stand } from "./pictureWalk";
import { stepsNow, stepsOf, type Step } from "./stepsOfExit";
import type { Moved, View } from "./WorkflowPicture";

/** A layer's workflow as the program says it, and what the page can change
 * of it: read together, so the field never offers one picture's box with
 * another one's steps. */
interface Read {
  scopeKey: string;
  round: number;
  view: WorkflowView | null;
  editing: WorkflowEditing | null;
}

/** What the page shows: what was read, with its picture. */
export interface Shown extends Read {
  drawn: Drawn | null;
  /** What of the picture before is where in this one. */
  moved?: { first: Moved | null; all: Moved[] };
  /** Where the steps of the chosen box stand now, by where they stood, after
   * a change that wasn't made at them: one taken back or made elsewhere. */
  steps?: (number | null)[];
}

/** The last picture of a layer, by which what is chosen is found again once
 * one couldn't be read or drawn meanwhile. */
interface Last {
  scopeKey: string;
  drawn: Drawn;
  /** The last one of which was known what can be changed. */
  known: { drawn: Drawn; editing: WorkflowEditing } | null;
}

/** Where a box lay as a change was made at it, by its layer and exit: taken
 * away and back, it lies there again. As long as the steps of "Undo". */
const worked = new Map<string, Pick<Moved, "from" | "laid">>();

/** A change on its way, from the moment it is handed over until its picture
 * is there. */
interface Pending {
  /** The picture it was made in, and what was chosen there. */
  drawn: Drawn;
  chosen: Chosen | null;
  renamed: Renamed | null;
  /** The program answered: the next picture has it. */
  answered: boolean;
  /** The exit it added, whose box is then chosen. */
  added?: AddedExit;
  /** It takes another back: the keyboard goes where that shows. */
  undoes: boolean;
}

/** A state with its latest value, also before that is rendered: a store the
 * page reads renders it at once, without what was only set (React's lanes),
 * and the next picture may come in between. */
const useLatest = <T>(first: T) => {
  const [value, put] = useState(first);
  const latest = useRef(first);
  const set = useCallback((next: T) => {
    latest.current = next;
    put(next);
  }, []);
  return [value, set, latest] as const;
};

/** After how long the page says that a picture is still being drawn, in
 * milliseconds: a small one is there before that. */
const SLOW = 400;

const NOTHING: ReadonlySet<number> = new Set();

/** Whether an action of `before` stands at another place in `after`, or is
 * gone. */
export const haveMoved = (before: Step[], after: Step[]): boolean =>
  stepsNow(before, after).some((to, at) => to !== at);

/** The middle of a circle, which is as large as its lines need: with one line
 * less it stays there all the same. */
const middle = ({ x, y, width, height }: DrawnAt): DrawnAt => ({
  x: x + width / 2,
  y: y + height / 2,
  width: 0,
  height: 0,
});

/** Every box and circle followed, where it was and where it is. */
const allMoved = (before: Drawn, followed: Followed): Moved[] => [
  ...before.boxes.flatMap((box) => {
    const there = followed.boxes.get(box.k);
    return there ? [{ from: box.at, to: there.at }] : [];
  }),
  ...before.states.flatMap((state) => {
    const there = followed.circles.get(state.id);
    return there ? [{ from: middle(state.at), to: middle(there.at) }] : [];
  }),
];

/** What stays at its place: the chosen box or circle; for one that's gone the
 * circle it left, and where that is gone too, as with a tap whose release was
 * chosen, the nearest one before it on the way from rest. */
export const firstMoved = (
  before: Drawn,
  after: Drawn,
  chosen: Chosen | null,
  followed: Followed,
): Moved | null => {
  const from = atOf(before, chosen);
  const to = atOf(after, chosenThere(chosen, followed));
  if (from && to)
    return chosen?.kind === "circle"
      ? { from: middle(from), to: middle(to) }
      : { from, to };
  const start = boxOf(before, chosen)?.from ?? circleOf(before, chosen)?.number;
  const back = new Set(start === undefined ? [] : [start]);
  for (const number of back) {
    const circle = before.states.find((state) => state.number === number);
    const there = circle && followed.circles.get(circle.id);
    if (there)
      return { from: middle(circle.at), to: middle(there.at), gone: true };
    for (const box of before.boxes) if (box.to === number) back.add(box.from);
  }
  return null;
};

/**
 * DanyWhere: the workflow of the page's layer, read from the program and
 * drawn, again after each change of it or of the settings; and what is
 * chosen in the picture, followed from one picture into the next
 * (`followPicture.ts`), with the boxes the last change changed, until the
 * person goes on, and where
 * the keyboard stands in it (`pictureWalk.ts`).
 */
export const useDrawnWorkflow = (
  scope: Scope,
  settings: unknown,
  os: OSType,
  dark: boolean,
  valueWords: ValueWords,
  compact: boolean,
  laidNow: { current?: () => View },
) => {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const scopeKey = JSON.stringify(scope);
  const [read, setRead] = useState<Read | undefined>(undefined);
  const [viewFailed, setViewFailed] = useState(false);
  const [shown, setShown, shownNow] = useLatest<Shown | null>(null);
  const [failed, setFailed] = useState(false);
  const [chosen, setChosen, chosenNow] = useLatest<Chosen | null>(null);
  const [changed, setChanged, changedNow] =
    useLatest<ReadonlySet<number>>(NOTHING);
  /** What the last change added, in the picture that came with it. */
  const [addedNow, setAddedNow] = useState<AddedBranch | null>(null);
  const [stand, setStand, standNow] = useLatest<Stand | null>(null);
  /** The fields that are closed and hold something begun, followed from one
   * picture into the next as what is chosen is. */
  const [begunFields, setBegunFields, begunFieldsNow] = useLatest<BegunField[]>(
    [],
  );
  /** What of them went with its part of the picture, in words. */
  const [lost, setLost] = useState<string[]>([]);
  /** The next picture is another workflow's: the keyboard begins at rest. */
  const restNext = useRef(false);
  const [round, setRound] = useState(0);
  const pending = useRef<Pending | null>(null);
  const last = useRef<Last | null>(null);
  // As they are now, for the answers that come later.
  const now = useRef({ read, shown, scopeKey });
  now.current = { read, shown, scopeKey };

  // An edit names the steps or pieces of an exit as a whole, as the page
  // shows them: until it has read what the last change left, or the layer it
  // turned to, the next one would take that change back. The field shows
  // what stands in the picture, so its edits wait for that.
  const rounds = useRef(0);
  const readAgain = useCallback(() => {
    rounds.current += 1;
    if (pending.current) pending.current.answered = true;
    setRound(rounds.current);
  }, []);
  const behind = useCallback((inField: boolean) => {
    const { read, shown, scopeKey } = now.current;
    const seen = inField ? shown : read;
    return seen?.round !== rounds.current || seen.scopeKey !== scopeKey;
  }, []);

  /** A change goes out from the picture shown. */
  const begin = useCallback((renamed: Renamed | null, undoes = false) => {
    const [shown, chosen] = [shownNow.current, chosenNow.current];
    const box = boxOf(shown?.drawn, chosen ?? standNow.current?.at ?? null);
    const laid = laidNow.current?.();
    if (box && laid && !undoes) {
      const at = `${shown?.scopeKey} ${box.exits[0]}`;
      // Set anew, it is the last of the map: the one worked at latest.
      worked.delete(at);
      worked.set(at, { from: box.at, laid });
    }
    pending.current = shown?.drawn
      ? { drawn: shown.drawn, chosen, renamed, answered: false, undoes }
      : null;
  }, []);
  /** It was refused: nothing changes. */
  const refuse = useCallback(() => {
    pending.current = null;
  }, []);
  /** It added an exit, whose box the field opens at once it is drawn: in
   * this round of reads. */
  const added = useCallback((exit: AddedExit) => {
    if (pending.current) pending.current.added = exit;
    return rounds.current;
  }, []);

  /** Another workflow took the place of this one: no box of it changed. */
  const unmark = useCallback(() => setChanged(NOTHING), []);
  // What changed stays as it is while the rest recedes until the person goes
  // on, wherever they press (`WorkflowPicture`).
  const marks = changed.size > 0;
  useEffect(() => {
    if (!marks) return;
    const heard = ["pointerdown", "keydown"] as const;
    for (const type of heard) window.addEventListener(type, unmark, true);
    return () => {
      for (const type of heard) window.removeEventListener(type, unmark, true);
    };
  }, [marks, unmark]);
  /** The person put another workflow in its place, a template's or an
   * earlier one: the keyboard begins at rest in it. */
  const toRest = useCallback(() => {
    restNext.current = true;
    const shown = shownNow.current;
    if (shown?.drawn) setStand(atRest(shown.drawn));
  }, []);

  /** The keyboard goes back to the box or circle the field is open at. */
  const standAtChosen = useCallback(() => {
    const chosen = chosenNow.current;
    if (chosen) setStand({ at: chosen, came: [] });
  }, []);

  /** The person went to `at` themselves: a change still on its way shows
   * there, and no longer takes the keyboard where it changed something. */
  const goTo = useCallback((at: Chosen) => {
    if (pending.current) {
      pending.current.undoes = false;
      pending.current.added = undefined;
      pending.current.chosen = at;
    }
    setStand({ at, came: [] });
  }, []);

  useEffect(() => {
    setChosen(null);
    setStand(null);
    restNext.current = false;
    setChanged(NOTHING);
    pending.current = null;
  }, [scopeKey]);

  useEffect(() => {
    let current = true;
    const asked = JSON.parse(scopeKey) as Scope;
    void Promise.all([
      commands.getWorkflowView(asked),
      commands.getWorkflowEditing(asked).catch(() => null),
    ])
      .then(([answer, editing]) => {
        if (!current) return;
        // A view the program couldn't work out is no profile that is gone.
        if (answer.status !== "ok") throw new Error(answer.error);
        setViewFailed(false);
        setRead({ scopeKey, round, view: answer.data, editing });
      })
      .catch(() => {
        if (!current) return;
        setViewFailed(true);
        setRead(undefined);
        setShown(null);
      });
    return () => {
      current = false;
    };
  }, [scopeKey, settings, round]);

  /** Puts `drawn` in the place of the picture before. */
  const put = useCallback(
    (read: Read, drawn: Drawn | null) => {
      const [before, chosen] = [shownNow.current, chosenNow.current];
      const [changed, stand] = [changedNow.current, standNow.current];
      const change = pending.current;
      if (change?.answered) pending.current = null;
      const { scopeKey, editing } = read;
      const was = last.current?.scopeKey === scopeKey ? last.current : null;
      const stepsIn = (editing: WorkflowEditing | null, box?: DrawnBox) => {
        // A tap's own entry comes first, then its press, which has none.
        const exit = editing?.exits.find(({ id }) => id === box?.exits[0]);
        return exit && stepsOf(exit);
      };
      if (drawn && was && begunFieldsNow.current.length > 0) {
        const followed = followPicture(was.drawn, drawn, change?.renamed);
        const place = placeOfScope(JSON.parse(scopeKey));
        const gone: string[] = [];
        setBegunFields(
          begunFieldsNow.current.flatMap((field) => {
            const at = chosenThere(field.at, followed);
            // A form at a box names its actions by their place.
            const before = stepsIn(
              was.known?.editing ?? null,
              boxOf(was.drawn, field.at),
            );
            const after = stepsIn(editing, boxOf(drawn, at));
            if (at && !(before && after && haveMoved(before, after)))
              return [{ ...field, at }];
            if (holdsBegun(place, field.opening))
              gone.push(partName(field.at, was.drawn, os, t));
            endDrafts(place, field.opening);
            return [];
          }),
        );
        if (gone.length > 0) setLost(gone);
      }
      if (drawn) {
        const known = was?.known ?? null;
        last.current = {
          scopeKey,
          drawn,
          known: editing ? { drawn, editing } : known,
        };
        if (known && editing && known.editing !== editing)
          renumberDrafts(
            placeOfScope(JSON.parse(scopeKey)),
            renumbered(
              known,
              { editing },
              followPicture(known.drawn, drawn, change?.renamed),
              change?.renamed,
            ),
          );
      }
      if (!drawn || !before?.drawn || before.scopeKey !== scopeKey) {
        const next = drawn
          ? was &&
            chosenThere(
              chosen,
              followPicture(was.drawn, drawn, change?.renamed),
            )
          : chosen;
        setShown({ ...read, drawn });
        setChosen(next);
        setStand(drawn && atRest(drawn));
        return;
      }
      // A picture drawn before the change shows it (another stored value) has
      // the key by its old name still.
      const followed = followPicture(before.drawn, drawn, change?.renamed);
      const plain = change?.renamed ? followPicture(before.drawn, drawn) : null;
      const follow =
        chosen && !chosenThere(chosen, followed) && plain ? plain : followed;
      let next = chosenThere(chosen, follow);
      const added = change?.added;
      let addedAt: Chosen | null = null;
      if (added) {
        addedAt = opensNext(drawn, editing?.exits ?? [], added);
        next = addedAt ?? next;
      }
      const lay = (box: DrawnBox) => worked.get(`${scopeKey} ${box.exits[0]}`);
      // What a change adds is new, also with the number of one that was there.
      const kept =
        change?.undoes === false ? drawn.boxes : [...follow.boxes.values()];
      // Of several that come back, the one worked at latest says where.
      const latest = [...worked.values()].reverse();
      const back = drawn.boxes
        .filter((box) => !kept.includes(box) && lay(box))
        .sort((a, b) => latest.indexOf(lay(a)!) - latest.indexOf(lay(b)!))[0];
      const stepsBefore = stepsIn(before.editing, boxOf(before.drawn, chosen));
      const stepsAfter = stepsIn(editing, boxOf(drawn, next));
      setShown({
        ...read,
        drawn,
        steps:
          stepsBefore && stepsAfter && (!change || change.undoes)
            ? stepsNow(stepsBefore, stepsAfter)
            : undefined,
        moved: {
          first: back
            ? { ...lay(back)!, to: back.at }
            : firstMoved(
                before.drawn,
                drawn,
                chosen ?? change?.chosen ?? null,
                follow,
              ),
          all: allMoved(before.drawn, follow),
        },
      });
      setChosen(next);
      const marks = change
        ? changedBoxes(
            change.drawn,
            drawn,
            change.drawn === before.drawn
              ? follow
              : followPicture(change.drawn, drawn, change.renamed),
          )
        : new Set(
            [...changed].flatMap((k) => {
              const box = follow.boxes.get(k);
              return box ? [box.k] : [];
            }),
          );
      setChanged(marks);
      // The same picture read once more, as after each stored change, still
      // shows what was added.
      if (addedAt) setAddedNow(addedBranch(drawn, addedAt, marks));
      else if (before.drawn !== drawn) setAddedNow(null);
      const fresh = restNext.current;
      restNext.current = false;
      setStand(
        addedAt
          ? { at: addedAt, came: [] }
          : fresh || !stand
            ? atRest(drawn)
            : // What a field is open at is what is spoken of, after Undo too.
              change?.undoes && change.answered && next
              ? { at: next, came: [] }
              : standThere(stand, {
                  before: before.drawn,
                  after: drawn,
                  followed: follow,
                  undone: change?.undoes && change.answered ? marks : null,
                }),
      );
    },
    [os, t],
  );

  useEffect(() => {
    if (!read) return;
    const { view, editing } = read;
    const names = namesDrawn(editing);
    if (!view) {
      setShown({ ...read, drawn: null });
      return;
    }
    let current = true;
    // Only what was read last is shown: before a change's answer it may lack it.
    const isOld = () => !current || read.round !== rounds.current;
    // The colours as workflow-colors.json in the data folder says them
    // now, read again for each picture (`appColours.ts`).
    workflowColours()
      .then((colours) => {
        if (colours.problems.length)
          console.warn(`workflow-colors.json: ${colours.problems.join("; ")}`);
        return drawView(
          view,
          os,
          t,
          dark ? colours.dark : colours.light,
          true,
          valueWords,
          names,
          compact,
        );
      })
      .then((drawn) => {
        if (isOld()) return;
        // The overlay and the tray say a circle's number as it stands here.
        // The compact picture leaves some out.
        if (!compact) noteDrawn(view, names, os, language, drawn);
        put(read, drawn);
        setFailed(false);
      })
      .catch(() => {
        if (isOld()) return;
        put(read, null);
        setFailed(true);
      });
    return () => {
      current = false;
    };
  }, [read, os, t, language, dark, valueWords, compact, put]);

  // A large picture may take seconds: until it is there, the field shows what
  // stood before the change and takes no other.
  const waiting =
    shown !== null &&
    (shown.round !== round || (read !== undefined && shown.view !== read.view));
  const [drawing, setDrawing] = useState(false);
  useEffect(() => {
    if (!waiting) {
      setDrawing(false);
      return;
    }
    const timer = setTimeout(() => setDrawing(true), SLOW);
    return () => clearTimeout(timer);
  }, [waiting]);

  return {
    /** `undefined` until the program answered; no view for a profile that
     * is gone. */
    read,
    viewFailed,
    shown,
    failed,
    drawing,
    chosen,
    setChosen,
    changed,
    addedNow,
    stand,
    setStand,
    begunFields,
    setBegunFields,
    begunFieldsNow,
    lost,
    goTo,
    toRest,
    standAtChosen,
    behind,
    begin,
    refuse,
    added,
    unmark,
    readAgain,
  };
};
