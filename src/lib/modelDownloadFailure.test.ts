// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/modelDownloadFailure.test.ts
//
// DanyWhere: the notice of a speech model's failed download says why in the
// words the local model's card uses, not in the backend's raw text: the file
// didn't match the size and hash the catalog pins and was deleted, whichever
// server sent it (DanyWhere's mirror or Hugging Face), the connection broke
// off, the server refused it, or the disk is full.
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

const LOCAL = "settings.postProcessing.setup.local";
const CORRUPT = `${LOCAL}.failedCorrupt`;
const t = (key: string, options?: Record<string, unknown>) =>
  `<${key}${options ? ` ${JSON.stringify(options)}` : ""}>`;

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

/** A speech model's download that failed from every source, `last` last. */
const everySource = (last: string) =>
  `Download failed from 1 mirror(s) and from Hugging Face after 4 attempt(s): ${last}`;

check("a connection that broke off is named so", () => {
  for (const last of [
    "transfer stalled: no progress for 60s",
    'RequestError(reqwest::Error { kind: Request, url: "https://huggingface.co/x", source: ConnectError("dns error") })',
    'RequestError(reqwest::Error { kind: Body, source: hyper::Error(Body, Custom { kind: UnexpectedEof, error: "end of file" }) })',
  ])
    assert.equal(
      downloadFailureDetail(t, everySource(last)),
      `<${LOCAL}.failedConnection>`,
    );
});

check("a server that refused is named with its status", () => {
  for (const kind of ["Status(503)", "Status(503, None)"])
    assert.equal(
      downloadFailureDetail(
        t,
        everySource(
          `RequestError(reqwest::Error { kind: ${kind}, url: "https://huggingface.co/x" })`,
        ),
      ),
      `<${LOCAL}.failedServer {"status":503}>`,
    );
});

check("a full disk is named so, on Windows in any language", () => {
  for (const last of [
    'IoError(Os { code: 28, kind: StorageFull, message: "No space left on device" })',
    'IoError(Os { code: 112, kind: StorageFull, message: "Es steht nicht genug Speicherplatz auf dem Datenträger zur Verfügung." })',
  ])
    assert.equal(
      downloadFailureDetail(t, everySource(last)),
      `<${LOCAL}.failedDiskFull>`,
    );
});

check("any other failure keeps the backend's text", () => {
  const error =
    "This computer runs no speech models: it turns speech into text on a server.";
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
