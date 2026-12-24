// Standalone check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/release-packages-from-builder.test.ts
//
// scripts/ci/release-packages-from-builder.ts, the steps of the workflow
// .github/workflows/release-packages-from-builder.yml: a release's packages
// built on a build machine of the maintainers' own go into the release
// without passing the maintainer's slow line. The maintainer's Mac signs only
// their BLAKE2b-512 hashes and uploads the .sig files; this workflow fetches
// the packages from the build machine, checks each against its size, its
// SHA-256 and the Mac's signature, and uploads only when every one passes.
//
// The signature check is the gate: the build machine serves the packages
// over plain HTTP at an address anyone could reach for those minutes, so a
// package that is not exactly what the Mac signed must never be uploaded.
// The vectors below come from the Tauri CLI itself (tauri-cli 2.11.4, two
// throwaway keys made on the rented build Mac for this test, never the
// updater key), so the check is held to what Tauri writes and what the
// updater accepts; others are built here to reach the cases the CLI never
// writes (a legacy signature over the whole file).
import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import {
  type GitHubPort,
  type Plan,
  type ReleaseInfo,
  checkRelease,
  fetchPackages,
  planFromInputs,
  uploadPackages,
  verifyPackage,
} from "./release-packages-from-builder.ts";

// --- vectors from the Tauri CLI (tauri-cli 2.11.4, throwaway keys) ---------

const TAURI_FILE_NAME = "DanyWhere_9.9.9_amd64.deb";
const TAURI_FILE = Buffer.from(
  "DanyWhere test package for the updater signature check\n",
);
const TAURI_PUBKEY_A =
  "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDlERjgzNEEyOURGRUYyRjkKUldUNTh2NmRvalQ0blNldWFkTzBWSTdDanpJOFY3MG80Q3FQMlBnT2xpRXlXVlAvbzRXTmJHUDQK";
const TAURI_PUBKEY_B =
  "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDU4NzdENEUwNkFCMzRFRUQKUldUdFRyTnE0TlIzV0d0bk00cUhoSy9hT2tEU0Y4NXh3NEJEdkFsVFBsTUVkSEowOFVsL3R2Q2MK";
const TAURI_SIG_A =
  "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUNTh2NmRvalQ0bmNoV1RtZ1NOMWtYdEYreEFKenJCVlJXdU1lZFJRa1RzUHhrUnMwaXdDWjFNck1RS1kzN0FQSHVRZmErbEZtWGZydnUyeFlZSTNnbFNzL3h5SDJjQUE4PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3MTgyMzEwCWZpbGU6RGFueVdoZXJlXzkuOS45X2FtZDY0LmRlYgpaLzZQb1BDUDV1bjlsLzJ6emNlQ1ZuQ2xSWGw1djhsbmduY0liZmMvKzZnaHR4eDBSVFZ5REF1LzJnTDdzTUpMdG9rRU0vOUZ5aUwyQ2VBRXd1VWZDZz09Cg==";

// --- signatures built here, in the minisign format Tauri writes -------------

type Made = {
  pubkey: string;
  sign: (
    data: Buffer,
    name: string,
    legacy?: boolean,
    comment?: string,
  ) => string;
};

function makeKey(): Made {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const raw = Buffer.from(
    publicKey.export({ format: "jwk" }).x as string,
    "base64url",
  );
  const keyId = Buffer.from("0123456789abcdef", "hex");
  const pubText = `untrusted comment: minisign public key: ${Buffer.from(keyId).reverse().toString("hex").toUpperCase()}\n${Buffer.concat([Buffer.from("Ed"), keyId, raw]).toString("base64")}\n`;
  return {
    pubkey: Buffer.from(pubText).toString("base64"),
    sign(data, name, legacy = false, comment) {
      const message = legacy
        ? data
        : createHash("blake2b512").update(data).digest();
      const signature = sign(null, message, privateKey);
      const trusted = comment ?? `timestamp:1797182310\tfile:${name}`;
      const global = sign(
        null,
        Buffer.concat([signature, Buffer.from(trusted)]),
        privateKey,
      );
      const text = [
        "untrusted comment: signature from tauri secret key",
        Buffer.concat([
          Buffer.from(legacy ? "Ed" : "ED"),
          keyId,
          signature,
        ]).toString("base64"),
        `trusted comment: ${trusted}`,
        global.toString("base64"),
        "",
      ].join("\n");
      return Buffer.from(text).toString("base64");
    },
  };
}

