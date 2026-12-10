// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/serverAddress.test.ts
//
// DanyWhere: the page Server warns when a DanyWhere server's address sends
// the audio and the access key in the open to another computer (sidecar
// qa/2026-12-08_1220). The link reads an address as `request` in
// src-tauri/crates/danywhere-transcription/src/server_client/wire.rs does:
// without a scheme it is `ws://`, and only `wss://` is encrypted.
import assert from "node:assert/strict";
import { isOpenToTheNetwork } from "./serverAddress";

// Every check runs, so a run reports how many fail, not just the first.
let total = 0;
const failures: string[] = [];
const check = (name: string, body: () => void) => {
  total += 1;
  try {
    body();
  } catch (error) {
    failures.push(`${name}: ${(error as Error).message.split("\n")[0]}`);
  }
};

const open = (address: string) =>
  check(`open to the network: ${JSON.stringify(address)}`, () =>
    assert.equal(isOpenToTheNetwork(address), true),
  );
const fine = (address: string, why: string) =>
  check(`no warning (${why}): ${JSON.stringify(address)}`, () =>
    assert.equal(isOpenToTheNetwork(address), false),
  );

// --- Unencrypted, to another computer -------------------------------------
open("ws://studio.example:8443");
open("ws://studio.example");
open("WS://Studio.Example:8443/");
open("ws://192.168.1.20:9000");
open("ws://10.0.0.7");
// Without a scheme the link takes it as ws://.
open("studio.example:8443");
open("192.168.1.20:9000");
open("  studio.example:8443  ");
// An address of the network this computer also has is another computer's
// as far as the address tells.
open("ws://[fe80::1]:8443");
open("ws://[2001:db8::7]:8443");
open("ws://user@studio.example:8443/path");
// Names that only look like this computer's.
open("ws://localhost.example:8443");
open("ws://127.example:8443");
open("ws://1270.0.0.1:8443");

// --- This computer: nothing crosses a network ------------------------------
fine("ws://127.0.0.1:18443", "this computer");
fine("127.0.0.1:18443", "this computer");
fine("ws://127.8.9.10", "this computer");
fine("ws://localhost:8443", "this computer");
fine("ws://LOCALHOST:8443/", "this computer");
fine("localhost", "this computer");
fine("ws://tunnel.localhost:8443", "this computer");
fine("ws://[::1]:8443", "this computer");
fine("[::1]:8443", "this computer");

// --- Encrypted ---------------------------------------------------------------
fine("wss://studio.example", "encrypted");
fine("wss://studio.example:8443/", "encrypted");
fine("WSS://192.168.1.20:9000", "encrypted");

// --- Nothing set, or no address: the page's state line says the latter ------
fine("", "nothing set");
fine("   ", "nothing set");
fine("http://studio.example", "no address of a server");
fine("ws://", "no address of a server");
fine("ws://:8443", "no address of a server");

// --- A Sharplight server's base address --------------------------------------
// The link reads it as `Endpoint::parse` in
// src-tauri/crates/danywhere-core/src/sharplight_server.rs does: `http://`
// or `https://` and a host; only `https://` is encrypted, and without a
// scheme it is no address.
const openSharplight = (address: string) =>
  check(`Sharplight, open to the network: ${JSON.stringify(address)}`, () =>
    assert.equal(isOpenToTheNetwork(address, "sharplight"), true),
  );
const fineSharplight = (address: string, why: string) =>
  check(`Sharplight, no warning (${why}): ${JSON.stringify(address)}`, () =>
    assert.equal(isOpenToTheNetwork(address, "sharplight"), false),
  );
openSharplight("http://studio.example:8600/v1");
openSharplight("http://studio.example/v1/");
openSharplight("  http://192.168.1.20:8600/v1 ");
openSharplight("http://[2001:db8::7]:8600/v1");
openSharplight("http://user@studio.example/v1");
fineSharplight("https://api.danywhere.net/v1", "encrypted");
fineSharplight("https://studio.example:8600/v1", "encrypted");
fineSharplight("http://127.0.0.1:18600/v1", "this computer");
fineSharplight("http://localhost:8600/v1", "this computer");
fineSharplight("http://[::1]:8600/v1", "this computer");
fineSharplight("", "nothing set");
// Not the link's addresses for this kind: its state line says so.
fineSharplight("studio.example:8600/v1", "no scheme");
fineSharplight("ws://studio.example:8443", "a DanyWhere server's");
fineSharplight(
  "HTTP://studio.example/v1",
  "the link reads the scheme as written",
);
fineSharplight("http://", "no host");
// The DanyWhere server's rule is unchanged by the second kind.
check("a DanyWhere server's address as it was, named or not", () => {
  assert.equal(
    isOpenToTheNetwork("ws://studio.example:8443", "danywhere"),
    true,
  );
  assert.equal(isOpenToTheNetwork("http://studio.example", "danywhere"), false);
});

if (failures.length > 0) {
  console.error(
    `serverAddress.test.ts: ${failures.length} of ${total} checks failed`,
  );
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log(`serverAddress.test.ts: all ${total} checks passed`);
