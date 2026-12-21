// Standalone assert check. Run with:
//   bun scripts/french-formal-address.test.ts
//
// The French interface addresses the person as "vous" everywhere. This finds
// every informal form in src/i18n/locales/fr/translation.json: the pronouns
// and possessives of "tu" (tu, te, t', toi, ton, ta, tes) and the imperatives
// of the second person singular (clique, choisis-la, fais, …), and fails on
// any of them that isn't one of the exceptions below.
//
// An imperative of a verb in -er reads like its third person ("Ajoute le
// texte" says what a shortcut does), so those are looked for only where a
// clause begins, and a description in the third person is listed in
// THIRD_PERSON. Examples of what somebody says or types keep their "tu":
// SPOKEN.
import { readFileSync } from "node:fs";
import { join } from "node:path";

type Strings = { [key: string]: string | Strings };

/** Words that only the informal address uses. */
const PRONOUNS =
  /(?<![\p{L}'’-])(?:(?:tu|te|toi|ton|ta|tes)(?![\p{L}'’])|t['’](?=\p{L}))/giu;

/** Imperatives in the second person singular that end in -s or -ds and never
 * stand for a third person, wherever they are. */
const S_IMPERATIVES =
  "choisis|fais|dis|maintiens|attends|reviens|mets|prends|traduis|vois|lis|écris|saisis|remplis|réfléchis|tiens|viens|sois|aie|va";

/** Verbs in -er (or alike) whose imperative reads like their third person;
 * looked for where a clause begins only. */
const E_IMPERATIVES =
  "clique|glisse|appuie|ouvre|utilise|ajoute|vérifie|réessaie|essaie|sélectionne|tape|relâche|regarde|parle|lance|quitte|installe|télécharge|supprime|copie|colle|configure|connecte|retire|garde|laisse|change|modifie|déplace|enregistre|annule|coche|décoche|autorise|relance|redémarre|recommence|entre|tope|passe|essaye";

/** Where a clause begins: the start, after a full stop, a comma, a semicolon, a colon,
 * an exclamation or question mark, an opening bracket or guillemet. */
const CLAUSE_START = String.raw`(?:^|[.,;:!?]\s+|\(|«\s*)`;

const IMPERATIVE_AT_START = new RegExp(
  `${CLAUSE_START}(${S_IMPERATIVES}|${E_IMPERATIVES})(?![\\p{L}'’])`,
  "giu",
);

/** An imperative in -s joined to another one by "ou", "et" or "puis"
 * ("Glisse ou fais défiler"). */
const S_IMPERATIVE_JOINED = new RegExp(
  `(?<![\\p{L}])(?:ou|et|puis)\\s+(${S_IMPERATIVES})(?![\\p{L}'’])`,
  "giu",
);

/** An imperative with its object pronoun joined by a hyphen ("choisis-la"),
 * wherever it stands. */
const IMPERATIVE_WITH_PRONOUN = new RegExp(
  `(?<![\\p{L}])(${S_IMPERATIVES}|${E_IMPERATIVES})-(le|la|les|moi|toi|lui|leur|en|y|nous)(?![\\p{L}])`,
  "giu",
);

/** Text that isn't the interface speaking to the person: what somebody says
 * to somebody else or to the language model. Its "tu" stays. */
const SPOKEN: Record<string, string[]> = {
  // A chat message in the onboarding's demonstration.
  "onboarding.demo.chat": ["Tu"],
  // A dictation as it was spoken, before post-processing.
  "settings.postProcessing.setup.sample.text": ["t'"],
  // A spoken instruction to the language model.
  "settings.instructionKeys.description": ["traduis"],
  // A typed instruction to the language model.
  "settings.history.instructionField.placeholder": ["Traduis", "Traduis-le"],
};

/** Descriptions in the third person: the subject is the shortcut, the option
 * or the model, not the person. */
const THIRD_PERSON: Record<string, string[]> = {
  "onboarding.demo.screenLabel": ["appuie"],
  "settings.instructionKeys.summary": ["passe"],
  "settings.profiles.apps.movesFrom": ["passe"],
  "settings.debug.onboardingRun.description": ["télécharge"],
  "settings.debug.modelMigration.description": ["change"],
  "settings.general.shortcut.bindings.paste_last_transcript.description": [
    "Colle",
  ],
  "settings.general.shortcut.bindings.cycle_profile.description": ["Passe"],
  "settings.general.shortcut.bindings.add_collected_context.description": [
    "Ajoute",
  ],
  "settings.general.shortcut.bindings.add_collected_text.description": [
    "Ajoute",
  ],
  "settings.general.shortcut.bindings.remove_newest_collected_context.description":
    ["Retire"],
  "settings.general.shortcut.bindings.remove_all_collected_context.description":
    ["Retire"],
  "settings.general.shortcut.bindings.clear_collected_text.description": [
    "Retire",
  ],
  "settings.general.shortcut.bindings.clear_collected_context.description": [
    "Retire",
  ],
  "modelTable.tags.wordListsTitle": ["Utilise"],
  "settings.advanced.overlay.livePreview.description": ["Utilise"],
  "settings.advanced.pasteMethod.description": ["tape"],
  "settings.advanced.wordLists.switchModelNote": ["Utilise"],
  "settings.advanced.fillerWordRemoval.description": ["Supprime"],
  "settings.postProcessing.setup.chatgpt.body": ["Passe"],
  "settings.postProcessing.setup.connected.usingPlan": ["Utilise"],
  "settings.history.versions.saveHint": ["Modifie"],
  "settings.debug.themeFile.description": ["Ouvre"],
  "settings.debug.soundFile.description": ["Ouvre"],
  "settings.debug.keyboardDiagnostic.description": ["Vérifie"],
};

type Hit = { key: string; word: string };

function* strings(node: Strings, path = ""): Generator<[string, string]> {
  for (const [key, value] of Object.entries(node)) {
    const at = path ? `${path}.${key}` : key;
    if (typeof value === "string") yield [at, value];
    else yield* strings(value, at);
  }
}

/** Every informal form in `text`, as the words found. */
export function informalWords(text: string): string[] {
  const found: string[] = [];
  for (const match of text.matchAll(PRONOUNS)) found.push(match[0]);
  for (const match of text.matchAll(IMPERATIVE_AT_START)) found.push(match[1]);
  for (const match of text.matchAll(S_IMPERATIVE_JOINED)) found.push(match[1]);
  for (const match of text.matchAll(IMPERATIVE_WITH_PRONOUN))
    found.push(match[0]);
  return found;
}

const excepted = (key: string, word: string) =>
  [SPOKEN, THIRD_PERSON].some((list) => list[key]?.includes(word));

const failures: string[] = [];
const check = (name: string, ok: boolean, detail = "") => {
  if (!ok) failures.push(detail ? `${name}: ${detail}` : name);
};

// What the detector finds, on made-up texts.
const finds = (text: string, words: string[]) =>
  check(
    `finds ${JSON.stringify(words)} in ${JSON.stringify(text)}`,
    JSON.stringify(informalWords(text)) === JSON.stringify(words),
    JSON.stringify(informalWords(text)),
  );
finds("Ce que font tes touches.", ["tes"]);
finds("Ton texte a été inséré.", ["Ton"]);
finds("Glisse ou fais défiler pour te déplacer.", ["te", "Glisse", "fais"]);
finds("Clique sur une boîte.", ["Clique"]);
finds("(choisis-la sous « Fait »)", ["choisis", "choisis-la"]);
finds("ce que tu tapes", ["tu"]);
finds("je t'envoie ça", ["t'"]);
finds("Votre texte ; Cliquez sur une boîte.", []);
finds("Choisissez-la sous « Fait » ; faites défiler pour vous déplacer.", []);
finds("{{keys}} s'appuie en même temps que {{first}}.", []);
finds("La vérification a pris trop de temps.", []);
finds("Il utilise vos listes ; quelqu'un clique dans une app.", []);
finds("Ce que fait la touche, et ce qu'elle fait ensuite.", []);

// The real French locale.
const root = join(import.meta.dir, "..");
const french = JSON.parse(
  readFileSync(join(root, "src/i18n/locales/fr/translation.json"), "utf8"),
) as Strings;
const hits: Hit[] = [];
const foundIn = new Map<string, string[]>();
for (const [key, text] of strings(french)) {
  const words = informalWords(text);
  foundIn.set(key, words);
  for (const word of words) {
    if (!excepted(key, word)) hits.push({ key, word });
  }
}
// An exception that no longer matches anything is stale and goes.
for (const [key, words] of Object.entries({ ...SPOKEN, ...THIRD_PERSON })) {
  for (const word of words) {
    check(
      `exception ${key}: ${word} is still found there`,
      foundIn.get(key)?.includes(word) ?? false,
    );
  }
}
console.log(`informal forms in fr/translation.json: ${hits.length}`);
for (const hit of hits) console.log(`  ${hit.key}: ${hit.word}`);
check(
  "the French locale addresses the person as vous",
  hits.length === 0,
  `${hits.length} informal forms`,
);

if (failures.length > 0) {
  console.error(`${failures.length} failed:\n  ${failures.join("\n  ")}`);
  process.exit(1);
}
console.log("french-formal-address: all passed");
