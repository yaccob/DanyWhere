// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/components/settings/wordListModelLine.test.ts
// DanyWhere (word lists, stage 1a, 2026-11-22): the word list pages name the
// speech model in effect there and say whether it takes the word lists while
// it recognizes speech, or leaves them to post-processing as known terms;
// the model table shows it as a capability. The user's wish: tell word lists
// the model can use apart from those it can't (sidecar
// qa/2026-11-22_2145_wortlisten-je-modell.md).
//
// The LLM check (2026-11-24, sidecar
// qa/2026-11-24_0130_wortlisten-llm-pruefung.md): for a model without
// vocabulary the line says whether the lists work through post-processing
// or, without a provider, not at all; the switch `word_list_llm_check`
// needs a provider with a model that isn't Apple Intelligence, as the
// backend's `word_list_check::wanted` does.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { AppSettings, WordListRecognition } from "../../bindings";
import {
  checkOffered,
  postProcessingGetsWordLists,
  wordListCheckSetup,
  wordListModelLine,
} from "./wordListModelLine";

const HERE = join(fileURLToPath(import.meta.url), "..");
const source = (file: string) => readFileSync(join(HERE, file), "utf8");
const english = JSON.parse(
  readFileSync(join(HERE, "../../i18n/locales/en/translation.json"), "utf8"),
);

let checks = 0;
const failures: string[] = [];
const check = (name: string, run: () => void) => {
  checks += 1;
  try {
    run();
  } catch (error) {
    failures.push(`${name}: ${(error as Error).message.split("\n")[0]}`);
  }
};

const LISTS = "settings.advanced.wordLists";
const TURBO = { name: "Whisper Turbo", supports_vocabulary: true };
const CANARY = { name: "Canary 1B v2", supports_vocabulary: false };

/** The backend's answer (`get_word_list_recognition`). */
const answer = (
  gets: WordListRecognition["gets"],
  by: WordListRecognition["by"] = "this_computer",
  has_words = true,
): WordListRecognition => ({ gets, by, has_words });
const NO = answer("no");

// --- the line ------------------------------------------------------------
check("a model with vocabulary uses the word lists", () => {
  for (const ready of [true, false]) {
    assert.deepEqual(wordListModelLine(TURBO, null, ready), {
      key: `${LISTS}.modelUses`,
      model: "Whisper Turbo",
      state: "vocabulary",
    });
  }
});

check(
  "without vocabulary but with a provider, post-processing gets them",
  () => {
    assert.deepEqual(wordListModelLine(CANARY, NO, true), {
      key: `${LISTS}.modelIgnores`,
      model: "Canary 1B v2",
      state: "postProcessing",
    });
  },
);

check("without vocabulary and without a provider, they have no effect", () => {
  assert.deepEqual(wordListModelLine(CANARY, NO, false), {
    key: `${LISTS}.modelIgnoresNoPostProcess`,
    model: "Canary 1B v2",
    state: "noEffect",
  });
});

check("without a model there is no line", () => {
  assert.equal(wordListModelLine(undefined, NO, true), null);
  assert.equal(wordListModelLine(undefined, null, false), null);
});

// --- by the backend's answer for the scope's way (user, 2026-12-22) -------
// The line follows what the recognition gets on the way a dictation takes
// now, not the model's word on this computer alone, and warns only where
// there are words to lose.
check("a model that takes them here gets none on a DanyWhere server", () => {
  assert.deepEqual(
    wordListModelLine(TURBO, answer("no", "danywhere_server"), true),
    {
      key: `${LISTS}.modelIgnores`,
      model: "Whisper Turbo",
      state: "postProcessing",
    },
  );
});

check("a model the Sharplight server gives them to uses them", () => {
  assert.deepEqual(
    wordListModelLine(CANARY, answer("yes", "sharplight_server"), false),
    {
      key: `${LISTS}.modelUses`,
      model: "Canary 1B v2",
      state: "vocabulary",
    },
  );
});

