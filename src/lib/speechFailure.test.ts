// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/speechFailure.test.ts
//
// DanyWhere: when this computer's speech helper gives no text, on the GPU
// and on the CPU, the notice says what happened and what helps, in the
// user's language, and that the recording is kept in History. The backend
// puts the failure's id in the notice's detail (`SpeechFailure::id`); a raw
// error shows as before. With i18next itself and the real locale files.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import i18next from "i18next";
import type { Translate } from "./displayNames";
import {
  isSpeechFailure,
  speechFailureExplanation,
  speechFailureTitle,
} from "./speechFailure";

let total = 0;
const failures: string[] = [];
const check = (name: string, body: () => void) => {
  total += 1;
  try {
    body();
  } catch (error) {
    failures.push(
      `${name}: ${(error as Error).message.split("\n").slice(0, 6).join(" ")}`,
    );
  }
};

const localesDir = new URL("../i18n/locales/", import.meta.url);
const locales = readdirSync(localesDir, { withFileTypes: true })
  .filter((entry) => entry.isDirectory())
  .map((entry) => entry.name)
  .sort();

const i18n = i18next.createInstance();
await i18n.init({
  lng: "en",
  fallbackLng: false,
  resources: Object.fromEntries(
    locales.map((code) => [
      code,
      {
        translation: JSON.parse(
          readFileSync(new URL(`${code}/translation.json`, localesDir), "utf8"),
        ) as Record<string, unknown>,
      },
    ]),
  ),
  interpolation: { escapeValue: false },
});
const tFor = (lng: string): Translate => {
  const fixed = i18n.getFixedT(lng);
  return (key, options) => String(fixed(key, options ?? {}));
};
const en = tFor("en");

const KEPT =
  "The recording is kept in History, where you can transcribe it again.";
/** Each id the backend sends, with its English text and its own title. */
const FAILURES: [string, string, string | null][] = [
  [
    "too_little_memory",
    "There isn't enough free memory for this speech model. Close other apps and try again.",
    "Not Enough Memory",
  ],
  [
    "file_damaged",
    "The speech model's file can't be read. Delete the model under Models and download it again.",
    "Speech Model Damaged",
  ],
  [
    "not_this_computer",
    "This speech model doesn't run on this computer. Choose one that your server offers.",
    null,
  ],
  [
    "helper_missing",
    "DanyWhere's program for speech models is missing. Install DanyWhere again.",
    null,
  ],
  ["speech_failed", "The speech model stopped unexpectedly.", null],
];

for (const [id, what, title] of FAILURES) {
  check(`${id}: what happened and what helps, then the recording`, () => {
    assert.ok(isSpeechFailure(id));
    assert.equal(speechFailureExplanation(en, id), what);
    assert.equal(speechFailureExplanation(en, id, KEPT), `${what} ${KEPT}`);
    const key = speechFailureTitle(id);
    assert.equal(key === null ? null : en(key), title);
  });
}

check("a raw error stays what it is", () => {
  const raw = "no transcription model is loaded";
  assert.ok(!isSpeechFailure(raw));
  assert.equal(speechFailureTitle(raw), null);
  assert.equal(speechFailureExplanation(en, raw), raw);
  assert.equal(speechFailureExplanation(en, raw, KEPT), KEPT);
  for (const none of [null, undefined, ""]) {
    assert.ok(!isSpeechFailure(none));
    assert.equal(speechFailureExplanation(en, none), "");
  }
});

check("the backend sends no other id", () => {
  // The ids of `SpeechFailure::id`, as the Rust file names them.
  const rust = readFileSync(
    new URL(
      "../../src-tauri/crates/danywhere-core/src/speech_failure.rs",
      import.meta.url,
    ),
    "utf8",
  );
  const body = rust.slice(
    rust.indexOf("pub fn id(self)"),
    rust.indexOf("pub fn of("),
  );
  const ids = [...body.matchAll(/=> "([a-z_]+)"/g)].map((match) => match[1]);
  assert.deepEqual(ids.sort(), FAILURES.map(([id]) => id).sort());
});

check("in German", () => {
  const de = tFor("de");
  assert.equal(
    speechFailureExplanation(
      de,
      "too_little_memory",
      de("errors.speechFailureKept"),
    ),
    "Für dieses Sprachmodell ist nicht genug Arbeitsspeicher frei. Schließ andere Programme und versuch es erneut. Die Aufnahme bleibt im Verlauf, dort kannst du sie erneut transkribieren.",
  );
});

check("every locale says each failure in its own words, never a key", () => {
  const wrong: string[] = [];
  for (const code of locales) {
    const t = tFor(code);
    const kept = t("errors.speechFailureKept");
    const seen = new Set<string>();
    for (const [id] of FAILURES) {
      const text = speechFailureExplanation(t, id, kept);
      const title = speechFailureTitle(id);
      if (
        text.includes("errors.") ||
        text.includes(id) ||
        !text.endsWith(kept) ||
        (title !== null && t(title).includes("errors."))
      ) {
        wrong.push(`${code} ${id}: ${text}`);
      }
      seen.add(text);
    }
    if (seen.size !== FAILURES.length) wrong.push(`${code}: texts repeat`);
  }
  assert.deepEqual(wrong, []);
});

if (failures.length > 0) {
  console.error(`${failures.length} of ${total} checks failed:`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log(`speechFailure: all ${total} checks passed`);
