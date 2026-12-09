/**
 * Writes the license notices that every DanyWhere package ships, and checks
 * that they still match the app.
 *
 *   bun scripts/licenses.ts           write src-tauri/resources/licenses/ and licenses/components.json
 *   bun scripts/licenses.ts --check   fail when they no longer match (CI; needs no extra tool)
 *
 * `bun run licenses` and `bun run check:licenses` call it. Writing needs
 * cargo-about 0.9 (`cargo install cargo-about`, or Homebrew) and docs/manual's
 * dependencies (`bun run build:manual` installs them). Run it after changing
 * a dependency (Cargo.lock, bun.lock, docs/manual/bun.lock), the bundled
 * model or font, or the repository's LICENSE.
 *
 * What the notices cover:
 * - DanyWhere's own LICENSE, copied to resources/licenses/LICENSE.
 * - Rust crates linked into the app or into the program `danywhere-server`
 *   on any platform DanyWhere ships for (`cargo tree --edges
 *   normal,no-proc-macro`, once for each of the two; no build tools, no
 *   procedural macros), with the license texts cargo-about finds
 *   (licenses/about.toml),
 *   each crate's NOTICE and THIRD-PARTY files and `crateFiles`
 *   (licenses/config.json). The tests in src-tauri/src/license_notices.rs
 *   compare this list with Cargo.lock.
 * - npm packages with modules in the app's bundle (a Vite build that records
 *   them) and in the manual's client code (an Astro build that records them),
 *   plus `appAlso` and `manualAlso` from licenses/config.json. `--check` runs
 *   the Vite build again and compares the manual's list with its lockfile.
 * - native parts (`native` in licenses/config.json; the VAD model, the
 *   CJK font, the WebView2 loader, the MSVC runtime, the Vulkan headers),
 *   with texts in licenses/native/. `--check` checks each one's `pinnedBy`,
 *   so that a new model or font fails until its entry is updated.
 * - the Linux AppImage's system libraries (licenses/appimage-libraries.json:
 *   each Ubuntu package with the files of it that linuxdeploy bundles, plus
 *   the AppImage runtime and linuxdeploy's own files), with the packages'
 *   copyright files and the texts they cite in licenses/appimage/. That file
 *   comes from a build's AppImages (see its `$comment`; `build` names the
 *   workflow run when no release published them); `--check` checks its
 *   `pinnedBy` and that the notices hold all of it.
 */
import { createHash } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, relative } from "node:path";

const ROOT = join(import.meta.dir, "..");
const SRC_TAURI = join(ROOT, "src-tauri");
const CONFIG = join(ROOT, "licenses/config.json");
const ABOUT_CONFIG = join(ROOT, "licenses/about.toml");
const MANIFEST = join(ROOT, "licenses/components.json");
const NATIVE_TEXTS = join(ROOT, "licenses/native");
const APPIMAGE = join(ROOT, "licenses/appimage-libraries.json");
const APPIMAGE_TEXTS = join(ROOT, "licenses/appimage");
const SHIPPED = join(SRC_TAURI, "resources/licenses");
const SHIPPED_LICENSE = join(SHIPPED, "LICENSE");
const NOTICES = join(SHIPPED, "THIRD-PARTY-NOTICES.txt");
const MANUAL = join(ROOT, "docs/manual");

interface Component {
  name: string;
  version: string;
  license: string;
}

interface Manifest {
  $comment: string;
  notices: { sha256: string };
  cargo: { targets: string[]; crates: Component[] };
  app: Component[];
  manual: Component[];
  native: Component[];
  appimage: Component[];
}

interface Pin {
  file: string;
  contains?: string;
  sha256?: string;
}

interface NativeEntry extends Component {
  where: string;
  source: string;
  files: string[];
  /** One pin or several (the Vulkan headers come from three SDKs). */
  pinnedBy: Pin | Pin[];
}

/** An Ubuntu package the AppImage carries files of. */
interface AppImagePackage {
  package: string;
  version: string;
  source: string;
  sourceVersion: string;
  architectures: string[];
  /** Every license its copyright file names, "Files: *" first, joined. */
  license: string;
  licenses: string[];
  /** Relative to licenses/appimage/. */
  copyright: string | null;
  commonLicenses: string[];
  files: Record<string, string[]>;
}

/** Something else in the AppImage: its runtime, linuxdeploy's AppRun. */
interface AppImageComponent extends Component {
  where: string;
  source: string;
  /** Relative to licenses/appimage/. */
  files: string[];
}

/** The workflow run that built the AppImages the list was made from, when
 * no release published them. */
interface AppImageBuild {
  workflow: string;
  run: number;
  commit: string;
}

interface AppImageData {
  /** The version the AppImages carry. */
  release: string;
  build?: AppImageBuild;
  appimages: Record<string, string>;
  distribution: string;
  pinnedBy: Pin[];
  packages: AppImagePackage[];
  components: AppImageComponent[];
  unassigned: { file: string; architectures: string[]; reason: string }[];
}

