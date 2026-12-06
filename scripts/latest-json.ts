// scripts/latest-json.ts — The one writer of a release's latest.json
//
// latest.json is the list an installed DanyWhere reads to find an update: one
// entry per platform, with the address of the package and its signature. A
// platform missing from it gets no update, so nothing may drop an entry.
//
// Until 0.9.2 every writer kept its own copy of the truth. Each CI job
// (tauri-action) and the local macOS upload read the list, added their own
// entries, deleted the file and uploaded it again. Two of them at the same
// moment each uploaded what they had read, and the later one took the
// earlier one's entries away; 0.9.2 lost three entries like that.
//
// This script is the only writer now, and it keeps no copy: every run builds
// the whole list again from what the release holds. A platform is in the
// list exactly when its package and the package's `.sig` are both uploaded.
// Whoever uploads packages runs it afterwards: the release workflow in a
// last job after all platform jobs, the local macOS upload after each
// architecture. It can run any number of times, at any moment, also by hand.
//
// Two runs at the same moment are safe without a lock, because GitHub
// refuses both steps of a replacement to the one who comes second: an asset
// is deleted by its id, which only one run can do, and a second asset of the
// same name is refused. A run that is refused starts over and reads the
// release again. After it has written, a run reads the release once more and
// ends only when the list it finds is the one the signatures give, so
// packages that arrived meanwhile are in it.
//
// For a moment between deleting and uploading, the release has no
// latest.json (as before); an app that looks for an update in that second
// finds none and looks again later.
//
// Run with:
//   bun scripts/latest-json.ts --repo <owner/repo> --tag <tag> --version <version>
//       [--release-id <id>] [--require <platform or prefix>]... [--check]
//
//   --release-id  the release by its id (the CI knows it); else the one
//                 release, draft or published, whose tag is <tag>
//   --require     fail when a platform is missing afterwards; a prefix such
//                 as `windows-` or `darwin-aarch64` names all that start so
//   --check       read only: fail when the list differs from the signatures
//
// It talks to GitHub through `gh` (DANYWHERE_GH names another binary), which
// needs a token that may write the release's assets (`contents: write`).

import { mkdtempSync, rmSync, writeFileSync } from "fs";
import { tmpdir } from "os";
import { join } from "path";

export const MANIFEST = "latest.json";

export type Asset = { id: number; name: string; state: string };
export type Entry = { signature: string; url: string };
export type Platforms = Record<string, Entry>;

/** A release's assets, as much of GitHub as the writer needs. */
export interface ReleasePort {
  assets(): Promise<Asset[]>;
  /** The asset's text, or null when the asset is gone. */
  read(asset: Asset): Promise<string | null>;
  /** Deletes exactly this asset; "gone" when someone else already did. */
  remove(asset: Asset): Promise<"removed" | "gone">;
  /** Uploads a new asset; "exists" when the release has one of that name. */
  add(name: string, content: string): Promise<"added" | "exists">;
}

export type WriteOptions = {
  repo: string;
  tag: string;
  version: string;
  /** Read only. */
  check?: boolean;
  /** Platforms, or prefixes of them, that must be in the list afterwards. */
  require?: string[];
  /** How many times a run reads the release before it gives up. */
  attempts?: number;
  now?: () => Date;
  /** Waits before the next attempt (a random moment, so two runs that got
   * in each other's way don't meet again). */
  pause?: (attempt: number) => Promise<void>;
  log?: (line: string) => void;
};

export type WriteResult = {
  /** The list is as the signatures give it, nothing required is missing and
   * every signature belongs to a platform. */
  ok: boolean;
  outcome: "written" | "unchanged" | "differs" | "no-signatures" | "gave-up";
  platforms: Platforms;
  /** Platforms without an entry. */
  missing: string[];
  /** Those of `missing` that `require` asked for. */
  required: string[];
  /** `.sig` files that belong to no platform of this version. */
  strangers: string[];
  writes: number;
};

/** Updater platform → the packages that can serve it, the preferred first.
 *
 * A key with a package kind (`-deb`, `-msi`, …) is what an installed app
 * asks for; the key without one is its fallback, and gets the AppImage on
 * Linux and the MSI on Windows when they are there, as tauri-action chose
 * for every release so far. The names are the ones the builds give their
 * packages (`productName`, version and architecture in `tauri.conf.json`'s
 * and the bundlers' spelling). */
