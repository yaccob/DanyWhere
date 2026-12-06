// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/components/settings/history/sent.test.ts
// DanyWhere (V1, V2, V7 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md): what of a History
// entry left this computer. Every AI step of any version is one request,
// with what went along; a provider on this computer (DanyWhere's own model,
// Apple Intelligence) keeps it here. Later dictations that took the entry
// as context sent it too, to their own provider. And what the
// post-processing line says for the version shown.
import assert from "node:assert/strict";
import type {
  EntryWindowContext,
  HistoryEntry,
  HistoryVersion,
  VersionStep,
} from "@/bindings";
import {
  contextUsersOf,
  postProcessState,
  runsOnThisComputer,
  sentItems,
  sentSummary,
  wentOutAsContext,
} from "./sent";

let checks = 0;
let failures = 0;
const check = (name: string, run: () => void) => {
  checks += 1;
  try {
    run();
  } catch (error) {
    failures += 1;
    console.error(`FAILED: ${name}\n  ${(error as Error).message}`);
  }
};

// ---- entries -----------------------------------------------------------------

const context = (
  fields: Partial<EntryWindowContext> = {},
): EntryWindowContext => ({
  window_app_id: "com.googlecode.iterm2",
  window_app_name: "iTerm2",
  window_title: "hetzner-gex45-gpu-angebot",
  context_requested: false,
  context_entry_ids: [],
  sent_as_context_at: null,
  word_replacements: [],
  ...fields,
});

const step = (
  by: VersionStep["by"],
  fields: Partial<VersionStep> = {},
): VersionStep => ({ by, at: null, prompt_name: null, ...fields });

const transcription: HistoryVersion = {
  text: "also die mail kannst du abschicken",
  steps: [step("transcription", { model: "whisper-large-v3-turbo" })],
};

const PROFILE = { id: "profile_1795300000001", name: "Arbeit" };

/** An AI step as recorded since 2026-11-29, with its request since
 * 2026-12-06. */
const recorded = (fields: Partial<VersionStep> = {}): VersionStep =>
  step("ai", {
    at: 1_795_300_000_000,
    prompt_name: "Diktat (DE/EN) · Arbeit",
    prompts: [{ name: "Diktat (DE/EN) · Arbeit", text: "Clean it up." }],
    profile: PROFILE,
    provider: "anthropic",
    model: "claude-fable-5-2",
    ...fields,
  });

const version = (...steps: VersionStep[]): HistoryVersion => ({
  text: "Du kannst die E-Mail abschicken.",
  steps,
});

type Entry = Pick<
  HistoryEntry,
  | "id"
  | "timestamp"
  | "versions"
  | "spoken_instruction"
  | "window_context"
  | "post_process_requested"
>;

const entry = (id: number, fields: Partial<Entry> = {}): Entry => ({
  id,
  timestamp: 1_795_300_000 + id,
  versions: [transcription],
  spoken_instruction: null,
  window_context: context(),
  post_process_requested: false,
  ...fields,
});

const REQUEST = {
  system:
    'You clean up dictations.\n\n<instructions name="Diktat">\nClean it up.\n</instructions>',
  user: "<transcript>\nalso die mail kannst du abschicken\n</transcript>",
  context_entry_ids: [1851, 1852, 1853, 1854, 1855],
};

// ---- where a provider runs ----------------------------------------------------

check(
  "DanyWhere's own model and Apple Intelligence run on this computer",
  () => {
    assert.equal(runsOnThisComputer("local"), true);
    assert.equal(runsOnThisComputer("apple_intelligence"), true);
  },
);

check("every other provider, and one not recorded, may not", () => {
  assert.equal(runsOnThisComputer("anthropic"), false);
  assert.equal(runsOnThisComputer("openrouter"), false);
  assert.equal(runsOnThisComputer("custom"), false);
  assert.equal(runsOnThisComputer(null), false);
});

// ---- what went along ----------------------------------------------------------

check(
  "a request names the dictation, its prompts, instruction, selection and earlier dictations",
  () => {
    const items = sentItems(
      recorded({
        prompts: [
          { name: "Grammar", text: "Fix the grammar." },
          { name: "Formal", text: "Make it formal." },
        ],
        spoken_instruction: true,
        instruction: "auf Englisch",
        selection: "context",
        request: REQUEST,
      }),
      { spoken_instruction: "auf Englisch" },
    );
    assert.deepEqual(items, [
      { kind: "dictation" },
      { kind: "prompts", count: 2 },
      { kind: "spokenInstruction" },
      { kind: "selection" },
      { kind: "earlierDictations", count: 5 },
    ]);
  },
);

check("an instruction typed in History is the user's own", () => {
  const items = sentItems(recorded({ instruction: "kürzer" }), {
    spoken_instruction: null,
  });
  assert.deepEqual(items, [
    { kind: "dictation" },
    { kind: "prompts", count: 1 },
    { kind: "typedInstruction" },
  ]);
});

