// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/i18n/providerQuotes.test.ts
//
// DanyWhere (user, 2026-12-22, "613: a"): wherever a post-processing
// provider's name stands in a sentence, it stands in the quotation marks of
// the sentence's language, so that "Sent to Custom" reads „Gesendet an
// „Eigener Anbieter““ rather than as a broken sentence. A name that stands
// alone (an entry of a list, a heading that is only the name, a field)
// stays as it is.
//
// Two ways put the marks there, and every text that takes a provider's name
// goes one of them, never both:
// - IN_TEMPLATE: the placeholder is always a provider's name, so the text
//   itself carries the marks around it.
// - SET_BY_CODE: the placeholder is a provider's name only sometimes (a
//   server, a host or DanyWhere's server stand there too), or the name comes
//   with its model or country; the code quotes the provider's name alone with
//   `tray.providerInSentence` (`providerInSentence` in
//   `src/lib/displayNames.ts`, the tray's line in
//   `src-tauri/src/tray/place_line.rs`), so the text carries no marks.
import assert from "node:assert";
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

type Tree = { [key: string]: unknown };

const localesDir = fileURLToPath(new URL("locales", import.meta.url));

/** Each locale's quotation marks for a name, as its texts already set the
 * names of profiles, shortcuts and models. */
const QUOTES: Record<string, [string, string]> = {
  en: ["“", "”"],
  pt: ["“", "”"],
  hi: ["“", "”"],
  ne: ["“", "”"],
  id: ["“", "”"],
  vi: ["“", "”"],
  tr: ["“", "”"],
  zh: ["“", "”"],
  de: ["„", "“"],
  bg: ["„", "“"],
  cs: ["„", "“"],
  hu: ["„", "”"],
  pl: ["„", "”"],
  nl: ["„", "”"],
  he: ["„", "”"],
  ar: ["«", "»"],
  ca: ["«", "»"],
  es: ["«", "»"],
  it: ["«", "»"],
  ru: ["«", "»"],
  uk: ["«", "»"],
  fr: ["« ", " »"],
  da: ["»", "«"],
  sl: ["»", "«"],
  sv: ["”", "”"],
  ja: ["「", "」"],
  "zh-TW": ["「", "」"],
  ko: ["‘", "’"],
};

/** Texts whose `{{provider}}` is always a post-processing provider's name
 * (the model on this computer by its name included). */
const IN_TEMPLATE = [
  "tray.viaServer",
  "settings.profileTransfer.importDescription",
  "settings.profileTransfer.importDoneWithKey",
  "settings.advanced.wordLists.llmCheckDescription",
  "settings.advanced.wordLists.llmCheckDescriptionServerForward",
  "settings.advanced.wordLists.llmCheckDescriptionServerForwardInDefaults",
  "settings.advanced.wordLists.llmCheckServerTooOld",
  "settings.advanced.wordLists.llmCheckNotWith",
  "settings.postProcessing.setup.server.providerStepsIn",
  "settings.postProcessing.setup.server.providerNotAsked",
  "settings.postProcessing.setup.signIn.title",
  "settings.postProcessing.setup.signIn.unreachable",
  "settings.postProcessing.setup.signIn.refused",
  "settings.postProcessing.setup.connected.title",
  "errors.postProcessFailure.noModel",
  "errors.postProcessFailure.noApiKey",
  "errors.postProcessFailure.keyRefused",
  "errors.postProcessFailure.noCredit",
  "errors.postProcessFailure.modelNotFound",
  "errors.postProcessFailure.unreachable",
  "errors.postProcessFailure.timeout",
  "errors.postProcessFailure.status",
  "errors.postProcessFailure.emptyReply",
  "errors.postProcessFailure.unavailable",
  "errors.postProcessFailure.freeBusy",
  "errors.postProcessFailure.freeDailyLimit",
  "errors.postProcessFailure.keyLimit",
  "errors.postProcessFailure.planLimit",
  "errors.postProcessFailure.planNotEligible",
  "errors.postProcessFailure.signInExpired",
  "errors.postProcessFailure.noSignIn",
  "errors.postProcessFailure.rateLimited",
];

/** Texts whose other placeholder is always a post-processing provider's
 * name, or the model on this computer by its name where that is what runs
 * the post-processing, by the placeholder. */
