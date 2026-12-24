// Standalone assert check. Run with:
//   bun src/components/settings/history/headButtons.test.ts
// DanyWhere: which buttons in History's head keep their texts where the
// page is too narrow for all of them.
import assert from "node:assert/strict";
import { SPARE, textsShown, type TextsShown } from "./headButtons";

const TEXTS = {
  transcribe: 110,
  clear: 50,
  folder: 130,
  editor: 40,
  settings: 90,
};
const ALL: TextsShown = {
  transcribe: true,
  clear: true,
  folder: true,
  editor: true,
  settings: true,
};
const NONE: TextsShown = {
  transcribe: false,
  clear: false,
  folder: false,
  editor: false,
  settings: false,
};
const shown = (room: number, was = ALL, texts = TEXTS): string => {
  const all = textsShown(room, 300, texts, was);
  return (["transcribe", "clear", "folder", "editor", "settings"] as const)
    .filter((name) => all[name])
    .join(" ");
};

// 300 for the rest, 420 for the texts.
assert.equal(shown(1000), "transcribe clear folder editor settings");
assert.equal(shown(720), "transcribe clear folder editor settings", "just");
assert.equal(shown(719), "transcribe clear editor settings", "the folder's");
assert.equal(shown(590), "transcribe clear editor settings");
assert.equal(shown(589), "transcribe editor settings", "then the one of Clear");
assert.equal(shown(540), "transcribe editor settings");
assert.equal(
  shown(539),
  "editor settings",
  "then the one of the transcription",
);
assert.equal(shown(430), "editor settings");
assert.equal(shown(429), "settings", "then the editor's");
assert.equal(shown(390), "settings");
assert.equal(shown(389), "", "last the way to the settings");
assert.equal(shown(0), "");
// Before anything is laid out every size is 0: all texts show.
assert.deepEqual(
  textsShown(
    0,
    0,
    { transcribe: 0, clear: 0, folder: 0, editor: 0, settings: 0 },
    ALL,
  ),
  ALL,
);

// A text comes back with a few pixels to spare, so a head that just fits
// doesn't change to and fro when a hidden text is measured less exactly.
assert.equal(shown(720, NONE), "transcribe clear editor settings");
assert.equal(
  shown(720 + SPARE, NONE),
  "transcribe clear folder editor settings",
);
for (let room = 280; room < 750; room++) {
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
    assert.ok(changes <= 5, `${room} pixels, ${off} off: ${changes} changes`);
  }
}

console.log("headButtons: ok");
