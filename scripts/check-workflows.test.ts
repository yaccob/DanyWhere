// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/check-workflows.test.ts
//
// The rules of scripts/check-workflows.ts on made-up workflows, so each one
// is seen to fail without a real workflow breaking it.
import assert from "node:assert/strict";
import { findViolations } from "./check-workflows";

const SHA = "0123456789abcdef0123456789abcdef01234567";

/** The violations of one workflow, without the file name in front. */
const violationsOf = (text: string): string[] =>
  findViolations([{ path: "w.yml", text }]).map((line) =>
    line.replace(/^w\.yml: /, ""),
  );

/** A workflow from its lines. */
const workflow = (...lines: string[]): string => lines.join("\n") + "\n";

const CHECKOUT = `      - uses: actions/checkout@${SHA}`;

// a workflow that keeps every rule
{
  assert.deepEqual(
    violationsOf(
      workflow(
        "on:",
        "  push:",
        "    branches: [main]",
        "  pull_request:",
        "  workflow_dispatch:",
        "permissions:",
        "  contents: read",
        "jobs:",
        "  test:",
        "    runs-on: ubuntu-latest",
        "    steps:",
        CHECKOUT,
        "      - name: Say which pull request",
        "        env:",
        "          TITLE: ${{ github.event.pull_request.title }}",
        "          GH_TOKEN: ${{ github.token }}",
        '        run: echo "$TITLE on ${{ github.repository }}"',
      ),
    ),
    [],
  );

  // a release workflow: secrets and a write permission, but only for its own
  // commits and only in the job that needs them
  assert.deepEqual(
    violationsOf(
      workflow(
        "on: workflow_dispatch",
        "permissions:",
        "  contents: read",
        "jobs:",
        "  publish:",
        "    permissions:",
        "      contents: write",
        "    uses: ./.github/workflows/build.yml",
        "    secrets: inherit",
      ),
    ),
    [],
  );
}

// a scheduled workflow runs the default branch's latest commit, nothing sent
// from outside
{
  assert.deepEqual(
    violationsOf(
      workflow(
        "on:",
        "  schedule:",
        '    - cron: "23 5 * * 1"',
        "  workflow_dispatch:",
        "permissions:",
        "  contents: read",
        "jobs:",
        "  audit:",
        "    runs-on: ubuntu-latest",
        "    steps:",
        CHECKOUT,
      ),
    ),
    [],
  );
}

// triggers that run this repository's workflow on what someone else sent
{
  for (const trigger of [
    "pull_request_target",
    "workflow_run",
    "issue_comment",
  ]) {
    const expected = [`trigger \`${trigger}\` is not on the allowed list`];
    const rest = ["permissions: {}", "jobs: {}"];
    assert.deepEqual(
      violationsOf(workflow(`on: ${trigger}`, ...rest)),
      expected,
    );
    assert.deepEqual(
      violationsOf(workflow(`on: [push, ${trigger}]`, ...rest)),
      expected,
    );
    assert.deepEqual(
      violationsOf(workflow("on:", "  push:", `  ${trigger}:`, ...rest)),
      expected,
    );
  }
}

// a workflow builds only the commit that started it
{
  const withCheckoutInput = (input: string) =>
    workflow(
      "on:",
      "  workflow_dispatch:",
      "    inputs:",
      "      which:",
      "        type: string",
      "permissions:",
      "  contents: read",
      "jobs:",
      "  build:",
      "    runs-on: ubuntu-latest",
      "    steps:",
      "      - name: Checkout repository",
      `        uses: actions/checkout@${SHA}`,
      "        with:",
      `          ${input}`,
    );

  assert.deepEqual(
    violationsOf(withCheckoutInput("ref: ${{ inputs.which }}")),
    [
      'job `build` step "Checkout repository" checks out with `ref`: a workflow builds only the commit that started it',
    ],
  );
  assert.deepEqual(
    violationsOf(withCheckoutInput("repository: someone/fork")),
    [
      'job `build` step "Checkout repository" checks out with `repository`: a workflow builds only the commit that started it',
    ],
  );
  assert.deepEqual(violationsOf(withCheckoutInput("fetch-depth: 0")), []);

  // the pull request's merge commit handed to a called workflow
  assert.deepEqual(
    violationsOf(
      workflow(
        "on: workflow_dispatch",
        "permissions:",
        "  contents: read",
        "jobs:",
        "  build:",
        "    uses: ./.github/workflows/build.yml",
        "    with:",
        "      ref: ${{ format('refs/pull/{0}/merge', inputs.pr_number) }}",
        "    secrets: inherit",
      ),
    ),
    ["names `refs/pull/`: a workflow builds only the commit that started it"],
  );
}

