// scripts/check-layers/rust-source.ts — Rust source as the layer rules read it
//
// The rules of scripts/check-layers.ts look for names in Rust code. A name in
// a comment or a string is no use of it, so every rule reads the code through
// blankRust: comments (line, doc and nested block comments) and the contents
// of string, raw string, byte string and character literals become spaces.
// Every other character, every line break and so every line number and
// offset stays where it was. A lifetime (`'a`) is told from a character
// literal (`'a'`).
//
// scanCrate also says what is test code: an item under `#[cfg(test)]` or
// `#[cfg(any(test, feature = "test-support"))]` with its body, a file or
// folder whose `mod` declaration carries one of them (also through an
// ancestor), a file that starts with `#![cfg(test)]`, and everything under
// the crate's `tests/`, `benches/` and `examples/`.
//
// No Rust parser: the code is read by its brackets, which the blanking makes
// reliable, since no bracket of a comment or a literal is left.

export type SourceFile = { path: string; text: string };

const isIdentStart = (c: string | undefined) =>
  c !== undefined && /[A-Za-z_]/.test(c);
const isIdentChar = (c: string | undefined) =>
  c !== undefined && /[A-Za-z0-9_]/.test(c);

/** `text` with its comments and the contents of its literals as spaces; the
 *  quotes of a literal stay, and so do line breaks. */
export function blankRust(text: string): string {
  const out = text.split("");
  const n = text.length;
  const blank = (from: number, to: number) => {
    for (let k = from; k < Math.min(to, n); k++) {
      if (out[k] !== "\n" && out[k] !== "\r") out[k] = " ";
    }
  };

  /** A string's contents from `open` (its quote); returns the offset after
   *  the closing quote. */
  const string = (open: number): number => {
    let j = open + 1;
    while (j < n && text[j] !== '"') j += text[j] === "\\" ? 2 : 1;
    blank(open + 1, j);
    return j + 1;
  };

  /** A character literal or a lifetime at `open` (its apostrophe); returns
   *  the offset to go on from. */
  const charOrLifetime = (open: number): number => {
    if (text[open + 1] === "\\") {
      let j = open + 2;
      if (text[j] === "u" && text[j + 1] === "{") {
        const close = text.indexOf("}", j);
        j = close < 0 ? n : close + 1;
      } else if (text[j] === "x") {
        j += 3;
      } else {
        j += 1;
      }
      if (text[j] !== "'") return open + 1;
      blank(open + 1, j);
      return j + 1;
    }
    const code = text.charCodeAt(open + 1);
    const width = code >= 0xd800 && code <= 0xdbff ? 2 : 1;
    if (text[open + 1] !== "\n" && text[open + 1 + width] === "'") {
      blank(open + 1, open + 1 + width);
      return open + 2 + width;
    }
    return open + 1; // a lifetime or a label
  };

  let i = 0;
  while (i < n) {
    const c = text[i];
    const next = text[i + 1];
    if (c === "/" && next === "/") {
      let j = i;
      while (j < n && text[j] !== "\n") j++;
      blank(i, j);
      i = j;
    } else if (c === "/" && next === "*") {
      let depth = 1;
      let j = i + 2;
      while (j < n && depth > 0) {
        if (text[j] === "/" && text[j + 1] === "*") {
          depth++;
          j += 2;
        } else if (text[j] === "*" && text[j + 1] === "/") {
          depth--;
          j += 2;
        } else {
          j++;
        }
      }
      blank(i, j);
      i = j;
    } else if (isIdentStart(c)) {
      let j = i;
      while (isIdentChar(text[j])) j++;
      const word = text.slice(i, j);
      if (
        (word === "r" || word === "br" || word === "cr") &&
        (text[j] === '"' || text[j] === "#")
      ) {
        let k = j;
        while (text[k] === "#") k++;
        if (text[k] === '"') {
          const close = '"' + "#".repeat(k - j);
          const end = text.indexOf(close, k + 1);
          blank(k + 1, end < 0 ? n : end);
          i = end < 0 ? n : end + close.length;
          continue;
        }
        // r#ident, a raw identifier
      }
      if ((word === "b" || word === "c") && text[j] === '"') {
        i = string(j);
      } else if (word === "b" && text[j] === "'") {
        i = charOrLifetime(j);
      } else {
        i = j;
      }
    } else if (c === '"') {
      i = string(i);
    } else if (c === "'") {
      i = charOrLifetime(i);
    } else {
      i++;
    }
  }
  return out.join("");
}

