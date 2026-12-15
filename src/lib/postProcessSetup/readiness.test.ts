// What post-processing lacks with a scope's settings, as the backend's
// `post_process_setup::post_process_ready` decides it (a profile's page
// has only its settings). Run with `bun src/lib/postProcessSetup/readiness.test.ts`.
import assert from "node:assert/strict";
import table from "../../../src-tauri/crates/danywhere-core/src/post_process_setup/readiness_cases.json";
import { lacksModel, postProcessReadiness } from "./readiness";

let failures = 0;
const check = (name: string, run: () => void) => {
  try {
    run();
  } catch (error) {
    failures += 1;
    console.error(`FAILED: ${name}\n  ${(error as Error).message}`);
  }
};

const PROVIDERS = [
  { id: "openai", label: "OpenAI", base_url: "https://api.openai.com/v1" },
  { id: "custom", label: "Custom", base_url: "http://localhost:11434/v1" },
  { id: "local", label: "DanyWhere (local)", base_url: "http://127.0.0.1" },
];
const scope = (
  providerId: string,
  models: Record<string, string>,
  keys: Record<string, string> = {},
) => ({
  post_process_provider_id: providerId,
  post_process_providers: PROVIDERS,
  post_process_models: models,
  post_process_api_keys: keys,
});

check("a provider with a model and a key is ready", () => {
  assert.equal(
    postProcessReadiness(scope("openai", { openai: "gpt-5" }, { openai: "k" })),
    "ready",
  );
});
check("another provider without a model lacks the model", () => {
  const blank: Record<string, string>[] = [{}, { openai: "" }, { openai: " " }];
  for (const models of blank) {
    assert.equal(
      postProcessReadiness(scope("openai", models, { openai: "k" })),
      "model",
      JSON.stringify(models),
    );
  }
});
check("another provider without a key lacks the key", () => {
  assert.equal(postProcessReadiness(scope("openai", { openai: "x" })), "key");
});
check("a server of one's own needs no key", () => {
  assert.equal(postProcessReadiness(scope("custom", { custom: "x" })), "ready");
});

// DanyWhere's own provider needs no key (the backend's `needs_key`), and a
// blank or missing id stands for the suggested model (`lacks_model`; sidecar
// qa 2026-12-04_1255). Whether its file is there only the backend knows.
check("the local provider needs no key", () => {
  assert.equal(
    postProcessReadiness(scope("local", { local: "gemma-4-e4b" })),
    "ready",
  );
});
check("the local provider without a model id is ready", () => {
  const blank: Record<string, string>[] = [{}, { local: "" }, { local: " " }];
  for (const models of blank) {
    assert.equal(
      postProcessReadiness(scope("local", models)),
      "ready",
      JSON.stringify(models),
    );
  }
});
check("lacksModel is the backend's rule", () => {
  assert.equal(lacksModel("local", ""), false);
  assert.equal(lacksModel("local", undefined), false);
  assert.equal(lacksModel("custom", " "), true);
  assert.equal(lacksModel("custom", null), true);
  assert.equal(lacksModel("custom", "gemma4:12b"), false);
});
check("without a known provider the provider is missing", () => {
  assert.equal(postProcessReadiness(scope("gone", { gone: "x" })), "provider");
  assert.equal(postProcessReadiness(null), "provider");
});
check("every shared case is as ready as the table says", () => {
  assert.ok(table.cases.length > 20, `too few cases: ${table.cases.length}`);
  for (const c of table.cases) {
    const got = postProcessReadiness({
      post_process_provider_id: c.provider,
      post_process_providers: c.providers.map((id) => ({
        id,
        label: id,
        base_url: "https://example.invalid/v1",
      })),
      post_process_models: c.model === null ? {} : { [c.provider]: c.model },
      post_process_api_keys: c.key === null ? {} : { [c.provider]: c.key },
      chatgpt_signed_in: c.chatgpt_signed_in,
    });
    assert.equal(got, c.window, c.name);
  }
});

if (failures > 0) {
  console.error(`readiness: ${failures} check(s) failed`);
  process.exit(1);
}
console.log("readiness: all assertions passed");
