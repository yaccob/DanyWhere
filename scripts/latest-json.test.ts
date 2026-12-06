// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/latest-json.test.ts
//
// scripts/latest-json.ts against a release kept in memory: what it writes
// from the signatures, and that two runs at the same moment, or packages
// arriving while one runs, never lose an entry (0.9.2 lost three that way,
// when every CI job and the local macOS upload each rewrote the file).
import assert from "node:assert/strict";
import {
  MANIFEST,
  platformAssets,
  writeLatestJson,
  type Asset,
  type ReleasePort,
  type WriteOptions,
} from "./latest-json";

const REPO = "yaccob/DanyWhere";
const VERSION = "0.9.3";
const TAG = `danywhere-v${VERSION}`;
const BASE = `https://github.com/${REPO}/releases/download/${TAG}/`;

type Stored = Asset & { content: string };
type Operation = "assets" | "read" | "remove" | "add";

/** A release in memory. Like GitHub, it refuses a second asset of a name and
 * forgets an asset's id when the asset is deleted. */
class FakeRelease {
  stored: Stored[] = [];
  private nextId = 1;
  /** Every change of latest.json, by any writer: "remove" or "add". */
  manifestChanges: string[] = [];

  put(name: string, content = `content of ${name}`, state = "uploaded") {
    this.stored = this.stored.filter((asset) => asset.name !== name);
    this.stored.push({ id: this.nextId++, name, state, content });
  }

  /** A package with its signature, as one platform job uploads them. */
  putSigned(...names: string[]) {
    for (const name of names) {
      this.put(name);
      this.put(`${name}.sig`, `signature of ${name}\n`);
    }
  }

  drop(name: string) {
    this.stored = this.stored.filter((asset) => asset.name !== name);
  }

  manifest(): {
    version: string;
    notes: string;
    pub_date: string;
    platforms: Record<string, { signature: string; url: string }>;
  } | null {
    const asset = this.stored.find((a) => a.name === MANIFEST);
    return asset ? JSON.parse(asset.content) : null;
  }

  keys(): string[] {
    return Object.keys(this.manifest()?.platforms ?? {}).sort();
  }

  /** The port one writer sees. `before` runs ahead of each of its calls, so
   * a test can let something else happen at exactly that moment. */
  port(
    before: (
      operation: Operation,
      count: number,
    ) => void | Promise<void> = () => {},
  ): ReleasePort & { calls: Operation[] } {
    const calls: Operation[] = [];
    const step = async (operation: Operation) => {
      calls.push(operation);
      await before(operation, calls.filter((c) => c === operation).length);
    };
    return {
      calls,
      assets: async () => {
        await step("assets");
        return this.stored.map(({ id, name, state }) => ({ id, name, state }));
      },
      read: async (asset) => {
        await step("read");
        const found = this.stored.find((a) => a.id === asset.id);
        return found ? found.content : null;
      },
      remove: async (asset) => {
        await step("remove");
        const found = this.stored.find((a) => a.id === asset.id);
        if (!found) return "gone";
        this.stored = this.stored.filter((a) => a.id !== asset.id);
        if (found.name === MANIFEST) this.manifestChanges.push("remove");
        return "removed";
      },
      add: async (name, content) => {
        await step("add");
        if (this.stored.some((a) => a.name === name)) return "exists";
        this.stored.push({
          id: this.nextId++,
          name,
          state: "uploaded",
          content,
        });
        if (name === MANIFEST) this.manifestChanges.push("add");
        return "added";
      },
    };
  }
}

const options = (extra: Partial<WriteOptions> = {}): WriteOptions => ({
  repo: REPO,
  tag: TAG,
  version: VERSION,
  now: () => new Date("2026-12-06T16:00:00Z"),
  pause: async () => {},
  log: () => {},
  ...extra,
});

const write = (
  release: FakeRelease,
  extra: Partial<WriteOptions> = {},
  before?: Parameters<FakeRelease["port"]>[0],
) => writeLatestJson(release.port(before), options(extra));

