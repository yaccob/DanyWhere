// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/manual-download-links.test.ts
//
// The manual's download links must lead to the newest version. They point
// into the release `stable`, which the release order refills on every release
// under ten fixed names. The release `current` is immutable since 2026-12-01
// and stays at 0.7.2 for good, so a link into it hands out an old version.
import assert from "node:assert/strict";
import { Glob } from "bun";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const ROOT = join(import.meta.dir, "..");
const DOCS = join(ROOT, "docs/manual/src/content/docs");

/** The ten fixed names the release `stable` holds. */
const FIXED_NAMES = new Set([
  "DanyWhere-mac-apple-silicon.dmg",
  "DanyWhere-mac-intel.dmg",
  "DanyWhere-windows-x64-setup.exe",
  "DanyWhere-windows-arm64-setup.exe",
  "DanyWhere-linux-x64.deb",
  "DanyWhere-linux-arm64.deb",
  "DanyWhere-linux-x64.rpm",
  "DanyWhere-linux-arm64.rpm",
  "DanyWhere-linux-x64.AppImage",
  "DanyWhere-linux-arm64.AppImage",
]);

const LINK =
  /https:\/\/github\.com\/yaccob\/DanyWhere\/releases\/download\/([^/\s)]+)\/([^\s)"'>]+)/g;

interface Link {
  file: string;
  tag: string;
  name: string;
}

/** Every download link into DanyWhere's releases in the given text. */
export function downloadLinks(file: string, text: string): Link[] {
  return [...text.matchAll(LINK)].map((m) => ({ file, tag: m[1], name: m[2] }));
}

/** What is wrong with a link, or null when it leads to the newest version. */
export function problem(link: Link): string | null {
  if (link.tag !== "stable") {
    return `${link.file}: ${link.tag}/${link.name} does not point into the release stable`;
  }
  if (!FIXED_NAMES.has(link.name)) {
    return `${link.file}: stable/${link.name} is not one of stable's fixed names`;
  }
  return null;
}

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
