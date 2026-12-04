// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/postProcessSetup/localModels.test.ts
//
// DanyWhere: several local models to choose from on the same computers
// (sidecar qa 2026-12-04_1255): which one a place describes (the one stored
// for the provider `local`, else the suggested one), what each is doing
// when the backend says what the server does with one of them, and which
// one a download's event is about.
import assert from "node:assert/strict";
import type { LocalModelStatus } from "@/bindings";
import {
  chosenLocalModel,
  localModelDescriptionKey,
  localModelName,
  localModelsInUse,
  mentionsLocalModel,
  modelOfDownload,
  setupLocalModel,
  suggestedLocalModel,
  withActivity,
} from "./localModels";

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

const GiB = 1024 ** 3;
const model = (
  id: string,
  fields: Partial<LocalModelStatus> = {},
): LocalModelStatus => ({
  model_id: id,
  name: id.toUpperCase(),
  size_bytes: 5 * GiB,
  suggested: false,
  downloaded: true,
  partial_bytes: 0,
  downloading: false,
  download_id: `local-llm:${id}`,
  unavailable: null,
  free_disk_bytes: 61 * GiB,
  activity: { state: "idle" },
  ...fields,
});

const A = model("gemma-4-12b", { suggested: true });
const B = model("gemma-4-4b");
const C = model("qwen-3-14b");
const MODELS = [A, B, C];

const idOf = (found: LocalModelStatus | null | undefined) =>
  found?.model_id ?? null;

// --- which model a place describes ------------------------------------

check("chosen: the stored model", () =>
  assert.equal(idOf(chosenLocalModel(MODELS, "gemma-4-4b")), "gemma-4-4b"),
);
check("chosen: the last one stored", () =>
  assert.equal(idOf(chosenLocalModel(MODELS, "qwen-3-14b")), "qwen-3-14b"),
);
for (const stored of [null, undefined, ""]) {
  check(
    `chosen: nothing stored (${JSON.stringify(stored)}): the suggested one`,
    () => assert.equal(idOf(chosenLocalModel(MODELS, stored)), "gemma-4-12b"),
  );
}
check("chosen: an id DanyWhere doesn't know: the suggested one", () =>
  assert.equal(idOf(chosenLocalModel(MODELS, "llama-2-7b")), "gemma-4-12b"),
);
// Review of feat/more-local-models, finding 8: the backend trims the stored
// id (`catalog::find`), so the page compares trimmed ids too; blank is
// nothing stored.
check("chosen: a stored id with spaces: that model", () =>
  assert.equal(idOf(chosenLocalModel(MODELS, " gemma-4-4b ")), "gemma-4-4b"),
);
check("chosen: blank: the suggested one", () =>
  assert.equal(idOf(chosenLocalModel(MODELS, "   ")), "gemma-4-12b"),
);
check("chosen: an id the list holds with spaces: that model", () =>
  assert.equal(
    idOf(chosenLocalModel([A, model(" gemma-4-4b ")], "gemma-4-4b")),
    " gemma-4-4b ",
  ),
);
check("chosen: no list yet: none", () =>
  assert.equal(chosenLocalModel([], "gemma-4-4b"), null),
);
check("suggested: the one the backend marks, wherever it is", () =>
  assert.equal(
    idOf(
      suggestedLocalModel([
        model("x"),
        model("y", { suggested: true }),
        model("z"),
      ]),
    ),
    "y",
  ),
);
check("chosen: nothing stored follows the marked one, too", () =>
  assert.equal(
    idOf(chosenLocalModel([model("x"), model("y", { suggested: true })], "")),
    "y",
  ),
);
check("suggested: none marked: the first", () =>
  assert.equal(idOf(suggestedLocalModel([B, C])), "gemma-4-4b"),
);

// --- which models some place uses (review of feat/more-local-models,
// findings 2 and 4): the defaults and every profile that post-process with
// the provider `local`, each with the model its stored id stands for ------

const layer = (provider: string, stored?: string) => ({
  post_process_provider_id: provider,
  post_process_models: stored === undefined ? {} : { local: stored },
});
const ids = (found: Set<string>) => [...found].sort();

