// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/overlayProfile.test.ts
import assert from "node:assert";
import { readFileSync } from "node:fs";
import {
  OVERLAY_WINDOW,
  PILL,
  SELECTION_LIMIT,
  contextGlyph,
  instructionPill,
  labelPill,
  piecesCount,
  piecesGlyph,
  piecesLength,
  profileGlyph,
  profileNoticeLayout,
  recordingLayout,
  recordingPill,
  selectionCount,
  selectionGlyph,
  waitingKeysCount,
  workingLayout,
  workingPill,
} from "./overlayProfile";

// A card's content box is its window's width less its 1px border on each side.
const fits = (width: number, window: number) => width <= window - 2;

// About the width of "Transcribing..." / "Transkribiere..." in 12px text.
const LABEL = 88;

const rustConst = (name: string) => {
  const source = readFileSync(
    new URL("../../src-tauri/src/overlay.rs", import.meta.url),
    "utf8",
  );
  const match = source.match(new RegExp(`const ${name}: f64 = ([0-9.]+);`));
  return match ? Number(match[1]) : NaN;
};

const cssVar = (name: string) => {
  const source = readFileSync(
    new URL("../overlay/RecordingOverlay.css", import.meta.url),
    "utf8",
  );
  const match = source.match(new RegExp(`${name}: ([0-9]+)px;`));
  return match ? Number(match[1]) : NaN;
};

/** The declarations of the rule for exactly `selector`; "" if it has none. */
const cssRule = (selector: string) => {
  const source = readFileSync(
    new URL("../overlay/RecordingOverlay.css", import.meta.url),
    "utf8",
  );
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const match = source.match(new RegExp(`\\n${escaped} \\{([^}]*)\\}`));
  return match ? match[1] : "";
};

