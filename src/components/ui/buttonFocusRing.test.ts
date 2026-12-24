// Standalone check that every button shows when the keyboard is on it.
//
// Run with:
//   bun src/components/ui/buttonFocusRing.test.ts
//
// DanyWhere: a browser draws a ring around the button the keyboard is on.
// Where a class takes it away (`focus:outline-none`), the same button needs
// one that shows the focus another way (`focus-visible:ring-1`). This reads
// every button of `src/` with each way its classes can turn out: a
// condition's both sides, each entry of a record (`Button`'s variants),
// constants of the file or an import. A class handed in as a prop is judged
// where it is written.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import {
  contrast,
  resolve as color,
  stripComments,
  THEMES,
} from "@/styles/contrast";

const SRC = fileURLToPath(new URL("../..", import.meta.url));

// --- What a class does --------------------------------------------------------

/** One way a button's classes can turn out: whether they take the
 * browser's ring away, and whether they show the focus themselves. */
type Way = { removes: boolean; shows: boolean };

const REMOVES =
  /^(?:[^\s:]+:)*(?:outline-(?:none|hidden|0|transparent)|focus(?:-visible)?:ring-(?:0|transparent))$/;
const SHOWS =
  /^(?:[^\s:]+:)*focus(?:-visible)?:(?:ring(?:-\d+|-\[\d[^\]]*\])?|outline(?:-[1-9]\d*)?|border-(?!0|none|transparent)\S+|bg-(?!transparent)\S+|shadow(?!-none)\S*)$/;

const wayOf = (classes: string): Way => {
  const each = classes.split(/\s+/);
  return {
    removes: each.some((name) => REMOVES.test(name)),
    // A ring of no width is none.
    shows: each.some((name) => SHOWS.test(name) && !/:ring-0$/.test(name)),
  };
};

const NOTHING: Way = { removes: false, shows: false };

const unique = (ways: Way[]): Way[] => [
  ...new Map(ways.map((way) => [JSON.stringify(way), way])).values(),
];
const either = (...ways: Way[][]): Way[] => unique(ways.flat());
const both = (...parts: Way[][]): Way[] =>
  parts.reduce<Way[]>(
    (before, part) =>
      unique(
        before.flatMap((a) =>
          part.map((b) => ({
            removes: a.removes || b.removes,
            shows: a.shows || b.shows,
          })),
        ),
      ),
    [NOTHING],
  );

// --- Reading the files --------------------------------------------------------

const sources = new Map<string, ts.SourceFile>();
const sourceOf = (file: string): ts.SourceFile => {
  let source = sources.get(file);
  if (!source) {
    source = ts.createSourceFile(
      file,
      readFileSync(file, "utf8"),
      ts.ScriptTarget.Latest,
      true,
      file.endsWith("x") ? ts.ScriptKind.TSX : ts.ScriptKind.TS,
    );
    sources.set(file, source);
  }
  return source;
};

const fileOf = (from: string, path: string): string | null => {
  const base = path.startsWith("@/")
    ? join(SRC, path.slice(2))
    : path.startsWith(".")
      ? join(dirname(from), path)
      : null;
  if (!base) return null;
  const found = [".ts", ".tsx", "/index.ts"].map((end) => base + end);
  return found.find((file) => existsSync(file)) ?? null;
};

/** What the constant `name` is made of, as `at` sees it: the nearest one
 * around it, else the one it imports. */
const constantOf = (name: string, at: ts.Node): ts.Expression | null => {
  for (let around: ts.Node = at; around; around = around.parent) {
    if (!ts.isBlock(around) && !ts.isSourceFile(around)) continue;
    for (const statement of around.statements) {
      if (ts.isVariableStatement(statement))
        for (const one of statement.declarationList.declarations)
          if (ts.isIdentifier(one.name) && one.name.text === name)
            return one.initializer ?? null;
      if (
        ts.isImportDeclaration(statement) &&
        ts.isStringLiteral(statement.moduleSpecifier)
      ) {
        const names = statement.importClause?.namedBindings;
        const given =
          names && ts.isNamedImports(names)
            ? names.elements.find((element) => element.name.text === name)
            : undefined;
        const file =
          given &&
          fileOf(at.getSourceFile().fileName, statement.moduleSpecifier.text);
        if (given && file)
          return constantOf(
            (given.propertyName ?? given.name).text,
            sourceOf(file),
          );
      }
    }
  }
  return null;
};

