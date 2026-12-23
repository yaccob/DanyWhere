// Standalone assert check. Run with:
//   bun src/components/settings/history/headButtons.test.ts
// DanyWhere: which buttons in History's head keep their texts where the
// page is too narrow for all of them.
import assert from "node:assert/strict";
import { SPARE, textsShown, type TextsShown } from "./headButtons";

const TEXTS = { transcribe: 110, clear: 50, folder: 130, settings: 90 };
const ALL: TextsShown = {
  transcribe: true,
  clear: true,
  folder: true,
  settings: true,
};
const NONE: TextsShown = {
  transcribe: false,
  clear: false,
  folder: false,
  settings: false,
};
const shown = (room: number, was = ALL, texts = TEXTS): string => {
  const all = textsShown(room, 300, texts, was);
  return (["transcribe", "clear", "folder", "settings"] as const)
    .filter((name) => all[name])
    .join(" ");
};

// 300 for the rest, 380 for the texts.
assert.equal(shown(1000), "transcribe clear folder settings");
assert.equal(shown(680), "transcribe clear folder settings", "just enough");
assert.equal(shown(679), "transcribe clear settings", "the folder's first");
assert.equal(shown(550), "transcribe clear settings");
assert.equal(shown(549), "transcribe settings", "then the one of Clear");
assert.equal(shown(500), "transcribe settings");
assert.equal(shown(499), "settings", "then the one of the transcription");
assert.equal(shown(390), "settings");
assert.equal(shown(389), "", "last the way to the settings");
assert.equal(shown(0), "");
// Before anything is laid out every size is 0: all texts show.
assert.deepEqual(
  textsShown(0, 0, { transcribe: 0, clear: 0, folder: 0, settings: 0 }, ALL),
  ALL,
);

// A text comes back with a few pixels to spare, so a head that just fits
// doesn't change to and fro when a hidden text is measured less exactly.
assert.equal(shown(680, NONE), "transcribe clear settings");
assert.equal(shown(680 + SPARE, NONE), "transcribe clear folder settings");
for (let room = 280; room < 710; room++) {
  for (const off of [-3, -1.5, 0, 1.5, 3]) {
    let was = ALL;
    let changes = 0;
    for (let look = 0; look < 10; look++) {
      // What is hidden is measured `off` pixels wrong, what shows exactly.
      const hidden = Object.values(was).includes(false);
      const next = textsShown(room, 300 + (hidden ? off : 0), TEXTS, was);
      if (JSON.stringify(next) !== JSON.stringify(was)) changes++;
      was = next;
    }
    assert.ok(changes <= 4, `${room} pixels, ${off} off: ${changes} changes`);
  }
}

console.log("headButtons: ok");