check("without words there is no warning", () => {
  for (const ready of [true, false]) {
    assert.equal(
      wordListModelLine(CANARY, answer("no", "this_computer", false), ready),
      null,
    );
    assert.equal(
      wordListModelLine(
        CANARY,
        answer("unknown", "sharplight_server", false),
        ready,
      ),
      null,
    );
  }
  // The line that it uses them stays: nothing to warn of.
  assert.equal(
    wordListModelLine(TURBO, answer("yes", "this_computer", false), false)
      ?.state,
    "vocabulary",
  );
});

check("where nothing says, the line says it isn't known", () => {
  assert.deepEqual(
    wordListModelLine(TURBO, answer("unknown", "sharplight_server"), true),
    {
      key: `${LISTS}.modelUnknown`,
      model: "Whisper Turbo",
      state: "unknown",
    },
  );
});

check(
  "without the backend's answer no warning, only the model's own word",
  () => {
    assert.equal(wordListModelLine(CANARY, null, true), null);
    assert.equal(wordListModelLine(TURBO, null, true)?.state, "vocabulary");
  },
);

check("the check is offered wherever the recognition doesn't get them", () => {
  assert.equal(checkOffered(CANARY, NO), true);
  assert.equal(checkOffered(TURBO, answer("no", "danywhere_server")), true);
  assert.equal(
    checkOffered(TURBO, answer("unknown", "sharplight_server")),
    true,
  );
  assert.equal(checkOffered(CANARY, answer("yes", "sharplight_server")), false);
  // Also without words: it can be switched on before the first entry.
  assert.equal(
    checkOffered(CANARY, answer("no", "this_computer", false)),
    true,
  );
  // Without the answer, by the model's own word.
  assert.equal(checkOffered(CANARY, null), true);
  assert.equal(checkOffered(TURBO, null), false);
  assert.equal(checkOffered(undefined, NO), false);
});

check("every locale has the line for an answer nobody knows", () => {
  assert.ok(
    typeof english.settings.advanced.wordLists.modelUnknown === "string",
  );
});

// --- when the LLM check can run --------------------------------------------
const OPENAI = {
  id: "openai",
  label: "OpenAI",
  base_url: "https://api.openai.com/v1",
};
const CUSTOM = {
  id: "custom",
  label: "Custom",
  base_url: "http://localhost:11434/v1",
};
const APPLE = {
  id: "apple_intelligence",
  label: "Apple Intelligence",
  base_url: "",
};
const PROVIDERS = [OPENAI, CUSTOM, APPLE];

const settings = (
  providerId: string,
  models: Record<string, string>,
  extra: Partial<AppSettings> = {},
): Partial<AppSettings> => ({
  post_process_provider_id: providerId,
  post_process_providers: PROVIDERS,
  post_process_models: models,
  ...extra,
});

check("a provider with a model is ready, and named", () => {
  assert.deepEqual(
    wordListCheckSetup(settings("openai", { openai: "gpt-5-mini" })),
    { kind: "ready", provider: OPENAI },
  );
  assert.deepEqual(
    wordListCheckSetup(settings("custom", { custom: "llama3.2" })),
    { kind: "ready", provider: CUSTOM },
  );
});

check("neither an instruction shortcut nor a prompt matters", () => {
  for (const mode of ["with_instruction_key", "always"] as const) {
    assert.equal(
      wordListCheckSetup(
        settings(
          "openai",
          { openai: "gpt-5-mini" },
          {
            post_process_mode: mode,
            post_process_prompts: [],
            post_process_prompt_order: [],
          },
        ),
      ).kind,
      "ready",
      mode,
    );
  }
});

// With post-processing set to "never" nothing goes to a provider, the check
// neither (qa 2026-11-26_1841, "Kleinere Folgen … ohne Frage").
check("with post-processing never the check can't run", () => {
  assert.deepEqual(
    wordListCheckSetup(
      settings(
        "openai",
        { openai: "gpt-5-mini" },
        { post_process_mode: "never" },
      ),
    ),
    { kind: "never" },
  );
  assert.ok(
    typeof english.settings.advanced.wordLists.llmCheckNever === "string",
    "its text",
  );
});

