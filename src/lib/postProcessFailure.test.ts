// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/postProcessFailure.test.ts
//
// DanyWhere: a failed post-processing's notice names its reason (user,
// 2026-11-23). The backend's detail (src-tauri/src/post_process_failure.rs)
// becomes a sentence after the notice's explanation; a detail this app can't
// read leaves the explanation as it was. With i18next itself and the real
// locale files.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import i18next from "i18next";
import type { Translate } from "./displayNames";
import {
  dictationFailureExplanation,
  isPostProcessFailureDetail,
  postProcessFailureAction,
  postProcessFailureTitle,
  withPostProcessFailureReason,
} from "./postProcessFailure";

let total = 0;
const failures: string[] = [];
const check = (name: string, body: () => void) => {
  total += 1;
  try {
    body();
  } catch (error) {
    failures.push(
      `${name}: ${(error as Error).message.split("\n").slice(0, 6).join(" ")}`,
    );
  }
};

const localesDir = new URL("../i18n/locales/", import.meta.url);
const locales = readdirSync(localesDir, { withFileTypes: true })
  .filter((entry) => entry.isDirectory())
  .map((entry) => entry.name)
  .sort();

const i18n = i18next.createInstance();
await i18n.init({
  lng: "en",
  fallbackLng: false,
  resources: Object.fromEntries(
    locales.map((code) => [
      code,
      {
        translation: JSON.parse(
          readFileSync(new URL(`${code}/translation.json`, localesDir), "utf8"),
        ) as Record<string, unknown>,
      },
    ]),
  ),
  interpolation: { escapeValue: false },
});
const tFor = (lng: string): Translate => {
  const fixed = i18n.getFixedT(lng);
  return (key, options) => String(fixed(key, options ?? {}));
};
const en = tFor("en");
const de = tFor("de");

/** The detail the backend sends for `fields`. */
const detail = (fields: Record<string, unknown>) => JSON.stringify(fields);
const OPENAI = { providerId: "openai", provider: "OpenAI", model: "gpt-5" };
const CUSTOM = {
  providerId: "custom",
  provider: "Custom",
  model: "gemma4-12b-qat",
};
const APPLE = {
  providerId: "apple_intelligence",
  provider: "Apple Intelligence",
  model: "Apple Intelligence",
};

