// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/postProcessSetup/noProviderWording.test.ts
//
// DanyWhere: the line beside "Set up" while a model of the DanyWhere
// server's own post-processes and no provider is ready
// (settings.postProcessing.setup.server.noProvider) doesn't use the name of
// the entry "custom" in the provider list right under it
// (settings.postProcessing.api.provider.custom). Until 2026-12-09 it said
// "Ein eigener Anbieter ist nicht eingerichtet." over the entry "Eigener
// Anbieter", which read as if just that entry were missing, and so in eight
// other locales (sidecar qa 2026-12-09_1342, 1 b).
// tools/i18n/server_no_provider_wording_strings.py writes the sentence.
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

type Tree = { [key: string]: unknown };

const localesDir = fileURLToPath(
  new URL("../../i18n/locales", import.meta.url),
);
const locales = readdirSync(localesDir).filter((name) =>
  existsSync(join(localesDir, name, "translation.json")),
);

const at = (tree: Tree, dotted: string): unknown =>
  dotted
    .split(".")
    .reduce<unknown>(
      (node, part) =>
        node && typeof node === "object" ? (node as Tree)[part] : undefined,
      tree,
    );

let checks = 0;
const failures: string[] = [];
for (const locale of locales) {
  const tree = JSON.parse(
    readFileSync(join(localesDir, locale, "translation.json"), "utf8"),
  ) as Tree;
  const sentence = at(tree, "settings.postProcessing.setup.server.noProvider");
  const custom = at(tree, "settings.postProcessing.api.provider.custom");
  checks += 1;
  try {
    assert.equal(typeof sentence, "string", "no noProvider");
    assert.equal(typeof custom, "string", "no provider.custom");
    const lower = (text: string) => text.toLocaleLowerCase(locale);
    assert.ok(
      !lower(sentence as string).includes(lower(custom as string)),
      `“${sentence}” holds the entry's name “${custom}”`,
    );
  } catch (error) {
    failures.push(`${locale}: ${(error as Error).message.split("\n")[0]}`);
  }
}

assert.ok(checks >= 28, `only ${checks} locales found`);
if (failures.length > 0) {
  console.error(failures.join("\n"));
  console.error(
    `noProviderWording: ${failures.length} of ${checks} checks failed`,
  );
  process.exit(1);
}
console.log(`noProviderWording: all ${checks} checks passed`);
