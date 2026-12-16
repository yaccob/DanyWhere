// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/components/update-checker/portableInstaller.test.ts
import assert from "node:assert";
import {
  isOwnReleaseUrl,
  resolvePortableInstallerUrl as resolve,
  PORTABLE_RELEASES_URL,
} from "./portableInstaller";

// The address alone; `notOurs` is checked below where it matters.
const resolvePortableInstallerUrl = (
  ...args: Parameters<typeof resolve>
): string => resolve(...args).url;

const RELEASE =
  "https://github.com/yaccob/DanyWhere/releases/download/danywhere-v0.6.1";
const X64_SETUP = `${RELEASE}/DanyWhere_0.6.1_x64-setup.exe`;
const ARM64_SETUP = `${RELEASE}/DanyWhere_0.6.1_arm64-setup.exe`;

// Trimmed copy of the real latest.json served from the updater endpoint.
const manifest = {
  version: "0.6.1",
  platforms: {
    "windows-x86_64-nsis": { url: X64_SETUP, signature: "…" },
    "windows-x86_64-msi": {
      url: `${RELEASE}/DanyWhere_0.6.1_x64_en-US.msi`,
    },
    "windows-aarch64-nsis": { url: ARM64_SETUP, signature: "…" },
    "darwin-aarch64": {
      url: `${RELEASE}/DanyWhere_aarch64.app.tar.gz`,
    },
  },
};

// The fallback is DanyWhere's own releases page, never another project's:
// a portable DanyWhere sent there would download a different app.
assert.equal(
  PORTABLE_RELEASES_URL,
  "https://github.com/yaccob/DanyWhere/releases/latest",
);

// x64 Windows -> the x64 NSIS asset, pinned to the release tag
assert.equal(
  resolvePortableInstallerUrl(manifest, "windows", "x86_64"),
  X64_SETUP,
);

// arm64 Windows -> the arm64 NSIS asset
assert.equal(
  resolvePortableInstallerUrl(manifest, "windows", "aarch64"),
  ARM64_SETUP,
);

// no manifest (check() failed or returned no update) -> releases page fallback
assert.equal(
  resolvePortableInstallerUrl(undefined, "windows", "x86_64"),
  PORTABLE_RELEASES_URL,
);

// no NSIS bundle for this arch -> releases page fallback
assert.equal(
  resolvePortableInstallerUrl(manifest, "windows", "x86"),
  PORTABLE_RELEASES_URL,
);

// non-Windows portable install -> releases page, never a Windows .exe
assert.equal(
  resolvePortableInstallerUrl(manifest, "macos", "aarch64"),
  PORTABLE_RELEASES_URL,
);

// malformed manifest -> releases page fallback
assert.equal(
  resolvePortableInstallerUrl({ platforms: "nope" }, "windows", "x86_64"),
  PORTABLE_RELEASES_URL,
);

// ---- DanyWhere: only DanyWhere's own release pages are opened -----------
//
// latest.json isn't signed, only the packages are: whoever can change it,
// or the way to it, could name any page for the button.

const OWN = `${RELEASE}/DanyWhere_0.6.1_x64-setup.exe`;
const named = (url: unknown) => ({
  platforms: { "windows-x86_64-nsis": { url } },
});

assert.equal(isOwnReleaseUrl(OWN), true);
assert.equal(isOwnReleaseUrl(PORTABLE_RELEASES_URL), true);
assert.deepEqual(resolve(named(OWN), "windows", "x86_64"), {
  url: OWN,
  notOurs: false,
});

const foreign: [string, unknown][] = [
  ["another host", "https://evil.example/yaccob/DanyWhere/releases/x.exe"],
  [
    "a host that only begins like ours",
    "https://github.com.evil.example/yaccob/DanyWhere/releases/x.exe",
  ],
  [
    "our host as a user part",
    "https://github.com@evil.example/yaccob/DanyWhere/releases/x",
  ],
  [
    "a user part before our host",
    "https://someone@github.com/yaccob/DanyWhere/releases/x",
  ],
  ["another repository", "https://github.com/someone/DanyWhere/releases/x"],
  [
    "a repository that only begins like ours",
    "https://github.com/yaccob/DanyWhereElse/releases/x",
  ],
  [
    "another part of our repository",
    "https://github.com/yaccob/DanyWhere/issues/1",
  ],
  [
    "the releases' beginning alone",
    "https://github.com/yaccob/DanyWhere/releases",
  ],
  ["http", "http://github.com/yaccob/DanyWhere/releases/x.exe"],
  ["javascript:", "javascript:alert(1)"],
  [
    "javascript: with our address in it",
    "javascript://github.com/yaccob/DanyWhere/releases/%0aalert(1)",
  ],
  ["a port", "https://github.com:8443/yaccob/DanyWhere/releases/x.exe"],
  [
    "the default port written out",
    "https://github.com:443/yaccob/DanyWhere/releases/x",
  ],
  [
    "a path with ..",
    "https://github.com/yaccob/DanyWhere/releases/../../evil/x",
  ],
  [
    "a path with %2e%2e",
    "https://github.com/yaccob/DanyWhere/releases/%2e%2e/%2e%2e/evil/x",
  ],
  [
    "a path with %2E%2E",
    "https://github.com/yaccob/DanyWhere/releases/%2E%2E/%2E%2E/evil/x",
  ],
  [
    "an encoded slash",
    "https://github.com/yaccob/DanyWhere/releases/..%2f..%2fevil",
  ],
  ["a backslash", "https://github.com/yaccob/DanyWhere/releases/..\\..\\evil"],
  ["a host in capitals", "https://GITHUB.com/yaccob/DanyWhere/releases/x"],
  ["blanks around it", ` ${OWN}`],
  ["a relative path", "/yaccob/DanyWhere/releases/x.exe"],
  ["a protocol-relative address", "//github.com/yaccob/DanyWhere/releases/x"],
  ["data:", "data:text/html,<script>alert(1)</script>"],
  ["file:", "file:///C:/Windows/System32/calc.exe"],
  ["an empty text", ""],
  ["null", null],
  ["a number", 7],
];

for (const [what, url] of foreign) {
  assert.equal(isOwnReleaseUrl(url), false, `${what} counts as ours`);
  assert.deepEqual(
    resolve(named(url), "windows", "x86_64"),
    { url: PORTABLE_RELEASES_URL, notOurs: true },
    `${what}: the button opens ${String(url)}`,
  );
}

// Nothing at all: no address to open, and none that wasn't ours either.
assert.equal(isOwnReleaseUrl(undefined), false);
assert.deepEqual(resolve(named(undefined), "windows", "x86_64"), {
  url: PORTABLE_RELEASES_URL,
  notOurs: false,
});

// A manifest that names nothing is no foreign address: the releases page,
// and nothing for the log to say.
assert.deepEqual(resolve(undefined, "windows", "x86_64"), {
  url: PORTABLE_RELEASES_URL,
  notOurs: false,
});
assert.deepEqual(resolve(named(OWN), "macos", "aarch64"), {
  url: PORTABLE_RELEASES_URL,
  notOurs: false,
});

console.log("portableInstaller: all assertions passed");
