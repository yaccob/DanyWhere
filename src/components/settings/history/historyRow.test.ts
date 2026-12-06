// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/components/settings/history/historyRow.test.ts
// DanyWhere (V5 of the sidecar's
// qa/2026-12-02_2350_einstellungen-struktur-vorschlaege.md): History's
// compact row. One line of the shown version's text, during a search the
// part around the first hit; the app (or the transcribed file); badges for
// post-processed, spoken instruction, context and kept; the view "Compact"
// or "Detailed", remembered in localStorage; which entries are open.
import assert from "node:assert/strict";
import type {
  EntryWindowContext,
  HistoryEntry,
  HistoryVersion,
} from "@/bindings";
import {
  SNIPPET_LEAD,
  VIEW_STORAGE_KEY,
  isExpanded,
  readView,
  rowBadges,
  rowSnippet,
  rowSource,
  writeView,
} from "./historyRow";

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

// ---- the line of text --------------------------------------------------------

check("a row shows the text on one line", () => {
  const { text, ranges } = rowSnippet("First line\nsecond line\r\n\tthird", []);
  assert.equal(text, "First line second line   third");
  assert.deepEqual(ranges, []);
});

check("blank space before the text is dropped, the hits move along", () => {
  assert.deepEqual(rowSnippet("\n\nHello", []), { text: "Hello", ranges: [] });
  // "world" at 8..13 in "\n Hello world".
  assert.deepEqual(rowSnippet("\n Hello world", [[8, 13]]), {
    text: "Hello world",
    ranges: [[6, 11]],
  });
});

check("a hit near the start shows the text from its start", () => {
  const text = "Bitte prüf noch, ob der Test fehlschlägt.";
  assert.deepEqual(rowSnippet(text, [[6, 10]]), {
    text,
    ranges: [[6, 10]],
  });
});

check("a hit further in shows the text from a word shortly before it", () => {
  const text =
    "Ich wollte kurz Bescheid geben: Das Treffen am Donnerstag beginnt nicht um zehn, sondern erst um halb elf.";
  const start = text.indexOf("halb");
  const { text: shown, ranges } = rowSnippet(text, [[start, start + 4]]);
  assert.ok(shown.startsWith("… "), `starts with an ellipsis: ${shown}`);
  assert.equal(shown.slice(ranges[0][0], ranges[0][1]), "halb");
  const rest = shown.slice(2);
  assert.ok(text.endsWith(rest), "the rest of the text follows unchanged");
  // Cut at the start of a word.
  assert.equal(text[text.length - rest.length - 1], " ");
  // Some words before the hit, at most SNIPPET_LEAD characters.
  const before = ranges[0][0] - 2;
  assert.ok(before > 0 && before <= SNIPPET_LEAD, `${before} before the hit`);
});

check("every hit keeps its place after the cut", () => {
  const text =
    "Eins zwei drei vier fünf sechs sieben acht neun zehn Treffer elf Treffer zwölf";
  const first = text.indexOf("Treffer");
  const second = text.lastIndexOf("Treffer");
  const { text: shown, ranges } = rowSnippet(text, [
    [first, first + 7],
    [second, second + 7],
  ]);
  assert.equal(ranges.length, 2);
  for (const [start, end] of ranges) {
    assert.equal(shown.slice(start, end), "Treffer");
  }
});

check("a long word before the hit is cut right at the hit", () => {
  const text = `${"x".repeat(60)}Treffer`;
  assert.deepEqual(rowSnippet(text, [[60, 67]]), {
    text: "… Treffer",
    ranges: [[2, 9]],
  });
});

// ---- the app -----------------------------------------------------------------

const context = (
  app_name: string | null,
  app_id: string | null = null,
  title: string | null = null,
): EntryWindowContext => ({
  window_app_id: app_id,
  window_app_name: app_name,
  window_title: title,
  context_requested: false,
  context_entry_ids: [],
  sent_as_context_at: null,
  word_replacements: [],
});

check("a row names the transcribed file, else the app", () => {
  assert.deepEqual(
    rowSource({
      source_name: "interview.m4a",
      window_context: context("Mail"),
    }),
    { kind: "file", label: "interview.m4a" },
  );
  assert.deepEqual(
    rowSource({
      source_name: null,
      window_context: context("Mail", "com.apple.mail", "Inbox"),
    }),
    { kind: "app", label: "Mail" },
  );
  assert.deepEqual(
    rowSource({
      source_name: null,
      window_context: context(null, "net.whatsapp.WhatsApp"),
    }),
    { kind: "app", label: "net.whatsapp.WhatsApp" },
  );
  assert.equal(
    rowSource({ source_name: null, window_context: context(" ", null) }),
    null,
  );
});

// ---- the badges --------------------------------------------------------------

const transcription: HistoryVersion = {
  text: "raw words",
  steps: [{ by: "transcription", at: null, prompt_name: null }],
};
const processed: HistoryVersion = {
  text: "Clean words.",
  steps: [
    { by: "transcription", at: null, prompt_name: null },
    { by: "ai", at: null, prompt_name: "Grammar" },
  ],
};
const corrected: HistoryVersion = {
  text: "Clean words!",
  steps: [...processed.steps, { by: "user", at: null, prompt_name: null }],
};