check("a provider without a model is missing", () => {
  const without: Record<string, string>[] = [
    {},
    { openai: "" },
    { openai: "  " },
  ];
  for (const models of without) {
    assert.deepEqual(wordListCheckSetup(settings("openai", models)), {
      kind: "missing",
    });
  }
  // Another provider's model doesn't count.
  assert.deepEqual(
    wordListCheckSetup(settings("openai", { custom: "llama3.2" })),
    { kind: "missing" },
  );
});

// DanyWhere's own provider runs the suggested model for a blank or missing
// id, and so does the backend's check (`word_list_check::wanted` through
// `post_process_setup::lacks_model`; sidecar qa 2026-12-04_1255).
check("the local provider without a model id is ready", () => {
  const LOCAL = {
    id: "local",
    label: "DanyWhere (local)",
    base_url: "http://127.0.0.1",
  };
  const blank: Record<string, string>[] = [{}, { local: "" }, { local: "  " }];
  for (const models of blank) {
    assert.deepEqual(
      wordListCheckSetup({
        ...settings("local", models),
        post_process_providers: [...PROVIDERS, LOCAL],
      }),
      { kind: "ready", provider: LOCAL },
      JSON.stringify(models),
    );
  }
});

check("a provider that isn't in the list is missing", () => {
  assert.deepEqual(wordListCheckSetup(settings("gone", { gone: "model" })), {
    kind: "missing",
  });
});

check("Apple Intelligence can't take the request", () => {
  assert.deepEqual(
    wordListCheckSetup(
      settings("apple_intelligence", {
        apple_intelligence: "apple-intelligence",
      }),
    ),
    { kind: "unsupported", provider: APPLE },
  );
  assert.deepEqual(wordListCheckSetup(settings("apple_intelligence", {})), {
    kind: "unsupported",
    provider: APPLE,
  });
});

check("no settings, nothing ready", () => {
  assert.deepEqual(wordListCheckSetup(null), { kind: "missing" });
  assert.deepEqual(wordListCheckSetup(undefined), { kind: "missing" });
  assert.deepEqual(wordListCheckSetup({}), { kind: "missing" });
});

// --- a model of the DanyWhere server's own ----------------------------------
// With a DanyWhere server in use and a model of its own chosen
// (`serverModelInUse`), the server post-processes the dictations of every
// profile and gets the word lists' terms with each of them (`known_terms`
// in the backend's `actions/on_server.rs`), also where the profile has no
// provider (user, 2026-12-08). The LLM check asks the profile's provider
// itself and never a server: the server's model doesn't count for it.
const SERVER = {
  server_address: "wss://server.example:8443",
  server_enabled: true,
};
const SERVER_MODEL: Partial<AppSettings> = {
  ...SERVER,
  server_post_processing: { kind: "model", id: "gemma-4-12b" },
};
/** Settings of the server's that name no model of its own in use. */
const NO_SERVER_MODEL: [string, Partial<AppSettings>][] = [
  ["no server", {}],
  ["as it comes", { ...SERVER, server_post_processing: { kind: "off" } }],
  ["handed on", { ...SERVER, server_post_processing: { kind: "forward" } }],
  ["no address", { ...SERVER_MODEL, server_address: "" }],
  ["a blank address", { ...SERVER_MODEL, server_address: "   " }],
  ["switched off", { ...SERVER_MODEL, server_enabled: false }],
];

check("a ready provider's post-processing gets the word lists", () => {
  assert.equal(
    postProcessingGetsWordLists(settings("openai", { openai: "gpt-5-mini" })),
    true,
  );
  assert.equal(postProcessingGetsWordLists(settings("openai", {})), false);
  assert.equal(postProcessingGetsWordLists(null), false);
});

check(
  "with a model of the server's, post-processing gets them without a provider",
  () => {
    assert.equal(
      postProcessingGetsWordLists(settings("openai", {}, SERVER_MODEL)),
      true,
      "no model",
    );
    assert.equal(
      postProcessingGetsWordLists(settings("gone", {}, SERVER_MODEL)),
      true,
      "no provider",
    );
    // The server post-processes whatever the profile's provider is.
    assert.equal(
      postProcessingGetsWordLists(
        settings("apple_intelligence", {}, SERVER_MODEL),
      ),
      true,
      "Apple Intelligence",
    );
  },
);