/** Each reason the backend sends, with its English sentence. */
const REASONS: [string, Record<string, unknown>, string][] = [
  [
    "no provider",
    { reason: "no-provider" },
    "No provider is selected for post-processing.",
  ],
  [
    "no model",
    { reason: "no-model", providerId: "openai", provider: "OpenAI" },
    "No model is selected for OpenAI.",
  ],
  ["no prompt", { reason: "no-prompt", ...OPENAI }, "No prompt is active."],
  [
    "no API key",
    { reason: "no-api-key", ...OPENAI },
    "OpenAI needs an API key, and none is set.",
  ],
  [
    "a refused key",
    { reason: "key-refused", ...OPENAI },
    "OpenAI refused the API key.",
  ],
  [
    "a used-up credit",
    { reason: "no-credit", ...OPENAI },
    "Your credit with OpenAI has run out; top it up there.",
  ],
  [
    "a model the provider doesn't have",
    { reason: "model-not-found", ...CUSTOM },
    "Custom doesn't have the model “gemma4-12b-qat”.",
  ],
  [
    "a provider that can't be reached",
    { reason: "unreachable", ...CUSTOM },
    "Custom couldn't be reached.",
  ],
  [
    "no answer in time",
    { reason: "timeout", ...OPENAI, seconds: 60 },
    "OpenAI didn't answer within the time limit (60 s).",
  ],
  [
    "another status",
    { reason: "status", ...OPENAI, status: 503 },
    "OpenAI answered with HTTP status 503.",
  ],
  [
    "an empty answer",
    { reason: "empty-reply", ...OPENAI },
    "OpenAI sent back no text.",
  ],
  [
    "a cut-off answer",
    { reason: "truncated", ...OPENAI },
    "The answer was cut off at the model's output limit.",
  ],
  [
    // A placeholder such as "x" or "translate_chinese_to_english", or the
    // answer format itself (user, 2026-11-30).
    "an answer that is no text",
    { reason: "implausible-reply", ...OPENAI },
    "The model sent back no usable text.",
  ],
  [
    "a provider not available here",
    { reason: "unavailable", ...APPLE },
    "Apple Intelligence isn't available on this computer.",
  ],
  [
    "anything else",
    {
      reason: "other",
      ...OPENAI,
      error: "Invalid authorization header value",
    },
    "Error: Invalid authorization header value",
  ],
  [
    // DanyWhere's own model: its file isn't downloaded, or was deleted.
    "the model on this computer is missing",
    {
      reason: "local-model-missing",
      providerId: "local",
      provider: "DanyWhere (local)",
      model: "gemma-4-12b",
    },
    "The model on this computer isn't downloaded; set it up again under Post Process.",
  ],
  [
    // The dictation and its answer don't fit into what the model on this
    // computer holds at once (user, 2026-12-05 16:32, option a).
    "a dictation too long for the model on this computer",
    {
      reason: "too-long-for-local-model",
      providerId: "local",
      provider: "DanyWhere (local)",
      model: "gemma-4-12b",
    },
    "The dictation is too long for the model on this computer; dictate in shorter parts, or use an online provider for long dictations.",
  ],
  [
    // DanyWhere: a game or another model holds the graphics memory, and
    // the model on this computer couldn't load or answer, also when asked
    // once more (src-tauri/crates/danywhere-core/src/memory_shortage.rs).
    "the model on this computer without memory",
    {
      reason: "too-little-memory",
      providerId: "local",
      provider: "DanyWhere (local)",
      model: "gemma-4-12b",
    },
    "Not enough graphics memory free: another program is using it.",
  ],
];

// ---- the sentence per reason -----------------------------------------------
for (const [name, fields, sentence] of REASONS) {
  check(`English: ${name}`, () =>
    assert.equal(
      withPostProcessFailureReason(en, "BASE", detail(fields)),
      `BASE ${sentence}`,
    ),
  );
}

check("the user's case, in full, under the dictation's explanation", () =>
  assert.equal(
    withPostProcessFailureReason(
      en,
      en("errors.postProcessFailed"),
      detail({ reason: "model-not-found", ...CUSTOM }),
    ),
    "Post Process didn't finish, so the transcript is unchanged. Custom doesn't have the model “gemma4-12b-qat”.",
  ),
);

