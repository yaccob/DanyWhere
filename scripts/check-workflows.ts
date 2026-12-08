// scripts/check-workflows.ts — Keep secrets and write tokens away from code
// that is not this repository's own
//
// The workflows under .github/workflows/ hold the updater key, the Apple
// certificate and tokens that may write releases. Code from outside must
// never run next to them. It could come in three ways: as a pull request's
// code, as text someone outside controls (a title, a branch name) pasted into
// a script, or as an action or workflow of another repository whose tag moves.
// This check fails when a workflow opens one of those ways:
//
//   - a trigger that is not on the list below. `pull_request_target`,
//     `workflow_run`, `issue_comment` and their kind run this repository's
//     workflow, with its secrets, on what someone else sent.
//   - a checkout with `ref` or `repository`, or `refs/pull/` anywhere: every
//     workflow builds the commit that started it and nothing else.
//   - a workflow that pull requests start and that names a secret, hands
//     secrets on, calls another workflow or asks for a write permission.
//   - no top-level `permissions`, or a write permission there: the token is
//     read-only unless a job says what it writes.
//   - `github.event.…` or `github.head_ref` inside a `run:` or a
//     github-script `script:`. The expression is pasted into the script
//     before it runs; pass such a value through `env:` instead.
//   - an action that is not pinned to a full commit, or a called workflow
//     that is not this repository's own.
//   - a job that names a secret but not the environment `release`. The
//     secrets are kept only there, and GitHub hands them only to runs on
//     `main` or `release/*`; a job without it would get empty values.
//     `GITHUB_TOKEN` is the run's own token, not a secret of the repository.
//
// One more rule is about the releases, not about secrets: latest.json, the
// list an installed app reads to find an update, has one writer,
// scripts/latest-json.ts. When every platform job wrote it (tauri-action
// reads it, adds its entries, deletes it and uploads it), two jobs at the
// same moment lost each other's entries, as with 0.9.2. So a tauri-action
// step that uploads to a release sets `includeUpdaterJson: false`, and no
// `run:` or github-script names the file.
//
// And one is about a limit of GitHub's that no linter knows: a value with a
// `${{ … }}` in it is one expression as a whole, and an expression may have
// at most 21000 characters. A long script with a single `${{ inputs.target }}`
// in it is over that, and GitHub then takes none of the file: every push of
// the branch leaves a failed run without a job ("Exceeded max expression
// length 21000"), and every workflow that calls the file fails with it. A
// script that gets its values through `env:` holds no expression and has no
// such limit.
//
// The check guards `main` against a slip. It is no defence against a pull
// request that edits the workflows or this file: for pull requests from
// forks GitHub itself withholds the secrets and gives a read-only token, and
// whoever merges reads what a pull request changes under .github/.
//
// Run with:
//   bun run check:workflows

import { YAML } from "bun";
import { readdirSync, readFileSync } from "fs";
import { join, resolve } from "path";

export type WorkflowFile = { path: string; text: string };

/** Triggers that start a workflow on this repository's own commits, plus
 * `pull_request`, which GitHub runs without secrets for a fork. A `schedule`
 * runs the default branch's latest commit. */
export const ALLOWED_TRIGGERS = [
  "push",
  "pull_request",
  "workflow_dispatch",
  "workflow_call",
  "release",
  "schedule",
];

/** Contexts whose text someone outside the repository can choose. */
const UNTRUSTED_CONTEXTS = [/\bgithub\.event\./, /\bgithub\.head_ref\b/];

/** The environment that holds the repository's secrets. */
export const SECRETS_ENVIRONMENT = "release";

/** `owner/repo[/path]@<40 hex digits>` */
const PINNED_ACTION = /^[\w.-]+\/[\w./-]+@[0-9a-f]{40}$/;

/** The updater's list of a release, and the script that alone writes it. */
const UPDATER_LIST = "latest.json";
const UPDATER_LIST_WRITER = "scripts/latest-json.ts";

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
type JsonMap = { [key: string]: Json };

const isMap = (value: Json | undefined): value is JsonMap =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** Every string anywhere below `value`. */
function strings(value: Json | undefined): string[] {
  if (typeof value === "string") return [value];
  if (Array.isArray(value)) return value.flatMap(strings);
  if (isMap(value)) return Object.values(value).flatMap(strings);
  return [];
}

/** The events a workflow's `on:` names. YAML 1.1 parsers read the key `on`
 * as the boolean true. */