check("not while post-processing is set to never", () => {
  assert.equal(
    postProcessingGetsWordLists(
      settings("openai", {}, { ...SERVER_MODEL, post_process_mode: "never" }),
    ),
    false,
  );
});

check("a model of the server's doesn't make the LLM check ready", () => {
  assert.deepEqual(wordListCheckSetup(settings("openai", {}, SERVER_MODEL)), {
    kind: "missing",
  });
  assert.deepEqual(
    wordListCheckSetup(settings("apple_intelligence", {}, SERVER_MODEL)),
    { kind: "unsupported", provider: APPLE },
  );
  assert.deepEqual(
    wordListCheckSetup(
      settings("openai", { openai: "gpt-5-mini" }, SERVER_MODEL),
    ),
    { kind: "ready", provider: OPENAI },
  );
});

check("without a model of the server's in use nothing changes", () => {
  for (const [name, server] of NO_SERVER_MODEL) {
    assert.equal(
      postProcessingGetsWordLists(settings("openai", {}, server)),
      false,
      name,
    );
    assert.equal(
      postProcessingGetsWordLists(
        settings("openai", { openai: "gpt-5-mini" }, server),
      ),
      true,
      name,
    );
    assert.equal(
      postProcessingGetsWordLists(
        settings(
          "openai",
          { openai: "gpt-5-mini" },
          { ...server, post_process_mode: "never" },
        ),
      ),
      false,
      name,
    );
  }
});

// --- the strings and where they show --------------------------------------
check("the three lines exist in English and name the model", () => {
  const lists = english.settings.advanced.wordLists;
  for (const key of [
    "modelUses",
    "modelIgnores",
    "modelIgnoresNoPostProcess",
  ]) {
    assert.equal(typeof lists[key], "string", key);
    assert.ok(lists[key].includes("{{model}}"), key);
  }
});

check("the switch, its notes and the buttons exist in English", () => {
  const lists = english.settings.advanced.wordLists;
  const placeholders: Record<string, string[]> = {
    llmCheckTitle: [],
    llmCheckDescription: ["{{provider}}"],
    llmCheckDescriptionServer: ["{{server}}"],
    llmCheckDescriptionOwnServer: [],
    llmCheckNeedsModel: [],
    llmCheckNotWith: ["{{provider}}"],
    setUpPostProcessing: [],
    switchModel: ["{{model}}"],
    switchModelNote: [],
  };
  for (const [key, expected] of Object.entries(placeholders)) {
    assert.equal(typeof lists[key], "string", key);
    assert.deepEqual(lists[key].match(/\{\{[^}]*\}\}/g) ?? [], expected, key);
  }
});

check("the word list group shows the line", () => {
  const page = source("advanced/AdvancedSettings.tsx");
  assert.ok(page.includes("<WordListModelHint"), "AdvancedSettings");
});

check("the switch is a row of its own in the word list group", () => {
  const page = source("advanced/AdvancedSettings.tsx");
  assert.match(
    page,
    /<ScopedSetting field="word_list_llm_check">\s*<WordListLlmCheck\b/,
  );
});

check("the model table shows it as a capability", () => {
  const capabilities = source("../shared/modelTable/capabilities.ts");
  assert.match(capabilities, /wordLists: \{ Icon: \w+, flag: "vocabulary" \}/);
  const table = source("../shared/modelTable/tableModel.ts");
  assert.ok(table.includes("vocabulary: info.supports_vocabulary"));
  const tags = english.modelTable.tags;
  assert.equal(typeof tags.wordLists, "string");
  assert.equal(typeof tags.wordListsTitle, "string");
});

if (failures.length) {
  console.error(`${failures.length} of ${checks} checks failed:`);
  for (const failure of failures) console.error(`  ${failure}`);
  process.exit(1);
}
console.log(`${checks} of ${checks} checks passed`);
