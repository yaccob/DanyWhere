// scripts/update-try.ts — Try an update for real, without a release
//
// Serves, on 127.0.0.1 only, a latest.json that offers `--package` as a
// newer version, signed by a throwaway key this run makes in a temporary
// folder (`tauri signer generate`); the real key is never needed or read.
// A DanyWhere built in debug mode reads the address and the throwaway
// public key from two variables (`app_ports::update_install`, `try_out`);
// a release build never does, so its key stays the one in tauri.conf.json.
//
//   bun scripts/update-try.ts --package <file> [--version 99.0.0]
//        [--mode ok|slow|cut-off|stalled|bad-signature|missing] [--port 0]
//
// Modes:
//   ok             the package as it is
//   slow           the package at about 256 KB a second: dictate meanwhile;
//                  streamed without a size, so the app counts megabytes
//   cut-off        the connection ends half-way (as a lost network): the
//                  size named, half of it sent, then the connection closed
//   stalled        the size named, half of it sent, then nothing, the
//                  connection kept open (a network that stops answering)
//   bad-signature  the signature of other bytes: nothing may be installed
//   missing        the package's address answers 404
//
// The package is the one the bundler makes for the system the app runs on
// (`bun run tauri build --debug --bundles appimage`, …): an AppImage, a deb,
// an rpm, a macOS `.app.tar.gz`, a Windows `-setup.exe` or `.msi`. Its file
// name gives the entry of latest.json (`targetOf`); `--target` names one.
// It may be the same build as the one running: the version in latest.json
// is what makes it an update.
//
// The run prints the two variables to start the app with and serves until
// it is stopped (Ctrl+C). The steps for each system are in BUILD.md,
// "Try an update without a release".

import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "fs";
import { createServer, type AddressInfo, type Socket } from "net";
import { tmpdir } from "os";
import { basename, join, resolve } from "path";

export type Mode =
  | "ok"
  | "slow"
  | "cut-off"
  | "stalled"
  | "bad-signature"
  | "missing";
const MODES: Mode[] = [
  "ok",
  "slow",
  "cut-off",
  "stalled",
  "bad-signature",
  "missing",
];

/** The entry of latest.json a package's file name belongs to, as
 * `scripts/latest-json.ts` names them; `null` for a name it doesn't know. */
export function targetOf(file: string, arch: string): string | null {
  const name = basename(file);
  const a = arch === "arm64" || arch === "aarch64" ? "aarch64" : "x86_64";
  if (name.endsWith(".AppImage")) return `linux-${a}-appimage`;
  if (name.endsWith(".deb")) return `linux-${a}-deb`;
  if (name.endsWith(".rpm")) return `linux-${a}-rpm`;
  if (name.endsWith(".app.tar.gz")) return `darwin-${a}-app`;
  if (name.endsWith("-setup.exe")) return `windows-${a}-nsis`;
  if (name.endsWith(".msi")) return `windows-${a}-msi`;
  return null;
}

/** A throwaway key pair in `dir`: its public key as tauri.conf.json takes
 * it, and a function that signs a file with it. */
export function throwawayKey(dir: string) {
  const key = join(dir, "throwaway.key");
  run(["signer", "generate", "--ci", "-p", "", "-w", key]);
  const pubkey = readFileSync(`${key}.pub`, "utf8").trim();
  const sign = (file: string): string => {
    run(["signer", "sign", "-f", key, "-p", "", file]);
    return readFileSync(`${file}.sig`, "utf8").trim();
  };
  return { pubkey, sign };
}

function run(args: string[]) {
  const done = Bun.spawnSync(["bun", "x", "tauri", ...args], {
    env: { ...process.env, TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "" },
    stdout: "pipe",
    stderr: "pipe",
  });
  if (done.exitCode !== 0) {
    throw new Error(
      `tauri ${args[0]} ${args[1]} failed: ${done.stderr.toString()}`,
    );
  }
}

/** The latest.json that offers `version` at `url` for `target`. */
export function latestJson(
  version: string,
  target: string,
  url: string,
  signature: string,
) {
  return {
    version,
    notes: "Tried out with scripts/update-try.ts",
    pub_date: new Date().toISOString(),
    platforms: { [target]: { url, signature } },
  };
}

export type Served = { url: string; stop: () => void };

/** Serves `latest` at /latest.json and `bytes` at /package as `mode`
 * says, on 127.0.0.1 and `port` (0: any free one). A function for `mode`
 * is asked at each request, so a run can change it between two
 * (`scripts/update-try-run.ts`: cut off, then whole). A package cut off
 * or stalled comes from a plain socket of its own, whose latest.json names
 * it: Bun's server sends a stream chunked whatever size it is told, so
 * the end of a stream that fails wouldn't show as short of a size. */