export function platformAssets(version: string): Record<string, string[]> {
  const v = version;
  return {
    "darwin-aarch64": [`DanyWhere_${v}_aarch64.app.tar.gz`],
    "darwin-aarch64-app": [`DanyWhere_${v}_aarch64.app.tar.gz`],
    "darwin-x86_64": [`DanyWhere_${v}_x64.app.tar.gz`],
    "darwin-x86_64-app": [`DanyWhere_${v}_x64.app.tar.gz`],
    "linux-aarch64": [
      `DanyWhere_${v}_aarch64.AppImage`,
      `DanyWhere_${v}_arm64.deb`,
      `DanyWhere-${v}-1.aarch64.rpm`,
    ],
    "linux-aarch64-appimage": [`DanyWhere_${v}_aarch64.AppImage`],
    "linux-aarch64-deb": [`DanyWhere_${v}_arm64.deb`],
    "linux-aarch64-rpm": [`DanyWhere-${v}-1.aarch64.rpm`],
    "linux-x86_64": [
      `DanyWhere_${v}_amd64.AppImage`,
      `DanyWhere_${v}_amd64.deb`,
      `DanyWhere-${v}-1.x86_64.rpm`,
    ],
    "linux-x86_64-appimage": [`DanyWhere_${v}_amd64.AppImage`],
    "linux-x86_64-deb": [`DanyWhere_${v}_amd64.deb`],
    "linux-x86_64-rpm": [`DanyWhere-${v}-1.x86_64.rpm`],
    "windows-aarch64": [
      `DanyWhere_${v}_arm64_en-US.msi`,
      `DanyWhere_${v}_arm64-setup.exe`,
    ],
    "windows-aarch64-msi": [`DanyWhere_${v}_arm64_en-US.msi`],
    "windows-aarch64-nsis": [`DanyWhere_${v}_arm64-setup.exe`],
    "windows-x86_64": [
      `DanyWhere_${v}_x64_en-US.msi`,
      `DanyWhere_${v}_x64-setup.exe`,
    ],
    "windows-x86_64-msi": [`DanyWhere_${v}_x64_en-US.msi`],
    "windows-x86_64-nsis": [`DanyWhere_${v}_x64-setup.exe`],
  };
}

const UPLOADED = "uploaded";

/** How many times a run waits for a latest.json whose upload has not
 * finished before it takes the upload for broken and replaces the file. */
const PATIENCE = 2;

/** The entries the uploaded packages and signatures give, and the
 * signatures that belong to no platform. `signatures` has each `.sig`
 * asset's text by the asset's id. */
function entriesFrom(
  options: WriteOptions,
  assets: Asset[],
  signatures: Map<number, string>,
): { platforms: Platforms; strangers: string[] } {
  const table = platformAssets(options.version);
  const uploaded = new Map(
    assets
      .filter((asset) => asset.state === UPLOADED)
      .map((asset) => [asset.name, asset]),
  );
  const platforms: Platforms = {};
  for (const [key, names] of Object.entries(table)) {
    for (const name of names) {
      const signature = uploaded.get(`${name}.sig`);
      if (!uploaded.has(name) || !signature) continue;
      const text = signatures.get(signature.id);
      if (text === undefined) continue;
      platforms[key] = {
        signature: text.trim(),
        url: `https://github.com/${options.repo}/releases/download/${options.tag}/${name}`,
      };
      break;
    }
  }
  const known = new Set(Object.values(table).flat());
  const strangers = [...uploaded.keys()]
    .filter((name) => name.endsWith(".sig") && !known.has(name.slice(0, -4)))
    .sort();
  return { platforms, strangers };
}

/** Whether `text` is a list of this version with exactly these entries. */
function isListOf(text: string, version: string, platforms: Platforms) {
  let found: { version?: unknown; platforms?: unknown };
  try {
    found = JSON.parse(text);
  } catch {
    return false;
  }
  if (typeof found !== "object" || found === null) return false;
  if (found.version !== version) return false;
  const have = found.platforms;
  if (typeof have !== "object" || have === null) return false;
  const entries = have as Record<string, Partial<Entry> | null>;
  const keys = Object.keys(platforms);
  return (
    Object.keys(entries).length === keys.length &&
    keys.every(
      (key) =>
        entries[key]?.signature === platforms[key].signature &&
        entries[key]?.url === platforms[key].url,
    )
  );
}

