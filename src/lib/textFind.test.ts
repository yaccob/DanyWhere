// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/textFind.test.ts
//
// DanyWhere: the search in the editor window's sheet: where the sought words
// stand, whatever their case, and which place comes next.
import assert from "node:assert/strict";
import type { Place } from "./editorUndo";
import { firstPlace, nextPlace, placeAt, placesOf } from "./textFind";

let total = 0;
const failures: string[] = [];
const check = (name: string, body: () => void) => {
  total += 1;
  try {
    body();
  } catch (error) {
    failures.push(`${name}: ${(error as Error).message}`);
  }
};

const place = (field: Place["field"], from: number, to: number): Place => ({
  field,
  from,
  to,
});
/** The parts of `text` that `query` finds, as they stand there. */
const found = (text: string, query: string): string[] =>
  placesOf({ title: "", text }, query).map(({ from, to }) =>
    text.slice(from, to),
  );

check("title first, then the text, whatever the case", () => {
  assert.deepEqual(placesOf({ title: "To Anna", text: "anna, ANNA" }, "aNNa"), [
    place("title", 3, 7),
    place("text", 0, 4),
    place("text", 6, 10),
  ]);
});

check("nothing sought and nothing there find nothing", () => {
  assert.deepEqual(placesOf({ title: "a", text: "b" }, ""), []);
  assert.deepEqual(placesOf({ title: "a", text: "b" }, "c"), []);
  assert.deepEqual(placesOf({ title: "", text: "" }, "c"), []);
});

check("no place lies within another", () => {
  assert.deepEqual(placesOf({ title: "", text: "aaaaa" }, "aa"), [
    place("text", 0, 2),
    place("text", 2, 4),
  ]);
});

check("signs of a pattern are plain signs", () => {
  assert.deepEqual(found("a.c abc (a.c)", "a.c"), ["a.c", "a.c"]);
  assert.deepEqual(found("1 \\d", "\\d"), ["\\d"]);
});

check("letters of other scripts and languages", () => {
  assert.deepEqual(found("ÜBER über", "über"), ["ÜBER", "über"]);
  assert.deepEqual(found("ПРИВЕТ", "привет"), ["ПРИВЕТ"]);
  assert.deepEqual(found("ΟΔΟΣ οδός", "οδος"), ["ΟΔΟΣ"]);
  assert.deepEqual(found("ΟΔΟΣ", "οδοσ"), ["ΟΔΟΣ"]);
  assert.deepEqual(found("İstanbul, ISTANBUL", "istanbul"), [
    "İstanbul",
    "ISTANBUL",
  ]);
  assert.deepEqual(found("KAPI", "kapı"), ["KAPI"]);
  assert.deepEqual(found("東京、東京", "東京"), ["東京", "東京"]);
});

check("a character behind one of two units is where it is", () => {
  assert.deepEqual(placesOf({ title: "", text: "😀 İ Anna" }, "anna"), [
    place("text", 5, 9),
  ]);
});

check("no letter's place moves with its case", () => {
  for (let code = 0; code <= 0x10ffff; code++) {
    if (code >= 0xd800 && code < 0xe000) continue;
    const letter = String.fromCodePoint(code);
    const text = `${letter}|`;
    if (text.normalize("NFC") !== text || letter === "|") continue;
    const [at] = placesOf({ title: "", text }, "|");
    assert.deepEqual([code, at.from], [code, letter.length]);
  }
});

check("accents apart from their letter are the letter with its accent", () => {
  const apart = "für Ärzte";
  assert.deepEqual(found(apart, "für"), ["für"]);
  assert.deepEqual(found(apart, "ärzte"), ["Ärzte"]);
  assert.deepEqual(found("für", "für"), ["für"]);
  assert.deepEqual(found("한 " + "한".normalize("NFD"), "한"), [
    "한",
    "한".normalize("NFD"),
  ]);
});

check("a line break and a space that doesn't break are spaces", () => {
  assert.deepEqual(found("Hello\nAnna, hello Anna", "hello anna"), [
    "Hello\nAnna",
    "hello Anna",
  ]);
  assert.deepEqual(found("a\n\nb", "a\n\nb"), ["a\n\nb"]);
});

check("a character of several signs is found whole", () => {
  assert.deepEqual(found("👍🏽 and 👍", "👍"), ["👍🏽", "👍"]);
  assert.deepEqual(found("👩‍👩‍👧!", "👩"), ["👩‍👩‍👧"]);
  assert.deepEqual(found("👩‍👩‍👧!", "👧"), ["👩‍👩‍👧"]);
  assert.deepEqual(found("❤️ ❤", "❤"), ["❤️", "❤"]);
  // An accent that no single character has with its letter.
  assert.deepEqual(found("n̈n", "n"), ["n̈", "n"]);
  assert.deepEqual(found("किताब", "क"), ["कि"]);
});

