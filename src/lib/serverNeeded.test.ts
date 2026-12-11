// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/serverNeeded.test.ts
//
// DanyWhere: a dictation without a local speech model runs through the
// server; when the server can't take it, the recording still goes to
// History and the notice "Server Needed for Dictation" says why, in the
// user's language (user, 2026-12-11). The backend puts the reason's id in
// the notice's detail; the explanation is the reason's sentence, then the
// general sentences. An id this app doesn't know, or none, reads as
// "unknown". With i18next itself and the real locale files.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import i18next from "i18next";
import type { Translate } from "./displayNames";
import { serverNeededExplanation } from "./serverNeeded";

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

const GENERAL =
  "This computer has no speech model of its own, so this dictation can't be transcribed now. The recording is kept in History: transcribe it again there once the server works, or download a speech model under Models.";

/** Each reason id the backend sends, with its English sentence. */
const REASONS: [string, string][] = [
  ["no_server", "No server is set up."],
  ["not_signed_in", "You aren't signed in to the server."],
  ["not_unlocked", "The server hasn't unlocked your account yet."],
  ["sign_in_expired", "Your sign-in to the server has expired."],
  ["key_refused", "The server doesn't accept your access key."],
  ["unreachable", "The server can't be reached."],
  ["busy", "The server is busy."],
  ["not_offered", "The server doesn't offer this speech model."],
  // DanyWhere: no model chosen on the server's way, and none of the
  // server's writes the person's languages (`server_model_choice`).
  [
    "no_model_for_languages",
    "The server has no speech model for your languages yet.",
  ],
  ["unknown", "The server can't take this dictation right now."],
];
const UNKNOWN = "The server can't take this dictation right now.";

for (const [id, sentence] of REASONS) {
  check(`the reason ${id} comes first, then what to do`, () => {
    assert.equal(serverNeededExplanation(en, id), `${sentence} ${GENERAL}`);
  });
}

check("an id this app doesn't know reads as unknown, never as the id", () => {
  const text = serverNeededExplanation(en, "server_on_fire");
  assert.equal(text, `${UNKNOWN} ${GENERAL}`);
  assert.ok(!text.includes("server_on_fire"));
});

check("no detail reads as unknown", () => {
  assert.equal(serverNeededExplanation(en, null), `${UNKNOWN} ${GENERAL}`);
  assert.equal(serverNeededExplanation(en, undefined), `${UNKNOWN} ${GENERAL}`);
  assert.equal(serverNeededExplanation(en, ""), `${UNKNOWN} ${GENERAL}`);
});

check("in German", () => {
  assert.equal(
    serverNeededExplanation(tFor("de"), "not_signed_in"),
    "Du bist beim Server nicht angemeldet. Dieser Computer hat kein eigenes Sprachmodell, darum kann dieses Diktat jetzt nicht transkribiert werden. Die Aufnahme bleibt im Verlauf: Transkribiere sie dort erneut, sobald der Server funktioniert, oder lade unter Modelle ein Sprachmodell herunter.",
  );
});

check("Japanese and Chinese put no space between the sentences", () => {
  for (const code of ["ja", "zh", "zh-TW"]) {
    const t = tFor(code);
    const reason = t("errors.serverNeededReason.busy");
    const general = t("errors.serverNeededForDictation");
    assert.equal(serverNeededExplanation(t, "busy"), `${reason}${general}`);
  }
});

check("every locale names each reason in its own words, never a key", () => {
  const wrong: string[] = [];
  for (const code of locales) {
    const t = tFor(code);
    const general = t("errors.serverNeededForDictation");
    const seen = new Set<string>();
    for (const [id] of REASONS) {
      const text = serverNeededExplanation(t, id);
      // (The id itself may be a plain word of a sentence, as "busy" is in
      // English; an unknown id is checked above.)
      if (
        text.includes("errors.") ||
        text.includes("serverNeededReason") ||
        !text.endsWith(general) ||
        text === general
      ) {
        wrong.push(`${code} ${id}: ${text}`);
      }
      seen.add(text);
    }
    if (seen.size !== REASONS.length) wrong.push(`${code}: reasons repeat`);
  }
  assert.deepEqual(wrong, []);
});

if (failures.length > 0) {
  console.error(`${failures.length} of ${total} checks failed:`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log(`serverNeeded: all ${total} checks passed`);