// ---- German ----------------------------------------------------------------
check("German: a model the custom provider doesn't have", () =>
  assert.equal(
    withPostProcessFailureReason(
      de,
      de("errors.postProcessFailed"),
      detail({ reason: "model-not-found", ...CUSTOM }),
    ),
    "Die Nachbearbeitung wurde nicht abgeschlossen, daher ist das Transkript unverändert. Der Anbieter „Eigener Anbieter“ kennt das Modell „gemma4-12b-qat“ nicht.",
  ),
);
check("German: a dictation too long for the model on this computer", () =>
  assert.equal(
    withPostProcessFailureReason(
      de,
      "BASE",
      detail({
        reason: "too-long-for-local-model",
        providerId: "local",
        provider: "DanyWhere (local)",
        model: "gemma-4-12b",
      }),
    ),
    "BASE Das Diktat ist zu lang für das Modell auf diesem Computer; diktiere in kürzeren Teilen oder nimm für lange Diktate einen Anbieter im Internet.",
  ),
);
check("German: the model on this computer without memory", () =>
  assert.equal(
    withPostProcessFailureReason(
      de,
      "BASE",
      detail({ reason: "too-little-memory", providerId: "local" }),
    ),
    "BASE Zu wenig Grafikspeicher frei: Ein anderes Programm belegt ihn.",
  ),
);
check("German: the model on this computer is missing", () =>
  assert.equal(
    withPostProcessFailureReason(
      de,
      "BASE",
      detail({ reason: "local-model-missing", providerId: "local" }),
    ),
    "BASE Das Modell auf diesem Computer ist nicht heruntergeladen; richte es unter Nachbearbeitung neu ein.",
  ),
);
check("German: no API key", () =>
  assert.equal(
    withPostProcessFailureReason(
      de,
      "BASE",
      detail({ reason: "no-api-key", ...OPENAI }),
    ),
    "BASE Der Anbieter „OpenAI“ braucht einen API-Schlüssel, es ist aber keiner eingetragen.",
  ),
);
check("German: a refused key", () =>
  assert.equal(
    withPostProcessFailureReason(
      de,
      "BASE",
      detail({ reason: "key-refused", ...OPENAI }),
    ),
    "BASE Der Anbieter „OpenAI“ hat den API-Schlüssel abgelehnt.",
  ),
);
check("German: the user's case of 2026-11-26, a used-up credit", () =>
  assert.equal(
    withPostProcessFailureReason(
      de,
      de("errors.postProcessFailed"),
      detail({
        reason: "no-credit",
        providerId: "anthropic",
        provider: "Anthropic",
        model: "claude-fable-5-2",
      }),
    ),
    "Die Nachbearbeitung wurde nicht abgeschlossen, daher ist das Transkript unverändert. Das Guthaben beim Anbieter „Anthropic“ ist aufgebraucht; lade es dort auf.",
  ),
);
check("German: no answer in time", () =>
  assert.equal(
    withPostProcessFailureReason(
      de,
      "BASE",
      detail({ reason: "timeout", ...OPENAI, seconds: 60 }),
    ),
    "BASE Der Anbieter „OpenAI“ hat nicht innerhalb der Zeitgrenze geantwortet (60 s).",
  ),
);
check("German: a provider that can't be reached", () =>
  assert.equal(
    withPostProcessFailureReason(
      de,
      "BASE",
      detail({ reason: "unreachable", ...CUSTOM }),
    ),
    "BASE Der Anbieter „Eigener Anbieter“ ist nicht erreichbar.",
  ),
);

check("German: an answer that is no text", () =>
  assert.equal(
    withPostProcessFailureReason(
      de,
      "BASE",
      detail({ reason: "implausible-reply", ...OPENAI }),
    ),
    "BASE Das Modell gab keinen brauchbaren Text zurück.",
  ),
);

// ---- a DanyWhere server that didn't post-process ----------------------------
// The server was to post-process and didn't, and the settings keep the text
// as dictated then (`server_post_processing_fallback`). No provider was
// asked, so the backend's detail is the reason alone
// (src-tauri/crates/danywhere-core/src/post_process_failure.rs).
const SERVER_DID_NOT = detail({ reason: "server-did-not-post-process" });
check(
  "a server that didn't post-process, with no provider and no model",
  () => {
    assert.equal(
      withPostProcessFailureReason(en, "BASE", SERVER_DID_NOT),
      "BASE The server didn't answer or couldn't do it. The text stayed as dictated, and nothing went to another provider.",
    );
    // A reason, so the detail isn't shown as it is.
    assert.equal(isPostProcessFailureDetail(SERVER_DID_NOT), true);
    // It keeps the notice's own title and offers no next step.
    assert.equal(postProcessFailureTitle(SERVER_DID_NOT), null);
    assert.equal(
      postProcessFailureAction(SERVER_DID_NOT, () => ({})),
      null,
    );
  },
);
check("German: a server that didn't post-process", () =>
  assert.equal(
    withPostProcessFailureReason(de, "BASE", SERVER_DID_NOT),
    "BASE Der Server hat nicht geantwortet oder konnte es nicht. Der Text blieb, wie er diktiert wurde, und an keinen anderen Anbieter ging etwas.",
  ),
);
// It names no kind of server: a Sharplight server post-processes too, and
// the reason follows it as well.
check("every locale says so of the server, without naming its kind", () => {
  const missing: string[] = [];
  for (const code of locales) {
    const text = withPostProcessFailureReason(
      tFor(code),
      "BASE",
      SERVER_DID_NOT,
    );
    if (
      text === "BASE" ||
      text.includes("postProcessFailure.") ||
      text.includes("DanyWhere")
    ) {
      missing.push(`${code}: ${text}`);
    }
  }
  assert.deepEqual(missing, []);
});