interface Config {
  cargoTargets: string[];
  crateFiles: Record<string, string[] | string>;
  appAlso: Record<string, string>;
  npmTexts: Record<string, string>;
  manualAlso: Record<string, string>;
  native: NativeEntry[];
}

/** A license text and the components it belongs to. */
interface Text {
  title: string;
  text: string;
  users: Set<string>;
}

/** A component in the notices: what the list shows and which texts it has. */
interface Entry extends Component {
  detail?: string;
  texts: string[];
  further: { title: string; text: string }[];
}

const readJson = <T>(path: string): T =>
  JSON.parse(readFileSync(path, "utf8")) as T;

const config = (): Config => {
  const raw = readJson<Config>(CONFIG);
  const strip = <V>(map: Record<string, V>): Record<string, V> =>
    Object.fromEntries(
      Object.entries(map).filter(([key]) => !key.startsWith("$")),
    );
  return {
    ...raw,
    crateFiles: strip(raw.crateFiles),
    appAlso: strip(raw.appAlso),
    npmTexts: strip(raw.npmTexts),
    manualAlso: strip(raw.manualAlso),
  };
};

const sha256 = (data: string | Buffer): string =>
  createHash("sha256").update(data).digest("hex");

const key = (c: { name: string; version: string }): string =>
  `${c.name} ${c.version}`;

/** A license text without trailing spaces and blank lines at either end, so
 * that copies differing only there count as one. */
const normalize = (text: string): string =>
  text
    .replace(/\r\n?/g, "\n")
    .split("\n")
    .map((line) => line.trimEnd())
    .join("\n")
    .replace(/^\n+|\n+$/g, "");

// ---------------------------------------------------------------- Rust crates

function run(cmd: string[], cwd: string): string {
  const result = Bun.spawnSync({ cmd, cwd, stdout: "pipe", stderr: "pipe" });
  if (result.exitCode !== 0) {
    throw new Error(
      `${cmd.join(" ")} failed (${result.exitCode}):\n${result.stderr.toString()}`,
    );
  }
  return result.stdout.toString();
}

/** Whether a crate is DanyWhere's own: the app (`danywhere`) or one of the
 * workspace crates (`danywhere-*`), as src-tauri/src/license_notices.rs
 * decides it. */
function isOwnCrate(name: string): boolean {
  return name === "danywhere" || name.startsWith("danywhere-");
}

/** The program `danywhere-server`, which the packages carry beside the app: a
 * package of the workspace that is built alone, with the features it asks
 * for itself (scripts/ci/build-server.sh), so cargo may link crates into it
 * that the app's build doesn't link. src-tauri/src/license_notices.rs names
 * it the same way. */
const SERVER_PROGRAM = "danywhere-server";

/** `name version` of every crate linked on the targets into a program the
 * packages carry, the app or the program `danywhere-server`, as
 * src-tauri/src/license_notices.rs computes it. The app is asked as before,
 * without naming a package; the server as that package built alone.
 * `cargoAbout` below is still asked for the app's package only: a crate that
 * only the server links would stop `crateEntries` with its "cargo-about
 * lacks" error, which then needs an answer there. */
function linkedCrates(targets: string[]): Set<string> {
  const crates = new Set<string>();
  for (const selection of [[], ["-p", SERVER_PROGRAM]]) {
    const out = run(
      [
        "cargo",
        "tree",
        "--locked",
        "--edges",
        "normal,no-proc-macro",
        "--prefix",
        "none",
        "--format",
        "{p}",
        ...targets.flatMap((t) => ["--target", t]),
        ...selection,
      ],
      SRC_TAURI,
    );
    for (const line of out.split("\n")) {
      const [name, version] = line.trim().split(/\s+/);
      // DanyWhere's own crates (the app and the workspace crates under
      // src-tauri/crates) are not third-party components.
      if (!name || !version?.startsWith("v") || isOwnCrate(name)) continue;
      crates.add(`${name} ${version.slice(1)}`);
    }
  }
  return crates;
}

interface AboutCrate {
  package: {
    name: string;
    version: string;
    manifest_path: string;
    authors: string[];
  };
  license: string;
}

interface AboutLicense {
  name: string;
  id: string;
  text: string;
  source_path?: string | null;
  used_by: { crate: { name: string; version: string } }[];
}

function cargoAbout(): { crates: AboutCrate[]; licenses: AboutLicense[] } {
  const out = join(
    mkdtempSync(join(tmpdir(), "danywhere-licenses-")),
    "a.json",
  );
  try {
    run(
      [
        "cargo",
        "about",
        "generate",
        "--format",
        "json",
        "--locked",
        "--manifest-path",
        join(SRC_TAURI, "Cargo.toml"),
        "-c",
        ABOUT_CONFIG,
        "-o",
        out,
      ],
      ROOT,
    );
    return readJson(out);
  } finally {
    rmSync(dirname(out), { recursive: true, force: true });
  }
}

