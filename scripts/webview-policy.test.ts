// DanyWhere: the windows' Content-Security-Policy stays, with a reason for
// every source, and the asset protocol stays off
// (`bun scripts/webview-policy.test.ts`).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import {
  DEV_ONLY,
  REASONS,
  securityConfig,
  type Policy,
} from "./webview-policy";

let failed = 0;
const test = (name: string, body: () => void) => {
  try {
    body();
  } catch (error) {
    failed += 1;
    console.error(`FAIL ${name}\n  ${String(error).split("\n").join("\n  ")}`);
  }
};

const sourcesOf = (policy: Policy): Record<string, string[]> =>
  Object.fromEntries(
    Object.entries(policy).map(([directive, sources]) => [
      directive,
      sources.split(/\s+/).filter(Boolean),
    ]),
  );

const reasonsOf = (reasons: Record<string, Record<string, string>>) =>
  Object.fromEntries(
    Object.entries(reasons).map(([directive, sources]) => [
      directive,
      Object.keys(sources),
    ]),
  );

test("the windows have a policy, never none", () => {
  const security = securityConfig();
  assert.notEqual(security.csp, null);
  assert.equal(typeof security.csp, "object");
  assert.notEqual(security.devCsp, null);
  assert.equal(typeof security.devCsp, "object");
});

test("every source the policy allows has its reason, and no reason is left over", () => {
  assert.deepEqual(
    sourcesOf(securityConfig().csp as Policy),
    reasonsOf(REASONS),
  );
});

test("the development policy is the policy and what the dev server needs", () => {
  const expected = reasonsOf(REASONS);
  for (const [directive, sources] of Object.entries(DEV_ONLY)) {
    expected[directive] = [...expected[directive], ...Object.keys(sources)];
  }
  assert.deepEqual(sourcesOf(securityConfig().devCsp as Policy), expected);
});

test("nothing is loaded from another computer, and nothing is evaluated", () => {
  const policy = securityConfig().csp as Policy;
  const all = Object.values(policy ?? {}).join(" ");
  assert.doesNotMatch(all, /https?:\/\/(?!ipc\.localhost)/);
  assert.ok(!all.includes("*"));
  assert.ok(!all.includes("'unsafe-eval'"));
  assert.ok(!(policy?.["script-src"] ?? "").includes("'unsafe-inline'"));
});

test("Tauri keeps adding hashes and nonces to the scripts", () => {
  // Inline styles need 'unsafe-inline', which a nonce would switch off;
  // the scripts keep Tauri's hashes and nonces.
  assert.deepEqual(securityConfig().dangerousDisableAssetCspModification, [
    "style-src",
  ]);
});

test("the asset protocol stays off", () => {
  const asset = securityConfig().assetProtocol as
    | { enable?: boolean }
    | undefined;
  assert.equal(asset?.enable ?? false, false);
  const cargo = readFileSync(
    fileURLToPath(new URL("../src-tauri/Cargo.toml", import.meta.url)),
    "utf8",
  );
  assert.ok(!cargo.includes('"protocol-asset"'));
});

test("nothing in the frontend uses the asset protocol", () => {
  const out = Bun.spawnSync([
    "git",
    "grep",
    "-l",
    "-E",
    "convertFileSrc|asset://|asset\\.localhost",
    "--",
    "src",
    ":!*.test.ts",
    ":!*.test.tsx",
  ]);
  assert.equal(out.stdout.toString().trim(), "");
});

if (failed > 0) {
  console.error(`${failed} failed`);
  process.exit(1);
}
console.log("ok");