// what pull requests start gets no secret and no write permission
{
  const onPullRequests = (...jobLines: string[]) =>
    workflow(
      "on:",
      "  pull_request:",
      "permissions:",
      "  contents: read",
      "jobs:",
      "  build:",
      ...jobLines,
    );

  assert.deepEqual(
    violationsOf(
      onPullRequests(
        "    runs-on: ubuntu-latest",
        "    steps:",
        "      - run: make",
        "        env:",
        "          KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}",
      ),
    ),
    [
      "runs on pull requests and names a secret",
      "job `build` names `secrets.TAURI_SIGNING_PRIVATE_KEY` without the environment `release`, the only place secrets are kept",
    ],
  );
  assert.deepEqual(
    violationsOf(
      onPullRequests(
        "    permissions:",
        "      pull-requests: write",
        "    runs-on: ubuntu-latest",
        "    steps:",
        "      - run: make",
      ),
    ),
    ["job `build` runs on pull requests with a write permission"],
  );
  assert.deepEqual(
    violationsOf(
      onPullRequests(
        "    uses: ./.github/workflows/build.yml",
        "    secrets: inherit",
      ),
    ),
    [
      "job `build` runs on pull requests and hands secrets on",
      "job `build` runs on pull requests and calls another workflow",
    ],
  );
}

// the token is read-only unless a job says what it writes
{
  const rest = [
    "jobs:",
    "  build:",
    "    runs-on: ubuntu-latest",
    "    steps:",
    "      - run: make",
  ];
  assert.deepEqual(violationsOf(workflow("on: push", ...rest)), [
    "has no top-level `permissions` (read-only; a job says what it writes)",
  ]);
  for (const permissions of [
    ["permissions: write-all"],
    ["permissions:", "  contents: write"],
  ]) {
    assert.deepEqual(
      violationsOf(workflow("on: push", ...permissions, ...rest)),
      [
        "gives a write permission at the top level; give it to the one job that needs it",
      ],
    );
  }
  for (const permissions of [
    ["permissions: {}"],
    ["permissions: read-all"],
    ["permissions:", "  contents: read"],
  ]) {
    assert.deepEqual(
      violationsOf(workflow("on: push", ...permissions, ...rest)),
      [],
    );
  }
}

// text someone outside controls is not pasted into a script
{
  const withStep = (...stepLines: string[]) =>
    workflow(
      "on:",
      "  pull_request:",
      "permissions:",
      "  contents: read",
      "jobs:",
      "  build:",
      "    runs-on: ubuntu-latest",
      "    steps:",
      ...stepLines,
    );

  assert.deepEqual(
    violationsOf(
      withStep(
        "      - name: Greet",
        '        run: echo "${{ github.event.pull_request.title }}"',
      ),
    ),
    [
      'job `build` step "Greet" pastes `github.event.pull_request.title` into a script; pass it through `env:`',
    ],
  );
  assert.deepEqual(
    violationsOf(withStep("      - run: git switch ${{github.head_ref}}")),
    [
      "job `build` step 1 pastes `github.head_ref` into a script; pass it through `env:`",
    ],
  );
  assert.deepEqual(
    violationsOf(
      withStep(
        "      - name: Comment",
        `        uses: actions/github-script@${SHA}`,
        "        with:",
        "          script: |",
        "            const n = ${{ github.event.pull_request.number }};",
      ),
    ),
    [
      'job `build` step "Comment" pastes `github.event.pull_request.number` into a script; pass it through `env:`',
    ],
  );
  // in a condition the expression is evaluated, not pasted into a script
  assert.deepEqual(
    violationsOf(
      withStep(
        "      - if: github.event_name == 'pull_request' && github.event.pull_request.draft == false",
        "        run: make",
      ),
    ),
    [],
  );
}