/** Files at a package's root that hold notices beyond its license. */
const FURTHER = /^(notice|third[-_ ]?party)/i;

function furtherFiles(dir: string, extra: string[]) {
  const names = readdirSync(dir).filter(
    (name) => FURTHER.test(name) && statSync(join(dir, name)).isFile(),
  );
  for (const name of extra) {
    if (!existsSync(join(dir, name))) {
      throw new Error(
        `${dir} has no ${name} (crateFiles in licenses/config.json)`,
      );
    }
    if (!names.includes(name)) names.push(name);
  }
  return names.sort().map((name) => ({
    title: name,
    text: readFileSync(join(dir, name), "utf8"),
  }));
}

function crateEntries(cfg: Config, linked: Set<string>): Entry[] {
  const about = cargoAbout();
  const aboutCrates = new Map(about.crates.map((c) => [key(c.package), c]));
  const missing = [...linked].filter((k) => !aboutCrates.has(k));
  if (missing.length > 0) {
    throw new Error(
      `cargo-about lacks ${missing.length} linked crates (licenses/about.toml's targets?): ${missing.join(", ")}`,
    );
  }
  const found = new Map<string, AboutLicense[]>();
  for (const license of about.licenses) {
    for (const user of license.used_by) {
      const k = key(user.crate);
      if (!linked.has(k)) continue;
      const list = found.get(k) ?? [];
      list.push(license);
      found.set(k, list);
    }
  }
  return [...linked].sort().map((k) => {
    const crate = aboutCrates.get(k)!;
    const dir = dirname(crate.package.manifest_path);
    const extra = cfg.crateFiles[crate.package.name] ?? [];
    return {
      name: crate.package.name,
      version: crate.package.version,
      license: crate.license,
      texts: crateTexts(crate, dir, found.get(k) ?? []),
      further: furtherFiles(dir, Array.isArray(extra) ? extra : []),
    };
  });
}

/** The license texts of a crate. cargo-about's, where it read them from the
 * crate's license files; it also takes license headers of source files
 * (opusic-sys, ring) and, for a crate whose file it doesn't recognize
 * (tauri's LICENSE_MIT), the license's standard text with "<copyright
 * holders>" in it. Then the crate's own license files, or else the standard
 * text with a line that says so. */
function crateTexts(
  crate: AboutCrate,
  dir: string,
  licenses: AboutLicense[],
): string[] {
  const fromFiles = licenses.filter((l) =>
    LICENSE_FILE.test(basename(l.source_path ?? "")),
  );
  if (fromFiles.length > 0) {
    return fromFiles.map((l) => `${l.name}\n\n${l.text}`);
  }
  const own = licenseFilesOf(dir);
  if (own.length > 0) {
    return own.map(
      (path) => `${crate.license}\n\n${readFileSync(path, "utf8")}`,
    );
  }
  const authors = crate.package.authors.join(", ") || "not named";
  const note = `(${crate.package.name} ships no license file; this is the license's standard text. Its authors, as its Cargo.toml names them: ${authors}.)`;
  return licenses.map((l) => {
    const text = l.text.replace(
      /^Copyright \(c\) <year> <copyright holders>$/m,
      note,
    );
    return `${l.name}\n\n${text === l.text ? `${note}\n\n${text}` : text}`;
  });
}

// --------------------------------------------------------------- npm packages

/** The folder of the package a bundled module comes from, or null for the
 * app's own modules. */
function packageDir(id: string): string | null {
  const path = id.replace(/^\0/, "").split("?")[0];
  const at = path.lastIndexOf("/node_modules/");
  if (at < 0) return null;
  const rest = path.slice(at + "/node_modules/".length).split("/");
  const name = rest[0].startsWith("@") ? `${rest[0]}/${rest[1]}` : rest[0];
  return path.slice(0, at + "/node_modules/".length) + name;
}

interface BundleItem {
  type: string;
  modules?: Record<string, { renderedLength: number }>;
}

/** A Vite plugin that records the package folder of every module that
 * reaches an emitted chunk (in `environments` only, when given). */
function packageCollector(found: Set<string>, environments?: string[]) {
  return {
    name: "danywhere-license-packages",
    generateBundle(
      this: { environment?: { name: string } },
      _options: unknown,
      bundle: Record<string, BundleItem>,
    ) {
      const env = this.environment?.name;
      if (environments && env && !environments.includes(env)) return;
      for (const item of Object.values(bundle)) {
        if (item.type !== "chunk" || !item.modules) continue;
        for (const [id, info] of Object.entries(item.modules)) {
          const css = /\.css($|\?)/.test(id);
          if (info.renderedLength === 0 && !css) continue;
          const dir = packageDir(id);
          if (dir) found.add(dir);
        }
      }
    },
  };
}

/** Package folders with modules in the app's bundle (both windows' entry
 * points, as `vite build` makes them), written nowhere. */