// ---- no selected text is reworked any more (user, 2026-12-16) -------------
// A dictation no longer looks at what is selected, so no notice says that a
// selection stayed as it was: a detail marked `rework`, as the backend's old
// way still writes it, reads as any dictation's failure, and never shows as
// raw text.
check("a dictation's failure says the transcript is unchanged", () =>
  assert.equal(
    dictationFailureExplanation(
      en,
      detail({ reason: "unreachable", ...OPENAI }),
    ),
    "Post Process didn't finish, so the transcript is unchanged. OpenAI couldn't be reached.",
  ),
);
// DanyWhere: a dictation with text pieces whose post-processing failed
// inserts only what was spoken, or nothing for an instruction alone; the
// pieces stay collected, and the notice says so.
check("failed with text pieces: only what was spoken went in", () => {
  const kept = detail({
    reason: "unreachable",
    ...OPENAI,
    pieces_kept: "spoken_inserted",
  });
  assert.equal(
    dictationFailureExplanation(en, kept),
    "Post Process didn't finish, so the text is only what you said, without the pieces of text. They stay collected for the next dictation. OpenAI couldn't be reached.",
  );
  assert.equal(isPostProcessFailureDetail(kept), true);
});
check("failed instruction alone with text pieces: nothing went in", () =>
  assert.equal(
    dictationFailureExplanation(
      de,
      detail({ pieces_kept: "nothing_inserted" }),
    ),
    "Die Nachbearbeitung wurde nicht abgeschlossen, daher wurde nichts eingefügt. Die Bausteine für den Text bleiben für das nächste Diktat gesammelt.",
  ),
);
// DanyWhere: an instruction alone that worked on disabled text pieces: they
// stay disabled, and the same instruction takes them again; never "for the
// next dictation", which doesn't take them.
check(
  "failed instruction alone on disabled text pieces: they stay disabled",
  () => {
    const kept = detail({ pieces_kept: "stay_disabled" });
    assert.equal(
      dictationFailureExplanation(en, kept),
      "Post Process didn't finish, so nothing was inserted. The text pieces stay there, disabled, and the same spoken instruction without a dictation works on them again.",
    );
    assert.equal(
      dictationFailureExplanation(de, kept),
      "Die Nachbearbeitung wurde nicht abgeschlossen, daher wurde nichts eingefügt. Die Textbausteine bleiben deaktiviert liegen, und dieselbe gesprochene Anweisung ohne Diktat arbeitet noch einmal damit.",
    );
  },
);
check("a detail marked as a rework says nothing of a selection", () => {
  const marked = detail({ reason: "unreachable", ...OPENAI, rework: true });
  assert.equal(
    dictationFailureExplanation(en, marked),
    "Post Process didn't finish, so the transcript is unchanged. OpenAI couldn't be reached.",
  );
  assert.equal(postProcessFailureTitle(marked), null);
  const onlyRework = detail({ rework: true });
  assert.equal(
    dictationFailureExplanation(en, onlyRework),
    "Post Process didn't finish, so the transcript is unchanged.",
  );
  assert.equal(postProcessFailureTitle(onlyRework), null);
  assert.equal(isPostProcessFailureDetail(onlyRework), true);
  // Before the setup was finished, that is what the title says.
  assert.equal(
    postProcessFailureTitle(detail({ reason: "not-set-up", rework: true })),
    "errors.postProcessFailure.notSetUpTitle",
  );
});