// The packages of each platform job, by the names the builds give them.
const MAC_ARM = [`DanyWhere_${VERSION}_aarch64.app.tar.gz`];
const MAC_INTEL = [`DanyWhere_${VERSION}_x64.app.tar.gz`];
const WINDOWS_X64 = [
  `DanyWhere_${VERSION}_x64_en-US.msi`,
  `DanyWhere_${VERSION}_x64-setup.exe`,
];
const WINDOWS_ARM = [
  `DanyWhere_${VERSION}_arm64_en-US.msi`,
  `DanyWhere_${VERSION}_arm64-setup.exe`,
];
const LINUX_X64_DEB = [`DanyWhere_${VERSION}_amd64.deb`];
const LINUX_X64_REST = [
  `DanyWhere_${VERSION}_amd64.AppImage`,
  `DanyWhere-${VERSION}-1.x86_64.rpm`,
];
const LINUX_ARM = [
  `DanyWhere_${VERSION}_aarch64.AppImage`,
  `DanyWhere_${VERSION}_arm64.deb`,
  `DanyWhere-${VERSION}-1.aarch64.rpm`,
];
const EVERYTHING = [
  ...MAC_ARM,
  ...MAC_INTEL,
  ...WINDOWS_X64,
  ...WINDOWS_ARM,
  ...LINUX_X64_DEB,
  ...LINUX_X64_REST,
  ...LINUX_ARM,
];
const ALL_KEYS = Object.keys(platformAssets(VERSION)).sort();

const tests: [string, () => Promise<void>][] = [];
const test = (name: string, body: () => Promise<void>) =>
  tests.push([name, body]);

test("the table names the 18 platforms the releases carry", async () => {
  assert.deepEqual(ALL_KEYS, [
    "darwin-aarch64",
    "darwin-aarch64-app",
    "darwin-x86_64",
    "darwin-x86_64-app",
    "linux-aarch64",
    "linux-aarch64-appimage",
    "linux-aarch64-deb",
    "linux-aarch64-rpm",
    "linux-x86_64",
    "linux-x86_64-appimage",
    "linux-x86_64-deb",
    "linux-x86_64-rpm",
    "windows-aarch64",
    "windows-aarch64-msi",
    "windows-aarch64-nsis",
    "windows-x86_64",
    "windows-x86_64-msi",
    "windows-x86_64-nsis",
  ]);
});

test("a release with every package gets all 18 entries", async () => {
  const release = new FakeRelease();
  release.putSigned(...EVERYTHING);
  const result = await write(release);

  assert.equal(result.ok, true);
  assert.equal(result.outcome, "written");
  assert.deepEqual(result.missing, []);
  assert.deepEqual(release.keys(), ALL_KEYS);
  const manifest = release.manifest()!;
  assert.equal(manifest.version, VERSION);
  assert.equal(manifest.notes, `DanyWhere ${VERSION}`);
  assert.equal(manifest.pub_date, "2026-12-06T16:00:00Z");
  // the signature as the file has it, without its line end
  assert.deepEqual(manifest.platforms["linux-x86_64-deb"], {
    signature: `signature of DanyWhere_${VERSION}_amd64.deb`,
    url: `${BASE}DanyWhere_${VERSION}_amd64.deb`,
  });
  // the key without a package kind is what an app falls back to: as the
  // releases so far had it, the AppImage on Linux and the MSI on Windows
  const named = (key: string) => manifest.platforms[key].url.slice(BASE.length);
  assert.equal(named("linux-x86_64"), `DanyWhere_${VERSION}_amd64.AppImage`);
  assert.equal(named("linux-aarch64"), `DanyWhere_${VERSION}_aarch64.AppImage`);
  assert.equal(named("windows-x86_64"), `DanyWhere_${VERSION}_x64_en-US.msi`);
  assert.equal(
    named("windows-aarch64"),
    `DanyWhere_${VERSION}_arm64_en-US.msi`,
  );
  assert.equal(named("darwin-aarch64"), MAC_ARM[0]);
  assert.equal(named("darwin-x86_64-app"), MAC_INTEL[0]);
});

test("a second run finds nothing to change and writes nothing", async () => {
  const release = new FakeRelease();
  release.putSigned(...EVERYTHING);
  await write(release);
  release.manifestChanges = [];

  const port = release.port();
  const result = await writeLatestJson(port, options());
  assert.equal(result.ok, true);
  assert.equal(result.outcome, "unchanged");
  assert.deepEqual(release.manifestChanges, []);
  assert.equal(port.calls.includes("remove"), false);
  assert.equal(port.calls.includes("add"), false);
});

