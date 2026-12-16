// How a text gets into the pieces is said only where DanyWhere reads a
// selection on request: on macOS (`selection_request::reads_on_request` in
// the core). Run with `bun src/lib/instructionGaveNoText.test.ts`.
import assert from "node:assert/strict";
import type { TFunction } from "i18next";
import { instructionGaveNoText } from "./instructionGaveNoText";

const t = ((key: string) => key) as unknown as TFunction;
const NOTHING = "errors.instructionGaveNoTextNothing";

for (const key of ["ctrl+shift+x", ""]) {
  const detail = JSON.stringify({ reason: "nothing-to-work-on", key });
  for (const os of ["windows", "linux"]) {
    assert.equal(instructionGaveNoText(t, detail, os), NOTHING, os);
  }
  assert.equal(
    instructionGaveNoText(t, detail, "macos"),
    key
      ? `${NOTHING} errors.instructionGaveNoTextAddPiece`
      : `${NOTHING} errors.instructionGaveNoTextAddPieceNoKey`,
  );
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