async function appPackageDirs(): Promise<Set<string>> {
  const { build } = await import("vite");
  const found = new Set<string>();
  await build({
    root: ROOT,
    configFile: join(ROOT, "vite.config.ts"),
    logLevel: "error",
    build: { write: false, copyPublicDir: false },
    plugins: [packageCollector(found)],
  });
  return found;
}

/** Package folders with modules in the manual's client code. Builds the
 * manual (app target) into a temporary folder. */
async function manualPackageDirs(): Promise<Set<string>> {
  if (!existsSync(join(MANUAL, "node_modules", "astro"))) {
    throw new Error(
      "docs/manual has no dependencies; run `bun run build:manual` once",
    );
  }
  const { build } = await import(Bun.resolveSync("astro", MANUAL));
  const found = new Set<string>();
  const out = mkdtempSync(join(tmpdir(), "danywhere-manual-licenses-"));
  const cwd = process.cwd();
  process.env.MANUAL_TARGET = "app";
  process.env.ASTRO_TELEMETRY_DISABLED = "1";
  process.chdir(MANUAL);
  try {
    await build({
      root: MANUAL,
      outDir: out,
      logLevel: "error",
      vite: { plugins: [packageCollector(found, ["client"])] },
    });
  } finally {
    process.chdir(cwd);
    rmSync(out, { recursive: true, force: true });
  }
  return found;
}

interface PackageJson {
  name: string;
  version: string;
  license?: string | { type: string };
  licenses?: { type: string }[];
  author?: string | { name: string };
}

const LICENSE_FILE = /^(licen[cs]e|copying)([-._].*)?$/i;
const NOTICE_FILE = /^notice([-._].*)?$/i;

function npmLicense(pkg: PackageJson): string {
  if (typeof pkg.license === "string") return pkg.license;
  if (pkg.license?.type) return pkg.license.type;
  if (pkg.licenses?.length) {
    return pkg.licenses.map((l) => l.type).join(" OR ");
  }
  return "UNKNOWN";
}

/** npm packages without a license file, reported together at the end. */
const unlicensedPackages: string[] = [];

/** A package's license files: LICENSE, COPYING and the like at its root, or
 * the files in a folder of that name (pagefind has one). */
function licenseFilesOf(dir: string): string[] {
  const found: string[] = [];
  for (const name of readdirSync(dir).sort()) {
    if (!LICENSE_FILE.test(name)) continue;
    const path = join(dir, name);
    if (statSync(path).isFile()) found.push(path);
    else if (statSync(path).isDirectory()) {
      for (const inner of readdirSync(path).sort()) {
        if (statSync(join(path, inner)).isFile()) found.push(join(path, inner));
      }
    }
  }
  return found;
}

function npmEntry(cfg: Config, dir: string, detail?: string): Entry {
  const pkg = readJson<PackageJson>(join(dir, "package.json"));
  const files = readdirSync(dir).filter((name) =>
    statSync(join(dir, name)).isFile(),
  );
  const license = npmLicense(pkg);
  let licenseFiles = licenseFilesOf(dir);
  if (licenseFiles.length === 0 && cfg.npmTexts[pkg.name]) {
    licenseFiles = [join(NATIVE_TEXTS, cfg.npmTexts[pkg.name])];
  }
  const texts = licenseFiles.map(
    (path) => `${license}\n\n${readFileSync(path, "utf8")}`,
  );
  if (texts.length === 0) unlicensedPackages.push(`${pkg.name} ${pkg.version}`);
  return {
    name: pkg.name,
    version: pkg.version,
    license,
    detail,
    texts,
    further: files
      .filter((name) => NOTICE_FILE.test(name))
      .sort()
      .map((name) => ({
        title: name,
        text: readFileSync(join(dir, name), "utf8"),
      })),
  };
}

/** The installed folder of a package named in licenses/config.json. */
function installedDir(base: string, name: string): string {
  const dir = join(base, "node_modules", name);
  if (!existsSync(join(dir, "package.json"))) {
    throw new Error(
      `${name} isn't installed in ${relative(ROOT, base) || "."}`,
    );
  }
  return dir;
}

function npmEntries(
  cfg: Config,
  dirs: Set<string>,
  base: string,
  also: Record<string, string>,
): Entry[] {
  const all = new Map<string, Entry>();
  for (const dir of dirs) {
    const entry = npmEntry(cfg, dir);
    all.set(key(entry), entry);
  }
  for (const [name, why] of Object.entries(also)) {
    const entry = npmEntry(cfg, installedDir(base, name), why);
    all.set(key(entry), entry);
  }
  return [...all.values()].sort((a, b) => key(a).localeCompare(key(b)));
}

// --------------------------------------------------------------- native parts

function nativeEntries(cfg: Config): Entry[] {
  return cfg.native.map((n) => ({
    name: n.name,
    version: n.version,
    license: n.license,
    detail: `${n.where}. Source: ${n.source}`,
    texts: n.files.map(
      (file) =>
        `${n.license}\n\n${readFileSync(join(NATIVE_TEXTS, file), "utf8")}`,
    ),
    further: [],
  }));
}

/** Problems of a native entry's pin: its source changed, so its version or
 * texts may be outdated. */
