// DanyWhere: the editor window's own list of what stood in its title and its
// text, for undo and redo. A browser's own undo knows the changes one makes in
// a field but not those a page makes, and plays them back onto whatever stands
// there now: after "Clear", which empties both fields, that put a title in
// several times and lost empty lines. Here every step is the whole sheet.

export interface Written {
  title: string;
  text: string;
}

/** Where the cursor is, or what is selected. */
export interface Place {
  field: "title" | "text";
  from: number;
  to: number;
}

export interface Stand {
  sheet: Written;
  /** What the button "Undo" brings back: right after "Clear" only. */
  cleared: Written | null;
  place: Place;
}

/** How many characters all the steps back hold together at most; the oldest
 * go first. */
const MOST_CHARACTERS = 20_000_000;

/** What one types, a dead key's or an input method's characters too. */
const TYPING =
  /^(insert(Text|LineBreak|Paragraph|CompositionText|FromComposition)|delete(CompositionText|(Content|Word|SoftLine|HardLine|EntireSoftLine)\w*))$/;

const samePlace = (a: Place, b: Place): boolean =>
  a.field === b.field && a.from === b.from && a.to === b.to;

export const atTextEnd = ({ text }: Written): Place => ({
  field: "text",
  from: text.length,
  to: text.length,
});

export interface EditorUndo {
  /** What stands there. */
  now: () => Stand;
  /** Something is about to be written at `place`. */
  writingAt: (place: Place) => void;
  /** Something was written, the way `inputType` says. What is typed in one go
   * at one place is one step; a dictation, a paste or a cut each is its own. */
  wrote: (sheet: Written, place: Place, inputType: string) => void;
  /** "Clear" took everything. */
  clear: () => Stand;
  /** One step back or forth: what stands there then, or nothing where there
   * is none. */
  step: (does: "undo" | "redo") => Stand | null;
}

export const editorUndo = (
  sheet: Written,
  cleared: Written | null,
): EditorUndo => {
  let now: Stand = { sheet, cleared, place: atTextEnd(sheet) };
  const past: Stand[] = [];
  let future: Stand[] = [];
  // How the last change came, while the next one may still belong to it.
  let last = "";

  if (cleared)
    past.push({ sheet: cleared, cleared: null, place: atTextEnd(cleared) });

  const next = (stand: Stand) => {
    past.push(now);
    let characters = 0;
    for (let at = past.length - 1; at >= 0; at--) {
      const { title, text } = past[at].sheet;
      characters += title.length + text.length;
      // The last one always stays.
      if (characters <= MOST_CHARACTERS || at === past.length - 1) continue;
      past.splice(0, at + 1);
      break;
    }
    future = [];
    now = stand;
  };

  return {
    now: () => now,
    writingAt: (place) => {
      if (samePlace(place, now.place)) return;
      now = { ...now, place };
      // Text dragged to another place goes there in two parts.
      if (last !== "deleteByDrag") last = "";
    },
    wrote: (written, place, inputType) => {
      const stand = { sheet: written, cleared: null, place };
      const goesOn =
        (written.title === now.sheet.title &&
          written.text === now.sheet.text) ||
        (TYPING.test(last) && TYPING.test(inputType)) ||
        (last === "deleteByDrag" && inputType === "insertFromDrop");
      if (goesOn) now = stand;
      else next(stand);
      last = inputType;
    },
    clear: () => {
      now = { ...now, place: atTextEnd(now.sheet) };
      const empty = { title: "", text: "" };
      next({ sheet: empty, cleared: now.sheet, place: atTextEnd(empty) });
      last = "";
      return now;
    },
    step: (does) => {
      const [from, to] = does === "undo" ? [past, future] : [future, past];
      const stand = from.pop();
      if (!stand) return null;
      to.push(now);
      now = stand;
      last = "";
      return stand;
    },
  };
};
