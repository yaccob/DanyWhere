// scripts/check-layers.ts — Keep the backend's crates in their layers
//
// The Rust backend is split into layers (AGENTS.md, "Backend Layers
// (crates)"): `danywhere-core` holds the domain logic and its ports, the
// adapter crates under `src-tauri/crates/` talk to the outside world, and the
// app crate (`src-tauri/`) wires them to Tauri. This check fails when a crate
// reaches past its layer:
//
//   - danywhere-core: no Tauri, UI, network, audio, speech engine, key or
//     clipboard library and no database anywhere in its normal dependencies
//     (all targets), and no OS binding (windows, libc, objc2, …) as a direct
//     dependency (std-level crates such as tokio pull windows-sys in on
//     Windows, which is fine).
//   - every adapter crate: no Tauri anywhere in its normal dependencies.
//   - every crate under crates/: no other workspace crate except
//     danywhere-core, and danywhere-audio for danywhere-transcription;
//     danywhere-server, the program beside the app, may name
//     danywhere-transcription, danywhere-audio, danywhere-storage and
//     danywhere-llm, which itself names the core only.
//   - R1: the core's direct dependencies (normal, build, dev) are an
//     allowlist, and an entry it no longer uses fails.
//   - R2: build and dev dependencies of every crate under crates/ reach no
//     Tauri and no workspace crate beyond the edges of normal ones; a dev
//     dependency alone may be one of ALLOWED_DEV_EDGES, and an entry there
//     that its crate no longer has fails.
//   - R3: each adapter names no library of the kinds of outside world that
//     aren't its own.
//   - R4: outside test code the core names no process, file or socket API
//     of std or tokio, and asks no Path about the disk.
//   - R5: outside test code the core asks no `cfg` for the platform.
//   - R6: no normal or build dependency between workspace crates, and no
//     default feature, turns `test-support` on.
//   - R7: no `AppHandle` under crates/ (test code included); in the app only
//     in commands/, app_ports/, lib.rs and the files listed as wiring or
//     adapter.
//   - R8: global state per file, at most a ceiling each; no untyped event
//     anywhere: none sent or listened to by a name typed by hand
//     (`.emit(name, payload)`, `.emit_to`, `.emit_filter`, `.listen(name,
//     …)`, `Emitter::emit…`, `Listener::listen…`) in the backend, none in
//     the windows (`src/`: `listen`, `once`, `emit` of
//     `@tauri-apps/api/event`, a window's `listen("name", …)`) except
//     what Tauri itself sends (TAURI_OWN_EVENTS), and every typed event
//     registered in `collect_events!`.
//   - R9: no .rs file past 2000 lines, except those listed with a ceiling.
//
// The lists are in scripts/check-layers/rules.ts, the reading of Rust (no
// comments, no literals, what is test code) in
// scripts/check-layers/rust-source.ts. Every run prints the known breaches.
//
// Run with:
//   bun run check:layers
//
// New crates under src-tauri/crates/ are checked without changing this file
// (and fail until rules.ts says which outside world they may not reach).

import { readdirSync, readFileSync, statSync } from "fs";
import { join, relative, resolve, sep } from "path";
import ts from "typescript";

import {
  ALLOWED_ADAPTER_EDGES,
  CORE,
  CORE_DISK_METHODS,
  CORE_IO_MODULES,
  CORE_NET_VALUE_TYPES,
  type DepKind,
  LAYERS_SECTION,
  PLATFORM_CFG_WORDS,
  RULES,
  RULES_FILE,
  type Rules,
} from "./check-layers/rules";
import {
  blankRust,
  closingBracket,
  lineIndex,
  type ScannedFile,
  scanCrate,
  type SourceFile,
} from "./check-layers/rust-source";

export { ALLOWED_ADAPTER_EDGES, CORE };

export type TreeNode = {
  depth: number;
  name: string;
  chain: string[];
  /** The kind of the root's own edge on the way (parseKindTree only). */
  kind?: DepKind;
};

/** A direct dependency as `cargo metadata --no-deps` lists it. */
export type DirectDep = {
  name: string;
  kind: DepKind;
  /** `cfg(…)` or a target triple; null on every target. */
  target: string | null;
  features: string[];
};

export type CrateInfo = {
  name: string;
  /** The crate's folder from the repository's root; by default
   *  `src-tauri/crates/<name>`. */
  dir?: string;
  /** `cargo tree -e normal --target all --prefix depth --format {p}` */
  tree: TreeNode[];
  /** `cargo tree -e normal,build,dev --target all --format {p}`, parsed
   *  with parseKindTree; unchecked when absent. */
  kindTree?: TreeNode[];
  /** Direct dependencies; unchecked when absent. */
  deps?: DirectDep[];
  /** The crate's features; unchecked when absent. */
  features?: Record<string, string[]>;
  /** The crate's .rs files: path from the repository's root, and text. */
  sources: SourceFile[];
};

/** Parses `cargo tree --prefix depth --format {p}` into nodes with their
 *  chain from the root, e.g. ["danywhere-core", "tokio", "windows-sys"]. */
export function parseTree(text: string): TreeNode[] {
  const nodes: TreeNode[] = [];
  const stack: string[] = [];
  for (const line of text.split("\n")) {
    const match = /^(\d+)(\S+)/.exec(line.trim());
    if (!match) continue;
    const depth = Number(match[1]);
    const name = match[2];
    stack.length = depth;
    stack.push(name);
    nodes.push({ depth, name, chain: [...stack] });
  }
  return nodes;
}