const cases: Array<[string, () => void]> = [
  [
    "a notice shows the window while choosing by application is on, the padlock while it is off, the dot without assignments",
    () => {
      assert.strictEqual(profileGlyph("auto", "notice"), "window");
      assert.strictEqual(profileGlyph("lock", "notice"), "lock");
      assert.strictEqual(profileGlyph("none", "notice"), "dot");
    },
  ],
  [
    "a dictation's pill shows the same glyphs, and none without assignments",
    () => {
      assert.strictEqual(profileGlyph("auto", "dictation"), "window");
      assert.strictEqual(profileGlyph("lock", "dictation"), "lock");
      assert.strictEqual(profileGlyph("none", "dictation"), null);
    },
  ],
  [
    "the notice is as wide as its glyph and name",
    () => {
      const short = profileNoticeLayout(40);
      const long = profileNoticeLayout(120);
      assert.strictEqual(long.width - short.width, 80);
      assert.ok(short.width < PILL.rest, `${short.width}`);
      assert.ok(short.nameMax >= 40);
    },
  ],
  [
    "the notice cuts a long name only at its window's edge",
    () => {
      const layout = profileNoticeLayout(1000);
      assert.strictEqual(layout.width, OVERLAY_WINDOW.notice - 2);
      assert.ok(layout.nameMax > 250, `${layout.nameMax}`);
    },
  ],
  [
    "the recording pill shows a name of up to 90px and cuts it after that",
    () => {
      assert.strictEqual(recordingLayout(200, true).nameMax, 90);
      assert.strictEqual(recordingLayout(200, false).nameMax, 90);
      assert.ok(fits(recordingLayout(200, true).width, OVERLAY_WINDOW.session));
    },
  ],
  [
    "the recording pill grows with the name and its glyph",
    () => {
      const plain = recordingLayout(60, false).width;
      const glyph = recordingLayout(60, true).width;
      assert.strictEqual(recordingLayout(80, true).width - glyph, 20);
      assert.strictEqual(glyph - plain, 19);
    },
  ],
  [
    "a recording pill with a short name is no narrower than without a profile",
    () => assert.strictEqual(recordingLayout(5, false).width, PILL.rest),
  ],
  [
    "the working pill fits the transcribing label and the recording pill's longest name",
    () => {
      const layout = workingLayout(LABEL, 90, true);
      assert.ok(layout.nameMax >= 90, `${layout.nameMax}`);
      assert.ok(fits(layout.width, OVERLAY_WINDOW.session), `${layout.width}`);
      assert.ok(layout.width > PILL.work, `${layout.width}`);
    },
  ],
  [
    "the working pill cuts a long name only at its window's edge",
    () => {
      const layout = workingLayout(LABEL, 1000, true);
      assert.strictEqual(layout.width, OVERLAY_WINDOW.session - 2);
      assert.ok(layout.nameMax > 90, `${layout.nameMax}`);
    },
  ],
  [
    "the Live pill grows by the profile, its panel keeps its width",
    () => {
      const live = recordingLayout(60, true, true);
      assert.strictEqual(live.width, PILL.live + 33 + 60);
      assert.ok(fits(live.width, OVERLAY_WINDOW.live));
      assert.ok(fits(workingLayout(LABEL, 1000, true, true).width, 394));
    },
  ],
  [
    "no pill gets wider than its window",
    () => {
      for (let name = 0; name <= 600; name += 25) {
        for (const glyph of [true, false]) {
          assert.ok(
            fits(profileNoticeLayout(name).width, OVERLAY_WINDOW.notice),
          );
          assert.ok(
            fits(recordingLayout(name, glyph).width, OVERLAY_WINDOW.session),
          );
          assert.ok(
            fits(
              workingLayout(LABEL, name, glyph).width,
              OVERLAY_WINDOW.session,
            ),
          );
          assert.ok(
            fits(recordingLayout(name, glyph, true).width, OVERLAY_WINDOW.live),
          );
        }
      }
    },
  ],
  // DanyWhere: "Send Context" (2026-11-15).
  [
    "the notice after turning Send Context over shows the bubble, crossed out while off",
    () => {
      assert.strictEqual(contextGlyph(true, "notice"), "context");
      assert.strictEqual(contextGlyph(false, "notice"), "context-off");
    },
  ],
  [
    "a dictation's pill shows the bubble only while it sends context",
    () => {
      assert.strictEqual(contextGlyph(true, "dictation"), "context");
      assert.strictEqual(contextGlyph(false, "dictation"), null);
    },
  ],
  [
    "the bubble widens a pill with a profile by its own 20px",
    () => {
      const named = { named: true, glyph: true, context: true };
      assert.strictEqual(
        recordingPill(60, named).width - recordingLayout(60, true).width,
        20,
      );
      assert.strictEqual(
        workingPill(LABEL, 60, named).width -
          workingLayout(LABEL, 60, true).width,
        20,
      );
      assert.strictEqual(
        recordingPill(60, named, true).width -
          recordingLayout(60, true, true).width,
        20,
      );
    },
  ],
  [
    "with a single profile the bubble alone follows the separator",
    () => {
      const alone = { named: false, glyph: false, context: true };
      // 20px row padding, 44px side columns, 16px label padding, the
      // label, 8px separator, 20px bubble.
      assert.strictEqual(workingPill(150, 0, alone).width, 258);
      assert.strictEqual(
        recordingPill(500, alone).width,
        recordingPill(0, alone).width,
      );
      assert.strictEqual(recordingPill(0, alone).width, PILL.rest);
      // The Live pill: its own width, 8px separator, 20px bubble.
      assert.strictEqual(recordingPill(0, alone, true).width, PILL.live + 28);
    },
  ],
  [
    "the recording pill still cuts a name at 90px when the bubble follows it",
    () => {
      const named = { named: true, glyph: true, context: true };
      assert.strictEqual(recordingPill(200, named).nameMax, 90);
      assert.ok(fits(recordingPill(200, named).width, OVERLAY_WINDOW.session));
    },
  ],
  [
    "no pill with the bubble gets wider than its window",
    () => {
      for (let name = 0; name <= 600; name += 25) {
        for (const glyph of [true, false]) {
          const named = { named: true, glyph, context: true };
          assert.ok(
            fits(recordingPill(name, named).width, OVERLAY_WINDOW.session),
          );
          assert.ok(
            fits(workingPill(LABEL, name, named).width, OVERLAY_WINDOW.session),
          );
          assert.ok(
            fits(recordingPill(name, named, true).width, OVERLAY_WINDOW.live),
          );
          assert.ok(fits(workingPill(LABEL, name, named, true).width, 394));
        }
      }
    },
  ],
  // DanyWhere: the pills with the dot and one label (`LabelPill.tsx`): where
  // the text went, or which word list is on. A fixed 172px cut all but the
  // shortest of them (2026-11-17).
  [
    "a label pill is as wide as its label",
    () => {
      // 20px row padding, 44px side columns, 16px label padding, the label.
      assert.strictEqual(labelPill(200), 280);
      assert.strictEqual(labelPill(240) - labelPill(200), 40);
    },
  ],
  [
    "a short label keeps the resting pill's width",
    () => {
      assert.strictEqual(labelPill(40), PILL.rest);
      assert.strictEqual(labelPill(0), PILL.rest);
    },
  ],
  [
    "a label pill cuts its label only at its window's edge",
    () => {
      assert.strictEqual(labelPill(258), OVERLAY_WINDOW.notice - 2);
      assert.strictEqual(labelPill(1000), OVERLAY_WINDOW.notice - 2);
    },
  ],
  [
    "no label pill gets wider than its window",
    () => {
      for (let label = 0; label <= 600; label += 25) {
        assert.ok(fits(labelPill(label), OVERLAY_WINDOW.notice));
      }
    },
  ],
  [
    "the label pills show in overlay.rs's notice window",
    () => {
      const source = readFileSync(
        new URL("../../src-tauri/src/overlay.rs", import.meta.url),
        "utf8",
      );
      const body = source.match(/fn overlay_dimensions[\s\S]*?\n\}/)?.[0] ?? "";
      const states = body.match(/matches!\([\s\S]*?\)\s*\{/)?.[0] ?? "";
      for (const state of ["clipboard", "ready", "not_ready", "word_list"]) {
        assert.ok(states.includes(`"${state}"`), state);
      }
      assert.match(body, /\{\s*\(OVERLAY_NOTICE_WIDTH, OVERLAY_HEIGHT\)/);
    },
  ],
  [
    "the window widths are overlay.rs's",
    () => {
      assert.strictEqual(OVERLAY_WINDOW.session, rustConst("OVERLAY_WIDTH"));
      assert.strictEqual(
        OVERLAY_WINDOW.notice,
        rustConst("OVERLAY_NOTICE_WIDTH"),
      );
      assert.strictEqual(
        OVERLAY_WINDOW.live,
        rustConst("OVERLAY_STREAM_WIDTH"),
      );
    },
  ],
  // DanyWhere: the pill while it records a spoken instruction (strand Z1):
  // its glyph and "Instruction" before the waveform, the check mark after.
  [
    "the instruction pill grows by its label and the check mark",
    () => {
      const none = { named: false, glyph: false, context: false };
      // 20 row padding, 44 sides, 68 waveform; 19 glyph, 6 after the
      // label, 24 check mark (4 before it, 14, and 6 after it, so it
      // keeps clear of the cancel button as a profile's name does).
      assert.strictEqual(instructionPill(60, 0, none).width, 241);
      assert.strictEqual(instructionPill(80, 0, none).width, 261);
    },
  ],
  [
    "the instruction pill keeps the profile after the waveform",
    () => {
      const named = { named: true, glyph: false, context: false };
      assert.strictEqual(instructionPill(60, 50, named).width, 241 + 14 + 50);
      const long = instructionPill(60, 400, named);
      assert.ok(fits(long.width, OVERLAY_WINDOW.session), `${long.width}`);
    },
  ],
  [
    "the instruction pill is never narrower than the recording pill",
    () => {
      const none = { named: false, glyph: false, context: false };
      assert.ok(instructionPill(0, 0, none).width >= PILL.rest);
      assert.ok(instructionPill(0, 0, none, true).width >= PILL.live);
    },
  ],
  [
    "the fixed pill widths are RecordingOverlay.css's",
    () => {
      assert.strictEqual(PILL.rest, cssVar("--ov-rest-w"));
      assert.strictEqual(PILL.live, cssVar("--ov-pill-w"));
      assert.strictEqual(PILL.work, cssVar("--ov-work-w"));
    },
  ],
  // DanyWhere: the text selected when the recording started (2026-11-29,
  // sidecar qa/2026-11-29_2235_markierung-als-kontext.md): the overlay shows
  // that one was taken, with its length, and whether it goes along.
  [
    "a selection shows its glyph while it goes along, crossed out while it doesn't, none without one",
    () => {
      const taken = { chars: 342, truncated: false };
      assert.strictEqual(selectionGlyph(taken, true), "selection");
      assert.strictEqual(selectionGlyph(taken, false), "selection-off");
      assert.strictEqual(selectionGlyph(null, true), null);
      assert.strictEqual(selectionGlyph(null, false), null);
    },
  ],
  [
    "the count is the selection's length in the language's short form",
    () => {
      assert.strictEqual(selectionCount(342, false, "en"), "342");
      assert.strictEqual(selectionCount(1234, false, "en"), "1.2K");
      assert.strictEqual(selectionCount(1234, false, "de"), "1234");
      assert.strictEqual(selectionCount(8000, false, "en"), "8K");
    },
  ],
  [
    "a cut selection counts as the limit and more",
    () => {
      assert.strictEqual(SELECTION_LIMIT, 8000);
      assert.strictEqual(selectionCount(25_000, true, "en"), "8K+");
      assert.strictEqual(selectionCount(8001, true, "de"), "8000+");
    },
  ],
  [
    "the selection widens a pill by its glyph and count",
    () => {
      const named = { named: true, glyph: true, context: false };
      const taken = { ...named, selection: 30 };
      // 14px glyph and 6px after it, 3px before the 30px count.
      assert.strictEqual(
        recordingPill(60, taken).width - recordingPill(60, named).width,
        53,
      );
      assert.strictEqual(
        workingPill(LABEL, 60, taken).width -
          workingPill(LABEL, 60, named).width,
        53,
      );
      assert.strictEqual(
        recordingPill(60, taken, true).width -
          recordingPill(60, named, true).width,
        53,
      );
      // A label of 54px: with 60px the count no longer fits the Live
      // window since the check mark keeps 6px from the cancel button.
      assert.strictEqual(
        instructionPill(54, 20, taken, true).width -
          instructionPill(54, 20, named, true).width,
        53,
      );
      assert.strictEqual(recordingPill(60, taken).count, true);
    },
  ],
  [
    "the instruction pill with a profile has room for the selection's glyph, not its count",
    () => {
      const named = { named: true, glyph: true, context: false };
      const taken = { ...named, selection: 30 };
      const layout = instructionPill(60, 20, taken);
      assert.strictEqual(layout.count, false);
      assert.strictEqual(
        layout.width - instructionPill(60, 20, named).width,
        20,
      );
      // Without a profile's name the count fits (with a label of 54px;
      // the check mark keeps 6px from the cancel button).
      const unnamed = { named: false, glyph: false, context: true };
      assert.strictEqual(
        instructionPill(54, 0, { ...unnamed, selection: 30 }).count,
        true,
      );
    },
  ],
  [
    "with a single profile and no context the selection alone follows the separator",
    () => {
      const alone = { named: false, glyph: false, context: false };
      const taken = { ...alone, selection: 30 };
      // 20 row padding, 44 sides, 16 label padding, the label, 8 separator,
      // 53 selection.
      assert.strictEqual(workingPill(150, 0, taken).width, 291);
      // 20 row padding, 44 sides, 68 waveform, 8 separator, 53 selection.
      assert.strictEqual(recordingPill(0, taken).width, 193);
      assert.strictEqual(recordingPill(0, taken, true).width, PILL.live + 61);
      // The instruction pill gets a segment for the selection alone.
      assert.strictEqual(
        instructionPill(60, 0, taken).width -
          instructionPill(60, 0, alone).width,
        61,
      );
    },
  ],
  [
    "the recording pill always has room for the count",
    () => {
      for (let name = 0; name <= 600; name += 25) {
        for (const count of [0, 20, 45, 60]) {
          for (const context of [true, false]) {
            const s = { named: true, glyph: true, context, selection: count };
            assert.strictEqual(recordingPill(name, s).count, true);
            assert.strictEqual(recordingPill(name, s, true).count, true);
          }
        }
      }
    },
  ],
  [
    "the count gives way before it would leave the name less than 40px",
    () => {
      const all = { named: true, glyph: true, context: true };
      const roomy = workingPill(LABEL, 200, { ...all, selection: 30 });
      assert.strictEqual(roomy.count, true);
      assert.strictEqual(roomy.nameMax, 44);
      // A long working label: with the count, the name would get 2px.
      const tight = workingPill(140, 200, { ...all, selection: 40 });
      assert.strictEqual(tight.count, false);
      assert.strictEqual(tight.nameMax, 25);
      assert.strictEqual(tight.width, OVERLAY_WINDOW.session - 2);
      // A pill without a selection has no count to show.
      assert.ok(!workingPill(LABEL, 60, all).count);
    },
  ],
  [
    "no pill with the selection gets wider than its window",
    () => {
      for (let name = 0; name <= 600; name += 25) {
        for (const count of [0, 20, 45, 60]) {
          for (const [named, glyph, context] of [
            [true, true, true],
            [true, false, false],
            [false, false, true],
            [false, false, false],
          ]) {
            const s = { named, glyph, context, selection: count };
            const session = OVERLAY_WINDOW.session;
            assert.ok(fits(recordingPill(name, s).width, session));
            assert.ok(fits(workingPill(LABEL, name, s).width, session));
            assert.ok(fits(instructionPill(60, name, s).width, session));
            const live = OVERLAY_WINDOW.live;
            assert.ok(fits(recordingPill(name, s, true).width, live));
            assert.ok(fits(instructionPill(60, name, s, true).width, live));
            assert.ok(fits(workingPill(LABEL, name, s, true).width, 394));
          }
        }
      }
    },
  ],
  [
    "the selection's sizes are RecordingOverlay.css's",
    () => {
      assert.match(cssRule(".ssel"), /margin-inline-end: 6px;/);
      assert.match(cssRule(".ssel-glyph"), /width: 14px;/);
      assert.match(cssRule(".ssel-count"), /margin-inline-start: 3px;/);
      assert.match(cssRule(".ssel-count"), /font-size: 12px;/);
    },
  ],
  // DanyWhere: "Forward Typed Keys": the keyboard sign and the number of
  // keys that wait, after the bubble.
  [
    "the waiting keys read as their number, 99+ above 99, nothing at 0",
    () => {
      assert.strictEqual(waitingKeysCount(0, "en"), "");
      assert.strictEqual(waitingKeysCount(1, "en"), "1");
      assert.strictEqual(waitingKeysCount(12, "en"), "12");
      assert.strictEqual(waitingKeysCount(99, "en"), "99");
      assert.strictEqual(waitingKeysCount(100, "en"), "99+");
      assert.strictEqual(waitingKeysCount(5000, "de"), "99+");
      assert.strictEqual(waitingKeysCount(12, "he"), "12");
      assert.strictEqual(waitingKeysCount(12, "no-such-language-tag-!"), "12");
    },
  ],
  [
    "the waiting keys widen the pill by the sign, its gaps and the number",
    () => {
      const bubble = { named: false, glyph: false, context: true };
      const plain = { named: false, glyph: false, context: false };
      // "12" is about 14px wide in 12px tabular figures.
      const keys = 14;
      // 20 row padding, 44 sides, 68 waveform, 8 separator, 20 bubble: 160,
      // the resting pill's 172 at least; 23 and the number more with keys.
      assert.strictEqual(recordingPill(0, bubble).width, PILL.rest);
      assert.strictEqual(
        recordingPill(0, { ...bubble, waiting: keys }).width,
        160 + 23 + keys,
      );
      // Alone after the separator: 132, 8, and 23 and the number.
      assert.strictEqual(
        recordingPill(0, { ...plain, waiting: keys }).width,
        132 + 8 + 23 + keys,
      );
      assert.strictEqual(
        recordingPill(0, { ...bubble, waiting: keys }, true).width -
          recordingPill(0, bubble, true).width,
        23 + keys,
      );
      // 20, 44, 16 and the label, 8 separator, 20 bubble: 196, the working
      // pill's 216 at least.
      assert.strictEqual(workingPill(LABEL, 0, bubble).width, PILL.work);
      assert.strictEqual(
        workingPill(LABEL, 0, { ...bubble, waiting: keys }).width,
        196 + 23 + keys,
      );
      // The instruction pill gets a segment for the keys alone.
      assert.strictEqual(
        instructionPill(60, 0, { ...plain, waiting: keys }).width -
          instructionPill(60, 0, plain).width,
        8 + 23 + keys,
      );
    },
  ],
  [
    "a recording or working pill with every mark and 99+ keys stays in its window",
    () => {
      const all = {
        named: true,
        glyph: true,
        context: true,
        selection: 30,
        waiting: 22,
      };
      for (const name of [0, 60, 300]) {
        assert.ok(fits(recordingPill(name, all).width, OVERLAY_WINDOW.session));
        assert.ok(
          fits(recordingPill(name, all, true).width, OVERLAY_WINDOW.live),
        );
        assert.ok(
          fits(workingPill(LABEL, name, all).width, OVERLAY_WINDOW.session),
        );
      }
      // One profile: the instruction pill with the bubble and 99+ keys.
      const one = { named: false, glyph: false, context: true, waiting: 22 };
      assert.ok(
        fits(instructionPill(60, 0, one).width, OVERLAY_WINDOW.session),
      );
    },
  ],
  [
    "the waiting keys' widths match the stylesheet",
    () => {
      assert.match(cssRule(".skeys"), /margin-inline-end: 6px;/);
      assert.match(cssRule(".skeys-glyph"), /width: 14px;/);
      assert.match(cssRule(".skeys-count"), /margin-inline-start: 3px;/);
    },
  ],
  // DanyWhere: the collected context (`collected_pill.rs`): a paperclip
  // with how many pieces and their length, after the selection's glyph.
  [
    "the paperclip shows only with pieces, crossed out while they stay behind",
    () => {
      assert.strictEqual(piecesGlyph(null), null);
      assert.strictEqual(
        piecesGlyph({ pieces: 2, chars: 1200, goes: true }),
        "pieces",
      );
      assert.strictEqual(
        piecesGlyph({ pieces: 2, chars: 1200, goes: false }),
        "pieces-off",
      );
      // No pieces: nothing, whatever the rest says.
      assert.strictEqual(
        piecesGlyph({ pieces: 0, chars: 0, goes: true }),
        null,
      );
    },
  ],
  [
    "the number of pieces and their length read in the language's short form",
    () => {
      const counts = (lang: string) =>
        [0, 1, 12, 100].map((n) => piecesCount(n, lang));
      const lengths = (lang: string) =>
        [5, 8_000, 1_200_000].map((n) => piecesLength(n, lang));
      assert.deepStrictEqual(counts("en"), ["", "1", "12", "100"]);
      assert.deepStrictEqual(lengths("en"), ["5", "8K", "1.2M"]);
      assert.deepStrictEqual(counts("de"), ["", "1", "12", "100"]);
      assert.deepStrictEqual(lengths("de"), ["5", "8000", "1,2\u00a0Mio."]);
      assert.deepStrictEqual(counts("ar"), ["", "1", "12", "100"]);
      assert.deepStrictEqual(lengths("ar"), [
        "5",
        "8\u00a0آلاف",
        "1.2\u00a0مليون",
      ]);
      assert.deepStrictEqual(counts("ja"), ["", "1", "12", "100"]);
      assert.deepStrictEqual(lengths("ja"), ["5", "8000", "120万"]);
      // As the selection's length does.
      assert.strictEqual(
        piecesLength(1234, "en"),
        selectionCount(1234, false, "en"),
      );
      assert.strictEqual(piecesLength(1234, "no-such-language-tag-!"), "1.2K");
      assert.strictEqual(piecesCount(12, "no-such-language-tag-!"), "12");
    },
  ],
  [
    "without pieces every pill is today's, to the pixel",
    () => {
      const shapes = [
        { named: true, glyph: true, context: true },
        { named: true, glyph: false, context: false, selection: 30 },
        { named: false, glyph: false, context: true, waiting: 14 },
        { named: false, glyph: false, context: false },
        { named: true, glyph: true, context: true, selection: 40, waiting: 22 },
      ];
      for (const s of shapes) {
        for (const name of [0, 40, 120, 600]) {
          for (const pieces of [null, undefined]) {
            const none = { ...s, pieces };
            for (const live of [false, true]) {
              assert.deepStrictEqual(
                recordingPill(name, none, live),
                recordingPill(name, s, live),
              );
              assert.deepStrictEqual(
                workingPill(LABEL, name, none, live),
                workingPill(LABEL, name, s, live),
              );
              assert.deepStrictEqual(
                instructionPill(60, name, none, live),
                instructionPill(60, name, s, live),
              );
            }
          }
          // And a layout says it shows no length.
          assert.strictEqual(recordingPill(name, s).length, false);
        }
      }
      // The resting pill alone: today's widths.
      const alone = { named: false, glyph: false, context: false };
      assert.strictEqual(recordingPill(0, alone).width, PILL.rest);
      assert.strictEqual(workingPill(LABEL, 0, alone).width, PILL.work);
    },
  ],
  [
    "the paperclip widens the pill by its sign, its number and its length",
    () => {
      const bubble = { named: false, glyph: false, context: true };
      const plain = { named: false, glyph: false, context: false };
      // "2" is about 7px, " · 1.2K" about 34px in 12px text.
      const pieces = { count: 7, length: 34 };
      // 20 row padding, 44 sides, 68 waveform, 8 separator, 20 bubble:
      // 160; the paperclip's 20, 3 and the number, 4 and the length.
      assert.strictEqual(
        recordingPill(0, { ...bubble, pieces }).width,
        160 + 20 + 3 + 7 + 4 + 34,
      );
      // Alone after the separator.
      assert.strictEqual(
        recordingPill(0, { ...plain, pieces }).width,
        132 + 8 + 20 + 3 + 7 + 4 + 34,
      );
      assert.strictEqual(recordingPill(0, { ...plain, pieces }).length, true);
      // 20, 44, 16 and the label, 8 separator, 20 bubble: 196.
      assert.strictEqual(
        workingPill(LABEL, 0, { ...bubble, pieces }).width,
        196 + 20 + 3 + 7 + 4 + 34,
      );
      // The instruction pill gets a segment for the paperclip alone.
      assert.strictEqual(
        instructionPill(60, 0, { ...plain, pieces }).width -
          instructionPill(60, 0, plain).width,
        8 + 20 + 3 + 7 + 4 + 34,
      );
      // The Live pill grows by it too.
      assert.strictEqual(
        recordingPill(0, { ...bubble, pieces }, true).width -
          recordingPill(0, bubble, true).width,
        20 + 3 + 7 + 4 + 34,
      );
    },
  ],
  [
    "too narrow: the length gives way first, then the selection's count, then the name, then the label",
    () => {
      const all = {
        named: true,
        glyph: true,
        context: true,
        selection: 30,
        pieces: { count: 7, length: 34 },
      };
      // 20, 44, 68 waveform, 33 glyph and name's room, 20 bubble, 20
      // selection, 20 paperclip and 3 and 7: 235; the selection's count
      // 33 more, the length 38.
      const roomy = recordingPill(10, all);
      assert.strictEqual(roomy.count, true);
      assert.strictEqual(roomy.length, true);
      assert.strictEqual(roomy.nameMax, 12);
      assert.strictEqual(roomy.width, 235 + 33 + 38 + 10);
      // A longer name: the length goes first; the count stays while it
      // leaves the name 40px.
      const longName = recordingPill(300, all);
      assert.strictEqual(longName.length, false);
      assert.strictEqual(longName.count, true);
      assert.strictEqual(longName.nameMax, 50);
      assert.strictEqual(longName.width, OVERLAY_WINDOW.session - 2);
      // The working pill: 20, 44, 16 and 88 of label leave room for
      // neither; the name is cut, the paperclip and its number stay.
      const working = workingPill(LABEL, 300, all);
      assert.strictEqual(working.count, false);
      assert.strictEqual(working.length, false);
      assert.strictEqual(working.nameMax, 318 - (168 + 103));
      assert.strictEqual(working.labelMax, LABEL);
      // A label of 140: nothing left for the name, and the label is cut by
      // the 5px the pill would stick out.
      const tight = workingPill(140, 300, all);
      assert.strictEqual(tight.nameMax, 0);
      assert.strictEqual(tight.labelMax, 135);
      assert.strictEqual(tight.width, OVERLAY_WINDOW.session - 2);
      // The instruction pill with a profile: its label gives way the same.
      const instruction = instructionPill(60, 300, all);
      assert.strictEqual(instruction.nameMax, 0);
      assert.ok(instruction.labelMax! < 60);
      assert.strictEqual(instruction.width, OVERLAY_WINDOW.session - 2);
      // No label is cut where the pill fits.
      assert.strictEqual(
        workingPill(LABEL, 300, { ...all, pieces: null }).labelMax,
        LABEL,
      );
      assert.strictEqual(
        instructionPill(60, 20, { ...all, pieces: null }).labelMax,
        60,
      );
    },
  ],
  [
    "the number of pieces never gives way while there are pieces",
    () => {
      // What a pill shows besides the name: its width less the name's.
      const chrome = (l: { width: number; nameMax: number }, name: number) =>
        l.width - Math.min(name, l.nameMax);
      for (let name = 0; name <= 600; name += 25) {
        for (const count of [7, 14, 22]) {
          for (const length of [7, 34, 60]) {
            for (const [named, context] of [
              [true, true],
              [false, false],
            ]) {
              const s = {
                named,
                glyph: named,
                context,
                pieces: { count, length },
              };
              // The base, the separator (with the profile's glyph and the
              // name's gap), the bubble, and the paperclip with its number.
              const kept = (base: number) =>
                base + (named ? 33 : 8) + (context ? 20 : 0) + 20 + 3 + count;
              const what = `${name} ${count} ${length} ${named}`;
              const shown = named ? name : 0;
              assert.ok(
                chrome(recordingPill(shown, s), shown) >= kept(132),
                what,
              );
              assert.ok(
                chrome(recordingPill(shown, s, true), shown) >= kept(PILL.live),
                what,
              );
              assert.ok(
                chrome(workingPill(LABEL, shown, s), shown) >= kept(168),
                what,
              );
            }
          }
        }
      }
    },
  ],
  [
    "no pill with the paperclip gets wider than its window",
    () => {
      for (let name = 0; name <= 600; name += 25) {
        for (const [count, length] of [
          [7, 7],
          [14, 34],
          [22, 60],
        ]) {
          for (const [named, glyph, context] of [
            [true, true, true],
            [true, false, false],
            [false, false, true],
            [false, false, false],
          ]) {
            for (const label of [LABEL, 140]) {
              const s = {
                named,
                glyph,
                context,
                selection: 30,
                pieces: { count, length },
              };
              const session = OVERLAY_WINDOW.session;
              assert.ok(fits(recordingPill(name, s).width, session));
              assert.ok(fits(workingPill(label, name, s).width, session));
              assert.ok(fits(instructionPill(60, name, s).width, session));
              const live = OVERLAY_WINDOW.live;
              assert.ok(fits(recordingPill(name, s, true).width, live));
              assert.ok(fits(instructionPill(60, name, s, true).width, live));
              assert.ok(fits(workingPill(label, name, s, true).width, 394));
            }
          }
        }
      }
    },
  ],
  [
    "the paperclip's sizes are RecordingOverlay.css's",
    () => {
      assert.match(cssRule(".sclip"), /margin-inline-end: 6px;/);
      assert.match(cssRule(".sclip-glyph"), /width: 14px;/);
      assert.match(cssRule(".sclip-count"), /margin-inline-start: 3px;/);
      assert.match(cssRule(".sclip-length"), /margin-inline-start: 4px;/);
    },
  ],
];

let failed = 0;
for (const [name, check] of cases) {
  try {
    check();
  } catch (error) {
    failed += 1;
    console.error(`FAIL ${name}: ${(error as Error).message.split("\n")[0]}`);
  }
}
if (failed > 0) {
  console.error(`overlayProfile: ${failed} of ${cases.length} checks failed`);
  process.exit(1);
}
console.log(`overlayProfile: all ${cases.length} checks passed`);
