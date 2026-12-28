// DanyWhere: the place of a chosen speech model, read as the app reads it
// (`danywhere_core::model_choice`): both sides' tests go through one table.
import { readFileSync } from "node:fs";
import { choiceLines, chosenHere, modelOf, staysHere } from "./modelChoice";

const { cases } = JSON.parse(
  readFileSync(
    new URL(
      "../../src-tauri/crates/danywhere-core/src/model_choice_cases.json",
      import.meta.url,
    ),
    "utf8",
  ),
) as { cases: { choice: string; stays_here: boolean; model: string }[] };

const same = (what: string, is: unknown, expected: unknown) => {
  if (JSON.stringify(is) !== JSON.stringify(expected))
    throw new Error(
      `${what}: ${JSON.stringify(is)}, not ${JSON.stringify(expected)}`,
    );
};

for (const { choice, stays_here, model } of cases) {
  same(`the place of "${choice}"`, staysHere(choice), stays_here);
  same(`the model of "${choice}"`, modelOf(choice), model);
}
same("chosen here twice", chosenHere(chosenHere("m")), chosenHere("m"));
same("nothing chosen", chosenHere(""), "");

const models = [
  { id: "both" },
  { id: "alone" },
  { id: "own", is_custom: true },
];
const places = (offered: string[], chosen: string) =>
  choiceLines(models, offered, chosen).map((l) => [l.choice, l.place]);
same("a line for each place", places(["both"], "both"), [
  ["both", "server"],
  [chosenHere("both"), "here"],
  [chosenHere("alone"), null],
  ["own", null],
]);
same("alone, the chosen one is itself", places([], "both"), [
  ["both", null],
  [chosenHere("alone"), null],
  ["own", null],
]);
console.log(`modelChoice: ${cases.length} choices read alike`);