type BadgeEntry = Parameters<typeof rowBadges>[0];
const entry = (rest: Partial<HistoryEntry> = {}): BadgeEntry => ({
  versions: [transcription, processed],
  saved: false,
  spoken_instruction: null,
  window_context: context("Mail"),
  selection: null,
  ...rest,
});

check("✨ when the version shown was post-processed", () => {
  assert.deepEqual(rowBadges(entry(), 1), ["post_processed"]);
  assert.deepEqual(rowBadges(entry(), 0), []);
  assert.deepEqual(
    rowBadges(entry({ versions: [transcription, corrected] }), 1),
    ["post_processed"],
  );
});

check("a microphone for a spoken instruction, even one not understood", () => {
  assert.deepEqual(rowBadges(entry({ spoken_instruction: "formal" }), 0), [
    "spoken_instruction",
  ]);
  assert.deepEqual(rowBadges(entry({ spoken_instruction: "" }), 0), [
    "spoken_instruction",
  ]);
  assert.deepEqual(rowBadges(entry({ spoken_instruction: undefined }), 0), []);
});

check("context when earlier dictations or a selection went along", () => {
  const requested = {
    ...context("Mail"),
    context_requested: true,
    context_entry_ids: [1851, 1852],
  };
  assert.deepEqual(rowBadges(entry({ window_context: requested }), 0), [
    "context",
  ]);
  assert.deepEqual(
    rowBadges(
      entry({
        selection: {
          text: "old text",
          chars: 8,
          truncated: false,
          app_name: "Mail",
          sent_at: null,
        },
      }),
      0,
    ),
    ["context"],
  );
});

// DanyWhere (V7 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md): a cloud when the
// entry's content left this computer (`sentSummary`), as its own
// post-processing or as context of a later dictation. Going out as context
// is the cloud's, no longer the paperclip's.
check("a cloud when the entry left this computer", () => {
  assert.deepEqual(rowBadges(entry(), 0, true), ["sent"]);
  assert.deepEqual(rowBadges(entry(), 0, false), []);
  assert.deepEqual(rowBadges(entry(), 0), []);
  const sent = { ...context("Mail"), sent_as_context_at: 1_764_700_000 };
  assert.deepEqual(rowBadges(entry({ window_context: sent }), 0, true), [
    "sent",
  ]);
});

// DanyWhere (user, 2026-12-06): context lines only where context went
// along; asked for but none sent is no reason for the paperclip.
check("no context for context asked for but none sent", () => {
  const empty = { ...context("Mail"), context_requested: true };
  assert.deepEqual(rowBadges(entry({ window_context: empty }), 0), []);
});

check("a star when the recording is kept; all in a fixed order", () => {
  assert.deepEqual(rowBadges(entry({ saved: true }), 0), ["saved"]);
  assert.deepEqual(
    rowBadges(
      entry({
        saved: true,
        spoken_instruction: "formal",
        window_context: {
          ...context("Mail"),
          context_requested: true,
          context_entry_ids: [1851],
        },
      }),
      1,
      true,
    ),
    ["post_processed", "spoken_instruction", "context", "sent", "saved"],
  );
});

// ---- the view ----------------------------------------------------------------

const memoryStorage = (initial: Record<string, string> = {}) => {
  const values = new Map(Object.entries(initial));
  return {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => {
      values.set(key, value);
    },
    values,
  };
};

check("the view is compact unless detailed was chosen", () => {
  assert.equal(readView(memoryStorage()), "compact");
  assert.equal(
    readView(memoryStorage({ [VIEW_STORAGE_KEY]: "bogus" })),
    "compact",
  );
  assert.equal(readView(null), "compact");
  const storage = memoryStorage();
  writeView(storage, "detailed");
  assert.equal(storage.values.get(VIEW_STORAGE_KEY), "detailed");
  assert.equal(readView(storage), "detailed");
  writeView(storage, "compact");
  assert.equal(readView(storage), "compact");
});

check("a storage that refuses doesn't break History", () => {
  const refusing = {
    getItem: () => {
      throw new Error("denied");
    },
    setItem: () => {
      throw new Error("denied");
    },
  };
  assert.equal(readView(refusing), "compact");
  assert.doesNotThrow(() => writeView(refusing, "detailed"));
});

check("which entries are open", () => {
  // Compact: the first entry shown, unless the user closed it.
  assert.equal(isExpanded("compact", 0, undefined), true);
  assert.equal(isExpanded("compact", 3, undefined), false);
  assert.equal(isExpanded("compact", 0, false), false);
  assert.equal(isExpanded("compact", 3, true), true);
  // Detailed: every entry, unless the user closed it.
  assert.equal(isExpanded("detailed", 3, undefined), true);
  assert.equal(isExpanded("detailed", 3, false), false);
});

if (failures > 0) {
  console.error(
    `historyRow: ${failures} of ${checks} checks failed, ${checks - failures} passed`,
  );
  process.exit(1);
}
console.log(`historyRow: all ${checks} checks passed`);