function pinProblems(n: NativeEntry): string[] {
  const problems = [n.pinnedBy]
    .flat()
    .flatMap((pin) =>
      pinBroken(
        pin,
        n.name,
        "update the entry in licenses/config.json and its texts",
      ),
    );
  for (const file of n.files) {
    if (!existsSync(join(NATIVE_TEXTS, file))) {
      problems.push(`${n.name}: licenses/native/${file} is missing`);
    }
  }
  return problems;
}

/** What is wrong with a pin: its file is gone or changed. */
function pinBroken(pin: Pin, what: string, fix: string): string[] {
  const path = join(ROOT, pin.file);
  if (!existsSync(path)) return [`${what}: ${pin.file} is missing`];
  const problems: string[] = [];
  if (
    pin.contains !== undefined &&
    !readFileSync(path, "utf8").includes(pin.contains)
  ) {
    problems.push(
      `${what}: ${pin.file} no longer contains ${JSON.stringify(pin.contains)}; ${fix}`,
    );
  }
  if (pin.sha256 !== undefined && sha256(readFileSync(path)) !== pin.sha256) {
    problems.push(`${what}: ${pin.file} changed; ${fix}`);
  }
  return problems;
}

// ------------------------------------------------------------ Linux AppImage

const appImageData = (): AppImageData => readJson<AppImageData>(APPIMAGE);

/** Text files the AppImage's data file names, relative to licenses/appimage/. */
function appImageTexts(data: AppImageData): string[] {
  const files = new Set<string>();
  for (const p of data.packages) {
    if (p.copyright) files.add(p.copyright);
    for (const name of p.commonLicenses) files.add(`common-licenses/${name}`);
  }
  for (const c of data.components) for (const f of c.files) files.add(f);
  return [...files].sort();
}

const appImageText = (file: string): string =>
  readFileSync(join(APPIMAGE_TEXTS, file), "utf8");

/** `lead` and comma-separated items in lines of at most `width` characters;
 * the first item stays next to `lead`, and no item is ever split. */
function wrapList(lead: string, items: string[], width = 76): string[] {
  const lines: string[] = [];
  let line = lead;
  let onLine = 0;
  items.forEach((item, i) => {
    const piece = item + (i < items.length - 1 ? "," : "");
    if (onLine > 0 && line.length + 1 + piece.length > width) {
      lines.push(line);
      line = `  ${piece}`;
      onLine = 1;
    } else {
      line = line.length > 0 ? `${line} ${piece}` : piece;
      onLine += 1;
    }
  });
  if (line.trim()) lines.push(line);
  return lines;
}

/** `text` in lines of at most `width` characters, broken at its spaces. */
function wrapWords(text: string, width = 76): string[] {
  const lines: string[] = [];
  let line = "";
  for (const word of text.split(/\s+/).filter(Boolean)) {
    if (line && line.length + 1 + word.length > width) {
      lines.push(line);
      line = word;
    } else {
      line = line ? `${line} ${word}` : word;
    }
  }
  if (line) lines.push(line);
  return lines;
}

/** "amd64, arm64: a, b" when both hold the same files, else one list each. */
function appImageFileLines(files: Record<string, string[]>): string[] {
  const archs = Object.keys(files).sort();
  const same =
    archs.length > 1 &&
    archs.every(
      (a) => JSON.stringify(files[a]) === JSON.stringify(files[archs[0]]),
    );
  if (same) return wrapList(`Files (${archs.join(", ")}):`, files[archs[0]]);
  return archs.flatMap((a) => wrapList(`Files (${a}):`, files[a]));
}

function appImageEntries(data: AppImageData): Entry[] {
  const packages = data.packages.map((p): Entry => {
    const source =
      p.sourceVersion === p.version
        ? `Source package ${p.source}.`
        : `Source package ${p.source} ${p.sourceVersion}.`;
    const lines = [
      `${p.architectures.join(", ")}. ${source}`,
      ...appImageFileLines(p.files),
    ];
    const texts: string[] = [];
    if (p.copyright) {
      texts.push(
        `Ubuntu's copyright file of ${p.package} ${p.version} (usr/share/doc/${p.package}/copyright)\n\n${appImageText(p.copyright)}`,
      );
    }
    for (const name of p.commonLicenses) {
      texts.push(
        `${name} (as /usr/share/common-licenses/${name} on Ubuntu)\n\n${appImageText(`common-licenses/${name}`)}`,
      );
    }
    return {
      name: p.package,
      version: p.version,
      license: p.license,
      detail: lines.join("\n"),
      texts,
      further: [],
    };
  });
  const components = data.components.map(
    (c): Entry => ({
      name: c.name,
      version: c.version,
      license: c.license,
      detail: `${c.where}. Source: ${c.source}`,
      texts: c.files.map((file) => `${c.license}\n\n${appImageText(file)}`),
      further: [],
    }),
  );
  return [...packages, ...components];
}