/** A function from an offset in `text` to its line, counted from 1. */
export function lineIndex(text: string): (offset: number) => number {
  const starts = [0];
  for (let i = 0; i < text.length; i++) {
    if (text[i] === "\n") starts.push(i + 1);
  }
  return (offset) => {
    let low = 0;
    let high = starts.length - 1;
    while (low < high) {
      const mid = (low + high + 1) >> 1;
      if (starts[mid] <= offset) low = mid;
      else high = mid - 1;
    }
    return low + 1;
  };
}

/** The offset of the bracket that closes the one at `open` in blanked code,
 *  or the text's length. */
export function closingBracket(code: string, open: number): number {
  let depth = 0;
  for (let j = open; j < code.length; j++) {
    const ch = code[j];
    if (ch === "(" || ch === "[" || ch === "{") depth++;
    else if (ch === ")" || ch === "]" || ch === "}") {
      depth--;
      if (depth === 0) return j;
    }
  }
  return code.length;
}

/** Whether the attribute's text (`cfg(…)` without `#[ ]`) makes test code. */
export function isTestCfg(attribute: string): boolean {
  const flat = attribute.replace(/\s+/g, "");
  return (
    flat === "cfg(test)" ||
    flat === 'cfg(any(test,feature="test-support"))' ||
    flat === 'cfg(any(feature="test-support",test))'
  );
}

const ITEM_START =
  /^(pub\b|fn\b|mod\b|impl\b|struct\b|enum\b|union\b|use\b|static\b|const\b|type\b|trait\b|unsafe\b|async\b|extern\b|macro_rules!|let\b)/;

/** Where the item that starts at `start` ends (exclusive), in blanked code:
 *  after its `;`, after its first block, or before the `,` or bracket that
 *  ends a field, variant or match arm. */
function itemEnd(code: string, start: number): number {
  const itemish = ITEM_START.test(code.slice(start, start + 20));
  let depth = 0;
  for (let j = start; j < code.length; j++) {
    const ch = code[j];
    if (ch === "(" || ch === "[" || ch === "{") depth++;
    else if (ch === ")" || ch === "]" || ch === "}") {
      depth--;
      if (depth < 0) return j;
      if (depth === 0 && ch === "}") return j + 1;
    } else if (depth === 0 && ch === ";") return j + 1;
    else if (depth === 0 && ch === "," && !itemish) return j + 1;
  }
  return code.length;
}

/** The inline modules (`mod name { … }`) around `offset`, outermost first. */
function inlineModulesAt(
  code: string,
  modules: { name: string; start: number; end: number }[],
  offset: number,
): string[] {
  return modules
    .filter((m) => m.start < offset && offset < m.end)
    .map((m) => m.name);
}

export type Stripped = {
  /** The blanked code with its test items blanked as well. */
  code: string;
  /** The modules declared as test code, as paths from the file's module
   *  folder (`tests`, `inner/fakes`). */
  testModules: string[];
  /** Whether the file says of itself that it is test code. */
  wholeFile: boolean;
};

/** Blanks the test items of blanked code; `text` is the original, for the
 *  strings of the attributes. */
