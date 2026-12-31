// scripts/workflow-draw.ts — Draw a workflow with the app's own drawer
//
// The one way a pattern, a proposal or an excerpt of the user's keys is
// drawn: its model in, SVG out, through `src/lib/workflowDiagram/` (ELK,
// jumps where lines cross, the actions one per line, the keys as caps
// named as the app names them on each system and in each language, the
// colours of workflow-colors.json). A change of the logic changes the
// model; the drawing stays in one place.
//
// Run with:
//   bun scripts/workflow-draw.ts <model.json> [options] > picture.svg
//   bun scripts/workflow-draw.ts --default-colors > workflow-colors.json
//   bun scripts/workflow-draw.ts --help

import { readFileSync } from "node:fs";
import { join } from "node:path";
import ELK from "elkjs/lib/elk.bundled.js";
import { palettesFrom } from "../src/lib/workflowDiagram/colours";
import {
  DARK,
  draw,
  LIGHT,
  type DrawnBox,
  type DrawTransition,
  type DrawWords,
  type Graph,
  type Moves,
} from "../src/lib/workflowDiagram/draw";
import { excerpt } from "../src/lib/workflowDiagram/excerpt";
import {
  numbersOf,
  patternGraph,
  patternKeysOn,
  withSteps,
  type Pattern,
} from "../src/lib/workflowDiagram/pattern";
import widths from "../src/lib/workflowDiagram/widths.json";
import type { KeyNameT, OSType } from "../src/lib/utils/keyboard";

const HELP = `Draw a workflow with the app's drawer: its model in, SVG out.

  bun scripts/workflow-draw.ts <model.json> [options] > picture.svg

The model is a pattern (states "zustaende" and edges "kanten", as
src/lib/workflowDiagram/testdata/users-keys-model.json) or the
drawer's own graph ({"states": [{"held": [...]}], "trans": [{"from",
"on": "press"|"release"|"time", "key", "to" (null: rest), "text",
"steps"?, "other"?, "muted"?}]}).

Options:
  --system macos|windows|linux  how the caps name keys (macos)
  --language <code>             the app language of the key names (de); the
                                words around them are German for de and
                                English for every other language
  --one-line                    a box's actions in one line, as written
  --colors <file>               a workflow-colors.json to draw with
  --dark                        the dark colours
  --excerpt <file>              only part of the picture, from the model:
                                {"whole": [circles with every exit],
                                 "wayIn": [[from, to], ...],
                                 "added": [{"from", "on", "key", "to",
                                 "text"}] (drawn dashed)}, by the
                                whole picture's numbers
  --start <key,key,...>         the keys whose boxes go first out of a
                                circle
  --title, --corner, --footer <text>
  --default-colors              print the approved colours as a
                                workflow-colors.json to start from
`;

const listed = (language: string) => (names: string[]) =>
  new Intl.ListFormat(language, { type: "disjunction" }).format(names);

/** The words around the keys: the drawing's German and the app's English. */
export const WORDS: Record<"de" | "en", DrawWords> = {
  de: {
    title: "Workflow",
    corner: "esc: abbrechen",
    press: (n) => `${n} drücken`,
    release: (n) => `${n} loslassen`,
    hold: (n) => `${n} festhalten`,
    tap: (n) => `${n} tippen`,
    either: listed("de"),
    moves: {
      press: "drücken",
      release: "loslassen",
      time: "festhalten",
      tap: "tippen",
    },
    otherKey: "andere Taste drücken",
    otherKeyCap: "andere Taste",
  },
  en: {
    title: "Workflow",
    corner: "Esc: cancel",
    press: (n) => `press ${n}`,
    release: (n) => `release ${n}`,
    hold: (n) => `hold ${n}`,
    tap: (n) => `tap ${n}`,
    either: listed("en"),
    moves: { press: "press", release: "release", time: "hold", tap: "tap" },
    otherKey: "press any other key",
    otherKeyCap: "any other key",
  },
};

const LOCALES = join(import.meta.dir, "../src/i18n/locales");
const SYSTEMS: OSType[] = ["macos", "windows", "linux"];

/** The locale's `t` for `keyNames.*`, English where it has no text. */
function keyNamesIn(language: string): KeyNameT {
  const read = (lang: string) =>
    JSON.parse(readFileSync(join(LOCALES, lang, "translation.json"), "utf8"));
  const own = read(language),
    english = read("en");
  const lookup = (tree: unknown, path: string) =>
    path
      .split(".")
      .reduce<unknown>(
        (at, part) => (at as Record<string, unknown> | undefined)?.[part],
        tree,
      );
  return (key, options = {}) => {
    const found = lookup(own, key) ?? lookup(english, key);
    let text = typeof found === "string" ? found : key;
    for (const [name, value] of Object.entries(options))
      text = text.split(`{{${name}}}`).join(String(value));
    return text;
  };
}

