// scripts/eslint/element-comparisons.js — the lint rule
// `danywhere/element-comparisons` (eslint.config.js)
//
// A component test that hands an element to `expect` prints the element with
// everything it hangs in when the matcher fails: the whole window, over a
// gigabyte of log for one failure. This rule asks the types: every `expect`
// in a `*.test.tsx` whose value, or whose matcher's argument, is or holds a
// DOM node is an error, unless the matcher can only fail on a value that is
// no node (SAFE_MATCHERS). Such comparisons go through `src/test/same.ts`,
// which says each side in one line.
//
// Its test: scripts/eslint/element-comparisons.test.ts.

import ts from "typescript";

/** Matchers that, on a node, fail only when the value is no node at all, or
 * print its length alone: their failure prints little. */
export const SAFE_MATCHERS = new Set([
  "toBeTruthy",
  "toBeDefined",
  "toHaveLength",
  "not.toBeNull",
  "not.toBeUndefined",
  "not.toBeFalsy",
]);

/** How deep lists in lists are looked into. */
const DEPTH = 3;

const SKIPPED =
  ts.TypeFlags.Null |
  ts.TypeFlags.Undefined |
  ts.TypeFlags.Void |
  ts.TypeFlags.Any |
  ts.TypeFlags.Unknown |
  ts.TypeFlags.Never |
  ts.TypeFlags.StringLike |
  ts.TypeFlags.NumberLike |
  ts.TypeFlags.BigIntLike |
  ts.TypeFlags.BooleanLike |
  ts.TypeFlags.ESSymbolLike;

/** Whether a value of type `type` may be a DOM node or a list of them. */
function holdsNode(checker, type, depth = 0) {
  if (depth > DEPTH) return false;
  if (type.isUnion()) {
    return type.types.some((t) => holdsNode(checker, t, depth + 1));
  }
  if (type.flags & SKIPPED) return false;
  const apparent = checker.getApparentType(type);
  if (
    apparent.getProperty("nodeType") &&
    apparent.getProperty("parentNode") &&
    apparent.getProperty("isConnected")
  ) {
    return true;
  }
  // Arrays, tuples, NodeLists, HTMLCollections.
  const item = checker.getIndexTypeOfType(apparent, ts.IndexKind.Number);
  return item ? holdsNode(checker, item, depth + 1) : false;
}

/** Whether a value of type `type` may be a list rather than one node. */
function isList(checker, type) {
  const types = type.isUnion() ? type.types : [type];
  return types.some(
    (t) =>
      !(t.flags & SKIPPED) &&
      checker.getIndexTypeOfType(
        checker.getApparentType(t),
        ts.IndexKind.Number,
      ) !== undefined,
  );
}

/** The helper of `src/test/same.ts` for a matcher. */
function helperFor(matcher, list) {
  if (matcher === "not.toBe" || matcher === "not.toStrictEqual") {
    return "expectNotSame(actual, other)";
  }
  if (list) return "expectSameList(actual, expected)";
  if (matcher === "toBeNull") return "expectSame(actual, null)";
  if (matcher === "toBeUndefined") return "expectSame(actual, undefined)";
  return "expectSame(actual, expected)";
}

/** Whether the parser handed over the project's types. Without them every
 * import is `any`, which this rule leaves alone, so it would find nothing.
 * typescript-eslint hands over none without `projectService`, and in its
 * single-run mode (inferred from `CI=true` or the eslint binary) it takes a
 * second parse of the same path in one process for a `--fix` pass and gives
 * it a program of that file alone (`createIsolatedProgram`: `noResolve`, no
 * tsconfig). */
function projectTypes(services) {
  if (!services?.program || !services.esTreeNodeToTSNodeMap) return false;
  const options = services.program.getCompilerOptions();
  return !options.noResolve && typeof options.configFilePath === "string";
}

/** @type {import("eslint").Rule.RuleModule} */
export const elementComparisons = {
  meta: {
    type: "problem",
    docs: {
      description:
        "Elements in a component test's expect go through src/test/same.ts",
    },
    schema: [],
    messages: {
      element:
        "`expect(…).{{matcher}}` on an element prints the whole window when it fails: use {{helper}} from src/test/same.ts.",
      noTypes:
        "danywhere/element-comparisons got no project types for this file (parserOptions.projectService, and one parse of the file per run), so it can't tell elements from other values.",
    },
  },
  create(context) {
    const services = context.sourceCode.parserServices;
    if (!projectTypes(services)) {
      return {
        Program(node) {
          context.report({ node, messageId: "noTypes" });
        },
      };
    }
    const checker = services.program.getTypeChecker();
    const typeOf = (node) =>
      checker.getTypeAtLocation(services.esTreeNodeToTSNodeMap.get(node));

    return {
      CallExpression(node) {
        if (node.callee.type !== "Identifier" || node.callee.name !== "expect")
          return;
        if (node.arguments.length === 0) return;
        // expect(x).a.b(…): the names up to the call, and the call.
        const names = [];
        let at = node;
        while (
          at.parent?.type === "MemberExpression" &&
          at.parent.object === at &&
          at.parent.property.type === "Identifier"
        ) {
          names.push(at.parent.property.name);
          at = at.parent;
        }
        const call =
          at.parent?.type === "CallExpression" && at.parent.callee === at
            ? at.parent
            : undefined;
        const matcher = names.join(".");
        const receivedType = typeOf(node.arguments[0]);
        const received =
          holdsNode(checker, receivedType) && !SAFE_MATCHERS.has(matcher);
        const argument = (call?.arguments ?? []).some((a) =>
          holdsNode(checker, typeOf(a)),
        );
        if (!received && !argument) return;
        context.report({
          node: call ?? node,
          messageId: "element",
          data: {
            matcher: matcher || "…",
            helper: helperFor(matcher, isList(checker, receivedType)),
          },
        });
      },
    };
  },
};

export default {
  meta: { name: "danywhere" },
  rules: { "element-comparisons": elementComparisons },
};
