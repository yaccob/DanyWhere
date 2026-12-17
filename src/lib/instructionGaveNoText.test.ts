// How a text gets into the pieces is said only where DanyWhere can add one:
// the core says so in the detail (`can_add`, by what the system can read,
// `SystemFacts::reads_selection`), whatever the system's name. A detail
// without it, of an earlier build, says nothing of it. Run with
// `bun src/lib/instructionGaveNoText.test.ts`.
import assert from "node:assert/strict";
import type { TFunction } from "i18next";
import { instructionGaveNoText } from "./instructionGaveNoText";

const t = ((key: string) => key) as unknown as TFunction;
const NOTHING = "errors.instructionGaveNoTextNothing";

for (const key of ["ctrl+shift+t", "alt+shift+x", ""]) {
  for (const os of ["windows", "linux", "macos"]) {
    const told = (canAdd?: boolean) =>
      instructionGaveNoText(
        t,
        JSON.stringify({ reason: "nothing-to-work-on", key, can_add: canAdd }),
        os,
      );
    assert.equal(
      told(true),
      key
        ? `${NOTHING} errors.instructionGaveNoTextAddPiece`
        : `${NOTHING} errors.instructionGaveNoTextAddPieceNoKey`,
      `${os} ${key}`,
    );
    assert.equal(told(false), NOTHING, `${os} ${key}`);
    assert.equal(told(undefined), NOTHING, `${os} ${key}`);
  }
}

const pieces = JSON.stringify({ reason: "pieces-gave-nothing" });
for (const os of ["windows", "linux", "macos"]) {
  assert.equal(
    instructionGaveNoText(t, pieces, os),
    "errors.instructionGaveNoTextPieces",
  );
}

// An answer came, but none that could go in: it isn't called empty.
assert.equal(
  instructionGaveNoText(
    t,
    JSON.stringify({ reason: "pieces-no-usable-text" }),
    "macos",
  ),
  "errors.postProcessFailure.implausibleReply",
);

// An instruction alone in a profile that never post-processes: nothing went
// in, and the text pieces stay.
for (const os of ["windows", "linux", "macos"]) {
  assert.equal(
    instructionGaveNoText(
      t,
      JSON.stringify({ reason: "not-post-processed" }),
      os,
    ),
    "errors.instructionGaveNoTextNotPostProcessed",
  );
}