check("in use: the defaults' and every profile's model", () =>
  assert.deepEqual(
    ids(
      localModelsInUse(
        {
          ...layer("local", "gemma-4-12b"),
          default_values: layer("local", "gemma-4-12b"),
          profiles: [{ values: layer("local", "gemma-4-4b") }],
        },
        MODELS,
      ),
    ),
    ["gemma-4-12b", "gemma-4-4b"],
  ),
);
check("in use: a profile with another provider doesn't count", () =>
  assert.deepEqual(
    ids(
      localModelsInUse(
        {
          default_values: layer("local", "gemma-4-12b"),
          profiles: [{ values: layer("openai", "qwen-3-14b") }],
        },
        MODELS,
      ),
    ),
    ["gemma-4-12b"],
  ),
);
check("in use: a profile's unknown or missing id is the suggested one", () =>
  assert.deepEqual(
    ids(
      localModelsInUse(
        {
          default_values: layer("openai"),
          profiles: [
            { values: layer("local", "llama-2-7b") },
            { values: layer("local") },
          ],
        },
        MODELS,
      ),
    ),
    ["gemma-4-12b"],
  ),
);
check("in use: the defaults alone, when the values in use say otherwise", () =>
  assert.deepEqual(
    ids(
      localModelsInUse(
        {
          ...layer("openai"),
          default_values: layer("local", "qwen-3-14b"),
          profiles: [],
        },
        MODELS,
      ),
    ),
    ["qwen-3-14b"],
  ),
);
check("in use: settings from before the defaults: the values in use", () =>
  assert.deepEqual(
    ids(localModelsInUse(layer("local", "gemma-4-4b"), MODELS)),
    ["gemma-4-4b"],
  ),
);
check("in use: no list yet or no settings: none", () => {
  assert.deepEqual(
    ids(localModelsInUse({ default_values: layer("local") }, [])),
    [],
  );
  assert.deepEqual(ids(localModelsInUse(null, MODELS)), []);
});

// --- what each one is doing --------------------------------------------

check("activity: the model it is about, every other one idle", () => {
  const before = [{ ...A, activity: { state: "ready" as const } }, B, C];
  const after = withActivity(before, {
    model_id: "gemma-4-4b",
    activity: { state: "loading" },
  });
  assert.deepEqual(
    after.map((m) => [m.model_id, m.activity.state]),
    [
      ["gemma-4-12b", "idle"],
      ["gemma-4-4b", "loading"],
      ["qwen-3-14b", "idle"],
    ],
  );
});
check("activity: idle without a model: every one idle", () => {
  const after = withActivity(
    [{ ...A, activity: { state: "ready" as const } }, B],
    { model_id: null, activity: { state: "idle" } },
  );
  assert.deepEqual(
    after.map((m) => m.activity.state),
    ["idle", "idle"],
  );
});
check("activity: a failure stays with its model", () => {
  const after = withActivity(MODELS, {
    model_id: "qwen-3-14b",
    activity: { state: "failed", reason: "out of memory" },
  });
  assert.deepEqual(after[2].activity, {
    state: "failed",
    reason: "out of memory",
  });
  assert.deepEqual(after[0].activity, { state: "idle" });
});
check("activity: a model the list doesn't hold: every one idle", () => {
  const after = withActivity(
    [{ ...B, activity: { state: "ready" as const } }],
    { model_id: "llama-2-7b", activity: { state: "ready" } },
  );
  assert.deepEqual(after[0].activity, { state: "idle" });
});
check("activity: the rest of a status stays", () => {
  const after = withActivity(MODELS, {
    model_id: "gemma-4-4b",
    activity: { state: "ready" },
  });
  assert.deepEqual({ ...after[1], activity: B.activity }, B);
});

// --- which model a download's event is about ----------------------------

check("download: the model with that download id", () =>
  assert.equal(
    idOf(modelOfDownload(MODELS, "local-llm:qwen-3-14b")),
    "qwen-3-14b",
  ),
);
check("download: the suggested one's id", () =>
  assert.equal(
    idOf(modelOfDownload(MODELS, "local-llm:gemma-4-12b")),
    "gemma-4-12b",
  ),
);
check("download: a speech model's download: none", () =>
  assert.equal(modelOfDownload(MODELS, "parakeet-tdt-0.6b-v3"), undefined),
);

// --- what each one is good for (user, 2026-12-04) ------------------------
// i18next reads a dot as nesting and a colon as a namespace, and a model's
// id may hold either one day ("nemotron-3.5-…"): the key holds neither.

const DESCRIPTIONS = "settings.postProcessing.setup.local.models";