const IN_TEMPLATE_AS: Record<string, string> = {
  "settings.postProcessing.setup.sample.idle": "target",
  "settings.postProcessing.setup.sample.info": "target",
};

/** Texts whose placeholder the code fills with the provider's name already
 * quoted where it is one, by the placeholder it fills. */
const SET_BY_CODE: Record<string, string> = {
  // The tray's and the footer's line (`LineRecipient::Provider`).
  "tray.speechHereTextTo": "to",
  "tray.localServerDownTextTo": "to",
  "tray.lineTextTo": "to",
  "tray.onRequest": "to",
  "tray.ifItCantTextTo": "to",
  // `recipientPhrase` in `src/lib/whereTextGoes.ts`, for the sentence below
  // the choice of the provider, the page Server and the overlay's ➤.
  "settings.postProcessing.api.provider.goesTo.provider": "recipient",
  "settings.postProcessing.api.provider.goesTo.providerWithCountry": "name",
  "settings.postProcessing.api.provider.goesTo.withCountry": "name",
  "settings.postProcessing.api.provider.goesTo.passesOn": "provider",
  "settings.postProcessing.api.provider.goesTo.nameCheckServerOnTo": "provider",
  "settings.postProcessing.api.provider.goesTo.nameCheckServiceOnTo":
    "provider",
  "settings.postProcessing.api.provider.goesTo.serverHandsOn": "provider",
  "settings.postProcessing.api.provider.goesTo.serviceHandsOn": "provider",
  "settings.postProcessing.api.provider.goesTo.ifItCant": "recipient",
  "settings.advanced.serverPostProcessing.forwardsTo": "recipient",
  "settings.advanced.serverPostProcessing.notHandedOn": "recipient",
  "settings.advanced.serverPostProcessing.fallbackTo": "recipient",
  "settings.advanced.serverPostProcessing.offersForwards": "providers",
  // `checkNamesWords` in `src/lib/checkNames.ts`.
  "settings.workflow.checkNames.goesTo": "who",
  "settings.workflow.checkNames.sendsText": "who",
  "settings.workflow.checkNames.through": "provider",
  "overlay.textSign.postProcessing": "recipient",
  "overlay.textSign.mayCheckNames": "recipient",
  "overlay.textSign.along": "recipient",
  "overlay.textSign.alongVia": "recipient",
  // History's line "Sent" (`SentLine.tsx`, `cloudTooltip`): the provider
  // comes with its model in `providerModel`, which a server's model of its
  // own takes too.
  "settings.history.sent.to": "provider",
  "settings.history.sent.providerModel": "provider",
  "settings.history.sent.toLocalProvider": "provider",
  "settings.history.sent.viaServer": "provider",
  "settings.history.sent.viaServerUnnamed": "provider",
  "settings.history.sent.keyToServer": "provider",
  "settings.history.sent.keyMaybeToServer": "provider",
  "settings.history.sent.failedTo": "provider",
  "settings.history.sent.failedMaybeTo": "provider",
  "settings.history.sent.failedPassedOn": "provider",
  "settings.history.sent.failedMaybePassedOn": "provider",
  "settings.history.sent.wordCheckTo": "provider",
  "settings.history.sent.asContext": "provider",
  "settings.history.sent.asContextLocal": "provider",
  "settings.history.sent.asContextViaServer": "provider",
  "settings.history.sent.asContextViaServerUnnamed": "provider",
  "settings.history.sent.serverFirst": "provider",
  "settings.history.sent.serverFirstUnnamed": "provider",
  "settings.history.sent.leftTo": "providers",
  "settings.history.sent.mayHaveLeftTo": "providers",
};

/** Texts with `{{provider}}` that isn't a post-processing provider, and why
 * they stay as they are. */
const NOT_A_POST_PROCESSING_PROVIDER: Record<string, string> = {
  "settings.profileTransfer.importPostProcess":
    "a label and its value (“Post-processing by: OpenAI · gpt-5”), no sentence",
  "onboarding.signIn.almost.invited":
    "the account one signs in to the server with (Google, Apple, Microsoft)",
  "onboarding.signIn.almost.console":
    "the account one signs in to the server with (Google, Apple, Microsoft)",
  "settings.advanced.danywhereServer.sharplight.signIn.signedIn":
    "the account one signs in to the server with (Google, Apple, Microsoft)",
  "settings.advanced.danywhereServer.sharplight.signIn.signedInNoEmail":
    "the account one signs in to the server with (Google, Apple, Microsoft)",
};