function triggers(doc: JsonMap): string[] {
  const on = doc["on"] ?? doc["true"];
  if (typeof on === "string") return [on];
  if (Array.isArray(on)) return on.filter((t) => typeof t === "string");
  if (isMap(on)) return Object.keys(on);
  return [];
}

/** Whether a `permissions:` value lets the token write anything. */
function grantsWrite(permissions: Json | undefined): boolean {
  if (typeof permissions === "string") return permissions === "write-all";
  return isMap(permissions) && Object.values(permissions).includes("write");
}

/** The secrets of the repository that a value names, `GITHUB_TOKEN` left
 * out. */
function secretNames(value: Json | undefined): string[] {
  const names = strings(value).flatMap((s) =>
    [...s.matchAll(/\bsecrets\s*\.\s*([A-Za-z_][A-Za-z0-9_]*)/g)].map(
      (m) => m[1],
    ),
  );
  return [...new Set(names)].filter((name) => name !== "GITHUB_TOKEN");
}

/** Whether a job's `environment:` names the secrets' environment, as a plain
 * name or as a quoted name inside an expression. */
function namesSecretsEnvironment(environment: Json | undefined): boolean {
  const name = isMap(environment) ? environment["name"] : environment;
  return strings(name).some(
    (s) =>
      s.trim() === SECRETS_ENVIRONMENT ||
      s.includes(`'${SECRETS_ENVIRONMENT}'`),
  );
}

/** The `${{ … }}` expressions in a script's text. */
function expressions(text: string): string[] {
  return [...text.matchAll(/\$\{\{([\s\S]*?)\}\}/g)].map((m) => m[1].trim());
}

/** The most characters GitHub takes for one expression. */
export const MAX_EXPRESSION_LENGTH = 21000;

/** The length of the expression GitHub makes of a value, or null for a value
 * without a `${{ … }}`, which is none. A value that is one `${{ … }}` and
 * nothing else is that expression. Any other becomes
 * `format('<text>', <expressions>)`: `{0}`, `{1}`, … stand where the
 * expressions stood, and every quote and every brace of the text is doubled.
 * That is how the runner's template reader builds it (actions/runner,
 * `TemplateReader.ParseScalar`); GitHub documents only the limit's message. */