check("description: the key of a catalog id", () =>
  assert.equal(
    localModelDescriptionKey("gemma-4-12b"),
    `${DESCRIPTIONS}.gemma_4_12b.description`,
  ),
);
check("description: an id with a dot gives one key segment", () =>
  assert.equal(
    localModelDescriptionKey("nemotron-3.5-bolt-e4b"),
    `${DESCRIPTIONS}.nemotron_3_5_bolt_e4b.description`,
  ),
);
check("description: an id with a colon or a slash gives one segment", () => {
  for (const id of ["org/model:q4", "Org.Model 7B"]) {
    const segment = localModelDescriptionKey(id)
      .slice(DESCRIPTIONS.length + 1)
      .replace(/\.description$/, "");
    assert.match(segment, /^[a-z0-9_]+$/, id);
  }
});
check("description: the id trimmed, as the backend reads it", () =>
  assert.equal(
    localModelDescriptionKey(" gemma-4-e4b "),
    `${DESCRIPTIONS}.gemma_4_e4b.description`,
  ),
);

// --- a local model by its name (sidecar qa 2026-12-04_1255) -------------
// Where a value is summarised (a profile's rows, "Default: …", History, the
// sample), a model on this computer shows by the name its menu has.

check("name: a model the catalog knows, by its name", () => {
  assert.equal(localModelName(MODELS, "gemma-4-4b"), "GEMMA-4-4B");
  assert.equal(localModelName(MODELS, " gemma-4-4b "), "GEMMA-4-4B");
});
check("name: an id the catalog doesn't know, as stored", () => {
  assert.equal(localModelName(MODELS, "gemma-3-12b-old"), "gemma-3-12b-old");
  assert.equal(localModelName([], "gemma-4-4b"), "gemma-4-4b");
  assert.equal(localModelName(undefined, "gemma-4-4b"), "gemma-4-4b");
});

check("mentions: the defaults' provider is local", () =>
  assert.equal(
    mentionsLocalModel({ default_values: layer("local", "") }),
    true,
  ),
);
check("mentions: only a profile keeps a model for local", () =>
  assert.equal(
    mentionsLocalModel({
      default_values: layer("openai"),
      profiles: [
        {
          values: {
            post_process_provider_id: "openai",
            post_process_models: { local: "gemma-4-4b" },
          },
        },
      ],
    }),
    true,
  ),
);
// A blank entry for local is the suggested model (`lacks_model`), so a
// place showing it names that model and needs the list too.
check("mentions: a layer keeps a blank entry for local", () =>
  assert.equal(
    mentionsLocalModel({
      default_values: layer("openai", ""),
      profiles: [{ values: layer("anthropic") }],
    }),
    true,
  ),
);
check("name: a blank id is the suggested model", () => {
  const suggestedSecond = [
    { model_id: "gemma-4-e4b", name: "Gemma 4 E4B", suggested: false },
    { model_id: "gemma-4-12b", name: "Gemma 4 12B", suggested: true },
  ];
  assert.equal(localModelName(suggestedSecond, ""), "Gemma 4 12B");
  assert.equal(localModelName(suggestedSecond, "  "), "Gemma 4 12B");
  assert.equal(localModelName(MODELS, ""), suggestedLocalModel(MODELS)?.name);
  assert.equal(localModelName([], ""), "");
});
check("mentions: no layer has the provider local or a model for it", () => {
  assert.equal(
    mentionsLocalModel({
      ...layer("openai"),
      default_values: layer("openai"),
      profiles: [{ values: layer("anthropic") }],
    }),
    false,
  );
  assert.equal(mentionsLocalModel(null), false);
});

// --- the model the setup uses ------------------------------------------
// The connected card describes it; deleting it in Storage drops the card's
// sample, deleting another model doesn't (karte-bericht, "Offen" 3).

check("setup: the model its way names", () =>
  assert.equal(
    idOf(setupLocalModel({ kind: "local_model", model: "gemma-4-4b" }, MODELS)),
    "gemma-4-4b",
  ),
);
for (const stored of ["", "  ", "llama-2-7b"]) {
  check(`setup: ${JSON.stringify(stored)} stands for the suggested one`, () =>
    assert.equal(
      idOf(setupLocalModel({ kind: "local_model", model: stored }, MODELS)),
      "gemma-4-12b",
    ),
  );
}
check("setup: another way uses no local model", () => {
  assert.equal(
    setupLocalModel(
      { kind: "openrouter", free_tier: true, limit_usd: null },
      MODELS,
    ),
    null,
  );
  assert.equal(setupLocalModel({ kind: "on_device" }, MODELS), null);
  assert.equal(setupLocalModel(null, MODELS), null);
  assert.equal(setupLocalModel(undefined, MODELS), null);
});
check("setup: none before the backend listed the models", () =>
  assert.equal(
    setupLocalModel({ kind: "local_model", model: "gemma-4-4b" }, []),
    null,
  ),
);

if (failures.length > 0) {
  console.error(`${failures.length} of ${total} checks failed:`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log(`postProcessSetup/localModels: all ${total} checks passed`);