/** Parses `cargo tree -e normal,build,dev --format {p}` (the default indent
 *  prefix, four characters a level) into nodes that know the kind of the
 *  root's edge they hang from: `[build-dependencies]` and
 *  `[dev-dependencies]` at the start of a line begin the root's build and
 *  dev dependencies. */
export function parseKindTree(text: string): TreeNode[] {
  const nodes: TreeNode[] = [];
  const stack: string[] = [];
  let rootKind: DepKind = "normal";
  for (const line of text.split("\n")) {
    const match = /^([│├└─|`\-\s]*)(\S.*)$/.exec(line.replace(/\r$/, ""));
    if (!match) continue;
    const prefix = match[1].length;
    const rest = match[2];
    const header = /^\[(build|dev)-dependencies\]$/.exec(rest);
    if (header) {
      if (prefix === 0) rootKind = header[1] as DepKind;
      continue;
    }
    const depth = prefix / 4;
    const name = rest.split(" ")[0];
    stack.length = depth;
    stack.push(name);
    nodes.push({
      depth,
      name,
      chain: [...stack],
      kind: depth === 0 ? undefined : rootKind,
    });
  }
  return nodes;
}

/** Lines that name `AppHandle` outside comments and literals. */
export function appHandleLines(text: string): number[] {
  return namedLines(blankRust(text), /\bAppHandle\b/g);
}

/** The lines of blanked code a pattern (with the `g` flag) matches on, each
 *  once. */
function namedLines(code: string, pattern: RegExp): number[] {
  const line = lineIndex(code);
  const lines = new Set<number>();
  for (const match of code.matchAll(pattern)) lines.add(line(match.index));
  return [...lines];
}

/** Whether a node is forbidden and no node above it on its chain is: what
 *  Tauri pulls in is reported once, as Tauri. */
function firstOnChain(node: TreeNode, forbidden: RegExp[]): boolean {
  const hit = (name: string) => forbidden.some((pattern) => pattern.test(name));
  return hit(node.name) && !node.chain.slice(1, -1).some(hit);
}

/** Where a rule is written, for the end of its messages. */
const where = (rule: string, list?: string) =>
  ` — ${rule}, ${LAYERS_SECTION}` + (list ? `; ${list} in ${RULES_FILE}` : "");

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;
const lineList = (lines: number[]) =>
  `${lines.length === 1 ? "line" : "lines"} ${lines.join(", ")}`;

const dirOf = (crate: CrateInfo) =>
  crate.dir ?? `src-tauri/crates/${crate.name}`;
const manifestOf = (crate: CrateInfo) => `${dirOf(crate)}/Cargo.toml`;

// ---------------------------------------------------------------------------
// R4: processes, files and sockets in the core

export type Finding = {
  offset: number;
  /** What a known breach names to excuse it: `std::fs`, `.is_file()`. */
  key: string;
  /** What the message shows: `std::net::TcpStream`. */
  shown: string;
};

/** The paths of a `use` declaration's tree, each with the offset of its
 *  last name: `use std::{fs, net::TcpStream as T};` gives std::fs and
 *  std::net::TcpStream. */
export function useTreePaths(
  code: string,
  from: number,
  to: number,
): { segments: string[]; offset: number }[] {
  const tokens = [
    ...code.slice(from, to).matchAll(/::|[{},*]|[A-Za-z_][A-Za-z0-9_]*/g),
  ].map((m) => ({ text: m[0], offset: from + m.index }));
  const paths: { segments: string[]; offset: number }[] = [];
  let pos = 0;
  const tree = (prefix: string[]) => {
    const segments = [...prefix];
    while (pos < tokens.length) {
      const token = tokens[pos];
      if (token.text === "::") {
        pos++;
      } else if (token.text === "{") {
        pos++;
        while (pos < tokens.length && tokens[pos].text !== "}") {
          tree(segments);
          if (tokens[pos]?.text === ",") pos++;
        }
        pos++;
        return;
      } else if (token.text === "*") {
        pos++;
        paths.push({ segments: [...segments, "*"], offset: token.offset });
        return;
      } else if (token.text === "}" || token.text === ",") {
        return;
      } else {
        pos++;
        if (token.text !== "self") segments.push(token.text);
        if (tokens[pos]?.text === "::") continue;
        if (tokens[pos]?.text === "as") pos += 2;
        paths.push({ segments, offset: token.offset });
        return;
      }
    }
  };
  while (pos < tokens.length) {
    const before = pos;
    tree([]);
    if (tokens[pos]?.text === ",") pos++;
    if (pos === before) pos++;
  }
  return paths;
}

/** What a path names of the core's forbidden I/O, if anything. */
function ioOf(segments: string[]): { key: string; shown: string } | null {
  if (segments.length < 2) return null;
  const module = `${segments[0]}::${segments[1]}`;
  if (!CORE_IO_MODULES.includes(module)) return null;
  if (module === "std::net") {
    if (segments.length >= 3 && CORE_NET_VALUE_TYPES.includes(segments[2])) {
      return null;
    }
    return { key: module, shown: segments.slice(0, 3).join("::") };
  }
  return { key: module, shown: module };
}

/** Every process, file or socket API that blanked, test-free code names. */
export function coreIoFindings(code: string): Finding[] {
  const findings: Finding[] = [];
  let rest = code;
  for (const match of code.matchAll(/(?<![\w'])use\s/g)) {
    const start = match.index;
    let end = start;
    let depth = 0;
    for (; end < code.length; end++) {
      const ch = code[end];
      if (ch === "{") depth++;
      else if (ch === "}") depth--;
      else if (ch === ";" && depth <= 0) break;
    }
    for (const path of useTreePaths(code, start + 3, end)) {
      const io = ioOf(path.segments);
      if (io) findings.push({ offset: path.offset, ...io });
    }
    rest =
      rest.slice(0, start) +
      rest.slice(start, end).replace(/[^\n]/g, " ") +
      rest.slice(end);
  }
  for (const match of rest.matchAll(
    /(?<![\w:])(?:::\s*)?(std|tokio)\s*::\s*(process|fs|net)\b(?:\s*::\s*([A-Za-z_]\w*))?/g,
  )) {
    const segments = [match[1], match[2], ...(match[3] ? [match[3]] : [])];
    const io = ioOf(segments);
    if (io) findings.push({ offset: match.index, ...io });
  }
  const methods = CORE_DISK_METHODS.join("|");
  for (const match of rest.matchAll(
    new RegExp(`\\.\\s*(${methods})\\s*\\(\\s*\\)`, "g"),
  )) {
    const key = `.${match[1]}()`;
    findings.push({ offset: match.index, key, shown: key });
  }
  return findings.sort((a, b) => a.offset - b.offset);
}

// ---------------------------------------------------------------------------
// R5: platform code in the core

/** The offsets and platform words of every `cfg`, `cfg_attr` and `cfg!` in
 *  blanked code that asks for the platform. */
export function platformCfgs(code: string): { offset: number; word: string }[] {
  const found: { offset: number; word: string }[] = [];
  const words = new RegExp(`\\b(${PLATFORM_CFG_WORDS.join("|")})\\b`);
  const ask = (offset: number, open: number, attr: boolean) => {
    const close = closingBracket(code, open);
    let predicate = code.slice(open + 1, close);
    if (attr) {
      let depth = 0;
      for (let k = 0; k < predicate.length; k++) {
        const ch = predicate[k];
        if (ch === "(" || ch === "[" || ch === "{") depth++;
        else if (ch === ")" || ch === "]" || ch === "}") depth--;
        else if (ch === "," && depth === 0) {
          predicate = predicate.slice(0, k);
          break;
        }
      }
    }
    const word = words.exec(predicate);
    if (word) found.push({ offset, word: word[1] });
  };
  for (const match of code.matchAll(/#\s*!?\s*\[\s*(cfg_attr|cfg)\s*\(/g)) {
    ask(
      match.index,
      match.index + match[0].length - 1,
      match[1] === "cfg_attr",
    );
  }
  for (const match of code.matchAll(/\bcfg\s*!\s*\(/g)) {
    ask(match.index, match.index + match[0].length - 1, false);
  }
  return found.sort((a, b) => a.offset - b.offset);
}

// ---------------------------------------------------------------------------
// R8: global state and untyped events

/** The lines of blanked, test-free code with global state: a `static` whose
 *  type names Mutex, RwLock or RefCell, a `static mut`, each `static` of a
 *  `thread_local!`. */
export function globalStateLines(code: string): number[] {
  const line = lineIndex(code);
  const found: number[] = [];
  const locals: [number, number][] = [];
  for (const match of code.matchAll(/\bthread_local\s*!\s*[{([]/g)) {
    const open = match.index + match[0].length - 1;
    const close = closingBracket(code, open);
    locals.push([open, close]);
    for (const s of code.slice(open, close).matchAll(/(?<!')\bstatic\b/g)) {
      found.push(open + s.index);
    }
  }
  const inLocals = (offset: number) =>
    locals.some(([open, close]) => open < offset && offset < close);
  for (const match of code.matchAll(
    /(?<!')\bstatic\s+(mut\b|(?:ref\s+)?[A-Za-z_]\w*\s*:)/g,
  )) {
    if (inLocals(match.index)) continue;
    if (match[1].startsWith("mut")) {
      found.push(match.index);
      continue;
    }
    const typeStart = match.index + match[0].length;
    const ends = [code.indexOf("=", typeStart), code.indexOf(";", typeStart)]
      .filter((k) => k >= 0)
      .concat(code.length);
    const type = code.slice(typeStart, Math.min(...ends));
    if (/\b(Mutex|RwLock|RefCell)\b/.test(type)) found.push(match.index);
  }
  return found.sort((a, b) => a - b).map(line);
}

/** The number of top-level arguments of a call's blanked argument text: a
 *  comma inside brackets or the generic arguments of a turbofish
 *  (`pick::<A, B>(app)`) separates none. */
export function argumentCount(args: string): number {
  const text = args.trim().replace(/,$/, "").trimEnd();
  if (text === "") return 0;
  let depth = 0;
  /** The bracket depths at which a turbofish's `<` was opened. */
  const generics: number[] = [];
  let commas = 0;
  for (let k = 0; k < text.length; k++) {
    const ch = text[k];
    if (ch === "(" || ch === "[" || ch === "{") depth++;
    else if (ch === ")" || ch === "]" || ch === "}") depth--;
    else if (ch === "<") {
      const inGenerics = generics.length > 0 && generics.at(-1) === depth;
      if (inGenerics || /::\s*$/.test(text.slice(0, k))) generics.push(depth);
    } else if (ch === ">") {
      if (text[k - 1] === "-") continue; // Fn() -> T
      if (generics.length > 0 && generics.at(-1) === depth) generics.pop();
    } else if (ch === "," && depth === 0 && generics.length === 0) commas++;
  }
  return commas + 1;
}

/** The lines of blanked, test-free code with an untyped event, sent or
 *  listened to by a name typed by hand: `.emit(name, payload)`,
 *  `.emit_to(target, name, payload)`, `.emit_filter(name, payload,
 *  filter)`, `emit_str`, `emit_str_to` and `emit_str_filter` alike,
 *  `.listen(name, handler)` (and `listen_any`, `once`, `once_any`), and
 *  Tauri's traits called by their names,
 *  `Emitter::emit(&app, name, payload)` and `Listener::listen(&app, name,
 *  handler)` (also `tauri::Emitter::…` and `<AppHandle as Emitter<_>>::…`).
 *  A typed event's own `event.emit(&app)`, `event.emit_to(&app, target)`,
 *  `event.emit_filter(&app, filter)` and `SomeEvent::listen(&app, handler)`
 *  have one argument less and name no trait. */
export function untypedEventLines(code: string): number[] {
  const line = lineIndex(code);
  const found: number[] = [];
  const atLeast: Record<string, number> = {
    emit: 2,
    emit_to: 3,
    emit_filter: 3,
    emit_str: 2,
    emit_str_to: 3,
    emit_str_filter: 3,
    listen: 2,
    listen_any: 2,
    once: 2,
    once_any: 2,
  };
  for (const match of code.matchAll(
    /\.\s*(emit_str_to|emit_str_filter|emit_str|emit_to|emit_filter|emit|listen_any|listen|once_any|once)\b\s*(?:::\s*<(?:[^()]|\(\s*\))*>\s*)?\(/g,
  )) {
    const open = match.index + match[0].length - 1;
    const close = closingBracket(code, open);
    if (argumentCount(code.slice(open + 1, close)) >= atLeast[match[1]]) {
      found.push(match.index);
    }
  }
  for (const match of code.matchAll(
    /\b(?:Emitter|Listener)\b(?:\s*<[^<>()]*(?:<[^<>()]*>[^<>()]*)*>)?\s*>?\s*::\s*(?:emit_str_to|emit_str_filter|emit_str|emit_to|emit_filter|emit|listen_any|listen|once_any|once)\b\s*(?:::\s*<(?:[^()]|\(\s*\))*>\s*)?\(/g,
  )) {
    found.push(match.index);
  }
  return found.sort((a, b) => a - b).map(line);
}

/** The functions of `@tauri-apps/api/event` that take an event's name. */
const BY_NAME = new Set(["listen", "once", "emit", "emitTo"]);

/** The lines of a window's TypeScript with an event sent or listened to by
 *  a name typed by hand: `listen`, `once`, `emit` or `emitTo` of
 *  `@tauri-apps/api/event` (imported by name, renamed or as a namespace),
 *  and a method of that name on anything but the bindings' `events.<name>`
 *  that is handed a string or more than one argument (a window's
 *  `listen("name", handler)`). An event Tauri or a plugin sends
 *  (`ownEvents`) may be listened to by its name. Comments and strings
 *  name nothing; `path` says whether it is TSX. */
export function untypedWindowEventLines(
  code: string,
  ownEvents: Record<string, string>,
  path = "window.tsx",
): number[] {
  const source = ts.createSourceFile(
    path,
    code,
    ts.ScriptTarget.Latest,
    true,
    path.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS,
  );
  const named = new Set<string>();
  const namespaces = new Set<string>();
  for (const statement of source.statements) {
    if (
      !ts.isImportDeclaration(statement) ||
      !ts.isStringLiteral(statement.moduleSpecifier) ||
      statement.moduleSpecifier.text !== "@tauri-apps/api/event"
    ) {
      continue;
    }
    const bindings = statement.importClause?.namedBindings;
    if (bindings && ts.isNamespaceImport(bindings)) {
      namespaces.add(bindings.name.text);
    } else if (bindings) {
      for (const element of bindings.elements) {
        const imported = (element.propertyName ?? element.name).text;
        if (BY_NAME.has(imported)) named.add(element.name.text);
      }
    }
  }
  const isText = (node: ts.Node | undefined) =>
    node !== undefined &&
    (ts.isStringLiteral(node) ||
      ts.isNoSubstitutionTemplateLiteral(node) ||
      ts.isTemplateExpression(node));
  const tauriOwn = (node: ts.Node | undefined) =>
    node !== undefined &&
    (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) &&
    Object.hasOwn(ownEvents, node.text);
  /** `events.x` or `events.x(window)`: the bindings' typed event. */
  const isTypedEvent = (node: ts.Expression): boolean => {
    const target = ts.isCallExpression(node) ? node.expression : node;
    return (
      ts.isPropertyAccessExpression(target) &&
      ts.isIdentifier(target.expression) &&
      target.expression.text === "events"
    );
  };
  const found: number[] = [];
  const visit = (node: ts.Node) => {
    if (ts.isCallExpression(node)) {
      const callee = node.expression;
      const [first] = node.arguments;
      let untyped = false;
      if (ts.isIdentifier(callee) && named.has(callee.text)) {
        untyped = !tauriOwn(first);
      } else if (
        ts.isPropertyAccessExpression(callee) &&
        BY_NAME.has(callee.name.text)
      ) {
        if (
          ts.isIdentifier(callee.expression) &&
          namespaces.has(callee.expression.text)
        ) {
          untyped = !tauriOwn(first);
        } else if (!isTypedEvent(callee.expression)) {
          untyped =
            (isText(first) || node.arguments.length > 1) && !tauriOwn(first);
        }
      }
      if (untyped) {
        found.push(
          source.getLineAndCharacterOfPosition(node.getStart(source)).line + 1,
        );
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(source);
  return found;
}

/** The app's typed events (a `tauri_specta::Event` derive or impl outside
 *  test code) that `collect_events!` in `lib.rs` doesn't list, each with
 *  its file and line: sending one panics ("Event … not found in
 *  registry!"). */
export function unregisteredEvents(
  files: ScannedFile[],
): { path: string; line: number; name: string }[] {
  const lib = files.find((f) => f.path.endsWith("src-tauri/src/lib.rs"));
  const block = lib?.code.match(/collect_events!\s*\[([^\]]*)\]/);
  const listed = new Set(
    (block?.[1] ?? "")
      .split(",")
      .map((entry) => entry.trim().split("::").pop()?.split("<")[0].trim())
      .filter((name): name is string => !!name),
  );
  const missing: { path: string; line: number; name: string }[] = [];
  for (const file of files) {
    if (file.test) continue;
    const line = lineIndex(file.code);
    const types: { name: string; at: number }[] = [];
    for (const match of file.code.matchAll(
      /#\s*\[\s*derive\s*\(([^\]]*)\)\s*\]((?:\s*#\s*\[[^\]]*\])*)\s*(?:pub(?:\s*\([^)]*\))?\s+)?(?:struct|enum)\s+(\w+)/g,
    )) {
      if (!/(?:^|[\s,:])Event\s*(?:,|$)/.test(match[1].trim())) continue;
      types.push({
        name: match[3],
        at: match.index + match[0].length - match[3].length,
      });
    }
    for (const match of file.code.matchAll(
      /\bimpl\s+(?:tauri_specta\s*::\s*)?Event\s+for\s+(\w+)/g,
    )) {
      types.push({
        name: match[1],
        at: match.index + match[0].length - match[1].length,
      });
    }
    for (const { name, at } of types) {
      if (!listed.has(name))
        missing.push({ path: file.path, line: line(at), name });
    }
  }
  return missing;
}

// ---------------------------------------------------------------------------
// The check

export type CheckResult = {
  violations: string[];
  /** Lines every run prints: the known breaches, ceilings to lower. */
  notes: string[];
};

/** Every layer violation of `crates`, one message each; `members` are the
 *  workspace's package names (the app crate included). With `app` the
 *  whole workspace is described, and entries of the lists that match
 *  nothing fail too. */
export function findViolations(
  crates: CrateInfo[],
  members: string[],
  app?: CrateInfo,
  rules: Rules = RULES,
  windows: SourceFile[] = [],
): string[] {
  return checkLayers(crates, members, app, rules, windows).violations;
}

/** findViolations with the lines a run prints besides. `windows` are the
 *  windows' TypeScript files (`src/`), read for untyped events (R8). */
export function checkLayers(
  crates: CrateInfo[],
  members: string[],
  app?: CrateInfo,
  rules: Rules = RULES,
  windows: SourceFile[] = [],
): CheckResult {
  const violations: string[] = [];
  const notes: string[] = [];
  const reported = new Set<string>();
  const report = (message: string) => {
    if (reported.has(message)) return;
    reported.add(message);
    violations.push(message);
  };
  const whole = app !== undefined;

  const scanned = new Map<CrateInfo, ScannedFile[]>();
  for (const crate of crates) {
    scanned.set(crate, scanCrate(dirOf(crate), crate.sources));
  }
  const appFiles = app ? scanCrate(app.dir ?? "src-tauri", app.sources) : [];
  const allFiles = [...[...scanned.values()].flat(), ...appFiles];

  const breachUsed = new Set<string>();
  for (const breach of rules.knownBreaches) {
    notes.push(
      `known breach: ${breach.file} names ${breach.names.join(", ")} (${breach.rule}): ${breach.why}`,
    );
  }

  for (const crate of crates) {
    const isCore = crate.name === CORE;
    const allowedMembers = new Set([
      crate.name,
      CORE,
      ...(rules.adapterEdges[crate.name] ?? []),
    ]);
    const anywhere = isCore
      ? rules.coreForbiddenAnywhere
      : rules.adapterForbiddenAnywhere;
    const anywhereList = isCore
      ? "CORE_FORBIDDEN_ANYWHERE"
      : "ADAPTER_FORBIDDEN_ANYWHERE";

    // Normal dependencies at any depth.
    for (const node of crate.tree) {
      if (node.depth === 0) continue;
      const path = node.chain.join(" -> ");
      if (firstOnChain(node, anywhere)) {
        report(
          `${crate.name} depends on ${node.name} (${path})` +
            where("layers", anywhereList),
        );
      }
      if (
        isCore &&
        node.depth === 1 &&
        rules.coreForbiddenDirect.some((pattern) => pattern.test(node.name))
      ) {
        report(
          `${crate.name} names the OS binding ${node.name} directly` +
            where("layers", "CORE_FORBIDDEN_DIRECT"),
        );
      }
      if (members.includes(node.name) && !allowedMembers.has(node.name)) {
        report(
          `${crate.name} depends on the workspace crate ${node.name} (${path})` +
            where("layers", "ALLOWED_ADAPTER_EDGES"),
        );
      }
    }

    // R2: build and dev dependencies.
    for (const node of crate.kindTree ?? []) {
      if (node.depth === 0 || node.kind === "normal") continue;
      const path = node.chain.join(" -> ");
      if (firstOnChain(node, rules.adapterForbiddenAnywhere)) {
        report(
          `${crate.name} depends on ${node.name} as a ${node.kind} dependency (${path})` +
            where("R2", "ADAPTER_FORBIDDEN_ANYWHERE"),
        );
      }
      const inTests =
        node.kind === "dev" &&
        node.name in (rules.adapterDevEdges[crate.name] ?? {});
      if (
        members.includes(node.name) &&
        !allowedMembers.has(node.name) &&
        !inTests
      ) {
        report(
          `${crate.name} depends on the workspace crate ${node.name} as a ${node.kind} dependency (${path})` +
            where("R2", "ALLOWED_ADAPTER_EDGES"),
        );
      }
    }

    // R1: the core's direct dependencies.
    if (isCore && crate.deps) {
      const named: Record<DepKind, Set<string>> = {
        normal: new Set(),
        build: new Set(),
        dev: new Set(),
      };
      for (const dep of crate.deps) {
        named[dep.kind].add(dep.name);
        if (!(dep.name in rules.coreDependencies[dep.kind])) {
          report(
            `${manifestOf(crate)}: ${crate.name} has the ${dep.kind} dependency ${dep.name}, which is not on its list` +
              where("R1", `CORE_DEPENDENCIES.${dep.kind}`),
          );
        }
      }
      for (const kind of ["normal", "build", "dev"] as DepKind[]) {
        for (const name of Object.keys(rules.coreDependencies[kind])) {
          if (!named[kind].has(name)) {
            report(
              `${manifestOf(crate)}: CORE_DEPENDENCIES.${kind} names ${name}, which ${crate.name} no longer has as a ${kind} dependency; remove the entry` +
                where("R1", `CORE_DEPENDENCIES.${kind}`),
            );
          }
        }
      }
    }

    // R3: one kind of outside world per adapter.
    if (!isCore) {
      const forbidden = rules.adapterWorlds[crate.name];
      if (!forbidden) {
        report(
          `${dirOf(crate)}: ${crate.name} has no entry in ADAPTER_WORLDS in ${RULES_FILE}; add one that names the kinds of outside world it may not reach` +
            where("R3"),
        );
      } else {
        for (const dep of crate.deps ?? []) {
          for (const world of forbidden) {
            if ((rules.worlds[world] ?? []).some((p) => p.test(dep.name))) {
              const target = dep.target ? ` on ${dep.target}` : "";
              report(
                `${manifestOf(crate)}: ${crate.name} names ${dep.name} (${world}) as a ${dep.kind} dependency${target}, and ${world} is not its world` +
                  where("R3", "ADAPTER_WORLDS and WORLDS"),
              );
            }
          }
        }
      }
    }

    const files = scanned.get(crate) ?? [];

    // R4 and R5: the core's logic reaches the outside only through ports.
    if (isCore) {
      for (const file of files) {
        if (file.test || !file.rel.startsWith("src/")) continue;
        const line = lineIndex(file.code);
        for (const finding of coreIoFindings(file.code)) {
          const breach = rules.knownBreaches.find(
            (b) => b.file === file.path && b.names.includes(finding.key),
          );
          if (breach) {
            breachUsed.add(`${breach.file}\n${finding.key}`);
            continue;
          }
          report(
            `${file.path}:${line(finding.offset)} names ${finding.shown}; the core reaches processes, files and sockets only through ports` +
              where("R4", "KNOWN_BREACHES"),
          );
        }
        for (const cfg of platformCfgs(file.code)) {
          report(
            `${file.path}:${line(cfg.offset)} asks cfg for ${cfg.word}; platform code sits behind a trait in an adapter` +
              where("R5"),
          );
        }
      }
    }

    // R7: no AppHandle under crates/, test code included.
    for (const file of files) {
      for (const line of namedLines(file.blanked, /\bAppHandle\b/g)) {
        report(`${file.path}:${line} names AppHandle` + where("R7"));
      }
    }
  }

  // R4: a known breach without a breach.
  if (whole) {
    for (const breach of rules.knownBreaches) {
      for (const name of breach.names) {
        if (!breachUsed.has(`${breach.file}\n${name}`)) {
          report(
            `${breach.file} no longer names ${name}, which its entry in KNOWN_BREACHES in ${RULES_FILE} excuses; remove it from the entry` +
              where(breach.rule),
          );
        }
      }
    }
  }

  // R6: test-support stays out of release builds.
  for (const crate of [...crates, ...(app ? [app] : [])]) {
    for (const dep of crate.deps ?? []) {
      if (
        dep.kind !== "dev" &&
        members.includes(dep.name) &&
        dep.features.includes("test-support")
      ) {
        report(
          `${manifestOf(crate)}: ${crate.name} names ${dep.name} with its feature test-support as a ${dep.kind} dependency` +
            where("R6"),
        );
      }
    }
    const features = crate.features ?? {};
    const seen = new Set<string>();
    const walk = (feature: string, chain: string[]) => {
      for (const item of features[feature] ?? []) {
        const path = [...chain, item];
        if (item === "test-support" || /\??\/test-support$/.test(item)) {
          report(
            `${manifestOf(crate)}: ${crate.name}'s default features turn test-support on (${path.join(" -> ")})` +
              where("R6"),
          );
        } else if (item in features && !seen.has(item)) {
          seen.add(item);
          walk(item, path);
        }
      }
    };
    walk("default", ["default"]);
  }

  // R2: the edges of tests alone are still there.
  if (whole) {
    for (const [name, edges] of Object.entries(rules.adapterDevEdges)) {
      const deps = crates.find((crate) => crate.name === name)?.deps ?? [];
      for (const edge of Object.keys(edges)) {
        if (!deps.some((dep) => dep.kind === "dev" && dep.name === edge)) {
          report(
            `ALLOWED_DEV_EDGES names ${edge}, which ${name} no longer has as a dev dependency; remove the entry` +
              where("R2", "ALLOWED_DEV_EDGES"),
          );
        }
      }
    }
  }

  // R7: AppHandle in the app.
  if (app) {
    const named = new Set<string>();
    for (const file of appFiles) {
      if (file.test || !file.path.startsWith("src-tauri/src/")) continue;
      const lines = namedLines(file.code, /\bAppHandle\b/g);
      if (lines.length === 0) continue;
      named.add(file.path);
      const allowed = rules.appHandlePlaces.some((place) =>
        place.endsWith("/") ? file.path.startsWith(place) : file.path === place,
      );
      if (allowed || file.path in rules.appHandleFiles) continue;
      report(
        `${file.path}:${lines[0]} names AppHandle outside commands/, app_ports/ and lib.rs; put the file on APP_HANDLE_FILES as wiring or adapter, or move the AppHandle out` +
          where("R7", "APP_HANDLE_FILES"),
      );
    }
    for (const path of Object.keys(rules.appHandleFiles)) {
      if (!named.has(path)) {
        report(
          `${path}: APP_HANDLE_FILES in ${RULES_FILE} lists it, but it no longer names AppHandle outside test code; remove the entry` +
            where("R7"),
        );
      }
    }
  }

  // R8: ceilings for global state and untyped events.
  const ceilings = [
    {
      list: "GLOBAL_STATE_CEILINGS",
      word: "global state",
      rule: "rule 3",
      entries: rules.globalStateCeilings,
      lines: globalStateLines,
    },
  ];
  for (const ceiling of ceilings) {
    const counted = new Map<string, number>();
    for (const file of allFiles) {
      if (file.test) continue;
      const lines = ceiling.lines(file.code);
      counted.set(file.path, lines.length);
      if (lines.length === 0) continue;
      const entry = ceiling.entries[file.path];
      const found = `${file.path} has ${plural(lines.length, ceiling.word)} (${lineList(lines)})`;
      const rule = where(
        `R8 (${ceiling.rule} of the rules for new code)`,
        ceiling.list,
      );
      if (!entry) {
        report(
          `${found} and no entry in ${ceiling.list}; no new ${ceiling.word}s` +
            rule,
        );
      } else if (lines.length > entry.max) {
        report(`${found}, more than its ceiling of ${entry.max}` + rule);
      } else if (lines.length < entry.max) {
        notes.push(
          `${file.path} has ${plural(lines.length, ceiling.word)}: its ceiling of ${entry.max} can be lowered to ${lines.length} in ${ceiling.list}`,
        );
      }
    }
    if (whole) {
      for (const path of Object.keys(ceiling.entries)) {
        const count = counted.get(path);
        if (count === undefined) {
          report(
            `${path}: its entry in ${ceiling.list} names a file that is gone; remove the entry` +
              where("R8", ceiling.list),
          );
        } else if (count === 0) {
          report(
            `${path}: its entry in ${ceiling.list} is for a file with none left; remove the entry` +
              where("R8", ceiling.list),
          );
        }
      }
    }
  }

  // R8: every event between the backend and the windows is typed.
  const typedRule = where("R8 (rule 4 of the rules for new code)");
  for (const file of allFiles) {
    if (file.test) continue;
    const lines = untypedEventLines(file.code);
    if (lines.length === 0) continue;
    report(
      `${file.path} has ${plural(lines.length, "untyped event")} (${lineList(lines)}); send and listen to a typed event (tauri_specta::Event, src-tauri/src/app_events.rs) instead` +
        typedRule,
    );
  }
  for (const file of windows) {
    const lines = untypedWindowEventLines(
      file.text,
      rules.tauriOwnEvents,
      file.path,
    );
    if (lines.length === 0) continue;
    report(
      `${file.path} has ${plural(lines.length, "untyped event")} (${lineList(lines)}); listen through the bindings' events.<name> instead; only what Tauri itself sends may be named` +
        where("R8 (rule 4 of the rules for new code)", "TAURI_OWN_EVENTS"),
    );
  }
  if (whole) {
    for (const { path, line, name } of unregisteredEvents(appFiles)) {
      report(
        `${path}:${line} ${name} is a typed event that collect_events! in src-tauri/src/lib.rs doesn't list; sending it panics` +
          typedRule,
      );
    }
  }

  // R9: file size.
  const lengths = new Map<string, number>();
  for (const file of allFiles) {
    lengths.set(file.path, file.lines);
    if (file.lines <= rules.maxFileLines) continue;
    const ceiling = rules.fileSizeCeilings[file.path];
    if (ceiling === undefined) {
      report(
        `${file.path} has ${file.lines} lines, more than ${rules.maxFileLines}; split it by responsibility (AGENTS.md rule 7)` +
          where("R9", "FILE_SIZE_CEILINGS"),
      );
    } else if (file.lines > ceiling) {
      report(
        `${file.path} has ${file.lines} lines, more than its ceiling of ${ceiling}; split it by responsibility (AGENTS.md rule 7)` +
          where("R9", "FILE_SIZE_CEILINGS"),
      );
    }
  }
  if (whole) {
    for (const [path, ceiling] of Object.entries(rules.fileSizeCeilings)) {
      const length = lengths.get(path);
      if (length === undefined) {
        report(
          `${path}: its entry in FILE_SIZE_CEILINGS (${ceiling}) names a file that is gone; remove the entry` +
            where("R9", "FILE_SIZE_CEILINGS"),
        );
      } else if (length <= rules.maxFileLines) {
        report(
          `${path} has ${length} lines, no more than ${rules.maxFileLines}: remove its entry from FILE_SIZE_CEILINGS` +
            where("R9", "FILE_SIZE_CEILINGS"),
        );
      }
    }
  }

  return { violations, notes };
}

