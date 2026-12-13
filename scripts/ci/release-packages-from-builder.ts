// scripts/ci/release-packages-from-builder.ts — Put a release's packages from
// a build machine of the maintainers' own into the release, past the
// maintainer's line
//
// The maintainers build a release's Linux and Windows packages on machines of
// their own (Linux ARM64 on a DGX Spark, Linux x64 on two Hetzner servers at
// once, Windows on an Azure machine). The updater key stays on the
// maintainer's Mac, so every package used to go down to that Mac to be
// signed and up again to GitHub: half a gigabyte each way over a home line,
// about twenty minutes per release. The signature Tauri's updater checks is a
// minisign signature over the package's BLAKE2b-512 hash ("prehashed"), so
// the Mac needs only that hash: it signs the hashes the build machine's
// manifest names, uploads the .sig files into the release, and starts
// .github/workflows/release-packages-from-builder.yml, whose steps this
// script is. The workflow fetches each package from the build machine, which
// serves them over HTTP for those minutes, and uploads it only once every
// package matches its size, its SHA-256 and the Mac's signature. No key and
// no account ever goes onto a build machine, and nothing that is not exactly
// what the Mac signed reaches the release: a package changed on the way
// fails the signature, whoever changed it.
//
// The steps, each a subcommand, in the order the workflow runs them:
//
//   plan     the inputs (env TAG, COMMIT, ASSETS, PLATFORMS,
//            REPLACE_PUBLISHED), checked strictly: tag, commit, every
//            package's address (http or https, a host and a port, a path of
//            safe characters without `..`), name, size and SHA-256, and the
//            names against the release commit's table of updater platforms
//            (platformAssets of its scripts/latest-json.ts): exactly the
//            packages of the platforms named, no more, no fewer.
//              plan --writer <latest-json.ts> --tauri-conf <file> --out <plan.json>
//   release  the release with the tag, draft or published: it must belong to
//            the release commit (its tag's commit, or a draft's target, as
//            the local upload tools hold it), hold every package's .sig, and,
//            published, hold none of the packages yet unless replace_published
//            says so (in a draft, a package of an earlier run is replaced).
//            Fetches the .sig files.
//              release --plan <plan.json> --repo <owner/repo> --sigs <dir> --out <state.json>
//   fetch    the packages, up to four at once, each refused past its size.
//              fetch --plan <plan.json> --dir <dir>
//   verify   every package: its size, its SHA-256, and the .sig against the
//            release commit's public key (key id, the signature over the
//            BLAKE2b-512 hash, the trusted comment's signature, the package's
//            release name in the trusted comment). Only prehashed signatures
//            ("ED", what Tauri writes) count.
//              verify --plan <plan.json> --tauri-conf <file> --packages <dir> --sigs <dir>
//   upload   deletes what is to be replaced, then uploads every package.
//              upload --plan <plan.json> --state <state.json> --repo <owner/repo> --packages <dir>
//
// The workflow then runs the release commit's scripts/latest-json.ts, the
// one writer of the updater's list, with --require for each platform.
//
// Exit 0, 1 when a check fails (every problem on standard error), 2 for a
// wrong call. Tests: scripts/ci/release-packages-from-builder.test.ts.