test("only the Apple silicon files: publishable with its two entries", async () => {
  const release = new FakeRelease();
  release.put(`DanyWhere_${VERSION}_aarch64.dmg`);
  release.putSigned(...MAC_ARM);
  const result = await write(release, { require: ["darwin-aarch64"] });

  assert.equal(result.ok, true);
  assert.deepEqual(release.keys(), ["darwin-aarch64", "darwin-aarch64-app"]);
  assert.equal(result.missing.length, 16);
});

test("an entry needs the package and its signature, both uploaded", async () => {
  const release = new FakeRelease();
  release.putSigned(...MAC_ARM);
  // a signature whose package is not there yet, a package without one, and
  // an upload still running
  release.put(`${LINUX_X64_DEB[0]}.sig`, "early signature");
  release.put(WINDOWS_X64[0]);
  release.put(WINDOWS_X64[1]);
  release.put(`${WINDOWS_X64[1]}.sig`, "half a signature", "starter");
  await write(release);

  assert.deepEqual(release.keys(), ["darwin-aarch64", "darwin-aarch64-app"]);
});

test("the fallback key takes what is there, in the order of preference", async () => {
  const release = new FakeRelease();
  release.putSigned(...LINUX_X64_DEB, WINDOWS_X64[1]);
  await write(release);
  const named = (key: string) =>
    release.manifest()!.platforms[key].url.slice(BASE.length);
  assert.equal(named("linux-x86_64"), LINUX_X64_DEB[0]);
  assert.equal(named("windows-x86_64"), WINDOWS_X64[1]);

  // the other Linux job and the MSI arrive: the fallback moves to them
  release.putSigned(...LINUX_X64_REST, WINDOWS_X64[0]);
  await write(release);
  assert.equal(named("linux-x86_64"), LINUX_X64_REST[0]);
  assert.equal(named("windows-x86_64"), WINDOWS_X64[0]);
  assert.equal(named("linux-x86_64-deb"), LINUX_X64_DEB[0]);
});

test("an entry whose package is gone leaves the list", async () => {
  const release = new FakeRelease();
  release.putSigned(...MAC_ARM, ...MAC_INTEL);
  await write(release);
  release.drop(MAC_INTEL[0]);
  release.drop(`${MAC_INTEL[0]}.sig`);
  const result = await write(release);

  assert.equal(result.outcome, "written");
  assert.deepEqual(release.keys(), ["darwin-aarch64", "darwin-aarch64-app"]);
});

test("a list of another version, or an unreadable one, is replaced", async () => {
  for (const old of [
    JSON.stringify({ version: "0.9.2", platforms: { "darwin-aarch64": {} } }),
    "not json",
  ]) {
    const release = new FakeRelease();
    release.putSigned(...MAC_ARM);
    release.put(MANIFEST, old);
    const result = await write(release);
    assert.equal(result.outcome, "written");
    assert.equal(release.manifest()!.version, VERSION);
    assert.deepEqual(release.keys(), ["darwin-aarch64", "darwin-aarch64-app"]);
  }
});

test("a re-signed package gets its new signature", async () => {
  const release = new FakeRelease();
  release.putSigned(...MAC_ARM);
  await write(release);
  release.put(`${MAC_ARM[0]}.sig`, "second signature");
  await write(release);
  assert.equal(
    release.manifest()!.platforms["darwin-aarch64"].signature,
    "second signature",
  );
});

// --- several writers, and packages arriving meanwhile -----------------------

