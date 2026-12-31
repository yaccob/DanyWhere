// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/manual-download-links.test.ts
//
// The manual's download links must lead to the newest version: into the
// release `stable` (scripts/stable-downloads.ts).
import assert from "node:assert/strict";
import { Glob } from "bun";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { downloadLinks, problem } from "./stable-downloads";

const ROOT = join(import.meta.dir, "..");
const DOCS = join(ROOT, "docs/manual/src/content/docs");

// The rules on made-up text, so each is seen to catch what it is for.
{
  const ok = downloadLinks(
    "a.mdx",
    "[x](https://github.com/yaccob/DanyWhere/releases/download/stable/DanyWhere-mac-intel.dmg)",
  );
  assert.equal(ok.length, 1);
  assert.equal(problem(ok[0]), null);

  const old = downloadLinks(
    "b.mdx",
    "[x](https://github.com/yaccob/DanyWhere/releases/download/current/DanyWhere-mac-intel.dmg)",
  );
  assert.match(problem(old[0]) ?? "", /does not point into the release stable/);

  const versioned = downloadLinks(
    "c.mdx",
    "[x](https://github.com/yaccob/DanyWhere/releases/download/danywhere-v0.9.6/DanyWhere_0.9.6_x64.dmg)",
  );
  assert.match(
    problem(versioned[0]) ?? "",
    /does not point into the release stable/,
  );

  const unknown = downloadLinks(
    "d.mdx",
    "[x](https://github.com/yaccob/DanyWhere/releases/download/stable/DanyWhere.dmg)",
  );
  assert.match(problem(unknown[0]) ?? "", /not one of stable's fixed names/);
}

// The real manual, in every language.
const problems: string[] = [];
let count = 0;
for (const rel of new Glob("**/*.{md,mdx}").scanSync(DOCS)) {
  const links = downloadLinks(rel, readFileSync(join(DOCS, rel), "utf8"));
  count += links.length;
  for (const link of links) {
    const p = problem(link);
    if (p) problems.push(p);
  }
}
assert.ok(
  count > 0,
  "the manual has no download links at all; did its folder move?",
);
assert.deepEqual(
  problems,
  [],
  `manual download links:\n${problems.join("\n")}`,
);

console.log(`manual download links: all ${count} lead into stable`);

// The app's own download of the right package (src/lib/rightPackage.ts,
// the notice "Version for Another Processor"): each link leads into stable
// and is one the manual's getting-started page names.
{
  const file = "src/lib/rightPackage.ts";
  const links = downloadLinks(file, readFileSync(join(ROOT, file), "utf8"));
  const manual = downloadLinks(
    "getting-started.mdx",
    readFileSync(join(DOCS, "getting-started.mdx"), "utf8"),
  ).map((link) => link.name);
  assert.deepEqual(
    links.map((link) => link.name).sort(),
    ["DanyWhere-mac-apple-silicon.dmg", "DanyWhere-windows-arm64-setup.exe"],
    `${file} names the downloads of the two right packages`,
  );
  for (const link of links) {
    assert.equal(problem(link), null);
    assert.ok(
      manual.includes(link.name),
      `${file}: ${link.name} is not on the manual's getting-started page`,
    );
  }
  console.log(
    `the app's right-package downloads: ${links.length}, as the manual names them`,
  );
}