const HELPER = "tray.providerInSentence";

const leaves = (node: Tree, prefix = ""): Map<string, string> => {
  const out = new Map<string, string>();
  for (const [key, value] of Object.entries(node)) {
    const path = prefix ? `${prefix}.${key}` : key;
    if (value && typeof value === "object") {
      for (const [k, v] of leaves(value as Tree, path)) out.set(k, v);
    } else {
      out.set(path, String(value));
    }
  }
  return out;
};

const read = (locale: string): Map<string, string> =>
  leaves(
    JSON.parse(
      readFileSync(`${localesDir}/${locale}/translation.json`, "utf8"),
    ) as Tree,
  );

const locales = readdirSync(localesDir).sort();
const failures: string[] = [];
const fail = (message: string) => failures.push(message);

// Every locale has its marks, and no other locale is there.
assert.deepStrictEqual(
  locales,
  Object.keys(QUOTES).sort(),
  "every locale needs its quotation marks in QUOTES",
);
assert.strictEqual(locales.length, 28);

// Every English text that names a provider by `{{provider}}`,
// `{{providers}}`, `{{recipient}}` or `{{target}}` is in exactly one list.
const english = read("en");
const listed = new Map<string, number>();
for (const key of [
  ...IN_TEMPLATE,
  ...Object.keys(IN_TEMPLATE_AS),
  ...Object.keys(SET_BY_CODE),
  ...Object.keys(NOT_A_POST_PROCESSING_PROVIDER),
]) {
  listed.set(key, (listed.get(key) ?? 0) + 1);
}
for (const [key, count] of listed) {
  if (count > 1) fail(`${key} is in more than one list`);
  if (!english.has(key)) fail(`${key} is no English text`);
}
for (const [key, text] of english) {
  if (key === HELPER) continue;
  if (
    /\{\{(provider|providers|recipient|target)\}\}/.test(text) &&
    !listed.has(key)
  )
    fail(`${key} takes a provider's name and is in no list: ${text}`);
}

const QUOTE_CHARS = /[„“”«»‘’「」"'‚‹›]/u;

for (const locale of locales) {
  const texts = read(locale);
  const [open, close] = QUOTES[locale];
  const quoted = `${open}{{provider}}${close}`;

  const helper = texts.get(HELPER);
  if (helper !== quoted)
    fail(`${locale} ${HELPER}: ${JSON.stringify(helper)}, wanted ${quoted}`);

  const inTemplate: [string, string][] = [
    ...IN_TEMPLATE.map((key): [string, string] => [key, "provider"]),
    ...Object.entries(IN_TEMPLATE_AS),
  ];
  for (const [key, name] of inTemplate) {
    const text = texts.get(key);
    if (text === undefined) continue; // check:translations says so
    const placeholder = `{{${name}}}`;
    const all = text.split(placeholder).length - 1;
    const inMarks = text.split(`${open}${placeholder}${close}`).length - 1;
    if (all === 0) fail(`${locale} ${key} lost ${placeholder}: ${text}`);
    else if (inMarks !== all)
      fail(`${locale} ${key}: ${placeholder} not in ${open}…${close}: ${text}`);
  }

  for (const [key, placeholder] of Object.entries(SET_BY_CODE)) {
    const text = texts.get(key);
    if (text === undefined) continue;
    const at = text.indexOf(`{{${placeholder}}}`);
    if (at < 0) {
      fail(`${locale} ${key} lost {{${placeholder}}}: ${text}`);
      continue;
    }
    const before = text.slice(0, at).trimEnd().slice(-1);
    const after = text
      .slice(at + placeholder.length + 4)
      .trimStart()
      .slice(0, 1);
    if (QUOTE_CHARS.test(before) || QUOTE_CHARS.test(after))
      fail(
        `${locale} ${key}: the code quotes {{${placeholder}}}, the text mustn't: ${text}`,
      );
  }
}

if (failures.length > 0) {
  console.error(failures.join("\n"));
  console.error(`${failures.length} failures`);
  process.exit(1);
}
console.log(
  `providerQuotes: ${locales.length} locales, ${IN_TEMPLATE.length + Object.keys(IN_TEMPLATE_AS).length} texts with the marks, ${Object.keys(SET_BY_CODE).length} quoted by the code`,
);