/** The platforms `require` names: each word a platform or a prefix of
 * some. A word that names none is a slip, not an empty wish. */
function requiredPlatforms(version: string, require: string[]): string[] {
  const all = Object.keys(platformAssets(version));
  const named = new Set<string>();
  for (const word of require) {
    const matching = all.filter((key) => key.startsWith(word));
    if (matching.length === 0) {
      throw new Error(
        `--require ${word} names no platform (${all.join(", ")})`,
      );
    }
    for (const key of matching) named.add(key);
  }
  return [...named];
}

/** Makes the release's latest.json say what its signatures say. */
export async function writeLatestJson(
  port: ReleasePort,
  options: WriteOptions,
): Promise<WriteResult> {
  const { version } = options;
  const attempts = options.attempts ?? 10;
  const now = options.now ?? (() => new Date());
  const log = options.log ?? (() => {});
  const pause =
    options.pause ??
    (() =>
      new Promise<void>((r) => setTimeout(r, 1000 + Math.random() * 2000)));
  const required = requiredPlatforms(version, options.require ?? []);

  const signatures = new Map<number, string>();
  let platforms: Platforms = {};
  let strangers: string[] = [];
  let writes = 0;
  let waited = 0;

  const finish = (outcome: WriteResult["outcome"]): WriteResult => {
    const missing = Object.keys(platformAssets(version)).filter(
      (key) => !(key in platforms),
    );
    const stillRequired = required
      .filter((key) => missing.includes(key))
      .sort();
    return {
      ok:
        (outcome === "written" || outcome === "unchanged") &&
        stillRequired.length === 0 &&
        strangers.length === 0,
      outcome,
      platforms,
      missing,
      required: stillRequired,
      strangers,
      writes,
    };
  };

  attempt: for (let attempt = 1; attempt <= attempts; attempt++) {
    const assets = await port.assets();
    for (const asset of assets) {
      if (!asset.name.endsWith(".sig") || asset.state !== UPLOADED) continue;
      if (signatures.has(asset.id)) continue;
      const text = await port.read(asset);
      if (text === null) {
        log(
          `${asset.name} went away while it was read; reading the release again`,
        );
        await pause(attempt);
        continue attempt;
      }
      signatures.set(asset.id, text);
    }
    ({ platforms, strangers } = entriesFrom(options, assets, signatures));

    const current = assets.find((asset) => asset.name === MANIFEST);
    if (current && current.state !== UPLOADED && waited < PATIENCE) {
      // Another run is uploading its list right now, or an upload broke off
      // and left this behind. Wait for the first; after that take it for
      // the second and replace it below.
      waited++;
      log(`${MANIFEST} is still being uploaded (${current.state}); waiting`);
      await pause(attempt);
      continue;
    }
    if (current && current.state === UPLOADED) {
      const text = await port.read(current);
      if (text === null) {
        log(
          `${MANIFEST} was replaced while it was read; reading the release again`,
        );
        await pause(attempt);
        continue;
      }
      if (isListOf(text, version, platforms)) {
        return finish(writes > 0 ? "written" : "unchanged");
      }
    }
    if (Object.keys(platforms).length === 0) return finish("no-signatures");
    if (options.check) return finish("differs");

    if (current && (await port.remove(current)) === "gone") {
      log(`another run replaced ${MANIFEST} first; reading the release again`);
      await pause(attempt);
      continue;
    }
    const text =
      JSON.stringify(
        {
          version,
          notes: `DanyWhere ${version}`,
          pub_date: now()
            .toISOString()
            .replace(/\.\d+Z$/, "Z"),
          platforms,
        },
        null,
        2,
      ) + "\n";
    if ((await port.add(MANIFEST, text)) === "exists") {
      log(`another run uploaded ${MANIFEST} first; reading the release again`);
      await pause(attempt);
      continue;
    }
    writes++;
    log(`uploaded ${MANIFEST} with ${Object.keys(platforms).length} entries`);
    // The next round reads the release again and ends when it finds this
    // list, or writes once more when packages arrived meanwhile.
  }
  return finish("gave-up");
}

