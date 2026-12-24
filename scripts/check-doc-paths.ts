// scripts/check-doc-paths.ts — Every path the contributor docs name exists
//
// AGENTS.md, the files under docs/architecture/, CONTRIBUTING.md and BUILD.md
// tell people and coding assistants where things are. When code moves (as it
// did when the backend was split into crates), a stale path sends a reader to
// a file that isn't there. This check fails on every path these documents
// name that the repository doesn't hold.
//
// What counts as a named path:
//
//   - the target of a relative Markdown link (`[text](BUILD.md#anchor)`),
//     resolved from the document's folder;
//   - an inline code span that looks like a path: it holds a `/` or ends in
//     a file extension, has no spaces and no placeholder (`<name>`, `*`,
//     `...`, `{`), and is neither absolute (`/usr/lib`, `~/`, `C:\`) nor a
//     URL, an import alias (`@/`), a package (`@tauri-apps/…`) or a path
//     inside a built macOS app (`Contents/…`);
//   - in a fenced code block, a word that starts with one of the
//     repository's tracked top-level folders (`src-tauri/…`, `scripts/…`).
//
// How a path is found:
//
//   - from the repository's root;
//   - in a section whose heading names a folder in parentheses, such as
//     "Frontend Structure (src/)", from that folder, and in a nested list
//     from the folder named by the parent item (`components/` →
//     `src/components/settings/`); there a path must be found from the root
//     or from that folder, nothing else;
//   - elsewhere, a bare or partial name (`build.rs`, `stores/x.ts`) passes
//     when exactly one tracked path ends with it; a name that several
//     tracked paths end with is ambiguous and fails: write it out.
//
// A path counts as present when git tracks it (a file, or a folder that
// holds tracked files) or when git ignores it (a build output such as
// `src-tauri/target/…`, which a fresh checkout doesn't have yet).
//
// Run with:
//   bun run check:docs

import { spawnSync } from "child_process";
import { readFileSync } from "fs";
import { dirname, join, normalize, resolve } from "path";

/** The documents this check reads beside those of `AREA_DOCS`, relative to
 *  the repository's root. */
export const DOCS = ["AGENTS.md", "CONTRIBUTING.md", "BUILD.md"];

/** The folder whose Markdown files it reads too: one per area of the code. */
const AREA_DOCS = "docs/architecture/";

/** The documents this check reads in a repository that holds `files`. */
export function docsIn(files: Iterable<string>): string[] {
  const areas = [...files].filter(
    (path) => path.startsWith(AREA_DOCS) && path.endsWith(".md"),
  );
  return [...DOCS, ...areas.sort()];
}

/**
 * Files the app writes at run time, which no checkout holds, named in the
 * docs by their bare name.
 */
export const RUNTIME_FILES = new Set([
  "settings_store.json",
  "editor_sheet.json",
]);

/** File extensions that make a code span without a `/` a file name. */
const FILE_EXTENSIONS = [
  "rs",
  "ts",
  "tsx",
  "js",
  "mjs",
  "json",
  "md",
  "toml",
  "yml",
  "yaml",
  "sh",
  "cs",
  "csproj",
  "py",
  "png",
  "svg",
  "wav",
  "gguf",
  "plist",
  "lock",
  "nix",
  "html",
  "css",
  "txt",
];

const EXTENSION = new RegExp(`\\.(${FILE_EXTENSIONS.join("|")})$`);

/** One path a document names, with where it names it. */
export interface Mention {
  doc: string;
  line: number;
  path: string;
  /** Folders to look in besides the root, innermost first ("" = none). */
  bases: string[];
  /** Whether a unique suffix match may find it (not in a based section). */
  suffixAllowed: boolean;
  /** Named as a word in a fenced code block. */
  fenced?: boolean;
}

/** The repository's tracked paths: every file and every folder above one. */
export interface Tree {
  files: Set<string>;
  dirs: Set<string>;
  /** Top-level folders, for words in fenced code blocks. */
  topDirs: Set<string>;
  /** Paths git ignores (build outputs); asked only for unfound paths. */
  isIgnored: (paths: string[]) => Set<string>;
}

/** Whether a code span's text is meant as a path in the repository. */
export function looksLikePath(text: string): boolean {
  if (text.length === 0 || /\s/.test(text)) return false;
  if (/[<>*{}]|\.\.\./.test(text)) return false;
  if (text.includes("://")) return false;
  if (/^(\/|~|[A-Za-z]:\\|%|@|\$)/.test(text)) return false;
  if (text.includes("\\")) return false;
  if (text.includes("::")) return false;
  // A path inside a built macOS app, not in the repository.
  if (text.startsWith("Contents/")) return false;
  return text.includes("/") || EXTENSION.test(text);
}