interface GraphFile {
  states: { held: string[]; number?: number }[];
  trans: (Partial<DrawTransition> & {
    from: number;
    on: Moves;
    key: string;
    to: number | null;
  })[];
}

/** The drawer's graph as a file writes it, with what it leaves out. */
function graphOf(file: GraphFile): Graph {
  return {
    states: file.states,
    trans: file.trans.map((t) => ({
      other: false,
      muted: false,
      text: "",
      ...t,
      sig: t.sig ?? JSON.stringify(t.steps ?? t.text ?? ""),
    })),
  };
}

interface ExcerptFile {
  whole: number[];
  wayIn: [number, number][];
  added?: {
    from: number;
    on: Moves;
    key: string;
    to: number | null;
    text: string;
  }[];
}

export interface Drawing {
  /** What goes to standard output: the SVG, or the colours file. */
  text: string;
  svg: string;
  /** What didn't read in the colours file. */
  problems: string[];
  boxes: DrawnBox[];
  circles: number[];
}

/** The drawing the arguments ask for; throws on what it can't do. */
export async function drawCommand(argv: string[]): Promise<Drawing> {
  const options = new Map<string, string>();
  const flags = new Set<string>();
  const files: string[] = [];
  const valued = [
    "--system",
    "--language",
    "--colors",
    "--excerpt",
    "--start",
    "--title",
    "--corner",
    "--footer",
  ];
  const switches = ["--one-line", "--dark", "--default-colors", "--help"];
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (valued.includes(arg)) {
      if (i + 1 >= argv.length) throw new Error(`${arg} needs a value`);
      options.set(arg, argv[++i]);
    } else if (switches.includes(arg)) flags.add(arg);
    else if (arg.startsWith("--")) throw new Error(`unknown option ${arg}`);
    else files.push(arg);
  }
  const empty = { svg: "", problems: [], boxes: [], circles: [] };
  if (flags.has("--help")) return { ...empty, text: HELP };
  if (flags.has("--default-colors"))
    return {
      ...empty,
      text: JSON.stringify({ light: LIGHT, dark: DARK }, null, 2) + "\n",
    };
  if (files.length !== 1) throw new Error("one model file, please (--help)");

  const system = (options.get("--system") ?? "macos") as OSType;
  if (!SYSTEMS.includes(system))
    throw new Error(`--system is one of ${SYSTEMS.join(", ")}`);
  const language = options.get("--language") ?? "de";

  const read = JSON.parse(readFileSync(files[0], "utf8")) as
    | Pattern
    | GraphFile;
  let graph: Graph, numbers: number[];
  if ("kanten" in read) {
    graph = patternGraph(read);
    if (!flags.has("--one-line")) graph = withSteps(graph);
    numbers = numbersOf(read);
  } else {
    graph = graphOf(read);
    if (!flags.has("--one-line"))
      graph = {
        ...graph,
        trans: graph.trans.map((t) => ({
          ...t,
          steps: t.steps ?? (t.text ? t.text.split(", ") : []),
        })),
      };
    numbers = read.states.map((s, i) => s.number ?? i);
  }
  const cut = options.get("--excerpt");
  if (cut !== undefined) {
    const choice = JSON.parse(readFileSync(cut, "utf8")) as ExcerptFile;
    graph = excerpt(graph, {
      numbers,
      whole: choice.whole,
      wayIn: choice.wayIn,
      added: (choice.added ?? []).map((a) => ({
        ...a,
        other: false,
        sig: a.text,
        steps: [a.text],
        muted: true,
      })),
    });
  }

  const colours = options.get("--colors");
  const palettes = palettesFrom(
    colours === undefined ? null : readFileSync(colours, "utf8"),
  );
  const base = WORDS[language === "de" ? "de" : "en"];
  const words: DrawWords = {
    ...base,
    title: options.get("--title") ?? base.title,
    corner: options.get("--corner") ?? base.corner,
    footer: options.get("--footer"),
  };
  const start = options.get("--start");
  const drawn = await draw(
    {
      graph,
      names: patternKeysOn(system, keyNamesIn(language)),
      words,
      widths,
      startOrder: start ? start.split(",") : [],
      palette: flags.has("--dark") ? palettes.dark : palettes.light,
    },
    new ELK(),
  );
  return {
    text: drawn.svg,
    svg: drawn.svg,
    problems: palettes.problems,
    boxes: drawn.boxes,
    circles: drawn.circles,
  };
}

if (import.meta.main) {
  try {
    const drawing = await drawCommand(process.argv.slice(2));
    for (const problem of drawing.problems) console.error(problem);
    process.stdout.write(drawing.text);
    // ELK's bundled worker keeps the process open.
    process.exit(0);
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(2);
  }
}