// actions are pinned to a full commit, called workflows are our own
{
  const withAction = (action: string) =>
    workflow(
      "on: push",
      "permissions:",
      "  contents: read",
      "jobs:",
      "  build:",
      "    runs-on: ubuntu-latest",
      "    steps:",
      "      - name: Set up",
      `        uses: ${action}`,
    );

  for (const action of [
    "actions/checkout@v5",
    "dtolnay/rust-toolchain@stable",
    "humbletim/install-vulkan-sdk@v1.2",
    "tauri-apps/tauri-action@0123456",
    "docker://alpine:3",
  ]) {
    assert.deepEqual(violationsOf(withAction(action)), [
      `job \`build\` step "Set up" uses \`${action}\`, which is not pinned to a full commit`,
    ]);
  }
  for (const action of [
    `tauri-apps/tauri-action@${SHA} # v0`,
    `github/codeql-action/init@${SHA}`,
    "./.github/actions/setup",
  ]) {
    assert.deepEqual(violationsOf(withAction(action)), []);
  }

  assert.deepEqual(
    violationsOf(
      workflow(
        "on: push",
        "permissions:",
        "  contents: read",
        "jobs:",
        "  build:",
        `    uses: someone/workflows/.github/workflows/build.yml@${SHA}`,
      ),
    ),
    [
      `job \`build\` calls \`someone/workflows/.github/workflows/build.yml@${SHA}\`, a workflow of another repository`,
    ],
  );
}

// the secrets live in the environment `release`, which only `main` and
// `release/*` may use: a job that names one says so
{
  const withJob = (...jobLines: string[]) =>
    workflow(
      "on: workflow_call",
      "permissions:",
      "  contents: read",
      "jobs:",
      "  build:",
      "    runs-on: ubuntu-latest",
      ...jobLines,
      "    steps:",
      "      - run: make",
      "        env:",
      "          KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}",
      "          TOKEN: ${{ secrets.GITHUB_TOKEN }}",
    );
  const outside = [
    "job `build` names `secrets.TAURI_SIGNING_PRIVATE_KEY` without the environment `release`, the only place secrets are kept",
  ];

  assert.deepEqual(violationsOf(withJob()), outside);
  assert.deepEqual(violationsOf(withJob("    environment: staging")), outside);
  assert.deepEqual(violationsOf(withJob("    environment: release")), []);
  assert.deepEqual(
    violationsOf(
      withJob(
        "    environment:",
        "      name: ${{ inputs.sign-binaries && 'release' || '' }}",
        "      deployment: false",
      ),
    ),
    [],
  );

  // the token GitHub gives every run is no secret of the repository
  assert.deepEqual(
    violationsOf(
      workflow(
        "on: workflow_dispatch",
        "permissions:",
        "  contents: read",
        "jobs:",
        "  notes:",
        "    runs-on: ubuntu-latest",
        "    steps:",
        "      - run: gh release view",
        "        env:",
        "          GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}",
      ),
    ),
    [],
  );
}

// latest.json has one writer, scripts/latest-json.ts: tauri-action uploads
// the packages and leaves the list alone, and no script names the file
{
  const upload = (...inputs: string[]) =>
    workflow(
      "on: workflow_call",
      "permissions:",
      "  contents: read",
      "jobs:",
      "  build:",
      "    runs-on: ubuntu-latest",
      "    steps:",
      "      - name: Upload to the release",
      `        uses: tauri-apps/tauri-action@${SHA}`,
      "        with:",
      ...inputs,
    );
  const writes = [
    'job `build` step "Upload to the release" lets tauri-action write latest.json; set `includeUpdaterJson: false`, scripts/latest-json.ts is its only writer',
  ];

  assert.deepEqual(violationsOf(upload("          releaseId: 7")), writes);
  assert.deepEqual(violationsOf(upload("          tagName: v1")), writes);
  assert.deepEqual(
    violationsOf(
      upload("          releaseId: 7", "          includeUpdaterJson: true"),
    ),
    writes,
  );
  assert.deepEqual(
    violationsOf(
      upload("          releaseId: 7", "          includeUpdaterJson: false"),
    ),
    [],
  );
  assert.deepEqual(
    violationsOf(
      upload("          tagName: v1", '          includeUpdaterJson: "false"'),
    ),
    [],
  );
  // a build that names no release uploads nothing
  assert.deepEqual(violationsOf(upload("          args: --bundles deb")), []);

  const script = (...run: string[]) =>
    workflow(
      "on: workflow_dispatch",
      "permissions:",
      "  contents: read",
      "jobs:",
      "  finish:",
      "    runs-on: ubuntu-latest",
      "    steps:",
      "      - name: Finish",
      ...run,
    );
  assert.deepEqual(
    violationsOf(
      script("        run: gh release upload v1 latest.json --clobber"),
    ),
    [
      'job `finish` step "Finish" names latest.json in a script; scripts/latest-json.ts is its only writer',
    ],
  );
  assert.deepEqual(
    violationsOf(
      script(
        `        uses: actions/github-script@${SHA}`,
        "        with:",
        "          script: await upload('latest.json')",
      ),
    ),
    [
      'job `finish` step "Finish" names latest.json in a script; scripts/latest-json.ts is its only writer',
    ],
  );
  assert.deepEqual(
    violationsOf(
      script('        run: bun scripts/latest-json.ts --tag "$TAG"'),
    ),
    [],
  );
}