import { createHash, createPublicKey, verify } from "node:crypto";
import { mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

/** A package as the Mac names it: where the build machine serves it, its
 * name in the release, its size and its SHA-256. */
export type Asset = { url: string; name: string; size: number; sha256: string };
export type Plan = {
  tag: string;
  version: string;
  commit: string;
  platforms: string[];
  assets: Asset[];
  replacePublished: boolean;
};
export type ReleaseAsset = { id: number; name: string; state: string };
export type ReleaseInfo = {
  id: number;
  tag_name: string;
  draft: boolean;
  target_commitish: string;
  assets: ReleaseAsset[];
};
export type ReleaseState = {
  releaseId: number;
  /** Assets to delete before the upload: packages of an earlier run. */
  replaceIds: number[];
  problems: string[];
};

/** As much of GitHub as the steps need. */
export interface GitHubPort {
  releases(): Promise<ReleaseInfo[]>;
  /** The ref refs/tags/<tag>, or null when the tag does not exist. */
  tagRef(tag: string): Promise<{ type: string; sha: string } | null>;
  /** What an annotated tag points at. */
  tagObject(sha: string): Promise<{ type: string; sha: string }>;
  download(assetId: number, path: string): Promise<void>;
  deleteAsset(assetId: number): Promise<void>;
  upload(tag: string, files: string[]): Promise<void>;
}

const TAG = /^danywhere-v([0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?)$/;
const COMMIT = /^[0-9a-f]{40}$/;
const SHA256 = /^[0-9a-f]{64}$/;
/** A file name in the release: letters, digits and . _ + -, not starting
 * with a dot, without "..". */
const NAME = /^[A-Za-z0-9][A-Za-z0-9._+-]*$/;
const PLATFORM = /^(linux|windows|darwin)-(x86_64|aarch64)$/;
/** One part of an address's path. */
const SEGMENT = /^[A-Za-z0-9_~+-][A-Za-z0-9._~+-]*$/;
/** A DNS name, or an IPv4 address (which this matches as well). */
const HOST =
  /^(?=.{1,253}$)([A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?)(\.[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?)*$/;
const ADDRESS = /^(https?):\/\/([^/:@?#\s]+)(?::([0-9]{1,5}))?(\/[^?#\s]*)$/;
/** No package of DanyWhere's comes near this; a larger number is a slip. */
const MAX_SIZE = 4 * 1024 ** 3;

/** What is wrong with a package's address, or null. Checked by its text,
 * not by what a URL parser makes of it, so that what is checked is what curl
 * is handed. */
export function addressProblem(url: string): string | null {
  const match = ADDRESS.exec(url);
  if (!match)
    return "is no http or https address with a host and a path (no user, query or fragment)";
  const [, , host, port, path] = match;
  if (!HOST.test(host))
    return `has the host ${host}, which is no DNS name or IPv4 address`;
  if (port !== undefined && (Number(port) < 1 || Number(port) > 65535))
    return `has the port ${port}`;
  const segments = path.slice(1).split("/");
  if (segments.some((s) => !SEGMENT.test(s) || s.includes(".."))) {
    return 'has a path part that is empty, "..", or has characters other than letters, digits and . _ ~ + -';
  }
  return null;
}

/** The plan from the workflow's inputs; with problems, no plan. */
export function planFromInputs(
  inputs: {
    tag: string;
    commit: string;
    assets: string;
    platforms: string;
    replacePublished: string;
  },
  table: Record<string, string[]>,
  conf: { version: string },
): { plan?: Plan; problems: string[] } {
  const problems: string[] = [];
  const tag = TAG.exec(inputs.tag ?? "");
  if (!tag)
    problems.push(
      `tag ${JSON.stringify(inputs.tag)} is not danywhere-v<version>`,
    );
  const version = tag?.[1] ?? "";
  if (tag && conf.version !== version) {
    problems.push(
      `the release commit's src-tauri/tauri.conf.json says version ${conf.version}, the tag ${inputs.tag}`,
    );
  }
  if (!COMMIT.test(inputs.commit ?? ""))
    problems.push(
      `commit ${JSON.stringify(inputs.commit)} is not a full commit id (40 lower-case hex digits)`,
    );
  if (
    inputs.replacePublished !== "true" &&
    inputs.replacePublished !== "false"
  ) {
    problems.push(
      `replace_published ${JSON.stringify(inputs.replacePublished)} is neither true nor false`,
    );
  }

  const platforms = (inputs.platforms ?? "")
    .trim()
    .split(/\s+/)
    .filter(Boolean);
  if (platforms.length === 0) problems.push("platforms names no platform");
  const expected = new Map<string, string>();
  for (const platform of platforms) {
    const keys = Object.keys(table).filter(
      (key) => key === platform || key.startsWith(`${platform}-`),
    );
    if (!PLATFORM.test(platform) || !(platform in table)) {
      problems.push(
        `platform ${platform} is no updater platform the release commit's writer knows`,
      );
      continue;
    }
    for (const key of keys)
      for (const name of table[key]) expected.set(name, platform);
  }

  let raw: unknown;
  try {
    raw = JSON.parse(inputs.assets ?? "");
  } catch {
    problems.push("assets is no JSON");
  }
  const assets: Asset[] = [];
  if (raw !== undefined && !Array.isArray(raw))
    problems.push("assets is no JSON list");
  const seen = new Set<string>();
  for (const [index, item] of (Array.isArray(raw) ? raw : []).entries()) {
    const where = `assets[${index}]`;
    if (typeof item !== "object" || item === null) {
      problems.push(`${where} is no object`);
      continue;
    }
    const { url, name, size, sha256 } = item as Record<string, unknown>;
    const before = problems.length;
    if (typeof name !== "string" || !NAME.test(name) || name.includes("..")) {
      problems.push(
        `${where}: name ${JSON.stringify(name)} is no plain file name (letters, digits, . _ + -, no "/" or "..")`,
      );
    }
    if (typeof url !== "string") {
      problems.push(`${where}: url is missing`);
    } else {
      const why = addressProblem(url);
      if (why) problems.push(`${where}: url ${JSON.stringify(url)} ${why}`);
    }
    if (
      typeof size !== "number" ||
      !Number.isInteger(size) ||
      size < 1 ||
      size > MAX_SIZE
    ) {
      problems.push(
        `${where}: size ${JSON.stringify(size)} is no whole number of bytes between 1 and 4 GiB`,
      );
    }
    if (typeof sha256 !== "string" || !SHA256.test(sha256)) {
      problems.push(
        `${where}: sha256 ${JSON.stringify(sha256)} is not 64 lower-case hex digits`,
      );
    }
    if (problems.length > before) continue;
    const asset = { url, name, size, sha256 } as Asset;
    if (seen.has(asset.name)) {
      problems.push(`${where}: ${asset.name} is named twice`);
      continue;
    }
    seen.add(asset.name);
    if (expected.size > 0 && !expected.has(asset.name)) {
      problems.push(
        `${asset.name} is not a package of ${platforms.join(", ")} (expected: ${[...expected.keys()].sort().join(", ")})`,
      );
    }
    assets.push(asset);
  }
  for (const [name, platform] of expected) {
    if (!seen.has(name))
      problems.push(
        `${name} is missing; ${platform} needs every one of its packages`,
      );
  }

  if (problems.length > 0) return { problems };
  return {
    plan: {
      tag: inputs.tag,
      version,
      commit: inputs.commit,
      platforms,
      assets,
      replacePublished: inputs.replacePublished === "true",
    },
    problems,
  };
}

function blake2b512(data: Buffer): Buffer {
  const BunGlobal = (
    globalThis as {
      Bun?: {
        CryptoHasher: new (algorithm: string) => {
          update(data: Buffer): void;
          digest(): Uint8Array;
        };
      };
    }
  ).Bun;
  if (BunGlobal) {
    const hasher = new BunGlobal.CryptoHasher("blake2b512");
    hasher.update(data);
    return Buffer.from(hasher.digest());
  }
  return createHash("blake2b512").update(data).digest();
}

/** The lines of a base64-wrapped minisign text, or null. */
function minisignLines(base64: string): string[] | null {
  const text = Buffer.from(base64.trim(), "base64").toString("utf8");
  const lines = text.split("\n").map((line) => line.replace(/\r$/, ""));
  return lines.length >= 2 && lines[0].startsWith("untrusted comment: ")
    ? lines
    : null;
}

/** What is wrong with a fetched package, or nothing: its size, its SHA-256,
 * and the Mac's .sig against the release commit's public key (base64 of a
 * minisign public key, as plugins.updater.pubkey holds it). */
export function verifyPackage(
  asset: Asset,
  file: string,
  sig: Buffer,
  pubkey: string,
): string[] {
  const fail = (why: string) => [`${asset.name}: ${why}`];
  let data: Buffer;
  try {
    data = readFileSync(file);
  } catch {
    return fail(`the fetched package is missing or cannot be read (${file})`);
  }
  if (data.length !== asset.size)
    return fail(`has ${data.length} bytes, the plan says ${asset.size}`);
  const sha = createHash("sha256").update(data).digest("hex");
  if (sha !== asset.sha256)
    return fail(`has sha256 ${sha}, the plan says ${asset.sha256}`);

  const keyLines = minisignLines(pubkey);
  const keyBytes = keyLines
    ? Buffer.from(keyLines[1], "base64")
    : Buffer.alloc(0);
  if (
    keyBytes.length !== 42 ||
    keyBytes.subarray(0, 2).toString("latin1") !== "Ed"
  ) {
    return fail("the release commit's public key is no minisign Ed25519 key");
  }
  const keyId = keyBytes.subarray(2, 10);
  const publicKey = createPublicKey({
    key: Buffer.concat([
      Buffer.from("302a300506032b6570032100", "hex"),
      keyBytes.subarray(10),
    ]),
    format: "der",
    type: "spki",
  });

  const sigLines = minisignLines(sig.toString("utf8"));
  if (
    !sigLines ||
    sigLines.length < 4 ||
    !sigLines[2].startsWith("trusted comment: ")
  ) {
    return fail("its .sig is no minisign signature with a trusted comment");
  }
  const sigBytes = Buffer.from(sigLines[1], "base64");
  if (sigBytes.length !== 74)
    return fail("its .sig's signature line has the wrong length");
  const kind = sigBytes.subarray(0, 2).toString("latin1");
  if (kind !== "ED") {
    return fail(
      `its .sig is of the kind ${JSON.stringify(kind)}; only prehashed signatures ("ED", what Tauri writes) are taken`,
    );
  }
  if (!sigBytes.subarray(2, 10).equals(keyId)) {
    return fail(
      "its .sig was made with another key (the key id differs from the release commit's public key)",
    );
  }
  const signature = sigBytes.subarray(10);
  const trusted = sigLines[2].slice("trusted comment: ".length);
  const globalSig = Buffer.from(sigLines[3], "base64");
  if (globalSig.length !== 64)
    return fail("its .sig's trusted comment signature has the wrong length");

  const problems: string[] = [];
  if (!verify(null, blake2b512(data), publicKey, signature)) {
    problems.push(
      `${asset.name}: the signature does not match the package and the release commit's key`,
    );
  }
  if (
    !verify(
      null,
      Buffer.concat([signature, Buffer.from(trusted, "utf8")]),
      publicKey,
      globalSig,
    )
  ) {
    problems.push(
      `${asset.name}: the trusted comment's signature does not match`,
    );
  }
  const named = /(?:^|\t)file:([^\t]*)/.exec(trusted)?.[1];
  if (named !== asset.name) {
    problems.push(
      `${asset.name}: the trusted comment names ${named ?? "no file"}, not this package`,
    );
  }
  return problems;
}

/** The commit a tag stands on, following annotated tags; null without one. */
async function tagCommit(
  port: GitHubPort,
  tag: string,
): Promise<string | null> {
  let ref = await port.tagRef(tag);
  if (!ref) return null;
  for (let depth = 0; ref.type === "tag" && depth < 5; depth++)
    ref = await port.tagObject(ref.sha);
  if (ref.type !== "commit")
    throw new Error(`the tag ${tag} leads to a ${ref.type}, not to a commit`);
  return ref.sha;
}

/** Checks the release against the plan and fetches the Mac's .sig files
 * into `sigDir` (as <name>.sig). The rules are those of the local upload
 * tools (tools/release/release-upload.sh in the maintainers' sidecar): one
 * commit per release, and a published release's files replaced only on
 * request. */
export async function checkRelease(
  port: GitHubPort,
  plan: Plan,
  sigDir: string,
): Promise<ReleaseState> {
  const state: ReleaseState = { releaseId: 0, replaceIds: [], problems: [] };
  const found = (await port.releases()).filter((r) => r.tag_name === plan.tag);
  if (found.length === 0) {
    state.problems.push(
      `there is no release ${plan.tag}; the release script uploads the .sig files first, which creates the draft`,
    );
    return state;
  }
  if (found.length > 1) {
    state.problems.push(
      `there is more than one release ${plan.tag} (ids ${found.map((r) => r.id).join(", ")}); delete the extra drafts`,
    );
    return state;
  }
  const release = found[0];
  state.releaseId = release.id;

  const onTag = await tagCommit(port, plan.tag);
  const bound = onTag ?? release.target_commitish;
  if (onTag === null && !COMMIT.test(bound)) {
    state.problems.push(
      `the draft ${plan.tag} aims at the branch ${bound}, not at a commit, so the commit its tag will get is open; set its target to ${plan.commit}`,
    );
  } else if (bound !== plan.commit) {
    state.problems.push(
      `the release ${plan.tag} belongs to ${bound} (${onTag ? "its tag" : "the draft's target"}), these packages to ${plan.commit}; all packages of a release come from one commit`,
    );
  }

  const byName = new Map(release.assets.map((a) => [a.name, a]));
  const sigs: [Asset, ReleaseAsset][] = [];
  for (const asset of plan.assets) {
    const sig = byName.get(`${asset.name}.sig`);
    if (!sig || sig.state !== "uploaded") {
      state.problems.push(
        `the release has no ${asset.name}.sig${sig ? " (still being uploaded)" : ""}; the Mac signs and uploads it before this runs`,
      );
    } else {
      sigs.push([asset, sig]);
    }
    const present = byName.get(asset.name);
    if (present) {
      if (!release.draft && !plan.replacePublished) {
        state.problems.push(
          `the release ${plan.tag} is published and already has ${asset.name}; replacing it needs replace_published`,
        );
      } else {
        state.replaceIds.push(present.id);
      }
    }
  }
  if (state.problems.length > 0) return state;

  mkdirSync(sigDir, { recursive: true });
  for (const [asset, sig] of sigs)
    await port.download(sig.id, join(sigDir, `${asset.name}.sig`));
  return state;
}

/** Fetches every package into `dir` under its release name, `parallel` at
 * once, with curl: no redirect, no other scheme, nothing past its size. */
export async function fetchPackages(
  plan: Plan,
  dir: string,
  options: { parallel: number; curl?: string },
): Promise<string[]> {
  mkdirSync(dir, { recursive: true });
  const problems: string[] = [];
  const queue = [...plan.assets];
  async function worker() {
    for (let asset = queue.shift(); asset; asset = queue.shift()) {
      const target = join(dir, asset.name);
      const child = Bun.spawn(
        [
          options.curl ?? "curl",
          "--fail",
          "--silent",
          "--show-error",
          "--proto",
          "=http,https",
          "--max-redirs",
          "0",
          "--connect-timeout",
          "20",
          "--max-time",
          "1800",
          "--retry",
          "3",
          "--retry-delay",
          "5",
          "--max-filesize",
          String(asset.size),
          "--output",
          target,
          "--",
          asset.url,
        ],
        { stdout: "ignore", stderr: "pipe" },
      );
      const [code, err] = await Promise.all([
        child.exited,
        new Response(child.stderr).text(),
      ]);
      let size = -1;
      try {
        size = statSync(target).size;
      } catch {
        // not there
      }
      if (code !== 0) {
        problems.push(
          `${asset.name}: fetching ${asset.url} failed (curl exit ${code}: ${err.trim()})`,
        );
      } else if (size !== asset.size) {
        problems.push(
          `${asset.name}: fetched ${size} bytes, the plan says ${asset.size}`,
        );
      } else {
        console.log(`fetched ${asset.name} (${size} bytes)`);
      }
    }
  }
  await Promise.all(
    Array.from({ length: Math.max(1, options.parallel) }, worker),
  );
  return problems;
}

/** Deletes the packages of an earlier run, then uploads every package. */
export async function uploadPackages(
  port: GitHubPort,
  plan: Plan,
  state: ReleaseState,
  dir: string,
): Promise<void> {
  if (state.problems.length > 0)
    throw new Error("the release check found problems; nothing is uploaded");
  // GitHub answered HTTP 500 to `gh release upload --clobber` for the local
  // tools; deleting first and uploading plainly works.
  for (const id of state.replaceIds) await port.deleteAsset(id);
  await port.upload(
    plan.tag,
    plan.assets.map((asset) => join(dir, asset.name)),
  );
}

/** GitHub through `gh`, with the workflow's token. */
export function ghPort(
  repo: string,
  gh = process.env.DANYWHERE_GH || "gh",
): GitHubPort {
  async function run(args: string[], output?: string): Promise<string> {
    const child = Bun.spawn([gh, ...args], {
      stdout: output ? Bun.file(output) : "pipe",
      stderr: "pipe",
    });
    const [code, out, err] = await Promise.all([
      child.exited,
      output
        ? Promise.resolve("")
        : new Response(child.stdout as ReadableStream).text(),
      new Response(child.stderr).text(),
    ]);
    if (code !== 0)
      throw new Error(`gh ${args.join(" ")} failed (${code}): ${err.trim()}`);
    return out;
  }
  return {
    async releases() {
      const out = await run([
        "api",
        "--paginate",
        `repos/${repo}/releases?per_page=100`,
        "--jq",
        ".[] | {id, tag_name, draft, target_commitish, assets: [.assets[] | {id, name, state}]}",
      ]);
      return out
        .split("\n")
        .filter(Boolean)
        .map((line) => JSON.parse(line) as ReleaseInfo);
    },
    async tagRef(tag) {
      const refs = JSON.parse(
        await run(["api", `repos/${repo}/git/matching-refs/tags/${tag}`]),
      ) as { ref: string; object: { type: string; sha: string } }[];
      const ref = refs.find((r) => r.ref === `refs/tags/${tag}`);
      return ref ? { type: ref.object.type, sha: ref.object.sha } : null;
    },
    async tagObject(sha) {
      const tag = JSON.parse(
        await run(["api", `repos/${repo}/git/tags/${sha}`]),
      ) as { object: { type: string; sha: string } };
      return tag.object;
    },
    async download(id, path) {
      await run(
        [
          "api",
          "-H",
          "Accept: application/octet-stream",
          `repos/${repo}/releases/assets/${id}`,
        ],
        path,
      );
    },
    async deleteAsset(id) {
      await run(["api", "-X", "DELETE", `repos/${repo}/releases/assets/${id}`]);
      console.log(`deleted asset ${id} of an earlier run`);
    },
    async upload(tag, files) {
      await run(["release", "upload", tag, "--repo", repo, ...files]);
      console.log(`uploaded ${files.length} packages into ${tag}`);
    },
  };
}

function usage(why: string): never {
  console.error(`release-packages-from-builder.ts: ${why}`);
  console.error(
    "usage: bun scripts/ci/release-packages-from-builder.ts (plan|release|fetch|verify|upload) --<option> <value>…",
  );
  process.exit(2);
}

function options(args: string[], names: string[]): Record<string, string> {
  const found: Record<string, string> = {};
  for (let i = 0; i < args.length; i += 2) {
    const name = args[i]?.replace(/^--/, "");
    if (
      !args[i]?.startsWith("--") ||
      !names.includes(name) ||
      args[i + 1] === undefined
    )
      usage(`unexpected ${args[i]}`);
    found[name] = args[i + 1];
  }
  for (const name of names) if (!(name in found)) usage(`--${name} is missing`);
  return found;
}

function stopWith(problems: string[], what: string): never {
  for (const problem of problems) console.error(problem);
  console.error(
    `release-packages-from-builder: ${what}; nothing was uploaded.`,
  );
  process.exit(1);
}

const readJson = <T>(path: string) =>
  JSON.parse(readFileSync(path, "utf8")) as T;

async function main() {
  const [command, ...args] = process.argv.slice(2);
  switch (command) {
    case "plan": {
      const o = options(args, ["writer", "tauri-conf", "out"]);
      const conf = readJson<{
        version: string;
        plugins?: { updater?: { pubkey?: string } };
      }>(o["tauri-conf"]);
      const writer = await import(resolve(o.writer));
      const tag = TAG.exec(process.env.TAG ?? "");
      const table = writer.platformAssets(tag?.[1] ?? conf.version) as Record<
        string,
        string[]
      >;
      const { plan, problems } = planFromInputs(
        {
          tag: process.env.TAG ?? "",
          commit: process.env.COMMIT ?? "",
          assets: process.env.ASSETS ?? "",
          platforms: process.env.PLATFORMS ?? "",
          replacePublished: process.env.REPLACE_PUBLISHED ?? "",
        },
        table,
        { version: conf.version },
      );
      if (!plan) stopWith(problems, "the inputs were refused");
      writeFileSync(o.out, JSON.stringify(plan, null, 1));
      console.log(
        `plan: ${plan.assets.length} packages of ${plan.platforms.join(", ")} for ${plan.tag} on ${plan.commit}`,
      );
      for (const asset of plan.assets)
        console.log(
          `  ${asset.name} ${asset.size} bytes from ${new URL(asset.url).host}`,
        );
      break;
    }
    case "release": {
      const o = options(args, ["plan", "repo", "sigs", "out"]);
      const state = await checkRelease(
        ghPort(o.repo),
        readJson<Plan>(o.plan),
        o.sigs,
      );
      if (state.problems.length > 0)
        stopWith(state.problems, "the release does not take these packages");
      writeFileSync(o.out, JSON.stringify(state, null, 1));
      console.log(
        `release ${state.releaseId}: belongs to the commit, holds every .sig; ${state.replaceIds.length} package(s) of an earlier run to replace`,
      );
      break;
    }
    case "fetch": {
      const o = options(args, ["plan", "dir"]);
      const problems = await fetchPackages(readJson<Plan>(o.plan), o.dir, {
        parallel: 4,
      });
      if (problems.length > 0)
        stopWith(problems, "not every package could be fetched");
      break;
    }
    case "verify": {
      const o = options(args, ["plan", "tauri-conf", "packages", "sigs"]);
      const plan = readJson<Plan>(o.plan);
      const pubkey = readJson<{ plugins?: { updater?: { pubkey?: string } } }>(
        o["tauri-conf"],
      ).plugins?.updater?.pubkey;
      if (!pubkey)
        stopWith(
          [
            "the release commit's src-tauri/tauri.conf.json names no plugins.updater.pubkey",
          ],
          "no key to check against",
        );
      const problems: string[] = [];
      for (const asset of plan.assets) {
        let sig: Buffer;
        try {
          sig = readFileSync(join(o.sigs, `${asset.name}.sig`));
        } catch {
          problems.push(`${asset.name}: its .sig was not fetched`);
          continue;
        }
        const found = verifyPackage(
          asset,
          join(o.packages, asset.name),
          sig,
          pubkey,
        );
        problems.push(...found);
        if (found.length === 0)
          console.log(
            `OK ${asset.name}: size, sha256 and the Mac's signature match`,
          );
      }
      if (problems.length > 0)
        stopWith(problems, "a package is not what the Mac signed");
      break;
    }
    case "upload": {
      const o = options(args, ["plan", "state", "repo", "packages"]);
      await uploadPackages(
        ghPort(o.repo),
        readJson<Plan>(o.plan),
        readJson<ReleaseState>(o.state),
        o.packages,
      );
      break;
    }
    default:
      usage(`unknown step ${command ?? "(none)"}`);
  }
}

if (import.meta.main) {
  main().catch((error) => {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  });
}