// ---------------------------------------------------------------------------
// Reading the workspace

async function run(command: string[], cwd: string): Promise<string> {
  const child = Bun.spawn(command, { cwd, stdout: "pipe", stderr: "pipe" });
  const [stdout, stderr, code] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);
  if (code !== 0) {
    console.error(`${command.join(" ")} failed:`);
    console.error(stderr);
    process.exit(2);
  }
  return stdout;
}

/** The .rs files under `dir`, without build output and `skip`. */
function rustFiles(dir: string, skip: Set<string> = new Set()): string[] {
  return readdirSync(dir).flatMap((entry) => {
    const path = join(dir, entry);
    if (entry === "target" || entry.startsWith(".") || skip.has(path)) {
      return [];
    }
    if (statSync(path).isDirectory()) return rustFiles(path, skip);
    return path.endsWith(".rs") ? [path] : [];
  });
}

/** The .ts and .tsx files under `dir`, the windows' code and its tests. */
function windowFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((entry) => {
    const path = join(dir, entry);
    if (entry === "node_modules" || entry.startsWith(".")) return [];
    if (statSync(path).isDirectory()) return windowFiles(path);
    return /\.tsx?$/.test(entry) ? [path] : [];
  });
}

type Metadata = {
  packages: {
    name: string;
    manifest_path: string;
    features: Record<string, string[]>;
    dependencies: {
      name: string;
      kind: "dev" | "build" | null;
      target: string | null;
      features: string[];
    }[];
  }[];
};

