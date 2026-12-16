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
import {
  reasonLabel,
  serverNeededAction,
  serverNeededExplanation,
  serverNeededTitle,
} from "./serverNeeded";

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
// DanyWhere: signed out, or the sign-in has ended: what helps is to sign
// in again (finding 3 of the sidecar's
// qa/2026-12-12_1257_auftrag-testerweg-probe-mit-zweitem-google-konto.md).
const SIGN_IN_GENERAL =
  "This computer has no speech model of its own, so this dictation can't be transcribed now. Open the server settings and sign in; the recording is kept in History, where you can transcribe it again afterwards.";
/** The reasons that a new sign-in mends. */
const SIGNED_OUT = new Set(["not_signed_in", "sign_in_expired"]);
const generalFor = (id: string) =>
  SIGNED_OUT.has(id) ? SIGN_IN_GENERAL : GENERAL;

/** Each reason id the backend sends, with its English sentence. */
const REASONS: [string, string][] = [
  ["no_server", "No server is set up."],
  // DanyWhere: each sentence says what happened, then what to do.
  ["not_signed_in", "You aren't signed in to the server: sign in again."],
  // DanyWhere: whoever is invited and chose another account has an
  // invitation: the likelier help first. Nothing promises that DanyWhere
  // asks again by itself, which it doesn't where the server refuses a
  // token.
  [
    "not_unlocked",
    "The server doesn't let this account in: sign in with the account that was invited, or ask whoever invited you for an invitation.",
  ],
  ["sign_in_expired", "Your sign-in to the server has expired: sign in again."],
  // DanyWhere: the server's sign-in can't work as it is set up; the page
  // Server says the same.
  [
    "sign_in_misconfigured",
    "The server's sign-in isn't set up correctly: tell whoever runs the server.",
  ],
  [
    "key_refused",
    "The server doesn't accept the access key: check it on the page Server.",
  ],
  [
    "unreachable",
    "The server can't be reached: check the connection; on a hotel's or a company's network, sign in to the network in the browser first.",
  ],
  ["busy", "The server is busy: try again in a moment."],
  [
    "not_offered",
    "The server doesn't offer this speech model: choose another one under Models.",
  ],
  // DanyWhere: no model chosen on the server's way, and none of the
  // server's writes the person's languages (`server_model_choice`).
  [
    "no_model_for_languages",
    "The server has no speech model for your languages yet: choose a speech model under Models.",
  ],
  ["unknown", "The server can't take this dictation right now."],
];
const UNKNOWN = "The server can't take this dictation right now.";

for (const [id, sentence] of REASONS) {
  check(`the reason ${id} comes first, then what to do`, () => {
    assert.equal(
      serverNeededExplanation(en, id),
      `${sentence} ${generalFor(id)}`,
    );
  });
}

// DanyWhere: on a computer that runs no speech models the backend puts
// "/server_only" after the id (`ServerNeeded::detail`): no download is
// offered there, and neither the title nor the button changes.
const SERVER_ONLY_GENERAL =
  "DanyWhere's speech models don't run on this computer, so this dictation can't be transcribed now. The recording is kept in History: transcribe it again there once the server works.";