const sha256 = (data: Buffer) =>
  createHash("sha256").update(data).digest("hex");

// --- a tiny harness: every case runs, the counts come at the end ------------

const results: { name: string; ok: boolean; why?: string }[] = [];
async function check(name: string, body: () => void | Promise<void>) {
  try {
    await body();
    results.push({ name, ok: true });
  } catch (error) {
    results.push({
      name,
      ok: false,
      why: error instanceof Error ? error.message : String(error),
    });
  }
}

const scratch = mkdtempSync(join(tmpdir(), "release-packages-from-builder-"));
function placed(name: string, data: Buffer): string {
  const dir = mkdtempSync(join(scratch, "p-"));
  const path = join(dir, name);
  writeFileSync(path, data);
  return path;
}
const tauriAsset = {
  url: `http://203.0.113.7:8765/tok/deb/${TAURI_FILE_NAME}`,
  name: TAURI_FILE_NAME,
  size: TAURI_FILE.length,
  sha256: sha256(TAURI_FILE),
};

// --- verifyPackage ----------------------------------------------------------

await check("a package the Tauri CLI signed passes", () => {
  const problems = verifyPackage(
    tauriAsset,
    placed(TAURI_FILE_NAME, TAURI_FILE),
    Buffer.from(TAURI_SIG_A),
    TAURI_PUBKEY_A,
  );
  assert.deepEqual(problems, []);
});

await check(
  "a changed package fails, with the right size and SHA-256 claimed for it",
  () => {
    const changed = Buffer.from(TAURI_FILE);
    changed[0] ^= 1;
    const asset = { ...tauriAsset, sha256: sha256(changed) };
    const problems = verifyPackage(
      asset,
      placed(TAURI_FILE_NAME, changed),
      Buffer.from(TAURI_SIG_A),
      TAURI_PUBKEY_A,
    );
    assert.ok(
      problems.some((p) => /signature/.test(p)),
      problems.join("; "),
    );
  },
);

await check(
  "a package whose release name is not the one the trusted comment names fails",
  () => {
    const asset = { ...tauriAsset, name: "DanyWhere_9.9.9_arm64.deb" };
    const problems = verifyPackage(
      asset,
      placed(asset.name, TAURI_FILE),
      Buffer.from(TAURI_SIG_A),
      TAURI_PUBKEY_A,
    );
    assert.ok(
      problems.some((p) => /trusted comment names/.test(p)),
      problems.join("; "),
    );
  },
);

