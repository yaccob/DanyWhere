// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/components/settings/history/historySelection.test.ts
// DanyWhere: which entries of History are open and which one is chosen, in
// the narrow and the wide form of the page, and from one to the other. How
// the page uses it is tested in `HistoryWide.test.tsx`.
import assert from "node:assert/strict";
import {
  NOTHING_CHOSEN,
  WIDE_FROM,
  besideList,
  choose,
  intoNarrow,
  isWide,
  neighbourOf,
  rowAfterKey,
  setOpenIn,
} from "./historySelection";

let checks = 0;
let failures = 0;
const check = (name: string, run: () => void) => {
  checks += 1;
  try {
    run();
  } catch (error) {
    failures += 1;
    console.error(`FAILED: ${name}\n  ${(error as Error).message}`);
  }
};

check("the page is wide from its boundary on", () => {
  assert.equal(isWide(WIDE_FROM - 1), false);
  assert.equal(isWide(WIDE_FROM), true);
  // Not measured yet.
  assert.equal(isWide(0), false);
});

check("the entry opened last is the chosen one, closed again none is", () => {
  let selection = setOpenIn(NOTHING_CHOSEN, 7, true);
  selection = setOpenIn(selection, 5, true);
  assert.equal(selection.chosen, 5);
  // Closing another one leaves it.
  selection = setOpenIn(selection, 7, false);
  assert.equal(selection.chosen, 5);
  selection = setOpenIn(selection, 5, false);
  assert.equal(selection.chosen, null);
  assert.deepEqual(
    [...selection.opened],
    [
      [7, false],
      [5, false],
    ],
  );
  assert.equal(NOTHING_CHOSEN.opened.size, 0);
});

check("entries chosen one after the other don't pile up as open ones", () => {
  let selection = setOpenIn(NOTHING_CHOSEN, 7, true);
  for (const id of [5, 4, 3]) selection = choose(selection, id);
  assert.deepEqual(
    [...intoNarrow(selection).opened],
    [
      [7, true],
      [3, true],
    ],
  );
  assert.equal(intoNarrow(selection).chosen, 3);
});

check("an entry closed before is open once it was chosen", () => {
  const closed = setOpenIn(NOTHING_CHOSEN, 7, false);
  assert.equal(intoNarrow(choose(closed, 7)).opened.get(7), true);
});

check("nothing changed is the same value", () => {
  assert.equal(intoNarrow(NOTHING_CHOSEN), NOTHING_CHOSEN);
  const chosen = setOpenIn(NOTHING_CHOSEN, 7, true);
  assert.equal(choose(chosen, 7), chosen);
  assert.equal(intoNarrow(chosen), chosen);
});

check(
  "beside the list: the chosen entry while it is there, else the first",
  () => {
    assert.equal(besideList([9, 8, 7], 7), 7);
    assert.equal(besideList([9, 8, 7], null), 9);
    assert.equal(besideList([9, 8], 7), 9);
    assert.equal(besideList([], 7), null);
  },
);

check(
  "a deleted entry gives way to the next, the last to the one before",
  () => {
    assert.equal(neighbourOf([9, 8, 7], 9), 8);
    assert.equal(neighbourOf([9, 8, 7], 7), 8);
    assert.equal(neighbourOf([9], 9), null);
    assert.equal(neighbourOf([9, 8], 3), null);
  },
);

check("the arrow keys stop at the list's ends", () => {
  assert.equal(rowAfterKey("ArrowDown", 0, 3), 1);
  assert.equal(rowAfterKey("ArrowDown", 2, 3), null);
  assert.equal(rowAfterKey("ArrowUp", 2, 3), 1);
  assert.equal(rowAfterKey("ArrowUp", 0, 3), null);
  assert.equal(rowAfterKey("Enter", 1, 3), null);
  assert.equal(rowAfterKey("ArrowUp", -1, 3), null);
  assert.equal(rowAfterKey("ArrowDown", -1, 3), null);
});

if (failures > 0) {
  console.error(
    `historySelection: ${failures} of ${checks} checks failed, ${checks - failures} passed`,
  );
  process.exit(1);
}
console.log(`historySelection: all ${checks} checks passed`);