/** The folder a heading names in parentheses, as "(src-tauri/src/)". */
export function headingBase(heading: string): string | null {
  const match = heading.match(/\(\s*`?([^()`\s]+\/)`?\s*\)/);
  return match ? match[1] : null;
}

/** Normalises a path for lookup: no "./", no trailing "/" (kept apart). */
function clean(path: string): { path: string; dir: boolean } {
  const dir = path.endsWith("/");
  let p = normalize(path).replace(/\\/g, "/");
  p = p.replace(/^\.\//, "").replace(/\/+$/, "");
  if (p === ".") p = "";
  return { path: p, dir };
}

/** Reads the paths one Markdown document names. */
export function mentionsIn(doc: string, text: string): Mention[] {
  const mentions: Mention[] = [];
  const docDir = dirname(doc) === "." ? "" : dirname(doc);
  const lines = text.split("\n");

  let fence: string | null = null;
  // The section's base folder, and the heading level that set it.
  let sectionBase: string | null = null;
  let sectionLevel = 0;
  // Nested list items naming a folder: indent and folder below the base.
  let listDirs: { indent: number; dir: string }[] = [];

  lines.forEach((raw, index) => {
    const line = index + 1;

    const fenceMatch = raw.match(/^\s*(```|~~~)/);
    if (fenceMatch) {
      fence = fence === null ? fenceMatch[1] : null;
      return;
    }
    if (fence !== null) {
      for (const word of raw.split(/[\s"'`=(),;]+/)) {
        const w = word.replace(/[.:]+$/, "");
        if (w.includes("/") && looksLikePath(w)) {
          mentions.push({
            doc,
            line,
            path: w,
            bases: [],
            suffixAllowed: false,
            fenced: true,
          });
        }
      }
      return;
    }

    const heading = raw.match(/^(#{1,6})\s+(.*)$/);
    if (heading) {
      const level = heading[1].length;
      if (sectionBase !== null && level <= sectionLevel) sectionBase = null;
      const base = headingBase(heading[2]);
      if (base !== null) {
        sectionBase = clean(base).path;
        sectionLevel = level;
        mentions.push({
          doc,
          line,
          path: base,
          bases: [],
          suffixAllowed: false,
        });
      }
      listDirs = [];
      return;
    }

    // A nested list keeps the folders its parent items named.
    const item = raw.match(/^(\s*)[-*+]\s+(.*)$/);
    let bases: string[] = [];
    // The folder an item opens with is itself found from its parent.
    let leadBases: { text: string; bases: string[] } | null = null;
    if (sectionBase !== null) {
      if (item) {
        const indent = item[1].length;
        listDirs = listDirs.filter((d) => d.indent < indent);
        const parent = listDirs.length
          ? listDirs[listDirs.length - 1].dir
          : sectionBase;
        bases = [parent];
        const lead = item[2].match(/^`([^`]+)`/);
        if (lead && lead[1].endsWith("/") && looksLikePath(lead[1])) {
          const dir = clean(join(parent, lead[1])).path;
          listDirs.push({ indent, dir });
          // The item's own words may name what lies in its folder:
          // "`shortcut/` - … (`backend.rs`)".
          bases = [dir, parent];
          leadBases = { text: lead[1], bases: [parent] };
        }
      } else if (raw.trim() === "") {
        // A blank line may sit inside a list; keep the folders.
      } else if (!/^\s/.test(raw)) {
        listDirs = [];
        bases = [sectionBase];
      } else {
        bases = listDirs.length
          ? [listDirs[listDirs.length - 1].dir]
          : [sectionBase];
      }
    }

    // Relative link targets, from the document's folder.
    for (const link of raw.matchAll(/\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g)) {
      const target = link[1];
      if (/^[a-z][a-z0-9+.-]*:/i.test(target) || target.startsWith("#")) {
        continue;
      }
      const path = target.split("#")[0];
      if (path === "") continue;
      mentions.push({
        doc,
        line,
        path: docDir ? join(docDir, path) : path,
        bases: [],
        suffixAllowed: false,
      });
    }

    // Inline code spans that look like paths (link texts included).
    const withoutLinkTargets = raw.replace(/\]\([^)]*\)/g, "]");
    for (const span of withoutLinkTargets.matchAll(/`([^`]+)`/g)) {
      const text = span[1].trim();
      if (!looksLikePath(text)) continue;
      mentions.push({
        doc,
        line,
        path: text,
        bases:
          leadBases && span.index === 0 && text === leadBases.text
            ? leadBases.bases
            : bases,
        suffixAllowed: sectionBase === null,
      });
    }
  });

  return mentions;
}

/** Finds a mention in the tree; returns the path it found or null. */
export function find(mention: Mention, tree: Tree): string | null {
  const { path, dir } = clean(mention.path);
  if (RUNTIME_FILES.has(path)) return path;
  const present = (p: string) =>
    p === "" || tree.dirs.has(p) || (!dir && tree.files.has(p));

  if (present(path)) return path || ".";
  for (const base of mention.bases) {
    const p = clean(join(base, path)).path;
    if (present(p)) return p;
  }
  if (mention.suffixAllowed && !path.includes("..")) {
    const ending = "/" + path;
    const pool = dir ? tree.dirs : new Set([...tree.files, ...tree.dirs]);
    const hits = [...pool].filter((p) => p.endsWith(ending));
    if (hits.length === 1) return hits[0];
  }
  return null;
}

/** Why a mention wasn't found, for the report. */
function reason(mention: Mention, tree: Tree): string {
  const { path, dir } = clean(mention.path);
  if (mention.suffixAllowed) {
    const ending = "/" + path;
    const pool = dir ? tree.dirs : new Set([...tree.files, ...tree.dirs]);
    const hits = [...pool].filter((p) => p.endsWith(ending));
    if (hits.length > 1) {
      return `ambiguous: ${hits.length} tracked paths end with it (${hits.slice(0, 3).join(", ")}${hits.length > 3 ? ", …" : ""}); write it out`;
    }
  }
  const looked = [path || ".", ...mention.bases.map((b) => join(b, path))];
  return `not in the repository (looked for ${[...new Set(looked)].join(", ")})`;
}

/** The mentions no tracked or ignored path answers. */
export function missing(mentions: Mention[], tree: Tree): Mention[] {
  const unfound = mentions.filter((m) => find(m, tree) === null);
  // A build output named from the root counts as present.
  // A folder is asked with its slash: patterns such as `/target/` match
  // only folders, and git can't tell a missing path is one otherwise.
  const key = (m: Mention) => {
    const { path, dir } = clean(m.path);
    return path && dir ? path + "/" : path;
  };
  const candidates = unfound.map(key).filter(Boolean);
  const ignored = candidates.length
    ? tree.isIgnored(candidates)
    : new Set<string>();
  return unfound.filter((m) => !ignored.has(key(m)));
}

/** Drops words of fenced blocks that don't start with a tracked folder. */
export function relevant(mentions: Mention[], tree: Tree): Mention[] {
  return mentions.filter((m) => {
    if (!m.fenced) return true;
    const first = clean(m.path).path.split("/")[0];
    return tree.topDirs.has(first);
  });
}

/** The tracked paths of the repository at `root`, from git. */
export function gitTree(root: string): Tree {
  const listed = spawnSync("git", ["-C", root, "ls-files", "-z"], {
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (listed.status !== 0) {
    throw new Error(`git ls-files failed: ${listed.stderr}`);
  }
  const files = new Set(listed.stdout.split("\0").filter(Boolean));
  const dirs = new Set<string>();
  const topDirs = new Set<string>();
  for (const file of files) {
    const parts = file.split("/");
    if (parts.length > 1) topDirs.add(parts[0]);
    for (let i = 1; i < parts.length; i++) {
      dirs.add(parts.slice(0, i).join("/"));
    }
  }
  const isIgnored = (paths: string[]): Set<string> => {
    const asked = spawnSync(
      "git",
      ["-C", root, "check-ignore", "--no-index", "--stdin"],
      { input: paths.join("\n") + "\n", encoding: "utf8" },
    );
    // Exit 1 means none is ignored; anything above is an error.
    if (asked.status !== 0 && asked.status !== 1) {
      throw new Error(`git check-ignore failed: ${asked.stderr}`);
    }
    return new Set(asked.stdout.split("\n").filter(Boolean));
  };
  return { files, dirs, topDirs, isIgnored };
}

if (import.meta.main) {
  const root = resolve(import.meta.dir, "..");
  const tree = gitTree(root);
  let mentions: Mention[] = [];
  const docs = docsIn(tree.files);
  for (const doc of docs) {
    const text = readFileSync(join(root, doc), "utf8");
    mentions = mentions.concat(mentionsIn(doc, text));
  }
  mentions = relevant(mentions, tree);
  const bad = missing(mentions, tree);
  for (const m of bad) {
    console.error(`${m.doc}:${m.line}: \`${m.path}\` ${reason(m, tree)}`);
  }
  if (bad.length > 0) {
    console.error(
      `\n${bad.length} of ${mentions.length} paths named in ${DOCS.join(", ")} and the files under ${AREA_DOCS} are missing.`,
    );
    process.exit(1);
  }
  console.log(
    `All ${mentions.length} paths named in ${DOCS.join(", ")} and ${docs.length - DOCS.length} files under ${AREA_DOCS} exist.`,
  );
}