check("an instruction alone sends no prompt", () => {
  const items = sentItems(
    recorded({ prompt_name: null, prompts: [], instruction: "kürzer" }),
    { spoken_instruction: null },
  );
  assert.deepEqual(items, [
    { kind: "dictation" },
    { kind: "typedInstruction" },
  ]);
});

check("a reworked selection went without a dictation", () => {
  const items = sentItems(
    recorded({
      prompt_name: null,
      prompts: [],
      spoken_instruction: true,
      instruction: "translate it",
      selection: "rework",
    }),
    { spoken_instruction: "translate it" },
  );
  assert.deepEqual(items, [
    { kind: "spokenInstruction" },
    { kind: "selection" },
  ]);
});

check(
  "a step from before the prompts were recorded names its prompt by its name",
  () => {
    const items = sentItems(step("ai", { prompt_name: "Grammar" }), {
      spoken_instruction: null,
    });
    assert.deepEqual(items, [
      { kind: "dictation" },
      { kind: "prompts", count: 1 },
    ]);
  },
);

check("earlier dictations count only from the recorded request", () => {
  const items = sentItems(
    recorded({ request: { ...REQUEST, context_entry_ids: [] } }),
    { spoken_instruction: null },
  );
  assert.deepEqual(items, [
    { kind: "dictation" },
    { kind: "prompts", count: 1 },
  ]);
});

// ---- the summary ---------------------------------------------------------------

check(
  "a dictation without post-processing that went nowhere sent nothing",
  () => {
    const summary = sentSummary(entry(1858), []);
    assert.equal(summary.requests.length, 0);
    assert.equal(summary.asContext.length, 0);
    assert.equal(summary.contextFallbackAt, null);
    assert.equal(summary.leftComputer, false);
    assert.deepEqual(summary.destinations, []);
  },
);

check("every AI step of every version is a request, in version order", () => {
  const first = recorded({ request: REQUEST });
  const second = recorded({
    at: 1_795_300_100_000,
    provider: "openrouter",
    model: "baidu/ernie-5.5-flash",
  });
  const summary = sentSummary(
    entry(1857, {
      versions: [
        transcription,
        version(step("transcription"), first),
        version(step("transcription"), second, step("user")),
      ],
    }),
    [],
  );
  assert.deepEqual(
    summary.requests.map((r) => [r.version, r.provider, r.model, r.local]),
    [
      [1, "anthropic", "claude-fable-5-2", false],
      [2, "openrouter", "baidu/ernie-5.5-flash", false],
    ],
  );
  assert.equal(summary.requests[0].request, REQUEST);
  assert.equal(summary.requests[1].request, null);
  assert.equal(summary.requests[0].atSeconds, 1_795_300_000);
  assert.equal(summary.requests[0].items.length, 3);
  assert.equal(summary.leftComputer, true);
  assert.deepEqual(summary.destinations, ["anthropic", "openrouter"]);
});

check("the same provider is one destination", () => {
  const summary = sentSummary(
    entry(1857, {
      versions: [transcription, version(recorded()), version(recorded())],
    }),
    [],
  );
  assert.deepEqual(summary.destinations, ["anthropic"]);
});

check("a request to a model on this computer didn't leave it", () => {
  const summary = sentSummary(
    entry(1857, {
      versions: [
        transcription,
        version(recorded({ provider: "local", model: "gemma-4-12b" })),
        version(recorded({ provider: "apple_intelligence", model: null })),
      ],
    }),
    [],
  );
  assert.deepEqual(
    summary.requests.map((r) => r.local),
    [true, true],
  );
  assert.equal(summary.leftComputer, false);
  assert.deepEqual(summary.destinations, []);
});

check("a step whose provider wasn't recorded counts as gone out", () => {
  const summary = sentSummary(
    entry(1700, {
      versions: [
        transcription,
        version(step("ai", { prompt_name: "Grammar" })),
      ],
    }),
    [],
  );
  assert.equal(summary.requests[0].local, false);
  assert.equal(summary.leftComputer, true);
  assert.deepEqual(summary.destinations, []);
});

// ---- sent as context of later dictations ----------------------------------------

const later = (id: number, ids: number[], steps: VersionStep[]): Entry =>
  entry(id, {
    versions: [transcription, version(step("transcription"), ...steps)],
    window_context: context({
      context_requested: true,
      context_entry_ids: ids,
    }),
  });

check(
  "later dictations that took it as context, grouped by their provider",
  () => {
    const users = [
      later(1860, [1855, 1856], [recorded({ provider: "anthropic" })]),
      later(1859, [1855], [recorded({ provider: "anthropic" })]),
      later(
        1862,
        [1855],
        [recorded({ provider: "local", model: "gemma-4-12b" })],
      ),
    ];
    const summary = sentSummary(
      entry(1855, {
        window_context: context({ sent_as_context_at: 1_795_301_862 }),
      }),
      users,
    );
    assert.deepEqual(
      summary.asContext.map((group) => [
        group.provider,
        group.local,
        group.timestamps,
      ]),
      [
        ["anthropic", false, [1_795_301_859, 1_795_301_860]],
        ["local", true, [1_795_301_862]],
      ],
    );
    assert.equal(summary.contextFallbackAt, null);
    assert.equal(summary.leftComputer, true);
    assert.deepEqual(summary.destinations, ["anthropic"]);
  },
);