/** Every way the classes `node` stands for can turn out. */
const waysOf = (node: ts.Node | null | undefined, depth = 0): Way[] => {
  if (!node || depth > 20) return [NOTHING];
  const go = (next: ts.Node | null | undefined) => waysOf(next, depth + 1);
  if (ts.isStringLiteralLike(node)) return [wayOf(node.text)];
  if (ts.isTemplateExpression(node))
    return both(
      [wayOf(node.head.text)],
      ...node.templateSpans.flatMap((span) => [
        go(span.expression),
        [wayOf(span.literal.text)],
      ]),
    );
  if (
    ts.isParenthesizedExpression(node) ||
    ts.isAsExpression(node) ||
    ts.isSatisfiesExpression(node) ||
    ts.isJsxExpression(node)
  )
    return go(node.expression);
  if (ts.isConditionalExpression(node))
    return either(go(node.whenTrue), go(node.whenFalse));
  if (ts.isBinaryExpression(node)) {
    const sign = node.operatorToken.kind;
    if (sign === ts.SyntaxKind.PlusToken)
      return both(go(node.left), go(node.right));
    if (sign === ts.SyntaxKind.AmpersandAmpersandToken)
      return either([NOTHING], go(node.right));
    return either(go(node.left), go(node.right));
  }
  if (ts.isIdentifier(node)) return go(constantOf(node.text, node));
  // One entry of a record, whichever.
  if (ts.isElementAccessExpression(node) || ts.isPropertyAccessExpression(node))
    return go(node.expression);
  if (ts.isObjectLiteralExpression(node))
    return either(
      ...node.properties.map((property) =>
        ts.isPropertyAssignment(property)
          ? go(property.initializer)
          : [NOTHING],
      ),
    );
  // `[…].filter(Boolean).join(" ")`, `cn(…)`.
  if (ts.isArrayLiteralExpression(node)) return both(...node.elements.map(go));
  if (ts.isCallExpression(node))
    return both(
      ts.isPropertyAccessExpression(node.expression)
        ? go(node.expression.expression)
        : [NOTHING],
      ...node.arguments.map(go),
    );
  return [NOTHING];
};

// --- The buttons --------------------------------------------------------------

const ROLES = ["button", "tab", "menuitem", "menuitemradio", "switch", "link"];

type Element = ts.JsxOpeningElement | ts.JsxSelfClosingElement;

const attribute = (element: Element, name: string) =>
  element.attributes.properties.find(
    (one): one is ts.JsxAttribute =>
      ts.isJsxAttribute(one) && one.name.getText() === name,
  )?.initializer;

const isButton = (element: Element): boolean => {
  const name = element.tagName.getText();
  if (["button", "summary", "a"].includes(name) || /Button$/.test(name))
    return true;
  const role = attribute(element, "role");
  return !!role && ts.isStringLiteral(role) && ROLES.includes(role.text);
};

/** The buttons of `source`, each with its line and its classes' ways. */
const buttonsIn = (source: ts.SourceFile) => {
  const found: { line: number; name: string; ways: Way[]; text: string }[] = [];
  const visit = (node: ts.Node) => {
    if (
      (ts.isJsxOpeningElement(node) || ts.isJsxSelfClosingElement(node)) &&
      isButton(node)
    ) {
      const classes = attribute(node, "className");
      found.push({
        line: source.getLineAndCharacterOfPosition(node.getStart()).line + 1,
        name: node.tagName.getText(),
        ways: drawnWithin(node) ? [NOTHING] : waysOf(classes),
        text: classes?.getText() ?? "",
      });
    }
    ts.forEachChild(node, visit);
  };
  visit(source);
  return found;
};

const isBare = ({ removes, shows }: Way) => removes && !shows;

/** Whether what `element` holds draws the ring for it
 * (`group-focus-visible:ring-2`, as around the setup's keycaps). */