// --- GitHub, through gh ------------------------------------------------------

type Ran = { code: number; stdout: string; stderr: string };

async function run(gh: string, args: string[]): Promise<Ran> {
  const child = Bun.spawn([gh, ...args], { stdout: "pipe", stderr: "pipe" });
  const [stdout, stderr, code] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);
  return { code, stdout, stderr };
}

const failure = (what: string, ran: Ran) =>
  new Error(
    `${what} failed (gh exit ${ran.code}): ${(ran.stderr || ran.stdout).trim()}`,
  );

/** Runs a call again when it fails for a reason that may pass (the network,
 * GitHub's 5xx), up to three times; `settled` says which answers are final. */
async function patiently(
  gh: string,
  args: string[],
  settled: (ran: Ran) => boolean = () => false,
): Promise<Ran> {
  let ran = await run(gh, args);
  for (let again = 1; again < 3 && ran.code !== 0 && !settled(ran); again++) {
    await new Promise((r) => setTimeout(r, 1500 * again));
    ran = await run(gh, args);
  }
  return ran;
}

const isNotFound = (ran: Ran) => ran.code !== 0 && /HTTP 404/.test(ran.stderr);
const isNameTaken = (ran: Ran) =>
  ran.code !== 0 && /already_exists/.test(ran.stdout + ran.stderr);

/** Every page of a list endpoint. */
async function pages<T>(gh: string, path: string): Promise<T[]> {
  const all: T[] = [];
  for (let page = 1; ; page++) {
    const ran = await patiently(gh, [
      "api",
      `${path}?per_page=100&page=${page}`,
    ]);
    if (ran.code !== 0) throw failure(`Listing ${path}`, ran);
    const items = JSON.parse(ran.stdout) as T[];
    all.push(...items);
    if (items.length < 100) return all;
  }
}

type GitHubRelease = { id: number; tag_name: string; draft: boolean };

/** The release to write to: the one with this id, or the only one whose
 * tag is `tag` (a draft has no tag yet, only the name of the one it will
 * get, so GitHub's lookup by tag does not find it). */
export async function findRelease(
  gh: string,
  repo: string,
  tag: string,
  id?: number,
): Promise<GitHubRelease> {
  if (id !== undefined) {
    const ran = await patiently(
      gh,
      ["api", `repos/${repo}/releases/${id}`],
      isNotFound,
    );
    if (ran.code !== 0) throw failure(`Reading release ${id}`, ran);
    const release = JSON.parse(ran.stdout) as GitHubRelease;
    if (release.tag_name !== tag) {
      throw new Error(`Release ${id} is ${release.tag_name}, not ${tag}`);
    }
    return release;
  }
  // A draft made a moment ago can be missing from the list for a second
  // (seen 2026-12-06), so "none" is asked again before it counts.
  let matching: GitHubRelease[] = [];
  for (let look = 1; look <= 4 && matching.length === 0; look++) {
    if (look > 1) await new Promise((r) => setTimeout(r, 2000));
    const releases = await pages<GitHubRelease>(gh, `repos/${repo}/releases`);
    matching = releases.filter((release) => release.tag_name === tag);
  }
  if (matching.length !== 1) {
    throw new Error(
      `${matching.length} releases of ${repo} have the tag ${tag}; expected one (with a token that only reads, drafts are not listed)`,
    );
  }
  return matching[0];
}

