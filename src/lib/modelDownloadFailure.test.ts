// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/modelDownloadFailure.test.ts
//
// DanyWhere: the notice of a speech model's failed download. A file that
// didn't match the size and hash the catalog pins was deleted, whichever
// server sent it (DanyWhere's mirror or Hugging Face); the notice says so in
// the words the local model's card uses, not in the backend's raw text.
import assert from "node:assert/strict";
import en from "@/i18n/locales/en/translation.json";
import { downloadFailureDetail } from "./modelDownloadFailure";

let total = 0;
const failures: string[] = [];
const check = (name: string, body: () => void) => {
  total += 1;
  try {
    body();
  } catch (error) {
    failures.push(`${name}: ${(error as Error).message.split("\n")[0]}`);
  }
};

const CORRUPT = "settings.postProcessing.setup.local.failedCorrupt";
const t = (key: string) => `<${key}>`;

check("a file from Hugging Face that didn't match is named as damaged", () => {
  assert.equal(
    downloadFailureDetail(
      t,
      "Download verification failed for handy-computer/parakeet-tdt-0.6b-v3-gguf/parakeet-tdt-0.6b-v3-Q8_0.gguf: file is corrupt. Please retry.",
    ),
    `<${CORRUPT}>`,
  );
});

check("a file that couldn't be read for the check is named as damaged", () => {
  assert.equal(
    downloadFailureDetail(
      t,
      "Failed to verify download for the language detector: No such file or directory (os error 2). Please retry.",
    ),
    `<${CORRUPT}>`,
  );
});

check("any other failure keeps the backend's text", () => {
  const error =
    "Download failed from 1 mirror(s) and from Hugging Face after 4 attempt(s): transfer stalled: no progress for 60s";
  assert.equal(downloadFailureDetail(t, error), error);
});

check("the damaged file's text exists in English", () => {
  const text = CORRUPT.split(".").reduce<unknown>(
    (node, key) => (node as Record<string, unknown>)[key],
    en,
  );
  assert.equal(text, "The file arrived damaged and was deleted.");
});

if (failures.length > 0) {
  console.error(`${failures.length} of ${total} checks failed:`);
  for (const failure of failures) console.error(`  ${failure}`);
  process.exit(1);
}
console.log(`All ${total} checks passed.`);