test("two runs at once: the one that comes second starts over, nothing is lost", async () => {
  // The CI's packages are in and listed; the Mac's run and the CI's run both
  // read that state. The CI's run finishes while the Mac's is about to
  // replace the list it read.
  const release = new FakeRelease();
  release.putSigned(...WINDOWS_X64);
  await write(release);
  release.putSigned(...MAC_ARM);

  let other: Promise<unknown> | null = null;
  const result = await write(release, {}, async (operation, count) => {
    if (operation === "remove" && count === 1) {
      release.putSigned(...LINUX_X64_DEB);
      other = write(release);
      await other;
    }
  });

  assert.notEqual(other, null);
  assert.equal(result.ok, true);
  assert.deepEqual(release.keys(), [
    "darwin-aarch64",
    "darwin-aarch64-app",
    "linux-x86_64",
    "linux-x86_64-deb",
    "windows-x86_64",
    "windows-x86_64-msi",
    "windows-x86_64-nsis",
  ]);
});

test("the other run uploads its list first: this one starts over", async () => {
  const release = new FakeRelease();
  release.putSigned(...MAC_ARM);
  const result = await write(release, {}, async (operation, count) => {
    if (operation === "add" && count === 1) {
      release.putSigned(...WINDOWS_ARM);
      await write(release);
    }
  });

  assert.equal(result.ok, true);
  assert.deepEqual(release.keys(), [
    "darwin-aarch64",
    "darwin-aarch64-app",
    "windows-aarch64",
    "windows-aarch64-msi",
    "windows-aarch64-nsis",
  ]);
});

test("both removed the old list: one uploads, the other starts over", async () => {
  const release = new FakeRelease();
  release.putSigned(...MAC_ARM);
  await write(release);
  release.putSigned(...MAC_INTEL);

  // the second writer removes the same list a moment earlier and is still
  // uploading when this one wants to remove it
  const result = await write(release, {}, async (operation, count) => {
    if (operation === "remove" && count === 1) {
      const current = release.stored.find((a) => a.name === MANIFEST)!;
      release.stored = release.stored.filter((a) => a !== current);
      release.putSigned(...LINUX_ARM);
    }
  });

  assert.equal(result.ok, true);
  assert.equal(release.keys().length, 4 + 4);
});

test("packages that arrive while a run writes are in the list when it ends", async () => {
  // No other writer helps here: the run itself reads the release once more
  // after it has written.
  const release = new FakeRelease();
  release.putSigned(...MAC_ARM);
  const result = await write(release, {}, (operation, count) => {
    if (operation === "add" && count === 1) release.putSigned(...LINUX_ARM);
  });

  assert.equal(result.ok, true);
  assert.equal(result.writes, 2);
  assert.deepEqual(release.keys(), [
    "darwin-aarch64",
    "darwin-aarch64-app",
    "linux-aarch64",
    "linux-aarch64-appimage",
    "linux-aarch64-deb",
    "linux-aarch64-rpm",
  ]);
});

test("every order of two runs and an arriving package ends with every entry", async () => {
  // Each writer's calls are the moments at which the other writer, or a
  // platform's upload followed by its own run, can come in between.
  const moments: [Operation, number][] = [
    ["assets", 1],
    ["read", 1],
    ["read", 2],
    ["remove", 1],
    ["add", 1],
    ["assets", 2],
    ["read", 3],
  ];
  for (const [operation, count] of moments) {
    for (const arriving of [LINUX_X64_DEB, MAC_INTEL, []]) {
      const release = new FakeRelease();
      release.putSigned(...WINDOWS_X64);
      await write(release);
      release.putSigned(...MAC_ARM);

      let happened = false;
      const result = await write(release, {}, async (op, n) => {
        if (happened || op !== operation || n !== count) return;
        happened = true;
        release.putSigned(...arriving);
        await write(release);
      });

      const expected = Object.entries(platformAssets(VERSION))
        .filter(([, names]) =>
          names.some((name) =>
            [...WINDOWS_X64, ...MAC_ARM, ...arriving].includes(name),
          ),
        )
        .map(([key]) => key)
        .sort();
      const where = `${operation} ${count}, arriving ${arriving.join(" ") || "nothing"}`;
      assert.equal(result.ok, true, where);
      assert.deepEqual(release.keys(), expected, where);
    }
  }
});