const drawnWithin = (element: Element): boolean =>
  ts.isJsxOpeningElement(element) &&
  /(?:^|[\s"'`])group-focus-visible(?:\/[\w-]+)?:ring-[1-9]/.test(
    element.parent.children.map((child) => child.getText()).join(""),
  );

// --- The reader itself --------------------------------------------------------

const bareIn = (code: string): number[] =>
  buttonsIn(
    ts.createSourceFile(
      join(SRC, "example.tsx"),
      code,
      ts.ScriptTarget.Latest,
      true,
      ts.ScriptKind.TSX,
    ),
  )
    .filter(({ ways }) => ways.some(isBare))
    .map(({ line }) => line);

const RING = "focus-visible:ring-1 focus-visible:ring-logo-primary";
for (const [code, bare] of [
  [`<button className="p-1" />`, false],
  [`<button className="focus:outline-none" />`, true],
  [`<button className="outline-none hover:bg-wash" />`, true],
  [`<button className="focus:outline-none ${RING}" />`, false],
  // A colour alone draws nothing, nor does a ring of another element.
  [`<button className="outline-none focus-visible:ring-logo-primary" />`, true],
  [`<button className="outline-none peer-focus-visible:ring-1" />`, true],
  [`<button className="outline-none focus-visible:ring-0" />`, true],
  [`<button className="focus-visible:outline-none focus:bg-wash" />`, false],
  [`<button className={\`outline-none \${on ? "${RING}" : ""}\`} />`, true],
  [`<button className={on ? "outline-none ${RING}" : "p-1"} />`, false],
  [`<button className={["outline-none", on && "p"].join(" ")} />`, true],
  [`<div role="button" className="outline-none" />`, true],
  [
    `<button className="group outline-none"><i className="group-focus-visible:ring-2" /></button>`,
    false,
  ],
  [
    `<button className="group outline-none"><i className="group-hover:ring-2" /></button>`,
    true,
  ],
  [`<div className="outline-none" />`, false],
  [`<Button className="focus-visible:ring-0" />`, true],
  [`<Button className="px-1" />`, false],
  [
    `const base = "outline-none"; const looks = { a: "${RING}", b: "p-1" };
     const B = () => { return <button className={\`\${base} \${looks[x]}\`} />; }`,
    true,
  ],
  [
    `const base = "outline-none"; const looks = { a: "${RING}" };
     const B = () => { return <button className={\`\${base} \${looks[x]} \${given}\`} />; }`,
    false,
  ],
] as const)
  assert.equal(bareIn(`${code};`).length > 0, bare, code);

// --- Every button ---------------------------------------------------------------

const files = [...new Bun.Glob("**/*.tsx").scanSync(SRC)]
  .filter((file) => !/\.test\.tsx$|^test\//.test(file))
  .sort();
const bare: string[] = [];
const classesOfButtons = new Set<string>();
let buttons = 0;
for (const file of files) {
  for (const { line, name, ways, text } of buttonsIn(
    sourceOf(join(SRC, file)),
  )) {
    buttons += 1;
    for (const [word] of text.matchAll(/[\w-]+/g)) classesOfButtons.add(word);
    if (ways.some(isBare)) bare.push(`src/${file}:${line} <${name}>`);
  }
}
assert.ok(buttons > 200, `only ${buttons} buttons found`);
assert.deepEqual(bare, [], "buttons that hide the ring and show nothing");

// --- The stylesheets ------------------------------------------------------------

const DRAWS =
  /(?:^|;)\s*(?:box-shadow|border(?:-color)?|background(?:-color)?|outline(?:-color|-width)?)\s*:\s*(?!none|0\s*(?:;|$)|transparent)/;
const inStyles: string[] = [];
for (const file of new Bun.Glob("**/*.css").scanSync(SRC)) {
  const css = stripComments(readFileSync(join(SRC, file), "utf8"));
  const rules = [...css.matchAll(/([^{};]+)\{([^{}]*)\}/g)].map(
    ([, selector, body]) => ({ selector: selector.trim(), body }),
  );
  for (const { selector, body } of rules) {
    if (!/(?:^|;)\s*outline(?:-style)?\s*:\s*(?:none|0)\b/.test(body)) continue;
    const names = [...selector.matchAll(/\.([\w-]+)/g)].map(([, name]) => name);
    if (!names.some((name) => classesOfButtons.has(name))) continue;
    const shows = rules.some(
      (rule) =>
        /:focus/.test(rule.selector) &&
        names.some((name) => rule.selector.includes(`.${name}`)) &&
        DRAWS.test(rule.body),
    );
    if (!shows)
      inStyles.push(`src/${relative(SRC, join(SRC, file))}: ${selector}`);
  }
}
assert.deepEqual(inStyles, [], "rules that hide a button's ring");

// --- `Button`'s own ring --------------------------------------------------------

const button = readFileSync(join(SRC, "components/ui/Button.tsx"), "utf8");
// By the keyboard only: `focus:` would draw it after a click, too.
assert.equal(/[\s"`]focus:(?!outline-)/.test(button), false, "Button: focus:");
assert.match(button, /focus-visible:ring-2 focus-visible:ring-logo-primary/);

for (const [mode, colors] of Object.entries(THEMES)) {
  const drawn = (token: string) => color(`var(${token})`, colors);
  const ratio = contrast(
    drawn("--color-logo-primary"),
    drawn("--color-background"),
  );
  // WCAG 2.2, 1.4.11: what shows the focus stands 3:1 off its ground.
  assert.ok(ratio >= 3, `${mode}: the ring at ${ratio.toFixed(2)}:1`);
}

console.log(`buttonFocusRing: ${buttons} buttons in ${files.length} files`);