/** The second description: letter by letter, as one sees them. */
const seen = (text: string, query: string): string[] => {
  const Segmenter = (
    Intl as unknown as {
      Segmenter: new () => {
        segment: (text: string) => Iterable<{ segment: string; index: number }>;
      };
    }
  ).Segmenter;
  const letters = [...new Segmenter().segment(text)];
  const plain = (what: string) =>
    what
      .normalize("NFC")
      .toLowerCase()
      .replace(/[\n\u00a0]/g, " ");
  const all: string[] = [];
  for (let at = 0; at < letters.length; at++)
    for (let to = at + 1; to <= letters.length; to++) {
      const part = letters.slice(at, to).map(({ segment }) => segment);
      if (plain(part.join("")) !== plain(query)) continue;
      all.push(`${letters[at].index}:${part.join("")}`);
      at = to - 1;
      break;
    }
  return all;
};

check("any text and any part of it, against a second description", () => {
  const LETTERS = [
    ..."a|A|b|ä|Ä|ß|é|n\u0308|\n| |\u00a0|한|👍|👍🏽|👩‍👧|🇦🇹|Ж|ж|ي|東|कि|1".split(
      "|",
    ),
    ...["ä", "Ä", "é", "한"].map((letter) => letter.normalize("NFD")),
  ];
  let state = 7;
  const roll = (below: number) => {
    state = (Math.imul(state, 1103515245) + 12345) >>> 0;
    return (state >>> 8) % below;
  };
  let hits = 0;
  for (let n = 0; n < 4000; n++) {
    const few = LETTERS.slice(roll(LETTERS.length)).slice(0, 2 + roll(5));
    const some = (length: number) =>
      Array.from({ length }, () => few[roll(few.length)]);
    const text = some(roll(14));
    const from = roll(text.length + 1);
    const query =
      roll(4) === 0 ? some(1 + roll(3)) : text.slice(from, from + 1 + roll(3));
    if (!query.length) continue;
    const got = placesOf(
      { title: "", text: text.join("") },
      query.join(""),
    ).map(({ from, to }) => `${from}:${text.join("").slice(from, to)}`);
    const due = seen(text.join(""), query.join(""));
    // 👍 is found in 👍🏽 too: more than letter by letter, never half a letter.
    if (/👍/u.test(query.join("")) && /👍🏽/u.test(text.join(""))) continue;
    assert.deepEqual(
      [text.join(""), query.join(""), got],
      [text.join(""), query.join(""), due],
    );
    hits += got.length;
  }
  assert.ok(hits > 2000, `only ${hits} places`);
});

const PLACES = [
  place("title", 0, 2),
  place("text", 4, 6),
  place("text", 8, 10),
];

check("the first place is at the start or behind it, going round", () => {
  assert.equal(firstPlace(PLACES, place("title", 0, 0)), PLACES[0]);
  assert.equal(firstPlace(PLACES, place("title", 1, 1)), PLACES[1]);
  assert.equal(firstPlace(PLACES, place("text", 4, 4)), PLACES[1]);
  assert.equal(firstPlace(PLACES, place("text", 5, 5)), PLACES[2]);
  assert.equal(firstPlace(PLACES, place("text", 9, 9)), PLACES[0]);
  assert.equal(firstPlace([], place("text", 0, 0)), null);
});

check("next and previous go round, through title and text", () => {
  for (const [way, order] of [
    ["next", [0, 1, 2, 0]],
    ["previous", [0, 2, 1, 0]],
  ] as const)
    for (let n = 0; n < 3; n++)
      assert.equal(
        nextPlace(PLACES, PLACES[order[n]], way),
        PLACES[order[n + 1]],
      );
});

check("from the cursor, a place that touches it counts", () => {
  assert.equal(nextPlace(PLACES, place("text", 4, 4), "next"), PLACES[1]);
  assert.equal(nextPlace(PLACES, place("text", 6, 6), "previous"), PLACES[1]);
  assert.equal(nextPlace(PLACES, place("text", 5, 5), "previous"), PLACES[0]);
  assert.equal(nextPlace(PLACES, place("text", 5, 5), "next"), PLACES[2]);
  assert.equal(nextPlace([], place("text", 5, 5), "previous"), null);
});

check("which place is selected", () => {
  assert.equal(placeAt(PLACES, place("text", 4, 6)), 1);
  assert.equal(placeAt(PLACES, place("text", 4, 5)), -1);
  assert.equal(placeAt(PLACES, place("title", 4, 6)), -1);
});

if (failures.length > 0) {
  console.error(failures.map((failure) => `✗ ${failure}`).join("\n"));
  process.exit(1);
}
console.log(`✓ ${total} checks of the search in the editor's sheet`);
