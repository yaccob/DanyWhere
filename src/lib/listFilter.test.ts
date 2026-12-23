import assert from "node:assert/strict";
import { listFilter } from "./listFilter";

let failures = 0;
const check = (name: string, run: () => void) => {
  try {
    run();
  } catch (error) {
    failures += 1;
    console.error(`FAILED: ${name}\n  ${(error as Error).message}`);
  }
};

const narrow = (labels: string[], typed: string) =>
  listFilter(labels, (label) => label).narrow(typed);

/** The parts of `label` that are highlighted. */
const marked = (label: string, typed: string) =>
  listFilter([label], (l) => l)
    .ranges(label, typed)
    .map(([start, end]) => label.slice(start, end));

check("nothing typed keeps the list as it is", () => {
  const list = ["b", "a"];
  assert.equal(narrow(list, ""), list);
  assert.equal(narrow(list, "  "), list);
});

check("a word's beginning matches, never its middle", () => {
  const list = ["Letter to Ada", "Newsletter", "Old letters"];
  assert.deepEqual(narrow(list, "let"), ["Letter to Ada", "Old letters"]);
  assert.deepEqual(narrow(list, "etter"), []);
  assert.deepEqual(narrow(list, "LET"), ["Letter to Ada", "Old letters"]);
});

check("a match at the very beginning goes first, else the order stays", () => {
  assert.deepEqual(
    narrow(["The plan", "A plan", "Plan B", "Planet", "Airplane"], "plan"),
    ["Plan B", "Planet", "The plan", "A plan"],
  );
});

check("of several words each has to occur, in any order", () => {
  const list = ["Budget 2027 draft", "Budget 2026", "Draft letter"];
  assert.deepEqual(narrow(list, "dra bud"), ["Budget 2027 draft"]);
  assert.deepEqual(narrow(list, "budget 2026 "), ["Budget 2026"]);
  assert.deepEqual(narrow(list, "budget letter"), []);
});

check("signs part words and can be typed themselves", () => {
  const list = ["interview_ada.m4a", "team-notes", "#general", "(old) list"];
  assert.deepEqual(narrow(list, "ada"), ["interview_ada.m4a"]);
  assert.deepEqual(narrow(list, ".m4"), ["interview_ada.m4a"]);
  assert.deepEqual(narrow(list, "notes"), ["team-notes"]);
  assert.deepEqual(narrow(list, "general"), ["#general"]);
  assert.deepEqual(narrow(list, "#gen"), ["#general"]);
  assert.deepEqual(narrow(list, "old"), ["(old) list"]);
});

check("case doesn't count in any alphabet", () => {
  assert.deepEqual(narrow(["ÜBERSICHT"], "über"), ["ÜBERSICHT"]);
  assert.deepEqual(narrow(["Большой план"], "ПЛАН"), ["Большой план"]);
  assert.deepEqual(narrow(["Große Straße"], "GROSS"), ["Große Straße"]);
  assert.deepEqual(narrow(["ΟΔΟΣ"], "οδος"), ["ΟΔΟΣ"]);
  assert.deepEqual(marked("İzmir gezi", "i̇zm"), ["İzm"]);
});

check("a letter written with its mark apart is the same letter", () => {
  const apart = "Gespräch Müller.wav";
  assert.deepEqual(narrow([apart], "müll"), [apart]);
  assert.deepEqual(marked(apart, "müll"), ["Müll"]);
  assert.deepEqual(narrow(["Müller"], "mü"), ["Müller"]);
  // A Korean syllable's vowel and last consonant are no letters of their own.
  const korean = "한글 문서".normalize("NFD");
  assert.deepEqual(narrow([korean], "문서"), [korean]);
  assert.deepEqual(marked(korean, "문서"), ["문서".normalize("NFD")]);
});

check("where no space parts words, one may begin anywhere", () => {
  assert.deepEqual(narrow(["年度会议记录"], "会议"), ["年度会议记录"]);
  assert.deepEqual(marked("年度会议记录", "会议"), ["会议"]);
});

check("every match is highlighted, overlaps as one", () => {
  assert.deepEqual(marked("Plan of the planet", "plan"), ["Plan", "plan"]);
  assert.deepEqual(marked("Planet", "pl plan"), ["Plan"]);
  assert.deepEqual(marked("Airplane", "plan"), []);
  assert.deepEqual(marked("Große", "gross"), ["Groß"]);
  assert.deepEqual(marked("Große", "gros"), ["Groß"]);
  assert.deepEqual(marked("🙂 Plan", "plan"), ["Plan"]);
  assert.deepEqual(marked("𝒳y plan", "𝒳"), ["𝒳"]);
});

check("5000 titles narrow within 50 ms per key", () => {
  const words = "Größe Übersicht letter plan 会议 notes draft budget".split(
    " ",
  );
  const titles = Array.from(
    { length: 5000 },
    (_, i) =>
      `${words[i % 8]} ${words[(i * 3) % 8]} of a made up document ${i} – page ${i % 9}`,
  );
  const keys = ["p", "pl", "pla", "pla 4", "pla 49", "zz", "über"];
  // Each key's fastest of five rounds: a pause of the machine is none of the
  // list's. Every round has a list of its own, whose first key folds it.
  const fastest = keys.map(() => Infinity);
  for (let round = 0; round < 5; round++) {
    const list = listFilter(titles, (title) => title);
    keys.forEach((typed, index) => {
      const start = performance.now();
      list.narrow(typed);
      fastest[index] = Math.min(fastest[index], performance.now() - start);
    });
  }
  const slowest = Math.max(...fastest);
  console.log(`slowest key: ${slowest.toFixed(1)} ms`);
  assert.ok(slowest < 50, `${slowest} ms`);
});

if (failures > 0) process.exit(1);
console.log("listFilter: ok");