/** What the notices say about the AppImage's libraries before listing them,
 * with where their source code is. */
function appImageIntro(data: AppImageData): string[] {
  const archs = Object.keys(data.appimages).sort().join(" and ");
  // A release's AppImages, or the ones a workflow run built: the list may be
  // made before the release whose AppImages it describes.
  const madeFrom = data.build
    ? `AppImages that a test build of DanyWhere ${data.release} produced (run ${data.build.run} of the workflow "${data.build.workflow}" in DanyWhere's repository on GitHub, at commit ${data.build.commit.slice(0, 8)})`
    : `the AppImages of DanyWhere ${data.release}`;
  return [
    ...wrapWords(
      `Only the Linux AppImage (${archs}) carries these. linuxdeploy copied them from the build machine, ${data.distribution}, into the AppImage, with what they need to run; the macOS, Windows, deb and rpm packages use the system's own libraries instead. This list was made from ${madeFrom}; a later AppImage may hold newer Ubuntu updates of the same packages until the list is made again.`,
    ),
    "",
    "Each entry names an Ubuntu package with its version, its files in the",
    "AppImage and the licenses its copyright file names, the one for all files",
    '("Files: *") first. Which part of the package each license covers, the',
    "copyright file says: each one is among the license texts below, with the",
    "texts it cites from /usr/share/common-licenses, and the AppImage also holds",
    "it at usr/share/doc/<package>/copyright.",
    "",
    "Source code: these libraries are Ubuntu's builds, unchanged except that",
    "linuxdeploy set their run path and may have removed debugging symbols.",
    "Their complete source code, as Ubuntu built them, is the source package",
    "named with each one, at the version named there. Its files (.dsc,",
    ".orig.tar.* and .debian.tar.*) are listed at",
    "  https://launchpad.net/ubuntu/+source/<source package>/<version>",
    "and on Ubuntu,",
    "  apt-get source <source package>=<version>",
    "fetches them.",
    "",
    "Using a changed library: extract the AppImage",
    "  ./DanyWhere_<version>_<architecture>.AppImage --appimage-extract",
    "replace the library in squashfs-root/usr/lib/ with an interface-compatible",
    "build of your own, and start squashfs-root/AppRun.",
    "",
  ];
}

/** Problems of the AppImage's data file: broken pins, missing texts, and
 * (given the notices) texts and packages the notices lack. */
function appImageProblems(data: AppImageData, notices?: string): string[] {
  const problems = data.pinnedBy.flatMap((pin) =>
    pinBroken(
      pin,
      "licenses/appimage-libraries.json",
      "assign the libraries of a new AppImage again",
    ),
  );
  for (const file of appImageTexts(data)) {
    const path = join(APPIMAGE_TEXTS, file);
    if (!existsSync(path)) {
      problems.push(`licenses/appimage/${file} is missing`);
    } else if (
      notices !== undefined &&
      !notices.includes(normalize(readFileSync(path, "utf8")))
    ) {
      problems.push(`licenses/appimage/${file} isn't in the notices`);
    }
  }
  return problems;
}

// ------------------------------------------------------------------- writing

const RULE = "-".repeat(80);
const DOUBLE = "=".repeat(80);

interface Section {
  title: string;
  intro?: string[];
  entries: Entry[];
}

