import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  canRunChosenPrompt,
  postProcessAvailability,
  retranscribeMode,
  retranscribeTitleKey,
} from "./postProcessEntry";

let failures = 0;
const check = (name: string, run: () => void) => {
  try {
    run();
  } catch (error) {
    failures += 1;
    console.error(`FAILED: ${name}\n  ${(error as Error).message}`);
  }
};

// DanyWhere: post-processing may run unless the mode is "never" (qa
// 2026-11-26_1810, "Schnittstelle Phase 2"); the wand needs no instruction
// shortcut.
const ready = {
  post_process_mode: "with_instruction_key" as const,
  post_process_provider_id: "anthropic",
  post_process_providers: [
    { id: "anthropic", label: "Anthropic", base_url: "https://api" },
  ],
  post_process_models: { anthropic: "claude" },
  post_process_prompts: [
    { id: "p1", name: "Clean", prompt: "Fix it" },
    { id: "p2", name: "Mail", prompt: "Make an email" },
  ],
  post_process_prompt_order: [
    { id: "p2", active: false },
    { id: "p1", active: true },
  ],
};

check("post-processing is ready when everything is set", () => {
  assert.equal(postProcessAvailability(ready), "ready");
});
check("post-processing is ready with an instruction shortcut or always", () => {
  assert.equal(
    postProcessAvailability({ ...ready, post_process_mode: "always" }),
    "ready",
  );
});
check("post-processing is off when set to never or unknown", () => {
  assert.equal(
    postProcessAvailability({ ...ready, post_process_mode: "never" }),
    "off",
  );
  assert.equal(
    postProcessAvailability({ ...ready, post_process_mode: undefined }),
    "off",
  );
  assert.equal(postProcessAvailability(null), "off");
});
check("post-processing needs a known provider", () => {
  assert.equal(
    postProcessAvailability({ ...ready, post_process_provider_id: "gone" }),
    "not_set_up",
  );
});
check("post-processing needs a model for the provider", () => {
  assert.equal(
    postProcessAvailability({ ...ready, post_process_models: {} }),
    "not_set_up",
  );
  assert.equal(
    postProcessAvailability({
      ...ready,
      post_process_models: { anthropic: " " },
    }),
    "not_set_up",
  );
});
// DanyWhere: the prompt library (src/lib/promptLibrary.ts).
check("post-processing needs at least one active prompt that exists", () => {
  assert.equal(
    postProcessAvailability({
      ...ready,
      post_process_prompt_order: [
        { id: "p1", active: false },
        { id: "p2", active: false },
      ],
    }),
    "not_set_up",
  );
  assert.equal(
    postProcessAvailability({
      ...ready,
      post_process_prompt_order: [{ id: "deleted", active: true }],
    }),
    "not_set_up",
  );
  assert.equal(
    postProcessAvailability({
      ...ready,
      post_process_prompt_order: [
        { id: "p1", active: true },
        { id: "p2", active: true },
      ],
    }),
    "ready",
  );
});

check("re-transcribe with Shift also post-processes when ready", () => {
  assert.equal(retranscribeMode(true, "ready"), "transcribe_and_post_process");
});
check("re-transcribe without Shift transcribes as dictated", () => {
  assert.equal(retranscribeMode(false, "ready"), "transcribe");
});
check("Shift does nothing while post-processing can't run", () => {
  assert.equal(retranscribeMode(true, "off"), "transcribe");
  assert.equal(retranscribeMode(true, "not_set_up"), "transcribe");
});

// H6 (strand E2): a prompt chosen in the wand's menu runs without being
// active; post-processing must be on and the provider set up.
check("a chosen prompt runs without any active prompt", () => {
  assert.equal(
    canRunChosenPrompt({ ...ready, post_process_prompt_order: [] }),
    true,
  );
});
check("a chosen prompt needs post-processing other than never", () => {
  assert.equal(
    canRunChosenPrompt({ ...ready, post_process_mode: "never" }),
    false,
  );
  assert.equal(
    canRunChosenPrompt({ ...ready, post_process_mode: "always" }),
    true,
  );
});
check("a chosen prompt needs the provider's model", () => {
  assert.equal(
    canRunChosenPrompt({ ...ready, post_process_models: {} }),
    false,
  );
});

// The tooltip says what a click does (qa 2026-11-22_0107, E6): an entry
// that was post-processed before is post-processed again without Shift.
check(
  "re-transcribing a post-processed entry says it post-processes again",
  () => {
    assert.equal(
      retranscribeTitleKey(true, "ready"),
      "settings.history.retranscribeAgain",
    );
  },
);
check("re-transcribing an entry never post-processed offers Shift", () => {
  assert.equal(
    retranscribeTitleKey(false, "ready"),
    "settings.history.retranscribeShift",
  );
});
check("every tooltip of Re-transcribe has an English text", () => {
  const english = JSON.parse(
    readFileSync(
      new URL("../../../i18n/locales/en/translation.json", import.meta.url),
      "utf8",
    ),
  ) as { settings: { history: Record<string, unknown> } };
  for (const key of [
    retranscribeTitleKey(true, "ready"),
    retranscribeTitleKey(false, "ready"),
    retranscribeTitleKey(false, "off"),
  ]) {
    const name = key.replace("settings.history.", "");
    assert.equal(typeof english.settings.history[name], "string", key);
  }
});
check("without post-processing, re-transcribing only transcribes", () => {
  assert.equal(
    retranscribeTitleKey(true, "off"),
    "settings.history.retranscribe",
  );
  assert.equal(
    retranscribeTitleKey(false, "not_set_up"),
    "settings.history.retranscribe",
  );
});