await check(
  "a changed trusted comment fails on the comment's signature",
  () => {
    const text = Buffer.from(TAURI_SIG_A, "base64")
      .toString("utf8")
      .replace("timestamp:1797182310", "timestamp:1797182311");
    const sig = Buffer.from(Buffer.from(text).toString("base64"));
    const problems = verifyPackage(
      tauriAsset,
      placed(TAURI_FILE_NAME, TAURI_FILE),
      sig,
      TAURI_PUBKEY_A,
    );
    assert.ok(
      problems.some((p) => /trusted comment's signature/.test(p)),
      problems.join("; "),
    );
  },
);

await check("a signature of another key fails on the key id", () => {
  const problems = verifyPackage(
    tauriAsset,
    placed(TAURI_FILE_NAME, TAURI_FILE),
    Buffer.from(TAURI_SIG_A),
    TAURI_PUBKEY_B,
  );
  assert.ok(
    problems.some((p) => /key id/.test(p)),
    problems.join("; "),
  );
});

await check("a size other than the plan's fails before anything else", () => {
  const problems = verifyPackage(
    { ...tauriAsset, size: TAURI_FILE.length + 1 },
    placed(TAURI_FILE_NAME, TAURI_FILE),
    Buffer.from(TAURI_SIG_A),
    TAURI_PUBKEY_A,
  );
  assert.ok(
    problems.some((p) => /bytes/.test(p)),
    problems.join("; "),
  );
});

await check("a SHA-256 other than the plan's fails", () => {
  const problems = verifyPackage(
    { ...tauriAsset, sha256: "0".repeat(64) },
    placed(TAURI_FILE_NAME, TAURI_FILE),
    Buffer.from(TAURI_SIG_A),
    TAURI_PUBKEY_A,
  );
  assert.ok(
    problems.some((p) => /sha256/i.test(p)),
    problems.join("; "),
  );
});

await check(
  "a prehashed signature built here passes (the format matches Tauri's)",
  () => {
    const key = makeKey();
    const data = Buffer.from("another package\n");
    const asset = {
      url: "http://203.0.113.7:8765/tok/x/DanyWhere_9.9.9_x64-setup.exe",
      name: "DanyWhere_9.9.9_x64-setup.exe",
      size: data.length,
      sha256: sha256(data),
    };
    const problems = verifyPackage(
      asset,
      placed(asset.name, data),
      Buffer.from(key.sign(data, asset.name)),
      key.pubkey,
    );
    assert.deepEqual(problems, []);
  },
);

await check(
  'a legacy signature over the whole file ("Ed") is refused although it is valid',
  () => {
    const key = makeKey();
    const data = Buffer.from("another package\n");
    const asset = {
      url: "http://203.0.113.7:8765/tok/x/DanyWhere_9.9.9_x64-setup.exe",
      name: "DanyWhere_9.9.9_x64-setup.exe",
      size: data.length,
      sha256: sha256(data),
    };
    const problems = verifyPackage(
      asset,
      placed(asset.name, data),
      Buffer.from(key.sign(data, asset.name, true)),
      key.pubkey,
    );
    assert.ok(
      problems.some((p) => /prehashed|ED/.test(p)),
      problems.join("; "),
    );
  },
);

await check("a .sig that is no minisign text fails without throwing", () => {
  const problems = verifyPackage(
    tauriAsset,
    placed(TAURI_FILE_NAME, TAURI_FILE),
    Buffer.from("bm90IGEgc2lnbmF0dXJl"),
    TAURI_PUBKEY_A,
  );
  assert.ok(problems.length > 0);
});

await check("a missing package fails without throwing", () => {
  const problems = verifyPackage(
    tauriAsset,
    join(scratch, "nowhere", TAURI_FILE_NAME),
    Buffer.from(TAURI_SIG_A),
    TAURI_PUBKEY_A,
  );
  assert.ok(
    problems.some((p) => /missing|cannot be read/.test(p)),
    problems.join("; "),
  );
});

// --- planFromInputs ---------------------------------------------------------

const VERSION = "0.9.9";
const COMMIT = "7c45fb96b2b0c2bb3a3ba1b7e0b5b3a5d7c0f0a1";
function table(version: string): Record<string, string[]> {
  const v = version;
  return {
    "darwin-aarch64": [`DanyWhere_${v}_aarch64.app.tar.gz`],
    "linux-x86_64": [
      `DanyWhere_${v}_amd64.AppImage`,
      `DanyWhere_${v}_amd64.deb`,
      `DanyWhere-${v}-1.x86_64.rpm`,
    ],
    "linux-x86_64-appimage": [`DanyWhere_${v}_amd64.AppImage`],
    "linux-x86_64-deb": [`DanyWhere_${v}_amd64.deb`],
    "linux-x86_64-rpm": [`DanyWhere-${v}-1.x86_64.rpm`],
    "windows-x86_64": [
      `DanyWhere_${v}_x64_en-US.msi`,
      `DanyWhere_${v}_x64-setup.exe`,
    ],
    "windows-x86_64-msi": [`DanyWhere_${v}_x64_en-US.msi`],
    "windows-x86_64-nsis": [`DanyWhere_${v}_x64-setup.exe`],
  };
}
// Linux x64 comes from two machines at once (22.04: deb and AppImage, 24.04:
// rpm), so every package carries its own address.
const linuxAssets = [
  {
    url: "http://203.0.113.7:8765/Zq3xK9vB2mT8pLw4/appimage/DanyWhere_0.9.9_amd64.AppImage",
    name: "DanyWhere_0.9.9_amd64.AppImage",
    size: 10,
    sha256: "a".repeat(64),
  },
  {
    url: "http://203.0.113.7:8765/Zq3xK9vB2mT8pLw4/deb/DanyWhere_0.9.9_amd64.deb",
    name: "DanyWhere_0.9.9_amd64.deb",
    size: 11,
    sha256: "b".repeat(64),
  },
  {
    url: "http://build-2.example.net:8766/Hn7cR2wQ9dK1sV5e/rpm/DanyWhere-0.9.9-1.x86_64.rpm",
    name: "DanyWhere-0.9.9-1.x86_64.rpm",
    size: 12,
    sha256: "c".repeat(64),
  },
];
const goodInputs = {
  tag: `danywhere-v${VERSION}`,
  commit: COMMIT,
  assets: JSON.stringify(linuxAssets),
  platforms: "linux-x86_64",
  replacePublished: "false",
};
const withAsset = (index: number, change: Record<string, unknown>) =>
  JSON.stringify(
    linuxAssets.map((a, i) => (i === index ? { ...a, ...change } : a)),
  );
const conf = { version: VERSION };

await check("good inputs give a plan with an address per package", () => {
  const { plan, problems } = planFromInputs(goodInputs, table(VERSION), conf);
  assert.deepEqual(problems, []);
  assert.ok(plan);
  assert.equal(plan.version, VERSION);
  assert.deepEqual(plan.platforms, ["linux-x86_64"]);
  assert.equal(plan.replacePublished, false);
  assert.deepEqual(
    plan.assets.map((a) => [a.name, a.url]),
    linuxAssets.map((a) => [a.name, a.url]),
  );
});

const refused: [string, Partial<typeof goodInputs>, RegExp][] = [
  ["a tag without the prefix", { tag: "v0.9.9" }, /tag/],
  ["a short commit", { commit: "7c45fb96" }, /commit/],
  ["an upper-case commit", { commit: COMMIT.toUpperCase() }, /commit/],
  [
    "another scheme",
    {
      assets: withAsset(0, {
        url: "ftp://203.0.113.7:8765/x/DanyWhere_0.9.9_amd64.AppImage",
      }),
    },
    /url/,
  ],
  [
    "an address with a user",
    {
      assets: withAsset(0, {
        url: "http://me@203.0.113.7:8765/x/DanyWhere_0.9.9_amd64.AppImage",
      }),
    },
    /url/,
  ],
  [
    "an address with a query",
    {
      assets: withAsset(0, {
        url: "http://203.0.113.7:8765/x/DanyWhere_0.9.9_amd64.AppImage?a=b",
      }),
    },
    /url/,
  ],
  [
    "an address with a fragment",
    {
      assets: withAsset(0, {
        url: "http://203.0.113.7:8765/x/DanyWhere_0.9.9_amd64.AppImage#a",
      }),
    },
    /url/,
  ],
  [
    "an address with ..",
    {
      assets: withAsset(0, {
        url: "http://203.0.113.7:8765/x/../DanyWhere_0.9.9_amd64.AppImage",
      }),
    },
    /url/,
  ],
  [
    "an address with an encoded ..",
    {
      assets: withAsset(0, {
        url: "http://203.0.113.7:8765/x/%2e%2e/DanyWhere_0.9.9_amd64.AppImage",
      }),
    },
    /url/,
  ],
  [
    "an address that ends in a folder",
    { assets: withAsset(0, { url: "http://203.0.113.7:8765/x/" }) },
    /url/,
  ],
  [
    "an address with a port out of range",
    {
      assets: withAsset(0, {
        url: "http://203.0.113.7:99999/x/DanyWhere_0.9.9_amd64.AppImage",
      }),
    },
    /url/,
  ],
  [
    "an address whose host is no name",
    {
      assets: withAsset(0, {
        url: "http://-bad-.example/x/DanyWhere_0.9.9_amd64.AppImage",
      }),
    },
    /url/,
  ],
  [
    "an address with a space",
    {
      assets: withAsset(0, {
        url: "http://203.0.113.7:8765/x y/DanyWhere_0.9.9_amd64.AppImage",
      }),
    },
    /url/,
  ],
  ["assets that are no JSON", { assets: "[{" }, /assets/],
  [
    "a package without an address",
    { assets: withAsset(0, { url: undefined }) },
    /url/,
  ],
  [
    "a name with a slash",
    { assets: withAsset(0, { name: "a/DanyWhere_0.9.9_amd64.AppImage" }) },
    /name/,
  ],
  [
    "a name with ..",
    { assets: withAsset(0, { name: "..DanyWhere_0.9.9_amd64.AppImage" }) },
    /name/,
  ],
  [
    "a sha256 that is not 64 hex digits",
    { assets: withAsset(0, { sha256: "abc" }) },
    /sha256/,
  ],
  [
    "a size that is no whole number",
    { assets: withAsset(0, { size: 1.5 }) },
    /size/,
  ],
  ["a size of 0", { assets: withAsset(0, { size: 0 }) }, /size/],
  [
    "a package twice",
    { assets: JSON.stringify([...linuxAssets, linuxAssets[0]]) },
    /twice/,
  ],
  [
    "a package missing for the platform",
    { assets: JSON.stringify(linuxAssets.slice(1)) },
    /missing/,
  ],
  [
    "a package the platform does not have",
    {
      assets: JSON.stringify([
        ...linuxAssets,
        {
          url: "http://203.0.113.7:8765/x/DanyWhere_0.9.9_x64-setup.exe",
          name: "DanyWhere_0.9.9_x64-setup.exe",
          size: 5,
          sha256: "d".repeat(64),
        },
      ]),
    },
    /not a package/,
  ],
  ["no platform", { platforms: " " }, /platform/],
  [
    "a platform the writer does not know",
    { platforms: "linux-riscv64" },
    /platform/,
  ],
  [
    "a platform word that is no platform",
    { platforms: "linux-x86_64-deb" },
    /platform/,
  ],
  [
    "replace_published that is no boolean",
    { replacePublished: "yes" },
    /replace_published/,
  ],
];
for (const [what, change, pattern] of refused) {
  await check(`refused: ${what}`, () => {
    const { plan, problems } = planFromInputs(
      { ...goodInputs, ...change },
      table(VERSION),
      conf,
    );
    assert.equal(plan, undefined, "no plan");
    assert.ok(
      problems.some((p) => pattern.test(p)),
      `${pattern} not in: ${problems.join("; ")}`,
    );
  });
}

await check("the address's last part may differ from the release name", () => {
  const { plan, problems } = planFromInputs(
    {
      ...goodInputs,
      assets: withAsset(1, {
        url: "http://203.0.113.7:8765/Zq3xK9vB2mT8pLw4/deb/danywhere_0.9.9_amd64.deb",
      }),
    },
    table(VERSION),
    conf,
  );
  assert.deepEqual(problems, []);
  assert.equal(plan?.assets[1].name, "DanyWhere_0.9.9_amd64.deb");
});

await check(
  "refused: the release commit says another version than the tag",
  () => {
    const { plan, problems } = planFromInputs(goodInputs, table(VERSION), {
      version: "0.9.8",
    });
    assert.equal(plan, undefined);
    assert.ok(
      problems.some((p) => /version/.test(p)),
      problems.join("; "),
    );
  },
);

await check("two platforms take the packages of both", () => {
  const windows = [
    {
      url: "http://20.52.184.173:8767/Tk4mW8qZ1pR6yB3n/msi/DanyWhere_0.9.9_x64_en-US.msi",
      name: "DanyWhere_0.9.9_x64_en-US.msi",
      size: 5,
      sha256: "e".repeat(64),
    },
    {
      url: "http://20.52.184.173:8767/Tk4mW8qZ1pR6yB3n/nsis/DanyWhere_0.9.9_x64-setup.exe",
      name: "DanyWhere_0.9.9_x64-setup.exe",
      size: 6,
      sha256: "f".repeat(64),
    },
  ];
  const { plan, problems } = planFromInputs(
    {
      ...goodInputs,
      platforms: "linux-x86_64 windows-x86_64",
      assets: JSON.stringify([...linuxAssets, ...windows]),
      replacePublished: "true",
    },
    table(VERSION),
    conf,
  );
  assert.deepEqual(problems, []);
  assert.equal(plan?.assets.length, 5);
  assert.equal(plan?.replacePublished, true);
});

// --- checkRelease -----------------------------------------------------------

function planOf(replacePublished = false): Plan {
  const { plan } = planFromInputs(
    { ...goodInputs, replacePublished: String(replacePublished) },
    table(VERSION),
    conf,
  );
  assert.ok(plan);
  return plan;
}
const sigAssets = linuxAssets.map((a, i) => ({
  id: 100 + i,
  name: `${a.name}.sig`,
  state: "uploaded",
}));
function release(change: Partial<ReleaseInfo> = {}): ReleaseInfo {
  return {
    id: 7,
    tag_name: `danywhere-v${VERSION}`,
    draft: true,
    target_commitish: COMMIT,
    assets: [...sigAssets],
    ...change,
  };
}
type Ref = { type: string; sha: string } | null;
function fakePort(
  releases: ReleaseInfo[],
  ref: Ref = null,
  tags: Record<string, { type: string; sha: string }> = {},
): GitHubPort & { calls: string[] } {
  const calls: string[] = [];
  return {
    calls,
    async releases() {
      calls.push("releases");
      return releases;
    },
    async tagRef(tag) {
      calls.push(`tagRef ${tag}`);
      return ref;
    },
    async tagObject(sha) {
      calls.push(`tagObject ${sha}`);
      const found = tags[sha];
      if (!found) throw new Error(`no tag object ${sha}`);
      return found;
    },
    async download(id, path) {
      calls.push(`download ${id}`);
      writeFileSync(path, `sig of ${id}`);
    },
    async deleteAsset(id) {
      calls.push(`delete ${id}`);
    },
    async upload(tag, files) {
      calls.push(
        `upload ${tag} ${files.map((f) => f.split("/").pop()).join(" ")}`,
      );
    },
  };
}
function sigDir() {
  const dir = mkdtempSync(join(scratch, "sigs-"));
  return dir;
}

await check(
  "a draft on the release commit with every .sig: the .sig files are fetched, nothing to replace",
  async () => {
    const port = fakePort([release()]);
    const dir = sigDir();
    const state = await checkRelease(port, planOf(), dir);
    assert.deepEqual(state.problems, []);
    assert.equal(state.releaseId, 7);
    assert.deepEqual(state.replaceIds, []);
    assert.deepEqual(
      port.calls.filter((c) => c.startsWith("download")),
      ["download 100", "download 101", "download 102"],
    );
  },
);

await check(
  "no release with the tag is refused (the Mac uploads the .sig files first)",
  async () => {
    const state = await checkRelease(fakePort([]), planOf(), sigDir());
    assert.ok(
      state.problems.some((p) => /no release/.test(p)),
      state.problems.join("; "),
    );
  },
);

await check("two releases with the tag are refused", async () => {
  const state = await checkRelease(
    fakePort([release(), release({ id: 8 })]),
    planOf(),
    sigDir(),
  );
  assert.ok(
    state.problems.some((p) => /two|more than one/.test(p)),
    state.problems.join("; "),
  );
});

await check("a draft aimed at a branch is refused", async () => {
  const state = await checkRelease(
    fakePort([release({ target_commitish: "main" })]),
    planOf(),
    sigDir(),
  );
  assert.ok(
    state.problems.some((p) => /branch/.test(p)),
    state.problems.join("; "),
  );
});

await check("a draft aimed at another commit is refused", async () => {
  const state = await checkRelease(
    fakePort([release({ target_commitish: "1".repeat(40) })]),
    planOf(),
    sigDir(),
  );
  assert.ok(
    state.problems.some((p) => /belongs to/.test(p)),
    state.problems.join("; "),
  );
});

await check(
  "a tag on another commit is refused, whatever the draft says",
  async () => {
    const port = fakePort([release({ draft: false })], {
      type: "commit",
      sha: "2".repeat(40),
    });
    const state = await checkRelease(port, planOf(), sigDir());
    assert.ok(
      state.problems.some((p) => /belongs to/.test(p)),
      state.problems.join("; "),
    );
  },
);

await check("an annotated tag is followed to its commit", async () => {
  const port = fakePort(
    [release({ draft: false, target_commitish: "main" })],
    { type: "tag", sha: "3".repeat(40) },
    { ["3".repeat(40)]: { type: "commit", sha: COMMIT } },
  );
  const state = await checkRelease(port, planOf(), sigDir());
  assert.deepEqual(state.problems, []);
});

await check("a missing .sig is refused, and nothing is fetched", async () => {
  const port = fakePort([release({ assets: sigAssets.slice(1) })]);
  const state = await checkRelease(port, planOf(), sigDir());
  assert.ok(
    state.problems.some((p) => /\.sig/.test(p)),
    state.problems.join("; "),
  );
  assert.equal(port.calls.filter((c) => c.startsWith("download")).length, 0);
});

await check("a .sig still being uploaded counts as missing", async () => {
  const assets = sigAssets.map((a, i) =>
    i === 0 ? { ...a, state: "open" } : a,
  );
  const state = await checkRelease(
    fakePort([release({ assets })]),
    planOf(),
    sigDir(),
  );
  assert.ok(
    state.problems.some((p) => /\.sig/.test(p)),
    state.problems.join("; "),
  );
});

await check(
  "a published release that already has a package is refused without replace_published",
  async () => {
    const assets = [
      ...sigAssets,
      { id: 200, name: linuxAssets[1].name, state: "uploaded" },
    ];
    const port = fakePort([release({ draft: false, assets })], {
      type: "commit",
      sha: COMMIT,
    });
    const state = await checkRelease(port, planOf(false), sigDir());
    assert.ok(
      state.problems.some((p) => /published/.test(p)),
      state.problems.join("; "),
    );
  },
);

await check(
  "a published release gets the package replaced with replace_published",
  async () => {
    const assets = [
      ...sigAssets,
      { id: 200, name: linuxAssets[1].name, state: "uploaded" },
    ];
    const port = fakePort([release({ draft: false, assets })], {
      type: "commit",
      sha: COMMIT,
    });
    const state = await checkRelease(port, planOf(true), sigDir());
    assert.deepEqual(state.problems, []);
    assert.deepEqual(state.replaceIds, [200]);
  },
);

await check(
  "a published release takes a platform it lacks without the switch",
  async () => {
    const port = fakePort([release({ draft: false })], {
      type: "commit",
      sha: COMMIT,
    });
    const state = await checkRelease(port, planOf(false), sigDir());
    assert.deepEqual(state.problems, []);
  },
);

await check(
  "a draft gets a package of an earlier run replaced without the switch",
  async () => {
    const assets = [
      ...sigAssets,
      { id: 201, name: linuxAssets[0].name, state: "uploaded" },
    ];
    const state = await checkRelease(
      fakePort([release({ assets })]),
      planOf(false),
      sigDir(),
    );
    assert.deepEqual(state.problems, []);
    assert.deepEqual(state.replaceIds, [201]);
  },
);

// --- fetchPackages ----------------------------------------------------------

const served: Record<string, Buffer> = {
  "/tok/appimage/DanyWhere_0.9.9_amd64.AppImage": Buffer.from("A".repeat(10)),
  "/tok/deb/DanyWhere_0.9.9_amd64.deb": Buffer.from("B".repeat(11)),
  "/tok/rpm/DanyWhere-0.9.9-1.x86_64.rpm": Buffer.from("C".repeat(12)),
};
let concurrent = 0;
let mostAtOnce = 0;
/** Whether the server keeps each answer back until a second request is there:
 * the test that asks for several at once doesn't hang on how fast the computer
 * is. A fetch one after the other never brings the second, so it gives up. */
let holdForTwo = false;
const HOLD_GIVE_UP_MS = 20_000;
const server = Bun.serve({
  port: 0,
  hostname: "127.0.0.1",
  // In seconds, longer than an answer is kept back.
  idleTimeout: 60,
  async fetch(request) {
    const path = new URL(request.url).pathname;
    concurrent += 1;
    mostAtOnce = Math.max(mostAtOnce, concurrent);
    const until = performance.now() + HOLD_GIVE_UP_MS;
    while (holdForTwo && mostAtOnce < 2) {
      if (performance.now() > until) holdForTwo = false;
      await Bun.sleep(10);
    }
    concurrent -= 1;
    const body = served[path];
    return body ? new Response(body) : new Response("no", { status: 404 });
  },
});
function servedPlan(
  change: (assets: typeof linuxAssets) => typeof linuxAssets = (a) => a,
): Plan {
  const local = linuxAssets.map((a) => ({
    ...a,
    url: a.url.replace(
      /^http:\/\/[^/]+\/[^/]+\//,
      `http://127.0.0.1:${server.port}/tok/`,
    ),
  }));
  const assets = change(local);
  const { plan, problems } = planFromInputs(
    { ...goodInputs, assets: JSON.stringify(assets) },
    table(VERSION),
    conf,
  );
  assert.deepEqual(problems, []);
  assert.ok(plan);
  return plan;
}

await check(
  "fetching puts every package under its release name, several at once",
  async () => {
    const dir = mkdtempSync(join(scratch, "fetch-"));
    mostAtOnce = 0;
    holdForTwo = true;
    const problems = await fetchPackages(servedPlan(), dir, { parallel: 4 });
    assert.deepEqual(problems, []);
    assert.equal(Bun.file(join(dir, "DanyWhere_0.9.9_amd64.deb")).size, 11);
    holdForTwo = false;
    assert.ok(mostAtOnce >= 2, `only ${mostAtOnce} at once`);
  },
);

await check(
  "a package the build machine does not have fails the fetch",
  async () => {
    const dir = mkdtempSync(join(scratch, "fetch-"));
    const plan = servedPlan((a) =>
      a.map((x, i) =>
        i === 0
          ? {
              ...x,
              url: x.url.replace(
                "DanyWhere_0.9.9_amd64.AppImage",
                "missing.AppImage",
              ),
            }
          : x,
      ),
    );
    const problems = await fetchPackages(plan, dir, { parallel: 4 });
    assert.ok(
      problems.some((p) => /DanyWhere_0\.9\.9_amd64\.AppImage/.test(p)),
      problems.join("; "),
    );
  },
);

await check("a package larger than the plan says is not taken", async () => {
  const dir = mkdtempSync(join(scratch, "fetch-"));
  const plan = servedPlan((a) =>
    a.map((x, i) => (i === 2 ? { ...x, size: 5 } : x)),
  );
  const problems = await fetchPackages(plan, dir, { parallel: 4 });
  assert.ok(
    problems.some((p) => /DanyWhere-0\.9\.9-1\.x86_64\.rpm/.test(p)),
    problems.join("; "),
  );
});
server.stop(true);

// --- uploadPackages ---------------------------------------------------------

await check(
  "uploading deletes the packages to replace first, then uploads every package in one go",
  async () => {
    const port = fakePort([release()]);
    const dir = mkdtempSync(join(scratch, "up-"));
    for (const a of linuxAssets) writeFileSync(join(dir, a.name), "x");
    await uploadPackages(
      port,
      planOf(),
      { releaseId: 7, replaceIds: [201, 202], problems: [] },
      dir,
    );
    assert.deepEqual(port.calls, [
      "delete 201",
      "delete 202",
      `upload danywhere-v${VERSION} DanyWhere_0.9.9_amd64.AppImage DanyWhere_0.9.9_amd64.deb DanyWhere-0.9.9-1.x86_64.rpm`,
    ]);
  },
);

await check("uploading refuses a state with problems", async () => {
  const port = fakePort([release()]);
  const dir = mkdtempSync(join(scratch, "up-"));
  mkdirSync(dir, { recursive: true });
  await assert.rejects(
    uploadPackages(
      port,
      planOf(),
      { releaseId: 7, replaceIds: [], problems: ["x"] },
      dir,
    ),
  );
  assert.deepEqual(port.calls, []);
});

rmSync(scratch, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok);
for (const r of failed) console.log(`FAILED ${r.name}: ${r.why}`);
console.log(
  `release-packages-from-builder: ${results.length - failed.length} passed, ${failed.length} failed of ${results.length}`,
);
if (failed.length > 0) process.exit(1);