check("where no speech models run, no download is offered", () => {
  for (const [id, sentence] of REASONS) {
    const detail = `${id}/server_only`;
    assert.equal(
      serverNeededExplanation(en, detail),
      `${sentence} ${SIGNED_OUT.has(id) ? SIGN_IN_GENERAL : SERVER_ONLY_GENERAL}`,
    );
    assert.equal(serverNeededTitle(detail), serverNeededTitle(id), id);
    assert.deepEqual(serverNeededAction(detail), serverNeededAction(id), id);
  }
  for (const code of locales) {
    const t = tFor(code);
    const general = t("errors.serverNeededForDictationServerOnly");
    assert.ok(!general.includes("errors."), code);
    assert.ok(
      serverNeededExplanation(t, "busy/server_only").endsWith(general),
      code,
    );
  }
});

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
    serverNeededExplanation(tFor("de"), "unreachable"),
    "Der Server ist nicht erreichbar: Prüfe die Verbindung; melde dich in einem Hotel- oder Firmennetz zuerst im Browser im Netzwerk an. Dieser Computer hat kein eigenes Sprachmodell, darum kann dieses Diktat jetzt nicht transkribiert werden. Die Aufnahme bleibt im Verlauf: Transkribiere sie dort erneut, sobald der Server funktioniert, oder lade unter Modelle ein Sprachmodell herunter.",
  );
  assert.equal(
    serverNeededExplanation(tFor("de"), "not_signed_in"),
    "Du bist beim Server nicht angemeldet: Melde dich neu an. Dieser Computer hat kein eigenes Sprachmodell, darum kann dieses Diktat jetzt nicht transkribiert werden. Öffne die Server-Einstellungen und melde dich an; die Aufnahme bleibt im Verlauf, dort kannst du sie danach neu transkribieren.",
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
    const seen = new Set<string>();
    for (const [id] of REASONS) {
      const general = t(
        SIGNED_OUT.has(id)
          ? "errors.serverNeededForDictationSignIn"
          : "errors.serverNeededForDictation",
      );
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

// DanyWhere: the overlay shows a notice's title alone, so the reasons the
// person can tell apart and act on have a title of their own: signed out,
// the sign-in ended, not let in, a key refused, the server not reached or
// busy, no model for the languages. Each is the tray's and the footer's
// label for it (`reasonLabel`) in Title Case.
const TITLES: [string, string][] = [
  ["not_signed_in", "Signed Out of the Server"],
  ["sign_in_expired", "Server Sign-In Expired"],
  ["not_unlocked", "Not Let In by the Server"],
  ["sign_in_misconfigured", "Server Sign-In Not Set Up Correctly"],
  ["key_refused", "Server Doesn't Accept the Key"],
  ["unreachable", "Server Can't Be Reached"],
  ["busy", "Server Busy"],
  ["no_model_for_languages", "No Model for Your Languages"],
];

check("each title says the tray's and the footer's words for it", () => {
  for (const [id, title] of TITLES) {
    assert.equal(reasonLabel(en, id).toLowerCase(), title.toLowerCase(), id);
  }
});

check("a reason the person can act on has a title of its own", () => {
  for (const [id, title] of TITLES) {
    const key = serverNeededTitle(id);
    assert.ok(key, id);
    assert.equal(en(key), title, id);
  }
});

check("any other reason keeps the notice's own title", () => {
  for (const id of ["no_server", "not_offered", "unknown", "server_on_fire"]) {
    assert.equal(serverNeededTitle(id), null, id);
  }
  assert.equal(serverNeededTitle(null), null);
  assert.equal(serverNeededTitle(undefined), null);
});

check("signed out, the notice's button says Sign In", () => {
  for (const id of SIGNED_OUT) {
    const action = serverNeededAction(id);
    assert.equal(action.kind, "open_page", id);
    assert.equal(en(action.label), "Sign In", id);
  }
  for (const id of ["not_unlocked", "unreachable", "unknown", ""]) {
    assert.equal(en(serverNeededAction(id).label), "Open Server Settings", id);
  }
});

// DanyWhere: the tray's and the footer's line put a reason's few words in
// front of the rest (`tray.localServerDown`, `tray.waitsInHistory`);
// Japanese joins them with "ため", which needs "の" after a noun.
check("Japanese reasons read in front of ため", () => {
  const t = tFor("ja");
  const wrong: string[] = [];
  for (const [id] of REASONS) {
    for (const key of ["tray.localServerDown", "tray.waitsInHistory"]) {
      const line = t(key, { reason: reasonLabel(t, id), model: "M" });
      if (
        /切れため|ないため$|不明ため/.test(line) ||
        line.includes("切れため")
      ) {
        wrong.push(`${id}: ${line}`);
      }
    }
  }
  assert.deepEqual(wrong, []);
  assert.ok(!reasonLabel(t, "sign_in_expired").endsWith("期限切れ"));
});

check("each title in every locale, in its own words", () => {
  const wrong: string[] = [];
  for (const code of locales) {
    const t = tFor(code);
    const general = t("errors.serverNeededForDictationTitle");
    const titles = TITLES.map(([id]) => t(serverNeededTitle(id) ?? ""));
    for (const title of titles) {
      if (title.includes("errors.") || title === "" || title === general) {
        wrong.push(`${code}: ${title}`);
      }
    }
    if (new Set(titles).size !== titles.length) {
      wrong.push(`${code}: titles repeat`);
    }
    const signIn = t("errors.serverNeededSignIn");
    if (signIn.includes("errors.") || signIn === "") {
      wrong.push(`${code}: ${signIn}`);
    }
  }
  assert.deepEqual(wrong, []);
});

if (failures.length > 0) {
  console.error(`${failures.length} of ${total} checks failed:`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log(`serverNeeded: all ${total} checks passed`);