export function serve(
  bytes: Uint8Array,
  latest: (base: string) => unknown,
  modeOf: Mode | (() => Mode),
  port = 0,
): Served {
  const modeNow = () => (typeof modeOf === "function" ? modeOf() : modeOf);
  const sockets = new Set<Socket>();
  const broken = createServer((socket) => {
    sockets.add(socket);
    socket.on("close", () => sockets.delete(socket));
    socket.on("error", () => {});
    socket.once("data", () => {
      const cut = modeNow() === "cut-off";
      socket.write(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\n" +
          `Content-Length: ${bytes.length}\r\nConnection: close\r\n\r\n`,
      );
      socket.write(bytes.subarray(0, Math.floor(bytes.length / 2)), () => {
        if (cut) socket.end();
      });
    });
  });
  broken.listen(0, "127.0.0.1");
  const server: ReturnType<typeof Bun.serve> = Bun.serve({
    hostname: "127.0.0.1",
    port,
    fetch(request): Response {
      const mode = modeNow();
      const path = new URL(request.url).pathname;
      if (path === "/latest.json") {
        const base: string =
          mode === "cut-off" || mode === "stalled"
            ? `http://127.0.0.1:${(broken.address() as AddressInfo).port}`
            : `http://127.0.0.1:${server.port}`;
        return Response.json(latest(base));
      }
      if (path !== "/package" || mode === "missing") {
        return new Response("not here", { status: 404 });
      }
      // A stream goes out without a size (Bun sends it chunked).
      const headers = { "Content-Length": String(bytes.length) };
      if (mode === "ok" || mode === "bad-signature") {
        return new Response(bytes, { headers });
      }
      // slow; cut-off and stalled come from the socket above.
      const step = 64 * 1024;
      let sent = 0;
      const stream = new ReadableStream({
        async pull(controller) {
          if (sent >= bytes.length) {
            controller.close();
            return;
          }
          const end = Math.min(sent + step, bytes.length);
          controller.enqueue(bytes.slice(sent, end));
          sent = end;
          // About 256 KB a second.
          await Bun.sleep(250);
        },
      });
      return new Response(stream, { headers });
    },
  });
  return {
    url: `http://127.0.0.1:${server.port}/latest.json`,
    stop: () => {
      server.stop(true);
      for (const socket of sockets) socket.destroy();
      broken.close();
    },
  };
}

function option(name: string): string | undefined {
  const at = process.argv.indexOf(`--${name}`);
  return at > 0 ? process.argv[at + 1] : undefined;
}

if (import.meta.main) {
  const packageFile = option("package");
  if (!packageFile) {
    console.error(
      "Usage: bun scripts/update-try.ts --package <file> [--version 99.0.0] [--mode ok|slow|cut-off|stalled|bad-signature|missing] [--target <entry>] [--port 0]",
    );
    process.exit(2);
  }
  const mode = (option("mode") ?? "ok") as Mode;
  if (!MODES.includes(mode)) {
    console.error(`--mode is one of ${MODES.join(", ")}`);
    process.exit(2);
  }
  const target = option("target") ?? targetOf(packageFile, process.arch);
  if (!target) {
    console.error(
      `No entry of latest.json for ${packageFile}: name one with --target`,
    );
    process.exit(2);
  }
  const version = option("version") ?? "99.0.0";
  const dir = mkdtempSync(join(tmpdir(), "danywhere-update-try-"));
  const bytes = new Uint8Array(readFileSync(resolve(packageFile)));
  const key = throwawayKey(dir);
  let signature: string;
  if (mode === "bad-signature") {
    const other = join(dir, "other-bytes");
    writeFileSync(other, "not the package");
    signature = key.sign(other);
  } else {
    const copy = join(dir, basename(packageFile));
    writeFileSync(copy, bytes);
    signature = key.sign(copy);
  }
  const served = serve(
    bytes,
    (base) => latestJson(version, target, `${base}/package`, signature),
    mode,
    Number(option("port") ?? 0),
  );
  const stop = () => {
    served.stop();
    rmSync(dir, { recursive: true, force: true });
    process.exit(0);
  };
  process.on("SIGINT", stop);
  process.on("SIGTERM", stop);
  console.log(
    `Serving ${basename(packageFile)} as ${version} (${target}, ${mode}).`,
  );
  console.log("Start the debug build of DanyWhere with:");
  console.log(`  DANYWHERE_UPDATE_TRY_ENDPOINT=${served.url}`);
  console.log(`  DANYWHERE_UPDATE_TRY_PUBKEY=${key.pubkey}`);
  console.log("Ctrl+C ends it and removes the throwaway key.");
}
