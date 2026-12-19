import assert from "node:assert/strict";
import { copyToClipboard } from "./clipboard";

const successfulClipboard = {
  writeText: async () => {},
};

const failedClipboard = {
  writeText: async () => {
    throw new Error("clipboard unavailable");
  },
};

assert.equal(await copyToClipboard("copied text", successfulClipboard), true);
assert.equal(await copyToClipboard("copied text", failedClipboard), false);

console.log("clipboard: all assertions passed");

// A copy refused because DanyWhere starts again is told apart from a
// failure: it says why itself (a toast), and the caller says nothing more.
const { copyText, CopyRefusedForRestart } = await import("./clipboard");
const refusedClipboard = {
  writeText: async () => {
    throw new CopyRefusedForRestart();
  },
};
assert.equal(await copyText("copied text", refusedClipboard), "restarting");
assert.equal(await copyText("copied text", failedClipboard), "failed");
assert.equal(await copyText("copied text", successfulClipboard), "copied");

console.log("clipboard: a refused copy is told apart");