// DanyWhere's own provider runs the suggested model for a blank or missing
// id (the backend's `post_process_setup::lacks_model`; sidecar qa
// 2026-12-04_1255): the wand and Re-transcribe count it as set up, as the
// backend does; any other provider still needs a model.
const local = {
  ...ready,
  post_process_provider_id: "local",
  post_process_providers: [
    ...ready.post_process_providers,
    { id: "local", label: "DanyWhere (local)", base_url: "http://127.0.0.1" },
  ],
};
check("the local provider without a model id is ready", () => {
  for (const models of [{}, { local: "" }, { local: "  " }]) {
    const settings = { ...local, post_process_models: models };
    assert.equal(
      postProcessAvailability(settings),
      "ready",
      JSON.stringify(models),
    );
    assert.equal(canRunChosenPrompt(settings), true, JSON.stringify(models));
  }
});
check("another provider without a model id is still not set up", () => {
  const settings = {
    ...ready,
    post_process_models: { anthropic: " ", local: "gemma-4-12b" },
  };
  assert.equal(postProcessAvailability(settings), "not_set_up");
  assert.equal(canRunChosenPrompt(settings), false);
});

// DanyWhere: with a DanyWhere server in use and a model of its own chosen
// (`serverModelInUse`), the server post-processes the dictations of every
// profile, also of one without a provider, and a job from History goes to
// it as a dictation's does (the backend's
// `process_transcription_output_with`). So the wand isn't locked for a
// missing provider then (user, 2026-12-08); the mode and the active prompt
// count as before.
const SERVER = {
  server_address: "wss://server.example:8443",
  server_enabled: true,
};
const SERVER_MODEL = {
  ...SERVER,
  server_post_processing: { kind: "model" as const, id: "gemma-4-12b" },
};
/** The settings without a provider that can post-process. */
const WITHOUT_PROVIDER = [
  { ...ready, post_process_provider_id: "gone" },
  { ...ready, post_process_models: {} },
  { ...ready, post_process_models: { anthropic: " " } },
];
check("with a model of the server's, the wand needs no provider", () => {
  for (const settings of WITHOUT_PROVIDER) {
    const name = JSON.stringify([
      settings.post_process_provider_id,
      settings.post_process_models,
    ]);
    assert.equal(
      postProcessAvailability({ ...settings, ...SERVER_MODEL }),
      "ready",
      name,
    );
    assert.equal(canRunChosenPrompt({ ...settings, ...SERVER_MODEL }), true);
    assert.equal(
      retranscribeMode(
        true,
        postProcessAvailability({ ...settings, ...SERVER_MODEL }),
      ),
      "transcribe_and_post_process",
      name,
    );
  }
});
check("with a model of the server's, never still turns it off", () => {
  const settings = {
    ...WITHOUT_PROVIDER[0],
    ...SERVER_MODEL,
    post_process_mode: "never" as const,
  };
  assert.equal(postProcessAvailability(settings), "off");
  assert.equal(canRunChosenPrompt(settings), false);
});
check("with a model of the server's, the wand still needs a prompt", () => {
  const settings = {
    ...WITHOUT_PROVIDER[0],
    ...SERVER_MODEL,
    post_process_prompt_order: [],
  };
  assert.equal(postProcessAvailability(settings), "not_set_up");
  // A prompt chosen by name, or an instruction of one's own, runs.
  assert.equal(canRunChosenPrompt(settings), true);
});
check("without a model of the server's in use the wand is as before", () => {
  const others = [
    {},
    { ...SERVER, server_post_processing: { kind: "off" as const } },
    { ...SERVER, server_post_processing: { kind: "forward" as const } },
    { ...SERVER_MODEL, server_address: "" },
    { ...SERVER_MODEL, server_address: "   " },
    { ...SERVER_MODEL, server_enabled: false },
  ];
  for (const server of others) {
    const name = JSON.stringify(server);
    for (const settings of WITHOUT_PROVIDER) {
      assert.equal(
        postProcessAvailability({ ...settings, ...server }),
        "not_set_up",
        name,
      );
      assert.equal(canRunChosenPrompt({ ...settings, ...server }), false, name);
    }
    assert.equal(postProcessAvailability({ ...ready, ...server }), "ready");
    assert.equal(canRunChosenPrompt({ ...ready, ...server }), true, name);
  }
});

if (failures > 0) {
  console.error(`postProcessEntry: ${failures} check(s) failed`);
  process.exit(1);
}
console.log("postProcessEntry: all assertions passed");