check("only as context of a local model: it stayed here", () => {
  const summary = sentSummary(entry(1855), [
    later(
      1862,
      [1855],
      [recorded({ provider: "local", model: "gemma-4-12b" })],
    ),
  ]);
  assert.equal(summary.leftComputer, false);
});

check("the step whose request took it decides over the first AI step", () => {
  const summary = sentSummary(entry(1855), [
    later(
      1860,
      [1855],
      [
        recorded({
          at: 1_000,
          provider: "local",
          request: { ...REQUEST, context_entry_ids: [] },
        }),
        recorded({
          at: 2_000,
          provider: "openrouter",
          request: { ...REQUEST, context_entry_ids: [1855] },
        }),
      ],
    ),
  ]);
  assert.deepEqual(
    summary.asContext.map((group) => group.provider),
    ["openrouter"],
  );
});

check(
  "without such a request, the earliest AI step of the later dictation",
  () => {
    const summary = sentSummary(entry(1855), [
      later(
        1860,
        [1855],
        [
          recorded({ at: 2_000, provider: "openrouter" }),
          recorded({ at: 1_000, provider: "anthropic" }),
        ],
      ),
    ]);
    assert.deepEqual(
      summary.asContext.map((group) => group.provider),
      ["anthropic"],
    );
  },
);

check(
  "a later dictation without an AI step: provider unknown, gone out",
  () => {
    const summary = sentSummary(entry(1855), [later(1860, [1855], [])]);
    assert.deepEqual(
      summary.asContext.map((group) => [group.provider, group.local]),
      [[null, false]],
    );
    assert.equal(summary.leftComputer, true);
  },
);

check(
  "sent as context, the later dictations not loaded: when, and gone out",
  () => {
    const summary = sentSummary(
      entry(1855, {
        window_context: context({ sent_as_context_at: 1_795_301_860 }),
      }),
      [],
    );
    assert.equal(summary.asContext.length, 0);
    assert.equal(summary.contextFallbackAt, 1_795_301_860);
    assert.equal(summary.leftComputer, true);
  },
);

// DanyWhere (user, 2026-12-06, option a): an entry that went out as context
// stays in the stored requests of the later dictations when it is deleted;
// its delete button says so. Whichever provider they went to, local too.
check("went out as context: later dictations loaded that took it", () => {
  const summary = sentSummary(entry(1855), [
    later(
      1862,
      [1855],
      [recorded({ provider: "local", model: "gemma-4-12b" })],
    ),
  ]);
  assert.equal(wentOutAsContext(summary), true);
});

check("went out as context: only known by when", () => {
  const summary = sentSummary(
    entry(1855, {
      window_context: context({ sent_as_context_at: 1_795_301_860 }),
    }),
    [],
  );
  assert.equal(wentOutAsContext(summary), true);
});

check("its own requests alone are no going out as context", () => {
  const summary = sentSummary(
    entry(1857, { versions: [transcription, version(recorded())] }),
    [],
  );
  assert.equal(wentOutAsContext(summary), false);
  assert.equal(wentOutAsContext(sentSummary(entry(1858), [])), false);
});

// ---- who took an entry as context ------------------------------------------------

check("the later entries that took an entry as context, by its id", () => {
  const a = later(1860, [1855, 1856], []);
  const b = entry(1861, {
    versions: [
      transcription,
      version(
        recorded({ request: { ...REQUEST, context_entry_ids: [1856, 1861] } }),
      ),
    ],
  });
  const users = contextUsersOf([a, b, entry(1855), entry(1856)]);
  assert.deepEqual(
    (users.get(1855) ?? []).map((user) => user.id),
    [1860],
  );
  assert.deepEqual(
    (users.get(1856) ?? []).map((user) => user.id),
    [1860, 1861],
  );
  // An entry is never its own context.
  assert.equal(users.has(1861), false);
  assert.equal(users.has(1858), false);
});

check("an entry loaded twice (two lists) counts once", () => {
  const a = later(1860, [1855], []);
  const users = contextUsersOf([a, a]);
  assert.equal((users.get(1855) ?? []).length, 1);
});

// ---- the post-processing line ----------------------------------------------------

check("the version shown made by post-processing", () => {
  const made = entry(1857, { versions: [transcription, version(recorded())] });
  assert.equal(postProcessState(made, 1), "made");
  assert.equal(postProcessState(made, 0), "notThisVersion");
});

check("not post-processed, and not asked for", () => {
  assert.equal(postProcessState(entry(1858), 0), "none");
});

check("asked for, but no version has an AI step", () => {
  assert.equal(
    postProcessState(entry(1858, { post_process_requested: true }), 0),
    "noResult",
  );
});

console.log(`${checks - failures} of ${checks} checks passed`);
if (failures > 0) process.exit(1);
