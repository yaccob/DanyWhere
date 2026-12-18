// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/components/update-checker/updateFailure.test.ts
// DanyWhere: a failed look for updates or a failed install names its reason
// (review finding 18). The texts are the updater plugin's own
// (tauri-plugin-updater 2.10.1, `error.rs`; reqwest's for the network).
import assert from "node:assert";
import { describeUpdateFailure } from "./updateFailure";

const cases: [string, unknown, string][] = [
  [
    "no network",
    "error sending request for url (https://github.com/yaccob/DanyWhere/releases/latest/download/latest.json)",
    "offline",
  ],
  [
    "the name doesn't resolve",
    "error sending request for url (https://github.com/…): client error (Connect): dns error: failed to lookup address information",
    "offline",
  ],
  ["a timeout", "operation timed out", "offline"],
  [
    "no latest.json, or not a usable one",
    "Could not fetch a valid release JSON from the remote",
    "server",
  ],
  [
    "latest.json that doesn't parse",
    "missing field `version` at line 1 column 2",
    "server",
  ],
  [
    "this platform is missing from latest.json",
    "the platform `darwin-aarch64` was not found in the response `platforms` object",
    "platform",
  ],
  [
    "a signature that doesn't verify",
    "Signature verification failed",
    "signature",
  ],
  [
    "a signature that doesn't decode",
    "The signature abc could not be decoded, please check if it is a valid base64 string.",
    "signature",
  ],
  [
    "an Error object",
    new Error("error sending request for url (x)"),
    "offline",
  ],
  ["anything else", "Failed to install package", "other"],
];

let failed = 0;
for (const [name, error, reason] of cases) {
  try {
    const failure = describeUpdateFailure(error);
    assert.equal(failure.reason, reason);
    assert.ok(failure.raw.length > 0, "the raw text is kept");
  } catch (e) {
    failed += 1;
    console.error(`FAIL ${name}: ${(e as Error).message}`);
  }
}
console.log(`updateFailure: ${cases.length - failed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);

// DanyWhere: a failed load or install, as the backend tells it, says the
// same sentences as a failed look, and two of its own.
import { installFailure } from "./updateFailure";
const installReasons: [Parameters<typeof installFailure>[0], string][] = [
  ["offline", "offline"],
  ["stalled", "stalled"],
  ["server", "server"],
  ["platform", "platform"],
  ["signature", "signature"],
  ["password_refused", "passwordRefused"],
  ["package_installer", "packageInstaller"],
  ["disk_full", "diskFull"],
  ["other", "other"],
];
for (const [backend, reason] of installReasons) {
  const failure = installFailure(backend, "the updater's text");
  assert.equal(failure.reason, reason, backend);
  assert.equal(failure.raw, "the updater's text");
}
console.log(`installFailure: ${installReasons.length} passed`);