export function stripTestCode(blanked: string, text: string): Stripped {
  const out = blanked.split("");
  const testModules: string[] = [];
  let wholeFile = false;

  const modules: { name: string; start: number; end: number }[] = [];
  for (const match of blanked.matchAll(/\bmod\s+([A-Za-z_]\w*)\s*\{/g)) {
    const open = match.index + match[0].length - 1;
    modules.push({
      name: match[1],
      start: open,
      end: closingBracket(blanked, open),
    });
  }

  let covered = 0;
  for (const match of blanked.matchAll(/#\s*(!?)\s*\[/g)) {
    const at = match.index;
    if (at < covered) continue;
    const open = at + match[0].length - 1;
    const close = closingBracket(blanked, open);
    if (!isTestCfg(text.slice(open + 1, close))) continue;
    if (match[1] === "!") {
      // An inner attribute: the file's own at its top level.
      if (inlineModulesAt(blanked, modules, at).length === 0) {
        wholeFile = true;
      }
      continue;
    }
    // Further attributes of the same item.
    let start = close + 1;
    for (;;) {
      while (start < blanked.length && /\s/.test(blanked[start])) start++;
      if (blanked[start] === "#" && blanked[start + 1] !== "!") {
        const bracket = blanked.indexOf("[", start);
        start = closingBracket(blanked, bracket) + 1;
      } else break;
    }
    const end = itemEnd(blanked, start);
    const declared = /^(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+([A-Za-z_]\w*)/.exec(
      blanked.slice(start, end),
    );
    if (declared) {
      testModules.push(
        [...inlineModulesAt(blanked, modules, at), declared[1]].join("/"),
      );
    }
    for (let k = at; k < end; k++) {
      if (out[k] !== "\n" && out[k] !== "\r") out[k] = " ";
    }
    covered = end;
  }
  return { code: out.join(""), testModules, wholeFile };
}

export type ScannedFile = {
  /** From the repository's root, with `/`. */
  path: string;
  /** From the crate's folder (`src/x.rs`, `build.rs`, `tests/it.rs`). */
  rel: string;
  text: string;
  /** The text through blankRust. */
  blanked: string;
  /** `blanked` with its test code blanked too; all blank for a test file. */
  code: string;
  /** Whether the whole file is test code. */
  test: boolean;
  /** Its number of lines, as `wc -l` counts them. */
  lines: number;
};

/** The folder a file's `mod x;` declarations are looked for in. */
export function moduleFolder(rel: string): string {
  const slash = rel.lastIndexOf("/");
  const folder = rel.slice(0, slash + 1);
  const name = rel.slice(slash + 1);
  if (
    name === "mod.rs" ||
    ((name === "lib.rs" || name === "main.rs") && folder === "src/")
  ) {
    return folder;
  }
  return folder + name.replace(/\.rs$/, "") + "/";
}

export function lineCount(text: string): number {
  if (text.length === 0) return 0;
  const breaks = text.split("\n").length - 1;
  return text.endsWith("\n") ? breaks : breaks + 1;
}

/** Reads a crate's files: `dir` is the crate's folder from the repository's
 *  root, the sources' paths start with it. */
export function scanCrate(dir: string, sources: SourceFile[]): ScannedFile[] {
  const prefix = dir.endsWith("/") ? dir : dir + "/";
  const read = sources.map((source) => {
    const rel = source.path.startsWith(prefix)
      ? source.path.slice(prefix.length)
      : source.path;
    const blanked = blankRust(source.text);
    return { source, rel, blanked, ...stripTestCode(blanked, source.text) };
  });

  const testFiles = new Set<string>();
  const testFolders: string[] = [];
  for (const file of read) {
    const folder = moduleFolder(file.rel);
    for (const module of file.testModules) {
      testFiles.add(folder + module + ".rs");
      testFolders.push(folder + module + "/");
    }
  }

  return read.map((file) => {
    const test =
      file.wholeFile ||
      /^(tests|benches|examples)\//.test(file.rel) ||
      testFiles.has(file.rel) ||
      testFolders.some((folder) => file.rel.startsWith(folder));
    return {
      path: file.source.path,
      rel: file.rel,
      text: file.source.text,
      blanked: file.blanked,
      code: test ? file.blanked.replace(/[^\n\r]/g, " ") : file.code,
      test,
      lines: lineCount(file.source.text),
    };
  });
}
