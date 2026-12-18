// Standalone check of scripts/update-try.ts. Run with:
//   bun scripts/update-try.test.ts
// It makes a throwaway key, signs a made-up package and serves it on
// 127.0.0.1 in each mode; nothing leaves this computer.
import assert from "node:assert";
import { mkdtempSync, rmSync, writeFileSync } from "fs";
import { tmpdir } from "os";
import { join } from "path";
import { latestJson, serve, targetOf, throwawayKey } from "./update-try";

let passed = 0;
const check = async (name: string, body: () => Promise<void> | void) => {
  await body();
  passed += 1;
  console.log(`ok - ${name}`);
};

/** The key id of a minisign key or signature, as tauri's files hold them. */
const keyId = (base64: string) => {
  const lines = Buffer.from(base64, "base64").toString("utf8").split("\n");
  return Buffer.from(lines[1], "base64").subarray(2, 10).toString("hex");
};

await check("each package's file name gives its entry of latest.json", () => {
  const cases: [string, string, string | null][] = [
    ["DanyWhere_0.11.0_amd64.AppImage", "x64", "linux-x86_64-appimage"],
    ["DanyWhere_0.11.0_arm64.deb", "arm64", "linux-aarch64-deb"],
    ["DanyWhere-0.11.0-1.x86_64.rpm", "x64", "linux-x86_64-rpm"],
    ["DanyWhere_0.11.0_aarch64.app.tar.gz", "arm64", "darwin-aarch64-app"],
    ["DanyWhere_0.11.0_x64-setup.exe", "x64", "windows-x86_64-nsis"],
    ["DanyWhere_0.11.0_x64_en-US.msi", "x64", "windows-x86_64-msi"],
    ["DanyWhere.dmg", "arm64", null],
  ];
  for (const [file, arch, target] of cases) {
    assert.equal(targetOf(file, arch), target, file);
  }
});

const dir = mkdtempSync(join(tmpdir(), "update-try-test-"));
try {
  const key = throwawayKey(dir);
  const bytes = new Uint8Array(300 * 1024).map((_, i) => i % 251);
  const pkg = join(dir, "DanyWhere_99.0.0_amd64.AppImage");
  writeFileSync(pkg, bytes);
  const signature = key.sign(pkg);

  await check("the throwaway key signs the package with its own id", () => {
    assert.match(
      Buffer.from(key.pubkey, "base64").toString("utf8"),
      /^untrusted comment: minisign public key/,
    );
    assert.equal(keyId(signature), keyId(key.pubkey));
  });

  const latest = (base: string) =>
    latestJson("99.0.0", "linux-x86_64-appimage", `${base}/package`, signature);

  await check(
    "ok: latest.json names the package, which comes whole",
    async () => {
      const served = serve(bytes, latest, "ok");
      try {
        const json = (await (await fetch(served.url)).json()) as {
          version: string;
          platforms: Record<string, { url: string; signature: string }>;
        };
        assert.equal(json.version, "99.0.0");
        const entry = json.platforms["linux-x86_64-appimage"];
        assert.equal(entry.signature, signature);
        assert.match(entry.url, /^http:\/\/127\.0\.0\.1:\d+\/package$/);
        const got = new Uint8Array(
          await (await fetch(entry.url)).arrayBuffer(),
        );
        assert.deepEqual(got, bytes);
      } finally {
        served.stop();
      }
    },
  );

  await check("missing: the package answers 404", async () => {
    const served = serve(bytes, latest, "missing");
    try {
      const package_ = served.url.replace("latest.json", "package");
      assert.equal((await fetch(package_)).status, 404);
    } finally {
      served.stop();
    }
  });

  /** The package's address latest.json names in `mode`. */
  const packageUrl = async (served: { url: string }) => {
    const json = (await (await fetch(served.url)).json()) as {
      platforms: Record<string, { url: string }>;
    };
    return json.platforms["linux-x86_64-appimage"].url;
  };

  /** Reads `url` until its end or `within` ms: the bytes, and how it ended. */
  const readFor = async (url: string, within: number) => {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), within);
    let got = 0;
    let declared = -1;
    let ended: "whole" | "broken" | "still open" = "whole";
    try {
      const response = await fetch(url, { signal: controller.signal });
      declared = Number(response.headers.get("content-length"));
      const reader = response.body!.getReader();
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        got += value.byteLength;
      }
      if (got < declared) ended = "broken";
    } catch {
      ended = controller.signal.aborted ? "still open" : "broken";
    } finally {
      clearTimeout(timer);
    }
    return { got, declared, ended };
  };

  await check(
    "cut-off: the connection closes half-way, short of the size it named",
    async () => {
      const served = serve(bytes, latest, "cut-off");
      try {
        const begun = Date.now();
        const read = await readFor(await packageUrl(served), 10_000);
        assert.equal(read.ended, "broken");
        assert.equal(read.declared, bytes.length);
        assert.ok(read.got < bytes.length, `got ${read.got}`);
        assert.ok(Date.now() - begun < 5_000, "it ended at once");
      } finally {
        served.stop();
      }
    },
  );

  await check(
    "stalled: half the package, then nothing, the connection kept open",
    async () => {
      const served = serve(bytes, latest, "stalled");
      try {
        const read = await readFor(await packageUrl(served), 2_000);
        assert.equal(read.ended, "still open");
        assert.equal(read.got, Math.floor(bytes.length / 2));
      } finally {
        served.stop();
      }
    },
  );

  await check(
    "a mode asked at each request: missing first, then whole",
    async () => {
      let mode: "missing" | "ok" = "missing";
      const served = serve(bytes, latest, () => mode);
      try {
        const package_ = served.url.replace("latest.json", "package");
        assert.equal((await fetch(package_)).status, 404);
        mode = "ok";
        const got = new Uint8Array(await (await fetch(package_)).arrayBuffer());
        assert.deepEqual(got, bytes);
      } finally {
        served.stop();
      }
    },
  );

  await check(
    "slow: the package comes whole, a part a quarter second",
    async () => {
      const served = serve(bytes, latest, "slow");
      try {
        const package_ = served.url.replace("latest.json", "package");
        const start = Date.now();
        const got = new Uint8Array(await (await fetch(package_)).arrayBuffer());
        assert.deepEqual(got, bytes);
        assert.ok(Date.now() - start >= 750, "it took its time");
      } finally {
        served.stop();
      }
    },
  );
} finally {
  rmSync(dir, { recursive: true, force: true });
}

console.log(`update-try: ${passed} passed`);
