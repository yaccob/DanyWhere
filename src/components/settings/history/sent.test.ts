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
  DictationRecord,
  EntryWindowContext,
  FailedRequest,
  HistoryEntry,
  HistoryVersion,
  VersionStep,
} from "@/bindings";
import {
  cloudTooltip,
  contextUsersOf,
  keyWentToServer,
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
  | "recording_servers"
  | "recording_servers_unreadable"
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

// DanyWhere: the text pieces a dictation put in with what was spoken
// went along, right after the dictation.
check("the text pieces a request carried come after the dictation", () => {
  const items = sentItems(recorded({ text_pieces: 2 }), {
    spoken_instruction: null,
  });
  assert.deepEqual(items, [
    { kind: "dictation" },
    { kind: "textPieces", count: 2 },
    { kind: "prompts", count: 1 },
  ]);
  // Without them, nothing more.
  assert.deepEqual(
    sentItems(recorded({ text_pieces: 0 }), { spoken_instruction: null }),
    [{ kind: "dictation" }, { kind: "prompts", count: 1 }],
  );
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

// DanyWhere: an instruction alone, nothing dictated (`transcription_text`
// empty), sends no dictation: the pieces of the text, or nothing but the
// instruction. A step History added later sent the version it worked on.
check("an instruction alone with nothing dictated sends no dictation", () => {
  const alone = recorded({
    prompt_name: null,
    prompts: [],
    spoken_instruction: true,
    instruction: "translate it",
    text_pieces: 1,
  });
  const alonesEntry = {
    spoken_instruction: "translate it",
    transcription_text: "",
  };
  assert.deepEqual(sentItems(alone, alonesEntry), [
    { kind: "textPieces", count: 1 },
    { kind: "spokenInstruction" },
  ]);
  // White space alone is nothing dictated either.
  assert.deepEqual(
    sentItems(
      { ...alone, text_pieces: 0 },
      { ...alonesEntry, transcription_text: " \n" },
    ),
    [{ kind: "spokenInstruction" }],
  );
  // Something dictated goes along.
  assert.deepEqual(
    sentItems(alone, { ...alonesEntry, transcription_text: "Hallo" }),
    [
      { kind: "dictation" },
      { kind: "textPieces", count: 1 },
      { kind: "spokenInstruction" },
    ],
  );
  // The wand's step later sends the text it works on.
  assert.deepEqual(
    sentItems({ ...alone, text_pieces: 0, added_later: true }, alonesEntry),
    [{ kind: "dictation" }, { kind: "spokenInstruction" }],
  );
  // And so does the line "Sent" of the entry.
  const summary = sentSummary(
    {
      ...entry(1859, {
        spoken_instruction: "translate it",
        versions: [
          { text: "", steps: [step("transcription")] },
          { text: "Hello", steps: [alone] },
        ],
      }),
      transcription_text: "",
    },
    [],
  );
  assert.deepEqual(summary.requests[0].items, [
    { kind: "textPieces", count: 1 },
    { kind: "spokenInstruction" },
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

// DanyWhere (user, 2026-12-08, "88"): the line "Sent" names the known terms
// a request carried, the word lists' terms in its <known_terms> block
// (`prompt_frame.rs`, `append_known_terms`). They are counted in the
// request as it was stored: the block's lines after its explanation, up to
// the words possibly misheard.

const TERMS_EXPLANATION =
  "Names and terms from the speaker's word lists, written as they should appear. Where the transcript has a word or phrase that sounds like one of them but does not fit the context, write the term as listed; keep every word that fits the context as dictated.";

/** The block as the backend writes it after the instructions. */
const knownTerms = (terms: string[], misheard: string[] = []): string => {
  const heard = ["", "Possibly misheard in this dictation:", ...misheard];
  const hints = misheard.length > 0 ? heard : [];
  const lines = [TERMS_EXPLANATION, ...terms, ...hints];
  return `<known_terms>\n${lines.join("\n")}\n</known_terms>`;
};

const FOUR_TERMS = ["Sharplight", "DanyWhere", "Trooper.AI", "Parakeet Ultra"];

/** A request with `block` after its instructions. */
const requestWith = (block: string, ids: number[] = []) => ({
  system: `You process the output of a speech recognition system.\n\nInstructions:\nClean it up.\n\n${block}`,
  user: REQUEST.user,
  context_entry_ids: ids,
});

/** What a recorded step with `request` and no instruction sent. */
const sentWith = (request: VersionStep["request"]) =>
  sentItems(recorded({ request }), { spoken_instruction: null });

check("a request names its known terms, after the instruction", () => {
  const request = requestWith(knownTerms(FOUR_TERMS), [1851, 1852, 1853]);
  const made = recorded({
    spoken_instruction: true,
    instruction: "auf Englisch",
    selection: "context",
    request,
  });
  const items = sentItems(made, { spoken_instruction: "auf Englisch" });
  assert.deepEqual(items, [
    { kind: "dictation" },
    { kind: "prompts", count: 1 },
    { kind: "spokenInstruction" },
    { kind: "knownTerms", count: 4 },
    { kind: "selection" },
    { kind: "earlierDictations", count: 3 },
  ]);
});

check("after the prompts where no instruction went along", () => {
  assert.deepEqual(sentWith(requestWith(knownTerms(["Sharplight"]))), [
    { kind: "dictation" },
    { kind: "prompts", count: 1 },
    { kind: "knownTerms", count: 1 },
  ]);
});

check("the block's explanation and the words misheard are no terms", () => {
  const heard = ['"Scharf Leid" (Sharplight?)', '"Denny wer" (DanyWhere?)'];
  const block = knownTerms(["Sharplight", "DanyWhere"], heard);
  assert.deepEqual(sentWith(requestWith(block)), [
    { kind: "dictation" },
    { kind: "prompts", count: 1 },
    { kind: "knownTerms", count: 2 },
  ]);
});

check("the known terms of a request that went as one message count", () => {
  const { system, user } = requestWith(knownTerms(FOUR_TERMS));
  const whole = { system: null, user: `${system}\n\n${user}` };
  assert.deepEqual(sentWith(whole)[2], { kind: "knownTerms", count: 4 });
});

check("a step without a recorded request says nothing about terms", () => {
  for (const request of [undefined, null]) {
    assert.deepEqual(sentWith(request), [
      { kind: "dictation" },
      { kind: "prompts", count: 1 },
    ]);
  }
});

check("the summary's request carries its known terms", () => {
  const made = recorded({ request: requestWith(knownTerms(FOUR_TERMS)) });
  const dictation = entry(1857, { versions: [transcription, version(made)] });
  assert.deepEqual(sentSummary(dictation, []).requests[0].items, [
    { kind: "dictation" },
    { kind: "prompts", count: 1 },
    { kind: "knownTerms", count: 4 },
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

// A later dictation D ran with the local model and took the entry along;
// pasted into another application, whose profile did D again with a
// provider, again with the entry (`VersionStep.replaced` keeps D's own
// step). Where several steps took it along, the one that left this
// computer counts, and of those the surest, whichever order they are in.
const tookIt = (fields: Partial<VersionStep>): VersionStep =>
  recorded({ request: { ...REQUEST, context_entry_ids: [1855] }, ...fields });
const LOCAL_TOOK = tookIt({ provider: "local", model: "gemma-4-12b" });
const ANTHROPIC_TOOK = tookIt({ provider: "anthropic" });
const OPENROUTER_TOOK = tookIt({ provider: "openrouter" });
/** The local model, after a server that may have got the job first. */
const MAYBE_SERVER_TOOK = tookIt({
  provider: "local",
  model: "gemma-4-12b",
  server: {
    name: "trooper-frankfurt",
    part: "unreachable",
    sent: true,
    unsure: true,
  },
});
const redoneAs = (own: VersionStep, redo: VersionStep): Entry =>
  later(1860, [1855], [{ ...redo, replaced: own }]);
const contextWay = (user: Entry) =>
  sentSummary(entry(1855), [user]).asContext.map((group) => [
    group.provider,
    group.local,
    group.server?.name ?? null,
    group.maybe,
  ]);

check(
  "taken along by the local model, then by a provider: the provider",
  () => {
    assert.deepEqual(contextWay(redoneAs(LOCAL_TOOK, ANTHROPIC_TOOK)), [
      ["anthropic", false, null, false],
    ]);
    assert.equal(
      sentSummary(entry(1855), [redoneAs(LOCAL_TOOK, ANTHROPIC_TOOK)]).wentOut,
      "yes",
    );
  },
);

check(
  "taken along by a provider, then by the local model: the provider",
  () => {
    assert.deepEqual(contextWay(redoneAs(ANTHROPIC_TOOK, LOCAL_TOOK)), [
      ["anthropic", false, null, false],
    ]);
    assert.equal(
      sentSummary(entry(1855), [redoneAs(ANTHROPIC_TOOK, LOCAL_TOOK)]).wentOut,
      "yes",
    );
  },
);

check("taken along by two providers: the first that took it", () => {
  assert.deepEqual(contextWay(redoneAs(ANTHROPIC_TOOK, OPENROUTER_TOOK)), [
    ["anthropic", false, null, false],
  ]);
  assert.deepEqual(contextWay(redoneAs(OPENROUTER_TOOK, ANTHROPIC_TOOK)), [
    ["openrouter", false, null, false],
  ]);
});

check("sent surely goes before may have, in either order", () => {
  for (const user of [
    redoneAs(MAYBE_SERVER_TOOK, ANTHROPIC_TOOK),
    redoneAs(ANTHROPIC_TOOK, MAYBE_SERVER_TOOK),
  ]) {
    assert.deepEqual(contextWay(user), [["anthropic", false, null, false]]);
  }
});

check("may have goes before stayed here, in either order", () => {
  for (const user of [
    redoneAs(LOCAL_TOOK, MAYBE_SERVER_TOOK),
    redoneAs(MAYBE_SERVER_TOOK, LOCAL_TOOK),
  ]) {
    assert.deepEqual(contextWay(user), [
      ["local", true, "trooper-frankfurt", true],
    ]);
    assert.equal(sentSummary(entry(1855), [user]).wentOut, "maybe");
  }
});

check("taken along by the local model twice: it stayed here", () => {
  const user = redoneAs(LOCAL_TOOK, LOCAL_TOOK);
  assert.deepEqual(contextWay(user), [["local", true, null, false]]);
  assert.equal(sentSummary(entry(1855), [user]).wentOut, "no");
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

// ---- a DanyWhere server ----------------------------------------------------------
// DanyWhere (user, 2026-12-08): the recording of a dictation made with a
// DanyWhere server set goes to that server, for its text or for the words
// shown while it records. The transcription's step says whether it did
// (`VersionStep.server.sent`), and the line "Sent" counts it: until now it
// said "nothing" of a dictation without post-processing whose audio had
// gone to the server.

type Server = NonNullable<VersionStep["server"]>;

const SERVER_RAN: Server = {
  name: "trooper-frankfurt",
  part: "ran",
  sent: true,
};

const heardWith = (
  server: Server | undefined,
  at: number | null = 1_795_300_000_000,
): HistoryVersion => ({
  text: "also die mail kannst du abschicken",
  steps: [step("transcription", { at, model: "parakeet-ultra", server })],
});

check("a recording the server transcribed left this computer for it", () => {
  const summary = sentSummary(
    entry(1860, { versions: [heardWith(SERVER_RAN)] }),
    [],
  );
  assert.deepEqual(summary.recordings, [
    { version: 0, server: "trooper-frankfurt", atSeconds: 1_795_300_000 },
  ]);
  assert.equal(summary.leftComputer, true);
  assert.deepEqual(summary.servers, ["trooper-frankfurt"]);
  // No request to a provider, and no provider it went to.
  assert.deepEqual(summary.requests, []);
  assert.deepEqual(summary.destinations, []);
});

check(
  "a recording the server got and this computer transcribed left it too",
  () => {
    for (const part of ["failed", "not_offered", "not_asked"] as const) {
      const summary = sentSummary(
        entry(1861, {
          versions: [
            heardWith({ name: "trooper-frankfurt", part, sent: true }),
          ],
        }),
        [],
      );
      assert.equal(summary.recordings.length, 1, part);
      assert.equal(summary.leftComputer, true, part);
      assert.deepEqual(summary.servers, ["trooper-frankfurt"], part);
    }
  },
);

check("a recording the server never got stayed on this computer", () => {
  for (const server of [
    { part: "unreachable" },
    { name: "trooper-frankfurt", part: "not_offered" },
    { name: "trooper-frankfurt", part: "failed", sent: false },
  ] as Server[]) {
    const summary = sentSummary(
      entry(1862, { versions: [heardWith(server)] }),
      [],
    );
    assert.deepEqual(summary.recordings, [], server.part);
    assert.equal(summary.leftComputer, false, server.part);
    assert.deepEqual(summary.servers, [], server.part);
  }
});

check("a dictation made without a server set sends no recording", () => {
  const summary = sentSummary(
    entry(1863, { versions: [heardWith(undefined)] }),
    [],
  );
  assert.deepEqual(summary.recordings, []);
  assert.deepEqual(summary.servers, []);
  assert.equal(summary.leftComputer, false);
});

check("a server without a known name got the recording all the same", () => {
  for (const name of [undefined, null, "  "]) {
    const summary = sentSummary(
      entry(1864, {
        versions: [heardWith({ name, part: "not_asked", sent: true })],
      }),
      [],
    );
    assert.deepEqual(
      summary.recordings.map((r) => r.server),
      [null],
    );
    assert.deepEqual(summary.servers, [null]);
    assert.equal(summary.leftComputer, true);
  }
});

check("every transcription a server got counts, and each server once", () => {
  const summary = sentSummary(
    entry(1865, {
      versions: [
        heardWith(SERVER_RAN, 1_795_300_000_000),
        version(recorded()),
        heardWith(SERVER_RAN, 1_795_300_900_000),
        heardWith(
          { name: "wohnzimmer", part: "ran", sent: true },
          1_795_301_800_000,
        ),
      ],
    }),
    [],
  );
  assert.deepEqual(
    summary.recordings.map((r) => [r.version, r.server, r.atSeconds]),
    [
      [0, "trooper-frankfurt", 1_795_300_000],
      [2, "trooper-frankfurt", 1_795_300_900],
      [3, "wohnzimmer", 1_795_301_800],
    ],
  );
  assert.deepEqual(summary.servers, ["trooper-frankfurt", "wohnzimmer"]);
  // The request to the provider is still its own row and destination.
  assert.equal(summary.requests.length, 1);
  assert.deepEqual(summary.destinations, ["anthropic"]);
});

// DanyWhere: what the entry keeps of the servers that got its recording,
// apart from its versions (`HistoryEntry.recording_servers`): a version
// deleted, the same text transcribed again or a stack started anew took
// the step that said so.
check(
  "a server the entry keeps got the recording, whatever its versions say",
  () => {
    for (const name of ["DanyWhere", "trooper-frankfurt", "sharplight-büro"]) {
      const summary = sentSummary(
        entry(1866, {
          versions: [heardWith(undefined)],
          recording_servers: [{ name, at: 1_795_300_000_000 }],
        }),
        [],
      );
      assert.deepEqual(
        summary.recordings,
        [{ version: null, server: name, atSeconds: 1_795_300_000 }],
        name,
      );
      assert.deepEqual(summary.servers, [name], name);
      assert.equal(summary.wentOut, "yes", name);
      assert.equal(summary.leftComputer, true, name);
    }
  },
);

check("a server a step still names is said once, with its version", () => {
  const summary = sentSummary(
    entry(1867, {
      versions: [heardWith(SERVER_RAN, 1_795_300_900_000)],
      recording_servers: [
        { name: "trooper-frankfurt", at: 1_795_300_000_000 },
        { name: null, at: null },
      ],
    }),
    [],
  );
  assert.deepEqual(
    summary.recordings.map((r) => [r.version, r.server, r.atSeconds]),
    [
      [0, "trooper-frankfurt", 1_795_300_900],
      [null, null, null],
    ],
  );
  assert.deepEqual(summary.servers, ["trooper-frankfurt", null]);
});

check("a server that may have got the recording is said as maybe", () => {
  const summary = sentSummary(
    entry(1868, {
      versions: [heardWith(undefined)],
      recording_servers: [
        { name: "trooper-frankfurt", at: 1_795_300_000_000, unsure: true },
      ],
    }),
    [],
  );
  assert.deepEqual(summary.recordings, []);
  assert.deepEqual(summary.servers, ["trooper-frankfurt"]);
  assert.deepEqual(summary.maybeServers, ["trooper-frankfurt"]);
  assert.equal(summary.wentOut, "maybe");
});

check("an entry that keeps no server says what its steps say", () => {
  for (const recording_servers of [undefined, []]) {
    const summary = sentSummary(
      entry(1869, { versions: [heardWith(undefined)], recording_servers }),
      [],
    );
    assert.deepEqual(summary.recordings, []);
    assert.equal(summary.wentOut, "no");
  }
});

check(
  "kept servers this version can't read are unknown, never 'nothing'",
  () => {
    const summary = sentSummary(
      entry(1871, {
        versions: [heardWith(undefined)],
        recording_servers: [],
        recording_servers_unreadable: true,
      }),
      [],
    );
    assert.equal(summary.recordingServersUnreadable, true);
    assert.equal(summary.wentOut, "unknown");
    // What a step still says holds.
    const said = sentSummary(
      entry(1872, {
        versions: [
          heardWith({ name: "trooper-frankfurt", part: "ran", sent: true }),
        ],
        recording_servers_unreadable: true,
      }),
      [],
    );
    assert.equal(said.wentOut, "yes");
  },
);

// ---- a post-processing a DanyWhere server had to do with ------------------------
// DanyWhere (user, 2026-12-08, "63: a"): a post-processing's request that
// reached a DanyWhere server left this computer for it, whoever
// post-processed then: a model of the server's own (the step has no
// provider, and no provider got anything), the profile's provider asked by
// the server, or, where the server didn't get it done, the profile's
// provider asked from this computer.

/** A post-processing by a model of the server's own: no provider. */
const byServerModel = (fields: Partial<VersionStep> = {}): VersionStep =>
  recorded({
    provider: null,
    model: "gemma-4-12b",
    server: SERVER_RAN,
    ...fields,
  });

check(
  "a request a model of the server's own ran went to the server alone",
  () => {
    const summary = sentSummary(
      entry(1870, { versions: [transcription, version(byServerModel())] }),
      [],
    );
    assert.equal(summary.requests.length, 1);
    const [request] = summary.requests;
    assert.deepEqual(request.server, {
      name: "trooper-frankfurt",
      role: "own_model",
      maybe: false,
      withKey: false,
    });
    assert.equal(request.provider, null);
    assert.equal(request.model, "gemma-4-12b");
    assert.equal(request.local, false);
    assert.deepEqual(request.items, [
      { kind: "dictation" },
      { kind: "prompts", count: 1 },
    ]);
    assert.equal(summary.leftComputer, true);
    assert.deepEqual(summary.servers, ["trooper-frankfurt"]);
    // No provider got anything.
    assert.deepEqual(summary.destinations, []);
    assert.deepEqual(summary.recordings, []);
  },
);

check(
  "a request the server handed on went to the server and the provider",
  () => {
    const summary = sentSummary(
      entry(1871, {
        versions: [transcription, version(recorded({ server: SERVER_RAN }))],
      }),
      [],
    );
    const [request] = summary.requests;
    assert.deepEqual(request.server, {
      name: "trooper-frankfurt",
      role: "forwarded",
      maybe: false,
      withKey: false,
    });
    assert.equal(request.provider, "anthropic");
    assert.equal(summary.leftComputer, true);
    assert.deepEqual(summary.servers, ["trooper-frankfurt"]);
    assert.deepEqual(summary.destinations, ["anthropic"]);
  },
);

check(
  "a request the server got and didn't get done went to it and, from here, to the provider",
  () => {
    for (const part of ["failed", "not_offered", "unreachable"] as const) {
      const summary = sentSummary(
        entry(1872, {
          versions: [
            transcription,
            version(
              recorded({
                server: { name: "trooper-frankfurt", part, sent: true },
              }),
            ),
          ],
        }),
        [],
      );
      assert.deepEqual(
        summary.requests[0].server,
        {
          name: "trooper-frankfurt",
          role: "provider_instead",
          maybe: false,
          withKey: false,
        },
        part,
      );
      assert.deepEqual(summary.servers, ["trooper-frankfurt"], part);
      assert.deepEqual(summary.destinations, ["anthropic"], part);
      assert.equal(summary.leftComputer, true, part);
    }
  },
);

check(
  "a request the server got left this computer, also when a model on this computer post-processed then",
  () => {
    const summary = sentSummary(
      entry(1873, {
        versions: [
          transcription,
          version(
            recorded({
              provider: "local",
              model: "gemma-4-12b",
              server: { name: "trooper-frankfurt", part: "failed", sent: true },
            }),
          ),
        ],
      }),
      [],
    );
    assert.equal(summary.requests[0].local, true);
    assert.equal(summary.leftComputer, true);
    assert.deepEqual(summary.servers, ["trooper-frankfurt"]);
    assert.deepEqual(summary.destinations, []);
  },
);

check("a request the server never got went to the provider alone", () => {
  for (const server of [
    { part: "unreachable" },
    { name: "trooper-frankfurt", part: "not_offered" },
    { name: "trooper-frankfurt", part: "failed", sent: false },
  ] as Server[]) {
    const summary = sentSummary(
      entry(1874, {
        versions: [transcription, version(recorded({ server }))],
      }),
      [],
    );
    assert.equal(summary.requests[0].server, null, server.part);
    assert.deepEqual(summary.servers, [], server.part);
    assert.deepEqual(summary.destinations, ["anthropic"], server.part);
    // With a model on this computer, nothing left it.
    const local = sentSummary(
      entry(1875, {
        versions: [
          transcription,
          version(
            recorded({ provider: "local", model: "gemma-4-12b", server }),
          ),
        ],
      }),
      [],
    );
    assert.equal(local.leftComputer, false, server.part);
    assert.deepEqual(local.servers, [], server.part);
  }
});

check("a request no server was to run is as it was", () => {
  for (const server of [undefined, null]) {
    const summary = sentSummary(
      entry(1876, {
        versions: [transcription, version(recorded({ server }))],
      }),
      [],
    );
    assert.equal(summary.requests[0].server, null);
    assert.deepEqual(summary.servers, []);
    assert.deepEqual(summary.destinations, ["anthropic"]);
    assert.equal(summary.leftComputer, true);
  }
  // A step from before providers were recorded still counts as gone out,
  // to a provider not known.
  const old = sentSummary(
    entry(1700, {
      versions: [
        transcription,
        version(step("ai", { prompt_name: "Grammar" })),
      ],
    }),
    [],
  );
  assert.equal(old.requests[0].server, null);
  assert.equal(old.requests[0].provider, null);
  assert.deepEqual(old.servers, []);
});

check("a server whose name isn't known got the request all the same", () => {
  const summary = sentSummary(
    entry(1877, {
      versions: [
        transcription,
        version(byServerModel({ server: { part: "ran", sent: true } })),
      ],
    }),
    [],
  );
  assert.deepEqual(summary.requests[0].server, {
    name: null,
    role: "own_model",
    maybe: false,
    withKey: false,
  });
  assert.deepEqual(summary.servers, [null]);
  assert.equal(summary.leftComputer, true);
});

check("the server that got the recording and the request is one server", () => {
  const summary = sentSummary(
    entry(1878, {
      versions: [heardWith(SERVER_RAN), version(byServerModel())],
    }),
    [],
  );
  assert.equal(summary.recordings.length, 1);
  assert.equal(summary.requests.length, 1);
  assert.deepEqual(summary.servers, ["trooper-frankfurt"]);
  // Another server's request is another server.
  const two = sentSummary(
    entry(1879, {
      versions: [
        heardWith(SERVER_RAN),
        version(
          byServerModel({
            server: { name: "wohnzimmer", part: "ran", sent: true },
          }),
        ),
      ],
    }),
    [],
  );
  assert.deepEqual(two.servers, ["trooper-frankfurt", "wohnzimmer"]);
});

check(
  "a step a server ran is a recorded one: its prompts count as recorded",
  () => {
    // Without prompts it ran with an instruction alone; the name it keeps
    // is no prompt from before they were recorded.
    const items = sentItems(
      step("ai", {
        prompt_name: "Grammar",
        instruction: "kürzer",
        server: SERVER_RAN,
      }),
      { spoken_instruction: null },
    );
    assert.deepEqual(items, [
      { kind: "dictation" },
      { kind: "typedInstruction" },
    ]);
  },
);

// ---- the profile's API key at a DanyWhere server ---------------------------------
// DanyWhere (user, 2026-12-08, "79" and "84: a"): a request the server
// handed on carried the profile's API key for the provider to the server
// (`JobModel::Forwarded`); the line "Sent" says so. A model of the server's
// own is asked without a key. Where the server got a request and didn't get
// it done, a step says since the user's "102: a" (2026-12-08) whether the
// job the server got was one to hand on with the key
// (`StepServer.with_key`). A step from before that was kept doesn't say
// what kind of job the server got, and nothing is said there.

/** The server of the one request of a dictation post-processed by `made`. */
const serverOf = (made: VersionStep) =>
  sentSummary(entry(1880, { versions: [transcription, version(made)] }), [])
    .requests[0].server;

check(
  "the profile's API key went to the server with a request it handed on",
  () => {
    assert.equal(
      keyWentToServer(serverOf(recorded({ server: SERVER_RAN }))),
      true,
    );
    // Whatever the server is called.
    assert.equal(
      keyWentToServer(
        serverOf(recorded({ server: { part: "ran", sent: true } })),
      ),
      true,
    );
  },
);

check("a model of the server's own was asked without a key", () => {
  assert.equal(keyWentToServer(serverOf(byServerModel())), false);
});

check("without a server no key went to one", () => {
  for (const server of [undefined, null]) {
    assert.equal(keyWentToServer(serverOf(recorded({ server }))), false);
  }
  // Nor where the server that was to run it never got the request.
  for (const server of [
    { part: "unreachable" },
    { name: "trooper-frankfurt", part: "not_offered" },
    { name: "trooper-frankfurt", part: "failed", sent: false },
  ] as Server[]) {
    assert.equal(
      keyWentToServer(serverOf(recorded({ server }))),
      false,
      server.part,
    );
  }
  // A step from before providers were recorded.
  assert.equal(
    keyWentToServer(serverOf(step("ai", { prompt_name: "Grammar" }))),
    false,
  );
});

check(
  "where the server got it and didn't get it done and the step says nothing of a key: not said",
  () => {
    // A step from before the key was kept, and one whose server got a job
    // for a model of its own.
    for (const said of [undefined, false]) {
      for (const part of ["failed", "unreachable", "not_offered"] as const) {
        const server = serverOf(
          recorded({
            server: {
              name: "trooper-frankfurt",
              part,
              sent: true,
              with_key: said,
            },
          }),
        );
        assert.equal(server?.role, "provider_instead", part);
        assert.equal(keyWentToServer(server), false, part);
      }
    }
  },
);

// DanyWhere (user, 2026-12-08, "102: a"): a step keeps whether the job the
// server got carried the profile's API key (`StepServer.with_key`), so the
// key is named on the way back too: the server got a job to hand on and
// didn't get it done, and this computer asked the provider then.

check("the summary carries what the step says of the key", () => {
  assert.deepEqual(
    serverOf(recorded({ server: { ...SERVER_RAN, with_key: true } })),
    {
      name: "trooper-frankfurt",
      role: "forwarded",
      maybe: false,
      withKey: true,
    },
  );
  for (const said of [undefined, false]) {
    assert.deepEqual(
      serverOf(recorded({ server: { ...SERVER_RAN, with_key: said } })),
      {
        name: "trooper-frankfurt",
        role: "forwarded",
        maybe: false,
        withKey: false,
      },
    );
  }
});

check(
  "the way back: the server got a job to hand on, and the key with it",
  () => {
    for (const part of ["failed", "unreachable"] as const) {
      const server = serverOf(
        recorded({
          server: {
            name: "trooper-frankfurt",
            part,
            sent: true,
            with_key: true,
          },
        }),
      );
      assert.deepEqual(
        server,
        {
          name: "trooper-frankfurt",
          role: "provider_instead",
          maybe: false,
          withKey: true,
        },
        part,
      );
      assert.equal(keyWentToServer(server), true, part);
    }
    // Whatever the server is called.
    assert.equal(
      keyWentToServer(
        serverOf(
          recorded({ server: { part: "failed", sent: true, with_key: true } }),
        ),
      ),
      true,
    );
  },
);

check(
  "a request that never reached the server took no key to it, whatever the step says",
  () => {
    for (const server of [
      { part: "unreachable", with_key: true },
      { name: "trooper-frankfurt", part: "not_offered", with_key: true },
      {
        name: "trooper-frankfurt",
        part: "failed",
        sent: false,
        with_key: true,
      },
    ] as Server[]) {
      const reached = serverOf(recorded({ server }));
      assert.equal(reached, null, server.part);
      assert.equal(keyWentToServer(reached), false, server.part);
    }
  },
);

check("handed on: the key went, with the step saying so and without", () => {
  for (const said of [true, false, undefined]) {
    assert.equal(
      keyWentToServer(
        serverOf(recorded({ server: { ...SERVER_RAN, with_key: said } })),
      ),
      true,
      String(said),
    );
  }
});

check(
  "a model of the server's own was asked without a key, whatever the step says",
  () => {
    const server = serverOf(
      byServerModel({ server: { ...SERVER_RAN, with_key: true } }),
    );
    assert.equal(server?.role, "own_model");
    assert.equal(keyWentToServer(server), false);
  },
);

// ---- as context of later dictations a DanyWhere server had to do with -----------
// DanyWhere (user, 2026-12-08, "79"): a later dictation that took the entry
// as context sent it wherever its own request went: to the DanyWhere server
// alone where a model of the server's own post-processed, to the server and
// through it to the provider, or to the server and then, from this computer,
// to the provider where the server didn't get it done. Until now the line
// named no destination for the first, and only the provider for the others.

const SERVER_FAILED: Server = {
  name: "trooper-frankfurt",
  part: "failed",
  sent: true,
};

/** What the summary says of where the entry went as context. */
const contextSends = (summary: ReturnType<typeof sentSummary>) =>
  summary.asContext.map((group) => [
    group.provider,
    group.local,
    group.server,
    group.timestamps,
  ]);

check(
  "as context of a dictation a model of the server's own post-processed: to the server, to no provider",
  () => {
    const summary = sentSummary(entry(1855), [
      later(1860, [1855], [byServerModel()]),
    ]);
    assert.deepEqual(contextSends(summary), [
      [
        null,
        false,
        { name: "trooper-frankfurt", role: "own_model" },
        [1_795_301_860],
      ],
    ]);
    assert.equal(summary.leftComputer, true);
    assert.deepEqual(summary.servers, ["trooper-frankfurt"]);
    assert.deepEqual(summary.destinations, []);
    assert.equal(wentOutAsContext(summary), true);
  },
);

check(
  "as context of a dictation the server handed on: to the server and the provider",
  () => {
    const summary = sentSummary(entry(1855), [
      later(1860, [1855], [recorded({ server: SERVER_RAN })]),
    ]);
    assert.deepEqual(contextSends(summary), [
      [
        "anthropic",
        false,
        { name: "trooper-frankfurt", role: "forwarded" },
        [1_795_301_860],
      ],
    ]);
    assert.deepEqual(summary.servers, ["trooper-frankfurt"]);
    assert.deepEqual(summary.destinations, ["anthropic"]);
  },
);

check(
  "as context of a dictation the server got and didn't get done: to it and, from here, to the provider",
  () => {
    for (const part of ["failed", "unreachable", "not_offered"] as const) {
      const summary = sentSummary(entry(1855), [
        later(
          1860,
          [1855],
          [
            recorded({
              server: { name: "trooper-frankfurt", part, sent: true },
            }),
          ],
        ),
      ]);
      assert.deepEqual(
        contextSends(summary),
        [
          [
            "anthropic",
            false,
            { name: "trooper-frankfurt", role: "provider_instead" },
            [1_795_301_860],
          ],
        ],
        part,
      );
      assert.deepEqual(summary.servers, ["trooper-frankfurt"], part);
      assert.deepEqual(summary.destinations, ["anthropic"], part);
    }
  },
);

check(
  "the server got the context, a model on this computer post-processed then: it left this computer",
  () => {
    const summary = sentSummary(entry(1855), [
      later(
        1860,
        [1855],
        [
          recorded({
            provider: "local",
            model: "gemma-4-12b",
            server: SERVER_FAILED,
          }),
        ],
      ),
    ]);
    assert.deepEqual(contextSends(summary), [
      [
        "local",
        true,
        { name: "trooper-frankfurt", role: "provider_instead" },
        [1_795_301_860],
      ],
    ]);
    assert.equal(summary.leftComputer, true);
    assert.deepEqual(summary.servers, ["trooper-frankfurt"]);
    assert.deepEqual(summary.destinations, []);
  },
);

check(
  "as context of a dictation whose server never got it: as without a server",
  () => {
    for (const server of [
      { part: "unreachable" },
      { name: "trooper-frankfurt", part: "not_offered" },
      { name: "trooper-frankfurt", part: "failed", sent: false },
    ] as Server[]) {
      const summary = sentSummary(entry(1855), [
        later(1860, [1855], [recorded({ server })]),
      ]);
      assert.deepEqual(
        contextSends(summary),
        [["anthropic", false, null, [1_795_301_860]]],
        server.part,
      );
      assert.deepEqual(summary.servers, [], server.part);
      // With a model on this computer, it stayed here.
      const local = sentSummary(entry(1855), [
        later(
          1860,
          [1855],
          [recorded({ provider: "local", model: "gemma-4-12b", server })],
        ),
      ]);
      assert.equal(local.leftComputer, false, server.part);
    }
  },
);

check("as context of a dictation made without a server: as it was", () => {
  for (const server of [undefined, null]) {
    const summary = sentSummary(entry(1855), [
      later(1860, [1855], [recorded({ server })]),
    ]);
    assert.deepEqual(contextSends(summary), [
      ["anthropic", false, null, [1_795_301_860]],
    ]);
    assert.deepEqual(summary.servers, []);
  }
  // A later dictation from before providers were recorded, and one without
  // an AI step.
  const old = sentSummary(entry(1855), [
    later(1859, [1855], [step("ai", { prompt_name: "Grammar" })]),
    later(1860, [1855], []),
  ]);
  assert.deepEqual(contextSends(old), [
    [null, false, null, [1_795_301_859, 1_795_301_860]],
  ]);
});

check(
  "later dictations that went the same way are one group, another way another",
  () => {
    const summary = sentSummary(entry(1855), [
      later(1859, [1855], [recorded()]),
      later(1860, [1855], [recorded({ server: SERVER_RAN })]),
      later(1861, [1855], [recorded({ server: SERVER_RAN })]),
      later(1862, [1855], [recorded({ server: SERVER_FAILED })]),
      later(
        1863,
        [1855],
        [recorded({ server: { name: "wohnzimmer", part: "ran", sent: true } })],
      ),
      later(1864, [1855], [byServerModel()]),
      later(1865, [1855], [recorded()]),
    ]);
    assert.deepEqual(contextSends(summary), [
      ["anthropic", false, null, [1_795_301_859, 1_795_301_865]],
      [
        "anthropic",
        false,
        { name: "trooper-frankfurt", role: "forwarded" },
        [1_795_301_860, 1_795_301_861],
      ],
      [
        "anthropic",
        false,
        { name: "trooper-frankfurt", role: "provider_instead" },
        [1_795_301_862],
      ],
      [
        "anthropic",
        false,
        { name: "wohnzimmer", role: "forwarded" },
        [1_795_301_863],
      ],
      [
        null,
        false,
        { name: "trooper-frankfurt", role: "own_model" },
        [1_795_301_864],
      ],
    ]);
    // Each server once, first use first; the provider once.
    assert.deepEqual(summary.servers, ["trooper-frankfurt", "wohnzimmer"]);
    assert.deepEqual(summary.destinations, ["anthropic"]);
  },
);

check(
  "what a later dictation's step says of its key is no part of the way the entry went",
  () => {
    // DanyWhere (user, 2026-12-08, "102: a"): the key is said of that
    // dictation's own request, in its own entry. Here the dictations whose
    // server got a job with the key and without it share one group, and the
    // group names the server alone.
    const summary = sentSummary(entry(1855), [
      later(1860, [1855], [recorded({ server: SERVER_FAILED })]),
      later(
        1861,
        [1855],
        [recorded({ server: { ...SERVER_FAILED, with_key: true } })],
      ),
      later(1862, [1855], [recorded({ server: SERVER_RAN })]),
      later(
        1863,
        [1855],
        [recorded({ server: { ...SERVER_RAN, with_key: true } })],
      ),
    ]);
    assert.deepEqual(contextSends(summary), [
      [
        "anthropic",
        false,
        { name: "trooper-frankfurt", role: "provider_instead" },
        [1_795_301_860, 1_795_301_861],
      ],
      [
        "anthropic",
        false,
        { name: "trooper-frankfurt", role: "forwarded" },
        [1_795_301_862, 1_795_301_863],
      ],
    ]);
  },
);

check("a server whose name isn't known got the context all the same", () => {
  const summary = sentSummary(entry(1855), [
    later(
      1860,
      [1855],
      [byServerModel({ server: { part: "ran", sent: true } })],
    ),
  ]);
  assert.deepEqual(contextSends(summary), [
    [null, false, { name: null, role: "own_model" }, [1_795_301_860]],
  ]);
  assert.deepEqual(summary.servers, [null]);
  assert.equal(summary.leftComputer, true);
});

check(
  "the server that got the entry's own request and the context is one server",
  () => {
    const summary = sentSummary(
      entry(1855, { versions: [transcription, version(byServerModel())] }),
      [later(1860, [1855], [byServerModel()])],
    );
    assert.deepEqual(summary.servers, ["trooper-frankfurt"]);
  },
);

// ---- whether it went out: one value for the line and the cloud ---------------

const recordWith = (
  fields: Partial<DictationRecord> = {},
): DictationRecord => ({
  profile: { id: "profile_1795300000001", name: "Arbeit" },
  end: null,
  post_process_failure: null,
  delivered: null,
  ...fields,
});

const failedTo = (
  reached: "yes" | "maybe" | "no",
  fields: Partial<FailedRequest> = {},
): FailedRequest => ({
  at: 1_795_301_900,
  provider: { id: "anthropic", model: "claude-fable-5-2", reached },
  ...fields,
});

/** A fake `t`: the key and its values, so a check sees which text. */
const fakeT = (key: string, options?: Record<string, unknown>): string =>
  options === undefined
    ? key
    : `${key}(${Object.entries(options)
        .map(([name, value]) => `${name}=${String(value)}`)
        .join(",")})`;
const cloudOf = (summary: ReturnType<typeof sentSummary>) =>
  cloudTooltip(summary, fakeT, (id) => `[${id}]`, "en");

check(
  "a request that reached a provider went out, and the cloud says so",
  () => {
    const summary = sentSummary(
      {
        ...entry(1901, { post_process_requested: true }),
        dictation: recordWith({ failed_requests: [failedTo("yes")] }),
      },
      [],
    );
    assert.equal(summary.wentOut, "yes");
    assert.equal(
      cloudOf(summary),
      "settings.history.sent.leftTo(providers=tray.providerInSentence(provider=[anthropic]))",
    );
  },
);

check(
  "a request without an answer may have gone, and the cloud says may",
  () => {
    const summary = sentSummary(
      {
        ...entry(1902, { post_process_requested: true }),
        dictation: recordWith({
          failed_requests: [
            failedTo("maybe", {
              server: { name: "trooper-frankfurt", reached: "maybe" },
            }),
          ],
        }),
      },
      [],
    );
    assert.equal(summary.wentOut, "maybe");
    assert.equal(
      cloudOf(summary),
      [
        "settings.history.sent.mayHaveLeftToServer(server=trooper-frankfurt)",
        "settings.history.sent.mayHaveLeftTo(providers=tray.providerInSentence(provider=[anthropic]))",
      ].join("\n"),
    );
  },
);

check("what surely went and what may have are said apart", () => {
  const summary = sentSummary(
    {
      ...entry(1903, {
        post_process_requested: true,
        versions: [transcription, version(recorded())],
      }),
      dictation: recordWith({
        failed_requests: [
          failedTo("maybe", {
            from_history: true,
            provider: { id: "openai", reached: "maybe" },
          }),
        ],
      }),
    },
    [],
  );
  assert.equal(summary.wentOut, "yes");
  assert.equal(
    cloudOf(summary),
    [
      "settings.history.sent.leftTo(providers=tray.providerInSentence(provider=[anthropic]))",
      "settings.history.sent.mayHaveLeftTo(providers=tray.providerInSentence(provider=[openai]))",
    ].join("\n"),
  );
});

check("a request that never went out leaves it at no, without a cloud", () => {
  const summary = sentSummary(
    {
      ...entry(1904, { post_process_requested: true }),
      dictation: recordWith({
        post_process_failure: '{"reason":"unreachable"}',
        failed_requests: [failedTo("no")],
      }),
    },
    [],
  );
  assert.equal(summary.wentOut, "no");
  assert.equal(cloudOf(summary), null);
});

check(
  "a dictation that ended before its post-processing's end was kept isn't known",
  () => {
    // Restored after the app ended during post-processing, or an entry up
    // to 0.10.1 whose post-processing failed only when it was transcribed
    // again: post-processing asked for, no step, no reason, no request.
    for (const dictation of [
      recordWith(),
      recordWith({ failed_requests: [] }),
      null,
    ]) {
      const summary = sentSummary(
        { ...entry(1905, { post_process_requested: true }), dictation },
        [],
      );
      assert.equal(summary.wentOut, "unknown", JSON.stringify(dictation));
      assert.equal(summary.unknownWhetherSent, true);
      assert.equal(
        cloudOf(summary),
        "settings.history.sent.unknownWhetherLeft",
      );
    }
  },
);

check("a try of History's that sent nothing keeps the unknown unknown", () => {
  // 0.9.0 kept no record; a new try that found no key sent nothing. Of the
  // dictation's own post-processing nothing is known still.
  const summary = sentSummary(
    {
      ...entry(1906, { post_process_requested: true }),
      dictation: recordWith({
        profile: null,
        failed_requests: [failedTo("no", { from_history: true })],
      }),
    },
    [],
  );
  assert.equal(summary.unknownWhetherSent, true);
  assert.equal(summary.wentOut, "unknown");
});

check("a dictation's own request that went nowhere is known: no", () => {
  const summary = sentSummary(
    {
      ...entry(1907, { post_process_requested: true }),
      dictation: recordWith({ failed_requests: [{ at: 1_795_301_907 }] }),
    },
    [],
  );
  assert.equal(summary.unknownWhetherSent, false);
  assert.equal(summary.wentOut, "no");
});

// DanyWhere: a job the server took before the connection was lost, then
// the profile's provider from this computer: the dictation says of the
// server "may have" and of the provider "sent"; the earlier dictation it
// took along says the same of both.
const UNSURE_SERVER = {
  name: "trooper-frankfurt",
  part: "unreachable",
  sent: true,
  unsure: true,
} as const;

check(
  "as context of a job the server may have got, then a provider: the server may have",
  () => {
    const user = later(1860, [1855], [recorded({ server: UNSURE_SERVER })]);
    const own = sentSummary(user, []);
    const context = sentSummary(entry(1855), [user]);
    for (const summary of [own, context]) {
      assert.deepEqual(summary.maybeServers, ["trooper-frankfurt"]);
      assert.deepEqual(summary.destinations, ["anthropic"]);
      assert.equal(summary.wentOut, "yes");
    }
    assert.deepEqual(
      context.asContext.map((group) => [group.maybe, group.serverMaybe]),
      [[false, true]],
    );
    assert.equal(
      cloudOf(context),
      [
        "settings.history.sent.mayHaveLeftToServer(server=trooper-frankfurt)",
        "settings.history.sent.leftTo(providers=tray.providerInSentence(provider=[anthropic]))",
      ].join("\n"),
    );
  },
);

check(
  "as context of a failed request the server may have got, then a provider that answered: the server may have",
  () => {
    const user = {
      ...entry(1860, {
        window_context: context({
          context_requested: true,
          context_entry_ids: [1855],
        }),
      }),
      dictation: recordWith({
        failed_requests: [
          failedTo("yes", {
            server: { name: "trooper-frankfurt", reached: "maybe" },
          }),
        ],
      }),
    };
    const summary = sentSummary(entry(1855), [user]);
    assert.deepEqual(summary.maybeServers, ["trooper-frankfurt"]);
    assert.deepEqual(summary.destinations, ["anthropic"]);
    assert.deepEqual(
      summary.asContext.map((group) => [group.maybe, group.serverMaybe]),
      [[false, true]],
    );
  },
);

// DanyWhere: a post-processing that gave the version's text back adds no
// version and keeps its request on the version (`VersionStep.replaced` of
// its first step), and so does a post-processed version deleted: the line
// says where the request went, never "nothing" or "not known".
check("a request kept on the transcription is said", () => {
  const kept = {
    ...recorded(),
    added_later: true,
    request: { ...REQUEST, system: null, user: "" },
  };
  const summary = sentSummary(
    entry(1910, {
      post_process_requested: true,
      versions: [
        {
          ...transcription,
          steps: [step("transcription", { replaced: kept })],
        },
      ],
    }),
    [],
  );
  assert.deepEqual(summary.destinations, ["anthropic"]);
  assert.equal(summary.wentOut, "yes");

  const local = sentSummary(
    {
      ...entry(1911, {
        post_process_requested: false,
        versions: [
          {
            ...transcription,
            steps: [
              step("transcription", {
                replaced: recorded({ provider: "local", model: "gemma-4-12b" }),
              }),
            ],
          },
        ],
      }),
      own_post_process_requested: true,
    },
    [],
  );
  assert.equal(local.unknownWhetherSent, false);
  assert.equal(local.wentOut, "no");
});

check("every request a chain of kept steps holds is said", () => {
  const summary = sentSummary(
    entry(1912, {
      versions: [
        transcription,
        version(
          recorded({
            provider: "local",
            added_later: true,
            replaced: recorded({
              provider: "anthropic",
              added_later: true,
              replaced: recorded({ provider: "local" }),
            }),
          }),
        ),
      ],
    }),
    [],
  );
  assert.deepEqual(summary.destinations, ["anthropic"]);
  assert.equal(summary.requests.length, 3);
});

console.log(`${checks - failures} of ${checks} checks passed`);
if (failures > 0) process.exit(1);
