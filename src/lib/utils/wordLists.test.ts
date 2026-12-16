import assert from "node:assert/strict";
import {
  NO_WORD_LIST,
  activeListOption,
  addWord,
  cleanListName,
  cleanListWords,
  newWordListId,
  normalizeWord,
  removeWord,
} from "./wordLists";

// Words are cleaned the way the global list always cleaned them.
assert.equal(normalizeWord('  Claude   "Code" '), "Claude Code");
assert.equal(normalizeWord("<b>"), "b");
// An apostrophe in either form, a hyphen and a dot stay in a name.
for (const kept of [
  "O'Brien",
  "O\u2019Brien",
  "Jean-Luc",
  "St. Pauli",
  "Node.js",
]) {
  assert.equal(normalizeWord(kept), kept);
  assert.deepEqual(addWord([], kept), { kind: "added", words: [kept] });
}
// Without a letter or digit it is no word.
assert.deepEqual(addWord([], "'"), { kind: "invalid" });
assert.deepEqual(addWord([], " - . "), { kind: "invalid" });

// Adding keeps the order and refuses blanks, duplicates and long words.
assert.deepEqual(addWord(["Jira"], " Confluence "), {
  kind: "added",
  words: ["Jira", "Confluence"],
});
assert.deepEqual(addWord(["Jira"], "Jira"), {
  kind: "duplicate",
  word: "Jira",
});
assert.deepEqual(addWord(["Jira"], "   "), { kind: "invalid" });
assert.deepEqual(addWord([], "x".repeat(51)), { kind: "invalid" });
assert.deepEqual(addWord([], "x".repeat(50)), {
  kind: "added",
  words: ["x".repeat(50)],
});

assert.deepEqual(removeWord(["a", "b", "c"], "b"), ["a", "c"]);

// The active-list dropdown: "none" is a value of its own, and an id that
// names no list shows as none.
const lists = [
  { id: "w1", name: "Work", words: [] },
  { id: "w2", name: "Code", words: [] },
];
assert.equal(activeListOption(lists, null), NO_WORD_LIST);
assert.equal(activeListOption(lists, "w2"), "w2");
assert.equal(activeListOption(lists, "gone"), NO_WORD_LIST);
assert.notEqual(NO_WORD_LIST, "");

// DanyWhere (strand E2): a list made in the defaults or in a profile gets an
// id as the backend makes them, unique among all lists of every layer.
assert.equal(newWordListId([], 1700), "word_list_1700");
assert.equal(
  newWordListId(["word_list_1700", "word_list_1700_2"], 1700),
  "word_list_1700_3",
);
assert.equal(cleanListName("  Work  "), "Work");
assert.equal(cleanListName("   "), null);
assert.deepEqual(cleanListWords([" a ", "", "b", "a"]), ["a", "b"]);