// a value with a `${{ }}` in it is one expression for GitHub, which takes at
// most 21000 characters; in it every quote and every brace of the text counts
// twice. A value without one has no such limit.
{
  const withStep = (...step: string[]) =>
    workflow(
      "on: workflow_dispatch",
      "permissions:",
      "  contents: read",
      "jobs:",
      "  audit:",
      "    runs-on: ubuntu-latest",
      "    steps:",
      "      - name: Audit the package",
      ...step,
    );
  const tooLong = (where: string, length: number) =>
    `\`${where}\` is one expression of ${length} characters for GitHub, which takes at most 21000 (a quote or a brace counts twice); hand a script its values through \`env:\`, so that it holds no \`\${{ }}\``;
  const RUN = 'jobs.audit.steps["Audit the package"].run';
  // `echo <n times x> ${{ github.sha }}` becomes
  // `format('echo <n times x> {0}', github.sha)`: n + 31 characters.
  const echo = (padding: string) =>
    `        run: echo ${padding} \${{ github.sha }}`;

  const cases: [string, string, string[]][] = [
    ["a script at the limit", withStep(echo("x".repeat(20969))), []],
    [
      "a script one character over it",
      withStep(echo("x".repeat(20970))),
      [tooLong(RUN, 21001)],
    ],
    [
      "a script of any length without an expression",
      withStep(`        run: echo ${"x{}'".repeat(20000)}`),
      [],
    ],
    [
      // 20000 + 3 * 300 characters of text, 20931 with the rest of the
      // line: under the limit as text, over it as GitHub counts.
      "quotes and braces count twice",
      withStep(echo("x".repeat(20000) + "{'}".repeat(300))),
      [tooLong(RUN, 20000 + 6 * 300 + 31)],
    ],
    [
      "a script of several lines, as a block",
      withStep(
        "        run: |",
        `          echo ${"x".repeat(20000)}`,
        '          if [ "${{ inputs.target }}" = "" ]; then exit 1; fi',
        `          echo ${"y".repeat(1000)}`,
      ),
      [
        tooLong(
          RUN,
          `format('echo ${"x".repeat(20000)}\nif [ "{0}" = "" ]; then exit 1; fi\necho ${"y".repeat(1000)}\n', inputs.target)`
            .length,
        ),
      ],
    ],
    [
      "a github-script",
      withStep(
        `        uses: actions/github-script@${SHA}`,
        "        with:",
        `          script: core.info("${"x".repeat(21000)} \${{ github.sha }}")`,
      ),
      [
        tooLong(
          'jobs.audit.steps["Audit the package"].with.script',
          `format('core.info("${"x".repeat(21000)} {0}")', github.sha)`.length,
        ),
      ],
    ],
    [
      "a value of the environment",
      withStep(
        "        env:",
        `          LIST: ${"x".repeat(21000)} \${{ github.sha }}`,
        '        run: echo "$LIST"',
      ),
      [
        tooLong(
          'jobs.audit.steps["Audit the package"].env.LIST',
          `format('${"x".repeat(21000)} {0}', github.sha)`.length,
        ),
      ],
    ],
  ];
  const wrong = cases.flatMap(([name, text, expected]) => {
    const found = violationsOf(text);
    return JSON.stringify(found) === JSON.stringify(expected)
      ? []
      : [
          `${name}: expected ${JSON.stringify(expected)}, found ${JSON.stringify(found.map((line) => line.slice(0, 300)))}`,
        ];
  });
  assert.equal(
    wrong.length,
    0,
    `${wrong.length} of ${cases.length} cases of the expression limit:\n${wrong.join("\n")}`,
  );
}

// a file that is no workflow is reported, not skipped
{
  assert.deepEqual(violationsOf("- just\n- a list\n"), ["is not a workflow"]);
  assert.equal(violationsOf("on: [push\n").length, 1);
  assert.match(violationsOf("on: [push\n")[0], /^is not readable YAML/);
}

console.log("check-workflows: all checks passed");