async function main() {
  const root = resolve(import.meta.dirname, "..");
  const backend = join(root, "src-tauri");
  const cratesDir = join(backend, "crates");
  const fromRoot = (path: string) => relative(root, path).split(sep).join("/");
  const sourcesOf = (paths: string[]): SourceFile[] =>
    paths.map((path) => ({
      path: fromRoot(path),
      text: readFileSync(path, "utf8"),
    }));

  const metadata = JSON.parse(
    await run(
      ["cargo", "metadata", "--no-deps", "--format-version", "1"],
      backend,
    ),
  ) as Metadata;
  const members = metadata.packages.map((p) => p.name);
  const describe = (p: Metadata["packages"][number]) => ({
    name: p.name,
    dir: fromRoot(resolve(p.manifest_path, "..")),
    deps: p.dependencies.map((d) => ({
      name: d.name,
      kind: (d.kind ?? "normal") as DepKind,
      target: d.target,
      features: d.features,
    })),
    features: p.features,
  });

  const layered = metadata.packages.filter((p) =>
    resolve(p.manifest_path).startsWith(cratesDir + sep),
  );
  const tree = (name: string, edges: string, prefix: string[]) =>
    run(
      [
        "cargo",
        "tree",
        "--locked",
        "-p",
        name,
        "-e",
        edges,
        "--target",
        "all",
        ...prefix,
        "--format",
        "{p}",
      ],
      backend,
    );
  const crates: CrateInfo[] = await Promise.all(
    layered.map(async (p) => {
      const crateDir = resolve(p.manifest_path, "..");
      const [normal, kinds] = await Promise.all([
        tree(p.name, "normal", ["--prefix", "depth"]),
        tree(p.name, "normal,build,dev", []),
      ]);
      return {
        ...describe(p),
        tree: parseTree(normal),
        kindTree: parseKindTree(kinds),
        sources: sourcesOf(rustFiles(crateDir)),
      };
    }),
  );

  const appPackage = metadata.packages.find(
    (p) => resolve(p.manifest_path) === join(backend, "Cargo.toml"),
  );
  if (!appPackage) {
    console.error(
      "The app crate (src-tauri/Cargo.toml) is not in the workspace.",
    );
    process.exit(2);
  }
  const app: CrateInfo = {
    ...describe(appPackage),
    tree: [],
    sources: sourcesOf(rustFiles(backend, new Set([cratesDir]))),
  };

  const windows = sourcesOf(
    windowFiles(join(root, "src")).filter(
      (path) => path !== join(root, "src", "bindings.ts"),
    ),
  );

  const { violations, notes } = checkLayers(
    crates,
    members,
    app,
    RULES,
    windows,
  );
  for (const note of notes) console.log(note);
  const names = crates.map((c) => c.name).join(", ");
  if (violations.length > 0) {
    console.error(`Layer check failed (${names}, ${app.name}):`);
    for (const violation of violations) console.error(`  - ${violation}`);
    console.error(
      "The core holds logic and ports only; adapters reach the app through ports (AGENTS.md, Backend Layers (crates)).",
    );
    process.exit(1);
  }
  console.log(`Layers ok: ${names}, ${app.name}`);
}

if (import.meta.main) await main();