test("a list whose upload is still running is waited for, not removed", async () => {
  const release = new FakeRelease();
  release.putSigned(...MAC_ARM);
  release.put(MANIFEST, "", "starter");
  let pauses = 0;
  const result = await write(release, {
    pause: async () => {
      pauses++;
      // the other writer's upload completes
      if (pauses === 1) {
        const done = new FakeRelease();
        done.putSigned(...MAC_ARM);
        await write(done);
        release.put(MANIFEST, JSON.stringify(done.manifest()));
      }
    },
  });

  assert.equal(result.ok, true);
  assert.equal(result.outcome, "unchanged");
  assert.deepEqual(release.manifestChanges, []);
});

test("a list whose upload broke off is replaced after a wait", async () => {
  const release = new FakeRelease();
  release.putSigned(...MAC_ARM);
  release.put(MANIFEST, "", "starter");
  let pauses = 0;
  const result = await write(release, {
    pause: async () => {
      pauses++;
    },
  });

  assert.equal(result.ok, true);
  assert.equal(result.outcome, "written");
  assert.ok(pauses >= 2, `waited ${pauses} times`);
  assert.deepEqual(release.keys(), ["darwin-aarch64", "darwin-aarch64-app"]);
});

test("a run that never gets through gives up and says so", async () => {
  const release = new FakeRelease();
  release.putSigned(...MAC_ARM);
  let turn = 0;
  // someone replaces the list before each of this run's uploads
  const result = await write(release, { attempts: 5 }, (operation) => {
    if (operation === "add") {
      release.put(
        MANIFEST,
        `{"version":"${VERSION}","platforms":{},"n":${turn++}}`,
      );
    }
  });

  assert.equal(result.ok, false);
  assert.equal(result.outcome, "gave-up");
});

// --- what a run reports ------------------------------------------------------

test("no signature at all: nothing is written", async () => {
  const release = new FakeRelease();
  release.put(`DanyWhere_${VERSION}_aarch64.dmg`);
  const result = await write(release);

  assert.equal(result.ok, false);
  assert.equal(result.outcome, "no-signatures");
  assert.equal(release.manifest(), null);
});

test("a required platform that is missing fails the run, after writing the rest", async () => {
  const release = new FakeRelease();
  release.putSigned(...WINDOWS_X64, ...LINUX_X64_REST);
  const result = await write(release, { require: ["windows-", "linux-"] });

  assert.equal(result.ok, false);
  assert.equal(result.outcome, "written");
  assert.deepEqual(result.required, [
    "linux-aarch64",
    "linux-aarch64-appimage",
    "linux-aarch64-deb",
    "linux-aarch64-rpm",
    "linux-x86_64-deb",
    "windows-aarch64",
    "windows-aarch64-msi",
    "windows-aarch64-nsis",
  ]);
  assert.equal(release.keys().length, 3 + 3);

  await assert.rejects(
    write(release, { require: ["windows-arm"] }),
    /names no platform/,
  );
});

test("a signature that belongs to no platform is reported", async () => {
  const release = new FakeRelease();
  release.putSigned(...MAC_ARM, "DanyWhere_0.9.2_aarch64.app.tar.gz");
  const result = await write(release);

  assert.equal(result.ok, false);
  assert.deepEqual(result.strangers, [
    "DanyWhere_0.9.2_aarch64.app.tar.gz.sig",
  ]);
  assert.deepEqual(release.keys(), ["darwin-aarch64", "darwin-aarch64-app"]);
});

test("--check reads only", async () => {
  const release = new FakeRelease();
  release.putSigned(...MAC_ARM);
  const port = release.port();
  const differs = await writeLatestJson(port, options({ check: true }));
  assert.equal(differs.ok, false);
  assert.equal(differs.outcome, "differs");
  assert.equal(release.manifest(), null);
  assert.deepEqual(
    port.calls.filter((c) => c === "remove" || c === "add"),
    [],
  );

  await write(release);
  const same = await write(release, { check: true });
  assert.equal(same.ok, true);
  assert.equal(same.outcome, "unchanged");
});

let failed = 0;
for (const [name, body] of tests) {
  try {
    await body();
  } catch (error) {
    failed++;
    console.error(
      `FAIL ${name}\n${String(error).split("\n").slice(0, 12).join("\n")}\n`,
    );
  }
}
if (failed > 0) {
  console.error(`latest-json: ${failed} of ${tests.length} checks failed`);
  process.exit(1);
}
console.log(`latest-json: all ${tests.length} checks passed`);
