// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/i18n/portuguese.test.ts
//
// The Portuguese locale is Brazilian Portuguese, as Handy wrote it ("você",
// "aplicativo", "arquivo", "tela", "baixar"). Texts added later must not bring
// in forms that only Portugal uses. Each pattern below is one of those; the
// Brazilian form the file uses instead is named next to it.
import assert from "node:assert";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

type Tree = { [key: string]: unknown };

const file = fileURLToPath(
  new URL("locales/pt/translation.json", import.meta.url),
);
const leaves = (node: Tree, prefix = ""): [string, string][] =>
  Object.entries(node).flatMap(([key, value]) => {
    const path = prefix ? `${prefix}.${key}` : key;
    return value && typeof value === "object"
      ? leaves(value as Tree, path)
      : [[path, String(value)] as [string, string]];
  });

// A whole word: no letter (accented ones included) or hyphen right before,
// no letter right after. `\b` treats "ã" or "é" as a word boundary.
const word = (source: string, flags = "i") =>
  new RegExp(`(?<![\\p{L}-])(?:${source})(?!\\p{L})`, `g${flags}u`);

const EUROPEAN: { pattern: RegExp; brazilian: string }[] = [
  {
    pattern: word("prem(?:ir|ido|ida|idos|idas|e|em|indo)|prim(?:a|e|am)"),
    brazilian: "pressionar, pressionado, Pressione",
  },
  {
    pattern: word(
      "est(?:á|ão|ou|ava|avam|ar|eja|ejam|iver|iverem|ando) a \\p{L}+(?:ar|er|ir)",
    ),
    brazilian: "está gravando, está sendo gravado",
  },
  {
    pattern: word("guard(?:ar|e|em|ado|ada|ados|adas)"),
    brazilian: "salvar",
  },
  { pattern: word("ecrãs?"), brazilian: "tela" },
  { pattern: word("ficheiros?"), brazilian: "arquivo" },
  { pattern: word("utilizador(?:es|a|as)?"), brazilian: "usuário" },
  {
    pattern: word("regist(?:o|os|ar|ado|ada|ados|adas)"),
    brazilian: "registro",
  },
  { pattern: word("telemóve(?:l|is)"), brazilian: "celular" },
  { pattern: word("ratos?"), brazilian: "mouse" },
  { pattern: word("definições"), brazilian: "configurações" },
  { pattern: word("partilh\\p{L}*"), brazilian: "compartilhar" },
  { pattern: word("polac[oa]s?"), brazilian: "polonês" },
  { pattern: word("auscultador(?:es)?"), brazilian: "fones de ouvido" },
  { pattern: word("contact(?:o|os|ar)"), brazilian: "contato" },
  { pattern: word("factos?"), brazilian: "fato" },
  { pattern: word("secç(?:ão|ões)"), brazilian: "seção" },
  // Portugal says "a app"; Brazil "o app", as Handy's texts do.
  {
    pattern: word(
      "(?:a|as|uma|umas|à|às|da|das|na|nas|pela|pelas|esta|nesta|desta) apps?",
    ),
    brazilian: "o app, os apps",
  },
  // Guillemets are Portugal's quotation marks; Brazil uses “…”.
  { pattern: /«[^»]*»|[«»]/gu, brazilian: "“…”" },
];

const hits = leaves(JSON.parse(readFileSync(file, "utf8"))).flatMap(
  ([key, text]) =>
    EUROPEAN.flatMap(({ pattern, brazilian }) =>
      [...text.matchAll(pattern)].map(
        (match) => `${key}: “${match[0]}” (Brazilian: ${brazilian})`,
      ),
    ),
);

assert.deepStrictEqual(
  hits,
  [],
  `pt: ${hits.length} European Portuguese forms in ${
    new Set(hits.map((hit) => hit.split(":")[0])).size
  } texts:\n${hits.join("\n")}`,
);

console.log(`portuguese: no European forms, ${EUROPEAN.length} patterns`);
