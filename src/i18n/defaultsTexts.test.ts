// Standalone assert check. Run with:
//   bun src/i18n/defaultsTexts.test.ts
//
// The pages of the defaults belong to no profile, so a sentence that says
// "this profile" on a profile's page has a second one for them, in every
// language: it names the defaults, as the page's own name does, and no
// profile.
import assert from "node:assert";
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

type Tree = { [key: string]: unknown };

const dir = fileURLToPath(new URL("locales/", import.meta.url));

const valueAt = (tree: Tree, path: string): string => {
  let node: unknown = tree;
  for (const part of path.split(".")) node = (node as Tree)[part];
  assert.equal(typeof node, "string", `${path} is a text`);
  return node as string;
};

/** A profile's sentence and the defaults' one. */
const PAIRS: [string, string][] = [
  ...[
    "settings.workflow.refused.postProcessNever",
    "settings.postProcessing.prompts.along.nothing",
    "settings.postProcessing.prompts.along.commandOnly",
    "settings.postProcessing.prompts.library.noActive",
    "settings.advanced.wordLists.description",
  ].map((key): [string, string] => [key, `${key}InDefaults`]),
  [
    "settings.workflow.hints.instruction-as-dictation",
    "settings.workflow.hints.instruction-as-dictation-in-defaults",
  ],
];

/** Notices and infos that show wherever the person is: no profile either. */
const NEUTRAL = [
  "errors.instructionGaveNoTextNotPostProcessed",
  "errors.outdatedPromptsAlone",
  "settings.collectedContext.description",
  // Its list names the defaults too, where the prompt is active in them.
  "settings.postProcessing.prompts.library.deleteActiveIn",
  // History runs it with what is in use, a profile or the defaults.
  "settings.history.instructionField.hint",
  // Where text and API key go: true with a profile and with the defaults.
  "settings.advanced.serverPostProcessing.description",
  "settings.advanced.serverPostProcessing.who.off",
  "settings.advanced.serverPostProcessing.who.forward",
  "settings.advanced.serverPostProcessing.who.forwardNotOffered",
  "settings.advanced.serverPostProcessing.forwardNote",
  "settings.advanced.serverPostProcessing.forwardHeldBack",
  "settings.advanced.serverPostProcessing.forwardsTo",
  "settings.advanced.serverPostProcessing.fallback.profileProvider",
  "settings.advanced.wordLists.llmCheckDescriptionServerForward",
  "settings.history.versions.step.providerUnreachable",
  "settings.history.versions.step.providerFailed",
  "settings.history.versions.step.providerNotOffered",
  "settings.history.sent.keyToServer",
  "settings.history.sent.keyMaybeToServer",
  "errors.serverDidNotPostProcess",
  "overlay.textSign.fallback",
];

/** The word for a profile, in all the forms the sentences take. */
const PROFILE =
  /profi[el]|perfil|профил|профіл|ملف الشخصي|פרופיל|प्रोफ़ाइल|प्रोफाइल|プロファイル|프로필|hồ sơ|配置文件|設定檔/i;

for (const language of readdirSync(dir)) {
  const tree: Tree = JSON.parse(
    readFileSync(`${dir}${language}/translation.json`, "utf8"),
  );
  for (const [ofProfile, ofDefaults] of PAIRS) {
    assert.match(
      valueAt(tree, ofProfile),
      PROFILE,
      `${language}: ${ofProfile}`,
    );
    assert.doesNotMatch(
      valueAt(tree, ofDefaults),
      PROFILE,
      `${language}: ${ofDefaults}`,
    );
  }
  for (const key of NEUTRAL)
    assert.doesNotMatch(
      valueAt(tree, key).replace(/\{\{.*?\}\}/g, ""),
      PROFILE,
      `${language}: ${key}`,
    );
}

console.log("defaultsTexts: ok");