export function expressionLength(text: string): number | null {
  const found = expressions(text);
  if (found.length === 0) return null;
  const literals = text.split(/\$\{\{[\s\S]*?\}\}/);
  if (found.length === 1 && literals.every((part) => part.trim() === "")) {
    return found[0].length;
  }
  const format = literals
    .map((part) => part.replace(/['{}]/g, (character) => character.repeat(2)))
    .reduce((whole, part, index) => `${whole}{${index - 1}}${part}`);
  const args = found.map((expression) => `, ${expression}`).join("");
  return `format('${format}'${args})`.length;
}

/** Every string below `value` with where it stands, as
 * `jobs.build.steps["Audit"].run`: an entry of a list that has a `name`, as
 * a step has, goes by it. */
function placedStrings(
  value: Json | undefined,
  place: string,
): [string, string][] {
  if (typeof value === "string") return [[place, value]];
  if (Array.isArray(value)) {
    return value.flatMap((item, index) => {
      const name =
        isMap(item) && typeof item["name"] === "string"
          ? JSON.stringify(item["name"])
          : String(index);
      return placedStrings(item, `${place}[${name}]`);
    });
  }
  if (isMap(value)) {
    return Object.entries(value).flatMap(([key, item]) =>
      placedStrings(item, place ? `${place}.${key}` : key),
    );
  }
  return [];
}

/** What breaks the rules at the top of this file, one line each. */
export function findViolations(files: WorkflowFile[]): string[] {
  const violations: string[] = [];

  for (const file of files) {
    const say = (what: string) => violations.push(`${file.path}: ${what}`);

    let doc: Json;
    try {
      doc = YAML.parse(file.text) as Json;
    } catch (error) {
      say(`is not readable YAML (${String(error)})`);
      continue;
    }
    if (!isMap(doc)) {
      say("is not a workflow");
      continue;
    }

    for (const [place, text] of placedStrings(doc, "")) {
      const length = expressionLength(text);
      if (length !== null && length > MAX_EXPRESSION_LENGTH) {
        say(
          `\`${place}\` is one expression of ${length} characters for GitHub, which takes at most ${MAX_EXPRESSION_LENGTH} (a quote or a brace counts twice); hand a script its values through \`env:\`, so that it holds no \`\${{ }}\``,
        );
      }
    }

    const events = triggers(doc);
    for (const event of events) {
      if (!ALLOWED_TRIGGERS.includes(event)) {
        say(`trigger \`${event}\` is not on the allowed list`);
      }
    }
    const fromPullRequests = events.includes("pull_request");

    if (file.text.includes("refs/pull/")) {
      say(
        "names `refs/pull/`: a workflow builds only the commit that started it",
      );
    }

    if (!("permissions" in doc)) {
      say(
        "has no top-level `permissions` (read-only; a job says what it writes)",
      );
    } else if (grantsWrite(doc["permissions"])) {
      say(
        "gives a write permission at the top level; give it to the one job that needs it",
      );
    }

    if (
      fromPullRequests &&
      strings(doc).some((s) => /\bsecrets\s*\./.test(s))
    ) {
      say("runs on pull requests and names a secret");
    }

    const jobs = isMap(doc["jobs"]) ? doc["jobs"] : {};
    for (const [jobId, job] of Object.entries(jobs)) {
      if (!isMap(job)) continue;
      const inJob = (what: string) => say(`job \`${jobId}\` ${what}`);

      if (fromPullRequests) {
        if (grantsWrite(job["permissions"])) {
          inJob("runs on pull requests with a write permission");
        }
        if ("secrets" in job) {
          inJob("runs on pull requests and hands secrets on");
        }
        if ("uses" in job) {
          inJob("runs on pull requests and calls another workflow");
        }
      }

      if (!namesSecretsEnvironment(job["environment"])) {
        for (const secret of secretNames(job)) {
          inJob(
            `names \`secrets.${secret}\` without the environment \`${SECRETS_ENVIRONMENT}\`, the only place secrets are kept`,
          );
        }
      }

      const called = job["uses"];
      if (typeof called === "string" && !called.startsWith("./")) {
        inJob(`calls \`${called}\`, a workflow of another repository`);
      }

      const steps = Array.isArray(job["steps"]) ? job["steps"] : [];
      steps.forEach((step, index) => {
        if (!isMap(step)) return;
        const name =
          typeof step["name"] === "string"
            ? `step "${step["name"]}"`
            : `step ${index + 1}`;
        const inStep = (what: string) => inJob(`${name} ${what}`);

        const action = step["uses"];
        const inputs = isMap(step["with"]) ? step["with"] : {};
        if (typeof action === "string") {
          if (!action.startsWith("./") && !PINNED_ACTION.test(action)) {
            inStep(`uses \`${action}\`, which is not pinned to a full commit`);
          }
          if (/^actions\/checkout@/.test(action)) {
            for (const key of ["ref", "repository"]) {
              if (key in inputs) {
                inStep(
                  `checks out with \`${key}\`: a workflow builds only the commit that started it`,
                );
              }
            }
          }
          // With `releaseId` or `tagName` tauri-action uploads, and unless
          // told otherwise it then rewrites the release's latest.json.
          if (
            /^tauri-apps\/tauri-action@/.test(action) &&
            ("releaseId" in inputs || "tagName" in inputs) &&
            String(inputs["includeUpdaterJson"]) !== "false"
          ) {
            inStep(
              `lets tauri-action write ${UPDATER_LIST}; set \`includeUpdaterJson: false\`, ${UPDATER_LIST_WRITER} is its only writer`,
            );
          }
        }

        const scripts = [step["run"], inputs["script"]].filter(
          (s): s is string => typeof s === "string",
        );
        if (scripts.some((script) => script.includes(UPDATER_LIST))) {
          inStep(
            `names ${UPDATER_LIST} in a script; ${UPDATER_LIST_WRITER} is its only writer`,
          );
        }
        for (const expression of scripts.flatMap(expressions)) {
          if (UNTRUSTED_CONTEXTS.some((context) => context.test(expression))) {
            inStep(
              `pastes \`${expression}\` into a script; pass it through \`env:\``,
            );
          }
        }
      });
    }
  }

  return violations;
}

function main() {
  const root = resolve(import.meta.dir, "..");
  const dir = join(root, ".github", "workflows");
  const files = readdirSync(dir)
    .filter((name) => /\.ya?ml$/.test(name))
    .sort()
    .map((name) => ({
      path: `.github/workflows/${name}`,
      text: readFileSync(join(dir, name), "utf8"),
    }));

  const violations = findViolations(files);
  if (violations.length > 0) {
    for (const violation of violations) console.error(violation);
    console.error(
      `\ncheck-workflows: ${violations.length} violation(s) in ${files.length} workflows. The rules and their reasons are at the top of scripts/check-workflows.ts.`,
    );
    process.exit(1);
  }
  console.log(`check-workflows: ${files.length} workflows, no violations`);
}

if (import.meta.main) main();