// ---- what can't be read leaves the explanation as it was --------------------
check("without a detail the explanation stays as it was", () => {
  assert.equal(withPostProcessFailureReason(en, "BASE", null), "BASE");
  assert.equal(withPostProcessFailureReason(en, "BASE", undefined), "BASE");
  assert.equal(withPostProcessFailureReason(en, "BASE", ""), "BASE");
});
check("a raw error isn't a reason, and shows as it is", () => {
  const raw = "The entry has no transcript to post-process";
  assert.equal(withPostProcessFailureReason(en, "BASE", raw), "BASE");
  assert.equal(isPostProcessFailureDetail(raw), false);
  assert.equal(isPostProcessFailureDetail(null), false);
  assert.equal(isPostProcessFailureDetail("42"), false);
  assert.equal(isPostProcessFailureDetail("[1]"), false);
});
check("a reason this app doesn't know: the explanation, and no code", () => {
  const newer = detail({ reason: "quota-exceeded", ...OPENAI });
  assert.equal(withPostProcessFailureReason(en, "BASE", newer), "BASE");
  assert.equal(isPostProcessFailureDetail(newer), true);
});
check("a reason without the field its sentence needs", () => {
  for (const fields of [
    { reason: "model-not-found", providerId: "custom", provider: "Custom" },
    { reason: "no-model" },
    { reason: "timeout", ...OPENAI },
    { reason: "status", ...OPENAI, status: "503" },
    { reason: "other", ...OPENAI },
  ]) {
    assert.equal(
      withPostProcessFailureReason(en, "BASE", detail(fields)),
      "BASE",
      JSON.stringify(fields),
    );
  }
});
check("the reasons are always details, never shown as they are", () => {
  for (const [, fields] of REASONS) {
    assert.equal(isPostProcessFailureDetail(detail(fields)), true);
  }
});

// ---- every locale ----------------------------------------------------------
check("every locale has a sentence for every reason, filled in", () => {
  const unfilled: string[] = [];
  for (const code of locales) {
    const t = tFor(code);
    for (const [name, fields] of REASONS) {
      const text = withPostProcessFailureReason(t, "BASE", detail(fields));
      if (
        text === "BASE" ||
        text.includes("{{") ||
        text.includes("postProcessFailure.")
      ) {
        unfilled.push(`${code}: ${name}: ${text}`);
      }
    }
  }
  assert.deepEqual(unfilled, []);
});
check("every locale names the model and the provider where it should", () => {
  const missing: string[] = [];
  for (const code of locales) {
    const text = withPostProcessFailureReason(
      tFor(code),
      "",
      detail({ reason: "model-not-found", ...OPENAI }),
    );
    if (!text.includes("gpt-5") || !text.includes("OpenAI")) {
      missing.push(`${code}: ${text}`);
    }
  }
  assert.deepEqual(missing, []);
});

// ---- History's wand with the profile of the entry's application -------------
check("a profile deleted before the job ran: nothing was sent", () =>
  assert.equal(
    withPostProcessFailureReason(
      en,
      "BASE",
      detail({ reason: "profile-gone" }),
    ),
    "BASE The profile of the entry's application was deleted in the meantime; nothing was sent.",
  ),
);
check("a failure with that profile names it after the reason", () =>
  assert.equal(
    withPostProcessFailureReason(
      en,
      "BASE",
      detail({ reason: "unreachable", ...OPENAI, profile: "Mail" }),
    ),
    "BASE OpenAI couldn't be reached. Profile: “Mail”.",
  ),
);
check("also where the reason isn't known", () =>
  assert.equal(
    withPostProcessFailureReason(en, "BASE", detail({ profile: "Mail" })),
    "BASE Profile: “Mail”.",
  ),
);
check("in Hebrew, the profile's name keeps its own direction", () =>
  assert.ok(
    withPostProcessFailureReason(
      tFor("he"),
      "BASE",
      detail({ profile: "Mail" }),
    ).includes("\u2068Mail\u2069"),
  ),
);
check("without a profile, as before", () =>
  assert.equal(
    withPostProcessFailureReason(
      en,
      "BASE",
      detail({ reason: "unreachable", ...OPENAI }),
    ),
    "BASE OpenAI couldn't be reached.",
  ),
);

if (failures.length > 0) {
  console.error(`${failures.length} of ${total} checks failed:`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log(`postProcessFailure: all ${total} checks passed`);