/** A release's assets through `gh api`. */
export function ghRelease(
  gh: string,
  repo: string,
  releaseId: number,
): ReleasePort {
  return {
    assets: () =>
      pages<Asset>(gh, `repos/${repo}/releases/${releaseId}/assets`),

    read: async (asset) => {
      const ran = await patiently(
        gh,
        [
          "api",
          `repos/${repo}/releases/assets/${asset.id}`,
          "-H",
          "Accept: application/octet-stream",
        ],
        isNotFound,
      );
      if (isNotFound(ran)) return null;
      if (ran.code !== 0) throw failure(`Reading ${asset.name}`, ran);
      return ran.stdout;
    },

    remove: async (asset) => {
      const ran = await patiently(
        gh,
        ["api", "-X", "DELETE", `repos/${repo}/releases/assets/${asset.id}`],
        isNotFound,
      );
      if (isNotFound(ran)) return "gone";
      if (ran.code !== 0) throw failure(`Deleting ${asset.name}`, ran);
      return "removed";
    },

    add: async (name, content) => {
      const folder = mkdtempSync(join(tmpdir(), "latest-json-"));
      try {
        const file = join(folder, name);
        writeFileSync(file, content);
        const ran = await patiently(
          gh,
          [
            "api",
            "-X",
            "POST",
            `https://uploads.github.com/repos/${repo}/releases/${releaseId}/assets?name=${encodeURIComponent(name)}`,
            "-H",
            "Content-Type: application/json",
            "--input",
            file,
          ],
          isNameTaken,
        );
        if (isNameTaken(ran)) return "exists";
        if (ran.code !== 0) throw failure(`Uploading ${name}`, ran);
        return "added";
      } finally {
        rmSync(folder, { recursive: true, force: true });
      }
    },
  };
}

// --- command line ------------------------------------------------------------

const USAGE =
  "usage: bun scripts/latest-json.ts --repo <owner/repo> --tag <tag> --version <version> [--release-id <id>] [--require <platform or prefix>]... [--check]";

function usage(why: string): never {
  console.error(`${why}\n${USAGE}`);
  process.exit(2);
}

async function main() {
  const args = process.argv.slice(2);
  const values: Record<string, string> = {};
  const require: string[] = [];
  let check = false;
  for (let i = 0; i < args.length; i++) {
    const arg = args[i];
    if (arg === "--check") {
      check = true;
    } else if (
      ["--repo", "--tag", "--version", "--release-id", "--require"].includes(
        arg,
      )
    ) {
      const value = args[++i];
      if (value === undefined || value === "") usage(`${arg} needs a value`);
      if (arg === "--require") require.push(value);
      else values[arg.slice(2)] = value;
    } else {
      usage(`unknown argument ${arg}`);
    }
  }
  const { repo, tag, version } = values;
  if (!repo || !tag || !version)
    usage("--repo, --tag and --version are needed");
  const id = values["release-id"];
  if (id !== undefined && !/^\d+$/.test(id))
    usage("--release-id must be a number");

  const gh = process.env.DANYWHERE_GH || "gh";
  const release = await findRelease(
    gh,
    repo,
    tag,
    id === undefined ? undefined : Number(id),
  );
  const result = await writeLatestJson(ghRelease(gh, repo, release.id), {
    repo,
    tag,
    version,
    check,
    require,
    log: (line) => console.log(`  ${line}`),
  });

  const table = platformAssets(version);
  const count = Object.keys(result.platforms).length;
  const total = Object.keys(table).length;
  const what = {
    written: "written",
    unchanged: "unchanged, it already says what the signatures say",
    differs: "DIFFERS from the signatures (--check, nothing written)",
    "no-signatures": "NOT WRITTEN, the release has no package with a signature",
    "gave-up": "NOT SETTLED, other runs kept replacing it; run this again",
  }[result.outcome];
  console.log(
    `${MANIFEST} of ${tag} (${release.draft ? "draft" : "published"}, release ${release.id}): ${what}`,
  );
  console.log(`entries: ${count} of ${total}`);
  for (const [key, entry] of Object.entries(result.platforms)) {
    console.log(`  ${key.padEnd(24)} ${entry.url.split("/").pop()}`);
  }
  const notRequired = result.missing.filter(
    (key) => !result.required.includes(key),
  );
  if (notRequired.length > 0) {
    console.log(`not in the release yet: ${notRequired.join(", ")}`);
  }
  for (const key of result.required) {
    console.log(
      `MISSING: ${key} (required; no ${table[key].join(" or ")} with its .sig)`,
    );
  }
  for (const name of result.strangers) {
    console.log(
      `UNKNOWN SIGNATURE: ${name} belongs to no platform of ${version}`,
    );
  }
  process.exit(result.ok ? 0 : 1);
}

if (import.meta.main) {
  try {
    await main();
  } catch (error) {
    // GitHub not reachable, no such release, a slip in the arguments: say
    // it in one line; nothing more was changed than the lines above say.
    console.error(
      `latest-json: ${error instanceof Error ? error.message : String(error)}`,
    );
    process.exit(1);
  }
}