function render(license: string, sections: Section[]): string {
  // Each distinct license text once, numbered in order of first use.
  const texts = new Map<string, Text>();
  const refs = new Map<Entry, string[]>();
  for (const section of sections) {
    for (const entry of section.entries) {
      const ids: string[] = [];
      for (const raw of entry.texts) {
        const [title, ...body] = normalize(raw).split("\n\n");
        const text = normalize(body.join("\n\n"));
        const known = texts.get(text);
        const id = known ? [...texts.keys()].indexOf(text) + 1 : texts.size + 1;
        if (!known) texts.set(text, { title, text, users: new Set() });
        texts.get(text)!.users.add(key(entry));
        if (!ids.includes(`L${id}`)) ids.push(`L${id}`);
      }
      refs.set(entry, ids);
    }
  }

  const out: string[] = [];
  out.push(
    "OPEN-SOURCE LICENSES OF DANYWHERE",
    DOUBLE,
    "",
    "DanyWhere is open-source software under the MIT License. It grew out of",
    "Handy by CJ Pais and contributors. Its license, with the copyright notices",
    "of Handy and of DanyWhere, comes first. After it come the parts of other",
    "people's software that DanyWhere includes, with their copyright notices and",
    "license texts:",
    "",
  );
  sections.forEach((s, i) =>
    out.push(`  ${i + 1}. ${s.title} (${s.entries.length})`),
  );
  out.push(
    `  ${sections.length + 1}. License texts (${texts.size}), each once, with the components it belongs to`,
    `  ${sections.length + 2}. Further notices of components (NOTICE and similar files)`,
    "",
    "Where a component offers a choice of licenses, the texts below are those of",
    "the license DanyWhere uses it under, or all license files the component",
    "ships. The Linux AppImage also carries system libraries of Ubuntu; their",
    "section says where their source code is.",
    "",
    "Source code: DanyWhere's is at https://github.com/yaccob/DanyWhere, and its",
    "Cargo.lock and bun.lock name every component's exact source. The Rust crates",
    "are published at https://crates.io/crates/<name>/<version> (a few come from",
    "Git repositories named in Cargo.lock), the JavaScript packages at",
    "https://www.npmjs.com/package/<name>/v/<version>, and each other component",
    "names its source below. This list is written by scripts/licenses.ts.",
    "",
    DOUBLE,
    "DANYWHERE",
    DOUBLE,
    "",
    normalize(license),
    "",
  );

  sections.forEach((section, i) => {
    out.push(DOUBLE, `${i + 1}. ${section.title.toUpperCase()}`, DOUBLE, "");
    if (section.intro) out.push(...section.intro);
    for (const entry of section.entries) {
      const ids = refs.get(entry)!;
      out.push(
        `${entry.name} ${entry.version}  (${entry.license})` +
          (ids.length > 0 ? `  [${ids.join(", ")}]` : ""),
      );
      for (const line of entry.detail?.split("\n") ?? []) {
        out.push(`    ${line}`);
      }
    }
    out.push("");
  });

  out.push(DOUBLE, `${sections.length + 1}. LICENSE TEXTS`, DOUBLE, "");
  [...texts.values()].forEach((t, i) => {
    out.push(
      RULE,
      `[L${i + 1}] ${t.title}`,
      `Used by: ${[...t.users].join(", ")}`,
      RULE,
      "",
      t.text,
      "",
    );
  });

  out.push(
    DOUBLE,
    `${sections.length + 2}. FURTHER NOTICES OF COMPONENTS`,
    DOUBLE,
    "",
  );
  for (const section of sections) {
    for (const entry of section.entries) {
      for (const file of entry.further) {
        out.push(
          RULE,
          `${entry.name} ${entry.version}: ${file.title}`,
          RULE,
          "",
          normalize(file.text),
          "",
        );
      }
    }
  }
  return out.join("\n");
}

const component = (e: Entry): Component => ({
  name: e.name,
  version: e.version,
  license: e.license,
});

function prettier(paths: string[]): void {
  run([join(ROOT, "node_modules/.bin/prettier"), "--write", ...paths], ROOT);
}

async function write(): Promise<void> {
  const cfg = config();
  const license = readFileSync(join(ROOT, "LICENSE"), "utf8");

  console.log("[licenses] Rust crates (cargo tree, cargo-about)");
  const crates = crateEntries(cfg, linkedCrates(cfg.cargoTargets));
  console.log("[licenses] the app's bundle (Vite)");
  const app = npmEntries(cfg, await appPackageDirs(), ROOT, cfg.appAlso);
  console.log("[licenses] the manual's client code (Astro)");
  const manual = npmEntries(
    cfg,
    await manualPackageDirs(),
    MANUAL,
    cfg.manualAlso,
  );
  if (unlicensedPackages.length > 0) {
    throw new Error(
      `${unlicensedPackages.length} npm packages have no license file: ${unlicensedPackages.join(", ")}`,
    );
  }
  const native = nativeEntries(cfg);
  const pins = cfg.native.flatMap(pinProblems);
  if (pins.length > 0) throw new Error(pins.join("\n"));
  console.log("[licenses] the Linux AppImage's system libraries");
  const appData = appImageData();
  const appProblems = appImageProblems(appData);
  if (appProblems.length > 0) throw new Error(appProblems.join("\n"));
  const appimage = appImageEntries(appData);

  const notices = render(license, [
    { title: "Rust crates linked into the program", entries: crates },
    { title: "JavaScript packages in the interface", entries: app },
    { title: "JavaScript packages in the bundled manual", entries: manual },
    { title: "Other components", entries: native },
    {
      title: "Linux AppImage: bundled system libraries",
      intro: appImageIntro(appData),
      entries: appimage,
    },
  ]);
  mkdirSync(SHIPPED, { recursive: true });
  writeFileSync(SHIPPED_LICENSE, license);
  writeFileSync(NOTICES, notices);
  const manifest: Manifest = {
    $comment:
      "Written by scripts/licenses.ts: what src-tauri/resources/licenses/THIRD-PARTY-NOTICES.txt covers. Don't edit; `bun scripts/licenses.ts --check` and src-tauri/src/license_notices.rs compare it with the app.",
    notices: { sha256: sha256(notices) },
    cargo: { targets: cfg.cargoTargets, crates: crates.map(component) },
    app: app.map(component),
    manual: manual.map(component),
    native: native.map(component),
    appimage: appimage.map(component),
  };
  writeFileSync(MANIFEST, JSON.stringify(manifest, null, 2) + "\n");
  prettier([MANIFEST]);
  console.log(
    `[licenses] ${crates.length} crates, ${app.length} + ${manual.length} npm packages, ${native.length} native parts, ${appimage.length} AppImage packages and parts; ${(notices.length / 1024).toFixed(0)} KiB in ${relative(ROOT, NOTICES)}`,
  );
}

// ------------------------------------------------------------------ checking

/** `name@version` of each package in a bun.lock (JSON with trailing commas). */
function lockedPackages(lockfile: string): Set<string> {
  const text = readFileSync(lockfile, "utf8").replace(/,(\s*[}\]])/g, "$1");
  const lock = JSON.parse(text) as { packages: Record<string, [string]> };
  return new Set(Object.values(lock.packages).map((p) => p[0]));
}

function compare(
  what: string,
  listed: Component[],
  actual: Component[],
): string[] {
  const listedKeys = new Set(listed.map(key));
  const actualKeys = new Set(actual.map(key));
  const missing = [...actualKeys].filter((k) => !listedKeys.has(k));
  const stale = [...listedKeys].filter((k) => !actualKeys.has(k));
  const problems: string[] = [];
  if (missing.length > 0) {
    problems.push(
      `${missing.length} ${what} are missing from the notices: ${missing.join(", ")}`,
    );
  }
  if (stale.length > 0) {
    problems.push(
      `${stale.length} ${what} in the notices are no longer included: ${stale.join(", ")}`,
    );
  }
  return problems;
}

async function check(): Promise<string[]> {
  const cfg = config();
  const problems: string[] = [];
  const manifest: Partial<Manifest> = existsSync(MANIFEST)
    ? readJson<Manifest>(MANIFEST)
    : {};
  if (!existsSync(MANIFEST))
    problems.push("licenses/components.json is missing");

  const license = readFileSync(join(ROOT, "LICENSE"));
  if (
    !existsSync(SHIPPED_LICENSE) ||
    !readFileSync(SHIPPED_LICENSE).equals(license)
  ) {
    problems.push(`${relative(ROOT, SHIPPED_LICENSE)} differs from LICENSE`);
  }
  if (!existsSync(NOTICES)) {
    problems.push(`${relative(ROOT, NOTICES)} is missing`);
  } else if (sha256(readFileSync(NOTICES)) !== manifest.notices?.sha256) {
    problems.push(
      `${relative(ROOT, NOTICES)} doesn't match licenses/components.json (edited by hand?)`,
    );
  }

  if (
    JSON.stringify(manifest.cargo?.targets ?? []) !==
    JSON.stringify(cfg.cargoTargets)
  ) {
    problems.push("cargoTargets in licenses/config.json changed");
  }

  const app = [...(await appPackageDirs())].map((dir) => {
    const pkg = readJson<PackageJson>(join(dir, "package.json"));
    return { name: pkg.name, version: pkg.version, license: npmLicense(pkg) };
  });
  for (const name of Object.keys(cfg.appAlso)) {
    const pkg = readJson<PackageJson>(
      join(installedDir(ROOT, name), "package.json"),
    );
    app.push({ name: pkg.name, version: pkg.version, license: "" });
  }
  problems.push(...compare("npm packages of the app", manifest.app ?? [], app));

  // The manual's client code isn't built here (its dependencies aren't
  // installed in the CI's checks): every package listed must still be in
  // its lockfile at that version, and every `manualAlso` must be listed.
  const locked = lockedPackages(join(MANUAL, "bun.lock"));
  const manual = manifest.manual ?? [];
  const gone = manual.filter((p) => !locked.has(`${p.name}@${p.version}`));
  if (gone.length > 0) {
    problems.push(
      `${gone.length} npm packages of the manual changed or are gone: ${gone.map(key).join(", ")}`,
    );
  }
  const unlisted = Object.keys(cfg.manualAlso).filter(
    (name) => !manual.some((p) => p.name === name),
  );
  if (unlisted.length > 0) {
    problems.push(`manualAlso not in the notices: ${unlisted.join(", ")}`);
  }

  problems.push(
    ...compare(
      "native parts",
      manifest.native ?? [],
      cfg.native.map((n) => ({
        name: n.name,
        version: n.version,
        license: n.license,
      })),
    ),
  );
  for (const n of cfg.native) problems.push(...pinProblems(n));

  const appData = appImageData();
  problems.push(
    ...compare("packages and parts of the AppImage", manifest.appimage ?? [], [
      ...appData.packages.map((p) => ({
        name: p.package,
        version: p.version,
        license: p.license,
      })),
      ...appData.components,
    ]),
  );
  problems.push(
    ...appImageProblems(
      appData,
      existsSync(NOTICES) ? normalize(readFileSync(NOTICES, "utf8")) : "",
    ),
  );
  return problems;
}

if (process.argv.includes("--check")) {
  const problems = await check();
  if (problems.length > 0) {
    console.error(
      `[licenses] ${problems.length} problems; run \`bun scripts/licenses.ts\` (needs cargo-about) and commit the result:`,
    );
    for (const p of problems) console.error(`- ${p}`);
    process.exit(1);
  }
  console.log("[licenses] the notices match the app");
} else {
  await write();
}
