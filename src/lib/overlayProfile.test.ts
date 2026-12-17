// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/overlayProfile.test.ts
import assert from "node:assert";
import { readFileSync } from "node:fs";
import {
  GIVE_WAY_TO_CLOUD,
  LABEL_KEPT,
  OVERLAY_WINDOW,
  PILL,
  SELECTION_LIMIT,
  TEXT_NAME_KEPT,
  TEXT_NAME_MAX,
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
    "a dictation's pill shows the bubble only while it sends context",
    () => {
      assert.strictEqual(contextGlyph(true), "context");
      assert.strictEqual(contextGlyph(false), null);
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
      for (const state of ["clipboard", "ready", "not_ready", "one_profile"]) {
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
      // A label of 28px: with 34px the count no longer fits the open Live
      // panel, whose side columns hold the timer and the cancel button.
      assert.strictEqual(
        instructionPill(28, 20, taken, true).width -
          instructionPill(28, 20, named, true).width,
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
    "without pieces every pill is main's, to the pixel, also where it sticks out",
    () => {
      // Widths, name caps and selection counts of the pill before the
      // paperclip, taken from that version of this file: shape, name, live,
      // then the recording pill, the working pill with labels of 88 and
      // 200, and the instruction pill with a label of 70.
      const shapes = {
        bubble: { named: true, glyph: true, context: true },
        selection: { named: true, glyph: false, context: false, selection: 30 },
        waiting: { named: false, glyph: false, context: true, waiting: 14 },
        plain: { named: false, glyph: false, context: false },
        all: {
          named: true,
          glyph: true,
          context: true,
          selection: 40,
          waiting: 22,
        },
        instrWide: { named: true, glyph: true, context: true, waiting: 14 },
      };
      const before: [
        keyof typeof shapes,
        number,
        boolean,
        ...[number, number, boolean][],
      ][] = [
        [
          "bubble",
          0,
          false,
          [185, 90, false],
          [221, 97, false],
          [333, 0, false],
          [304, 14, false],
        ],
        [
          "bubble",
          0,
          true,
          [237, 90, false],
          [221, 171, false],
          [333, 59, false],
          // Main's [356, 42, false] overlapped the open Live panel's timer.
          [356, 16, false],
        ],
        [
          "bubble",
          80,
          false,
          [265, 90, false],
          [301, 97, false],
          [333, 0, false],
          [318, 14, false],
        ],
        [
          "bubble",
          80,
          true,
          [317, 90, false],
          [301, 171, false],
          [392, 59, false],
          // Main's [398, 42, false] overlapped the open Live panel's timer.
          [372, 16, false],
        ],
        [
          "bubble",
          600,
          false,
          [275, 90, false],
          [318, 97, false],
          [333, 0, false],
          [318, 14, false],
        ],
        [
          "bubble",
          600,
          true,
          [327, 90, false],
          [392, 171, false],
          [392, 59, false],
          // Main's [398, 42, false] overlapped the open Live panel's timer.
          [372, 16, false],
        ],
        [
          "selection",
          0,
          false,
          [199, 90, true],
          [235, 83, true],
          [314, 4, false],
          [318, 0, true],
        ],
        [
          "selection",
          0,
          true,
          [251, 90, true],
          [235, 157, true],
          [347, 45, true],
          // Main's [370, 28, true] overlapped the open Live panel's timer.
          [370, 2, true],
        ],
        [
          "selection",
          80,
          false,
          [279, 90, true],
          [315, 83, true],
          [318, 4, false],
          [318, 33, false],
        ],
        [
          "selection",
          80,
          true,
          [331, 90, true],
          [315, 157, true],
          [392, 45, true],
          // Main's [398, 61, false] overlapped the open Live panel's timer.
          [372, 35, false],
        ],
        [
          "selection",
          600,
          false,
          [289, 90, true],
          [318, 83, true],
          [318, 4, false],
          [318, 33, false],
        ],
        [
          "selection",
          600,
          true,
          [341, 90, true],
          [392, 157, true],
          [392, 45, true],
          // Main's [398, 61, false] overlapped the open Live panel's timer.
          [372, 35, false],
        ],
        [
          "waiting",
          0,
          false,
          [197, 90, false],
          [233, 85, false],
          [345, 0, false],
          [316, 2, false],
        ],
        [
          "waiting",
          0,
          true,
          [249, 90, false],
          [233, 159, false],
          [345, 47, false],
          // Main's [368, 30, false] overlapped the open Live panel's timer.
          [368, 4, false],
        ],
        [
          "waiting",
          80,
          false,
          [197, 90, false],
          [233, 85, false],
          [345, 0, false],
          [316, 2, false],
        ],
        [
          "waiting",
          80,
          true,
          [249, 90, false],
          [233, 159, false],
          [345, 47, false],
          // Main's [368, 30, false] overlapped the open Live panel's timer.
          [368, 4, false],
        ],
        [
          "waiting",
          600,
          false,
          [197, 90, false],
          [233, 85, false],
          [345, 0, false],
          [316, 2, false],
        ],
        [
          "waiting",
          600,
          true,
          [249, 90, false],
          [233, 159, false],
          [345, 47, false],
          // Main's [368, 30, false] overlapped the open Live panel's timer.
          [368, 4, false],
        ],
        [
          "plain",
          0,
          false,
          [172, 90, false],
          [216, 142, false],
          [288, 30, false],
          [251, 67, false],
        ],
        [
          "plain",
          0,
          true,
          [192, 90, false],
          [216, 216, false],
          [288, 104, false],
          // Main's [303, 90, false] overlapped the open Live panel's timer.
          [303, 69, false],
        ],
        [
          "plain",
          80,
          false,
          [172, 90, false],
          [216, 142, false],
          [288, 30, false],
          [251, 67, false],
        ],
        [
          "plain",
          80,
          true,
          [192, 90, false],
          [216, 216, false],
          [288, 104, false],
          // Main's [303, 90, false] overlapped the open Live panel's timer.
          [303, 69, false],
        ],
        [
          "plain",
          600,
          false,
          [172, 90, false],
          [216, 142, false],
          [288, 30, false],
          [251, 67, false],
        ],
        [
          "plain",
          600,
          true,
          [192, 90, false],
          [216, 216, false],
          [288, 104, false],
          // Main's [303, 90, false] overlapped the open Live panel's timer.
          [303, 69, false],
        ],
        [
          "all",
          0,
          false,
          [293, 25, true],
          [286, 32, false],
          [398, 0, false],
          [369, 0, false],
        ],
        [
          "all",
          0,
          true,
          // Main's [345, 53, true] overlapped the open Live panel's timer.
          [345, 27, true],
          [329, 63, true],
          [398, 0, false],
          [421, 0, false],
        ],
        [
          "all",
          80,
          false,
          [318, 68, false],
          [318, 32, false],
          [398, 0, false],
          [369, 0, false],
        ],
        [
          "all",
          80,
          true,
          // Main's [398, 53, true] overlapped the open Live panel's timer.
          [372, 70, false],
          [392, 63, true],
          [398, 0, false],
          [421, 0, false],
        ],
        [
          "all",
          600,
          false,
          [318, 68, false],
          [318, 32, false],
          [398, 0, false],
          [369, 0, false],
        ],
        [
          "all",
          600,
          true,
          // Main's [398, 53, true] overlapped the open Live panel's timer.
          [372, 70, false],
          [392, 63, true],
          [398, 0, false],
          [421, 0, false],
        ],
        [
          "instrWide",
          0,
          false,
          [222, 90, false],
          [258, 60, false],
          [370, 0, false],
          [341, 0, false],
        ],
        [
          "instrWide",
          0,
          true,
          [274, 90, false],
          [258, 134, false],
          [370, 22, false],
          // Main's [393, 5, false] overlapped the open Live panel's timer.
          [393, 0, false],
        ],
        [
          "instrWide",
          80,
          false,
          [302, 90, false],
          [318, 60, false],
          [370, 0, false],
          [341, 0, false],
        ],
        [
          "instrWide",
          80,
          true,
          [354, 90, false],
          [338, 134, false],
          [392, 22, false],
          // Main's [398, 5, false] overlapped the open Live panel's timer.
          [393, 0, false],
        ],
        [
          "instrWide",
          600,
          false,
          [312, 90, false],
          [318, 60, false],
          [370, 0, false],
          [341, 0, false],
        ],
        [
          "instrWide",
          600,
          true,
          [364, 90, false],
          [392, 134, false],
          [392, 22, false],
          // Main's [398, 5, false] overlapped the open Live panel's timer.
          [393, 0, false],
        ],
      ];
      const seen = (l: { width: number; nameMax: number; count: boolean }) => [
        l.width,
        l.nameMax,
        l.count,
      ];
      assert.strictEqual(before.length, 36);
      for (const [key, name, live, rec, work88, work200, instr] of before) {
        for (const pieces of [null, undefined]) {
          const s = { ...shapes[key], pieces };
          const at = `${key} ${name} ${live}`;
          assert.deepStrictEqual(seen(recordingPill(name, s, live)), rec, at);
          const w88 = workingPill(88, name, s, live);
          assert.deepStrictEqual(seen(w88), work88, at);
          const w200 = workingPill(200, name, s, live);
          assert.deepStrictEqual(seen(w200), work200, at);
          const i70 = instructionPill(70, name, s, live);
          assert.deepStrictEqual(seen(i70), instr, at);
          // No label is cut without the paperclip.
          for (const l of [w88, w200, i70]) {
            assert.strictEqual(l.labelMax, undefined, at);
            assert.strictEqual(l.length, false, at);
          }
        }
      }
      // The instruction pill with a profile, the bubble and waiting keys
      // sticks out of its window today, and still does without pieces.
      assert.strictEqual(instructionPill(70, 80, shapes.instrWide).width, 341);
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
      // No label is cut where the pill fits, nor without the paperclip.
      assert.strictEqual(
        instructionPill(60, 0, {
          named: false,
          glyph: false,
          context: false,
          pieces: all.pieces,
        }).labelMax,
        60,
      );
      assert.strictEqual(
        workingPill(140, 300, { ...all, pieces: null }).labelMax,
        undefined,
      );
      // Everything at once in the instruction pill: the label keeps its
      // first letter and the ellipsis, and the pill sticks out of its
      // window by what is left, as one without the paperclip does.
      const crowded = {
        named: true,
        glyph: true,
        context: true,
        selection: 30,
        waiting: 14,
        pieces: { count: 7, length: 34 },
      };
      const full = instructionPill(70, 80, crowded);
      assert.strictEqual(full.nameMax, 0);
      assert.strictEqual(full.count, false);
      assert.strictEqual(full.length, false);
      assert.strictEqual(full.labelMax, LABEL_KEPT);
      assert.ok(full.width > OVERLAY_WINDOW.session - 2);
      // The same pill without pieces is no narrower for its label.
      assert.strictEqual(
        instructionPill(70, 80, { ...crowded, pieces: null }).labelMax,
        undefined,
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
    "no pill with the paperclip gets wider than its window, unless its label is cut to the least it keeps",
    () => {
      const within = (
        l: { width: number; labelMax?: number },
        window: number,
      ) => fits(l.width, window) || l.labelMax === LABEL_KEPT;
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
              assert.ok(within(workingPill(label, name, s), session));
              assert.ok(within(instructionPill(60, name, s), session));
              const live = OVERLAY_WINDOW.live;
              assert.ok(fits(recordingPill(name, s, true).width, live));
              assert.ok(within(instructionPill(60, name, s, true), live));
              assert.ok(within(workingPill(label, name, s, true), 394));
            }
          }
        }
      }
    },
  ],
  // DanyWhere: the collected text pieces' sign (`collected_pill.rs`): a
  // page before the paperclip, with its number and its length.
  [
    "the text pieces' sign widens the pill by its page, number and length where there is room",
    () => {
      const s = { named: true, glyph: true, context: false };
      const text = { ...s, textPieces: { count: 7, length: 34 } };
      const without = recordingPill(10, s);
      const shown = recordingPill(10, text);
      assert.strictEqual(shown.textLength, true);
      assert.strictEqual(shown.piecesCount, undefined);
      // 14 + 6 the page, 3 + 7 its number, 4 + 34 its length.
      assert.strictEqual(shown.width, Math.max(PILL.rest, without.width) + 68);
      // Without text pieces the layout says nothing of them.
      assert.strictEqual(without.textLength, undefined);
      // Both signs: the page and the paperclip, each with its own room.
      const both = recordingPill(10, {
        ...text,
        pieces: { count: 7, length: 34 },
      });
      assert.strictEqual(both.length, true);
      assert.strictEqual(both.width, shown.width + 68);
    },
  ],
  [
    "too narrow with both signs: the lengths go first, then the name, then the context's number; the text's number never",
    () => {
      const all = {
        named: true,
        glyph: true,
        context: true,
        selection: 30,
        textPieces: { count: 7, length: 34 },
        pieces: { count: 7, length: 34 },
      };
      // A longer name: both lengths go, the counts stay, the name is cut.
      const longName = recordingPill(300, all);
      assert.strictEqual(longName.textLength, false);
      assert.strictEqual(longName.length, false);
      assert.strictEqual(longName.piecesCount, undefined);
      assert.ok(longName.nameMax > 0);
      assert.ok(fits(longName.width, OVERLAY_WINDOW.session));
      // The context's length goes before the text's (shown here without
      // the selection, whose count goes after both lengths).
      let textOnly = false;
      for (let name = 0; name <= 300; name += 1) {
        const l = recordingPill(name, { ...all, selection: null });
        assert.ok(!(l.length && !l.textLength), `${name}`);
        if (l.textLength && !l.length) textOnly = true;
      }
      assert.ok(textOnly, "somewhere the text's length stays alone");
      // The working pill with a long label: the name is cut to nothing,
      // then the context's number goes; the page's number stays.
      const tight = workingPill(140, 300, all);
      assert.strictEqual(tight.nameMax, 0);
      assert.strictEqual(tight.piecesCount, false);
      assert.strictEqual(tight.textLength, false);
      // Where the name keeps room, the context's number stays.
      const roomy = workingPill(LABEL, 0, { ...all, named: false });
      assert.strictEqual(roomy.piecesCount, undefined);
    },
  ],
  [
    "every width with every other sign: the text's number shows and the pill fits its window",
    () => {
      for (let name = 0; name <= 600; name += 25) {
        for (const [count, length] of [
          [7, 7],
          [14, 34],
          [22, 60],
        ]) {
          for (const pieces of [null, { count, length }]) {
            for (const [named, glyph, context] of [
              [true, true, true],
              [false, false, false],
            ]) {
              for (const server of [false, true]) {
                const s = {
                  named,
                  glyph,
                  context,
                  selection: 30,
                  waiting: 14,
                  textPieces: { count, length },
                  pieces,
                  server,
                };
                const session = OVERLAY_WINDOW.session;
                const pills = [
                  [recordingPill(name, s), session],
                  [workingPill(LABEL, name, s), session],
                  [instructionPill(60, name, s), session],
                  [recordingPill(name, s, true), OVERLAY_WINDOW.live],
                  [instructionPill(60, name, s, true), OVERLAY_WINDOW.live],
                ] as const;
                for (const [l, window] of pills) {
                  const what = `${name} ${count} ${!!pieces} ${named} ${server} ${window}`;
                  // The width itself, not a label cut to the least it
                  // keeps: the signs give way in their order as for the
                  // cloud, and the page with its number stays.
                  assert.ok(fits(l.width, window), `${what}: ${l.width}`);
                  // The page is laid out with its number, whatever gave
                  // way: `textLength` is there only where the pill keeps
                  // the text pieces' sign.
                  assert.notStrictEqual(l.textLength, undefined, what);
                }
              }
            }
          }
        }
      }
    },
  ],
  // DanyWhere: the cloud of a server (`server_sign.rs`), last in the
  // segment: 20px that never make a pill wider than it was without them.
  [
    "the cloud widens a pill by its 20px where there is room",
    () => {
      const s = { named: true, glyph: true, context: true };
      const cloud = { ...s, server: true };
      for (const name of [0, 40]) {
        const rest = recordingPill(name, s);
        const shown = recordingPill(name, cloud);
        assert.strictEqual(shown.server, true);
        assert.strictEqual(shown.width, Math.max(PILL.rest, rest.width + 20));
        assert.strictEqual(shown.nameMax, rest.nameMax);
        const working = workingPill(LABEL, name, cloud);
        assert.strictEqual(working.server, true);
        assert.strictEqual(
          working.width,
          workingPill(LABEL, name, s).width + 20,
        );
        const live = recordingPill(name, cloud, true);
        assert.strictEqual(live.width, recordingPill(name, s, true).width + 20);
      }
      // No cloud asked for: the layout is the one from before.
      assert.deepStrictEqual(
        recordingPill(80, { ...s, server: false }),
        recordingPill(80, s),
      );
      assert.strictEqual(recordingPill(80, s).server, undefined);
    },
  ],
  [
    "a long name gives way to the cloud before the cloud gives way",
    () => {
      const s = {
        named: true,
        glyph: true,
        context: true,
        selection: 30,
        server: true,
      };
      const content = OVERLAY_WINDOW.session - 2;
      const l = recordingPill(600, s);
      assert.strictEqual(l.server, true);
      assert.ok(fits(l.width, OVERLAY_WINDOW.session));
      const without = recordingPill(600, { ...s, server: false });
      // The name is cut by the cloud's 20px; it still keeps enough for the
      // selection's count, which stays as without the cloud.
      assert.strictEqual(l.nameMax, without.nameMax - 20);
      assert.strictEqual(l.count, without.count);
      assert.strictEqual(l.width, content);
    },
  ],
  [
    "the order in which things give way: length, count, name, label, the other signs, then the cloud",
    () => {
      const all = {
        named: true,
        glyph: true,
        context: true,
        selection: 30,
        pieces: { count: 7, length: 34 },
        waiting: 14,
        server: true,
      };
      // The working pill: name and label are cut, the cloud stays.
      const working = workingPill(140, 300, all);
      assert.strictEqual(working.server, true);
      assert.strictEqual(working.length, false);
      assert.strictEqual(working.count, false);
      assert.strictEqual(working.nameMax, 0);
      assert.ok(working.labelMax! < 140);
      assert.ok(working.labelMax! >= LABEL_KEPT);
      assert.strictEqual(working.gaveWay, undefined);
      assert.ok(fits(working.width, OVERLAY_WINDOW.session));
      // The instruction's pill with everything: past the label's last
      // letter the keys that wait give way, then the selection, and the
      // cloud stays.
      const instruction = instructionPill(70, 80, all);
      assert.strictEqual(instruction.server, true);
      assert.ok(fits(instruction.width, OVERLAY_WINDOW.session));
      assert.deepStrictEqual(instruction.gaveWay, ["waiting", "selection"]);
      // Wider still: each sign in its turn, the paperclip last of them.
      const crowded = { ...all, pieces: { count: 60, length: 34 } };
      const gone = instructionPill(140, 80, crowded).gaveWay!;
      assert.deepStrictEqual(
        gone,
        GIVE_WAY_TO_CLOUD.slice(0, gone.length),
        "in the order named",
      );
      assert.deepStrictEqual(GIVE_WAY_TO_CLOUD, [
        "waiting",
        "selection",
        "context",
        "profile",
        "pieces",
        "text",
      ]);
    },
  ],
  [
    "without the live text, an instruction with a profile, its glyph, context, selection and the paperclip keeps the cloud",
    () => {
      const s = {
        named: true,
        glyph: true,
        context: true,
        selection: 30,
        pieces: { count: 7, length: 34 },
      };
      const instruction = instructionPill(70, 90, { ...s, server: true });
      assert.ok(
        !fits(instructionPill(70, 90, s).width + 20, OVERLAY_WINDOW.session),
        "the cloud has no room of its own here",
      );
      assert.strictEqual(instruction.server, true);
      assert.ok(fits(instruction.width, OVERLAY_WINDOW.session));
      assert.deepStrictEqual(instruction.gaveWay, ["selection"]);
    },
  ],
  [
    "with the cloud and room for everything, nothing gives way",
    () => {
      const s = {
        named: true,
        glyph: true,
        context: true,
        selection: 30,
        waiting: 14,
        server: true,
      };
      assert.strictEqual(recordingPill(40, s).gaveWay, undefined);
      assert.strictEqual(recordingPill(40, s, true).gaveWay, undefined);
    },
  ],
  [
    "with the cloud, every pill is never wider than without it, and fits where that one fits",
    () => {
      const session = OVERLAY_WINDOW.session;
      const live = OVERLAY_WINDOW.live;
      for (let name = 0; name <= 600; name += 25) {
        for (const [named, glyph, context] of [
          [true, true, true],
          [true, false, false],
          [false, false, true],
          [false, false, false],
        ]) {
          for (const pieces of [null, { count: 22, length: 60 }]) {
            for (const waiting of [null, 14]) {
              for (const selection of [null, 30]) {
                for (const label of [LABEL, 140]) {
                  const s = {
                    named,
                    glyph,
                    context,
                    selection,
                    pieces,
                    waiting,
                  };
                  const c = { ...s, server: true };
                  const pairs: [
                    { width: number },
                    { width: number },
                    number,
                  ][] = [
                    [recordingPill(name, c), recordingPill(name, s), session],
                    [
                      workingPill(label, name, c),
                      workingPill(label, name, s),
                      session,
                    ],
                    [
                      instructionPill(60, name, c),
                      instructionPill(60, name, s),
                      session,
                    ],
                    [
                      recordingPill(name, c, true),
                      recordingPill(name, s, true),
                      live,
                    ],
                    [
                      instructionPill(60, name, c, true),
                      instructionPill(60, name, s, true),
                      live,
                    ],
                    [
                      workingPill(label, name, c, true),
                      workingPill(label, name, s, true),
                      394,
                    ],
                  ];
                  for (const [withCloud, without, window] of pairs) {
                    const at = `name ${name}, ${JSON.stringify(c)}, label ${label}`;
                    assert.ok(
                      fits(withCloud.width, window) ||
                        withCloud.width <= without.width,
                      at,
                    );
                    if (fits(without.width, window))
                      assert.ok(fits(withCloud.width, window), at);
                  }
                }
              }
            }
          }
        }
      }
    },
  ],
  [
    "the cloud's sizes are RecordingOverlay.css's",
    () => {
      assert.match(cssRule(".ssrv"), /margin-inline-end: 6px;/);
      assert.match(cssRule(".ssrv-glyph"), /width: 14px;/);
      assert.match(cssRule(".ssrv-glyph"), /height: 14px;/);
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
  // DanyWhere: ➤ for the text (`words_go/sign.rs`), after the cloud: 20px
  // and the receiver's name behind it while it fits. The name gives way
  // first of all; ➤ second to last, only the cloud later.
  [
    "➤ with its name widens a pill by 20px, 3px and the name, cut at its maximum",
    () => {
      const s = { named: true, glyph: true, context: true };
      for (const name of [0, 40]) {
        const rest = recordingPill(name, s);
        const shown = recordingPill(name, { ...s, text: 46 });
        assert.strictEqual(shown.text, true);
        assert.strictEqual(shown.textName, true);
        assert.strictEqual(shown.textNameMax, 46);
        assert.strictEqual(
          shown.width,
          Math.max(PILL.rest, rest.width + 20 + 3 + 46),
        );
        // The profile's name stays whole.
        assert.ok(shown.nameMax! >= name);
      }
      // A long name is cut at its maximum where there is room, and at the
      // window's edge where there isn't.
      const long = recordingPill(
        0,
        { named: false, glyph: false, context: false, text: 400 },
        true,
      );
      assert.strictEqual(long.textName, true);
      assert.strictEqual(long.textNameMax, TEXT_NAME_MAX);
      const edge = recordingPill(40, { ...s, text: 400 });
      assert.strictEqual(edge.textName, true);
      assert.ok(edge.textNameMax! < TEXT_NAME_MAX);
      assert.ok(edge.textNameMax! >= TEXT_NAME_KEPT);
      assert.strictEqual(edge.width, OVERLAY_WINDOW.session - 2);
      assert.ok(edge.nameMax! >= 40, "the profile's name stays whole");
      // No ➤ asked for: the layout is the one from before.
      assert.deepStrictEqual(recordingPill(80, { ...s, text: null }), {
        ...recordingPill(80, s),
      });
      assert.strictEqual(recordingPill(80, s).text, undefined);
      // ➤ alone makes a segment, as the cloud does.
      const alone = recordingPill(0, {
        named: false,
        glyph: false,
        context: false,
        text: 40,
      });
      assert.strictEqual(alone.text, true);
      assert.ok(
        alone.width >
          recordingPill(0, { named: false, glyph: false, context: false })
            .width,
      );
    },
  ],
  [
    "➤ of several receivers cuts the first name alone and keeps the others' count whole behind it",
    () => {
      assert.match(cssRule(".splane-more"), /margin-inline-start: 3px;/);
      assert.match(cssRule(".splane-more"), /flex: none;/);
      const s = { named: true, glyph: true, context: true };
      // The first name and "+1": 20px, 3px, the name, 3px and the count.
      const rest = recordingPill(0, s);
      const two = recordingPill(0, { ...s, text: 46, textMore: 14 });
      assert.strictEqual(two.textName, true);
      assert.strictEqual(two.textNameMax, 46);
      assert.strictEqual(
        two.width,
        Math.max(PILL.rest, rest.width + 20 + 3 + 46 + 3 + 14),
      );
      // A long first name is cut at the maximum of one name, the count
      // comes on top.
      const long = recordingPill(
        0,
        { named: false, glyph: false, context: false, text: 400, textMore: 14 },
        true,
      );
      assert.strictEqual(long.textName, true);
      assert.strictEqual(long.textNameMax, TEXT_NAME_MAX);
      const alone = recordingPill(
        0,
        { named: false, glyph: false, context: false, text: 400 },
        true,
      );
      assert.strictEqual(long.width, alone.width + 3 + 14);
      // At the window's edge the first name is cut further, the count stays.
      const edge = recordingPill(40, { ...s, text: 400, textMore: 14 });
      assert.strictEqual(edge.textName, true);
      assert.ok(edge.textNameMax! < TEXT_NAME_MAX);
      assert.ok(edge.textNameMax! >= TEXT_NAME_KEPT);
      assert.strictEqual(edge.width, OVERLAY_WINDOW.session - 2);
      // Where the names give way, the count goes with them.
      const crowded = {
        named: true,
        glyph: true,
        context: true,
        selection: 30,
        pieces: { count: 7, length: 34 },
        server: true,
        text: TEXT_NAME_MAX,
      };
      const gone = recordingPill(600, { ...crowded, textMore: 14 });
      assert.strictEqual(gone.textName, false);
      assert.deepStrictEqual(gone, recordingPill(600, crowded));
    },
  ],
  [
    "the receiver's name gives way before the profile's name is cut and before the count and the length",
    () => {
      const s = {
        named: true,
        glyph: true,
        context: true,
        selection: 30,
        pieces: { count: 7, length: 34 },
        server: true,
        text: TEXT_NAME_MAX,
      };
      for (const live of [false, true]) {
        const crowded = recordingPill(600, s, live);
        assert.strictEqual(crowded.text, true, `live ${live}`);
        assert.strictEqual(crowded.textName, false, `live ${live}`);
        const without = recordingPill(600, { ...s, text: null }, live);
        // ➤'s own 20px come off the profile's name, which is cut, so no
        // room is left for the receiver's name; no sign gives way.
        assert.ok(crowded.nameMax! < 600);
        assert.ok(crowded.nameMax! >= without.nameMax! - 20);
        assert.strictEqual(crowded.gaveWay, without.gaveWay);
      }
      const working = workingPill(140, 300, s);
      assert.strictEqual(working.textName, false);
      assert.strictEqual(working.text, true);
      assert.strictEqual(working.server, true);
      assert.ok(fits(working.width, OVERLAY_WINDOW.session));
    },
  ],
  [
    "➤ gives way second to last, after every other sign and before the cloud",
    () => {
      const all = {
        named: true,
        glyph: true,
        context: true,
        selection: 30,
        pieces: { count: 60, length: 34 },
        waiting: 14,
        server: true,
        text: 60,
      };
      // Every other sign gave way, in their order; ➤ and the cloud stay.
      const crowded = instructionPill(140, 80, all);
      assert.deepStrictEqual(crowded.gaveWay, [
        "waiting",
        "selection",
        "context",
        "profile",
        "pieces",
      ]);
      assert.strictEqual(crowded.text, true);
      assert.strictEqual(crowded.server, true);
      assert.ok(fits(crowded.width, OVERLAY_WINDOW.session));
      // ➤ is next, then the cloud.
      assert.deepStrictEqual(GIVE_WAY_TO_CLOUD.slice(-1), ["text"]);
      // Wherever ➤ went, every other sign went before it and the cloud
      // stayed; wherever a sign went, the ones before it in the order did.
      for (const label of [60, 140, 300, 600]) {
        for (const name of [0, 80, 600]) {
          for (const live of [false, true]) {
            for (const l of [
              instructionPill(label, name, all, live),
              workingPill(label, name, all, live),
              recordingPill(name, all, live),
            ]) {
              const gone = l.gaveWay ?? [];
              assert.deepStrictEqual(
                gone,
                GIVE_WAY_TO_CLOUD.slice(0, gone.length),
              );
              // ➤ goes only after every other sign, the cloud only after ➤.
              if (l.text === false && l.server === true)
                assert.deepStrictEqual(gone, [...GIVE_WAY_TO_CLOUD]);
              if (l.server === false) assert.strictEqual(l.text, false);
            }
          }
        }
      }
    },
  ],
  [
    "with ➤, every pill is never wider than without it, and fits where that one fits",
    () => {
      const session = OVERLAY_WINDOW.session;
      const live = OVERLAY_WINDOW.live;
      for (let name = 0; name <= 600; name += 50) {
        for (const server of [false, true]) {
          for (const pieces of [null, { count: 22, length: 60 }]) {
            for (const waiting of [null, 14]) {
              for (const text of [0, 46, 400]) {
                const s = {
                  named: true,
                  glyph: true,
                  context: true,
                  selection: 30,
                  pieces,
                  waiting,
                  server,
                };
                const p = { ...s, text };
                const pairs: [{ width: number }, { width: number }, number][] =
                  [
                    [recordingPill(name, p), recordingPill(name, s), session],
                    [
                      workingPill(LABEL, name, p),
                      workingPill(LABEL, name, s),
                      session,
                    ],
                    [
                      instructionPill(60, name, p),
                      instructionPill(60, name, s),
                      session,
                    ],
                    [
                      recordingPill(name, p, true),
                      recordingPill(name, s, true),
                      live,
                    ],
                  ];
                for (const [plane, without, window] of pairs) {
                  const at = `name ${name}, ${JSON.stringify(p)}`;
                  assert.ok(
                    fits(plane.width, window) || plane.width <= without.width,
                    at,
                  );
                  if (fits(without.width, window))
                    assert.ok(fits(plane.width, window), at);
                }
              }
            }
          }
        }
      }
    },
  ],
  [
    "a change of ➤'s receiver moves no other sign: they stand before it, in the same room",
    () => {
      const s = {
        named: true,
        glyph: true,
        context: true,
        selection: 30,
        server: true,
      };
      // Another receiver of the same width, or the way back to the same
      // provider: the same pill to the pixel.
      assert.deepStrictEqual(
        recordingPill(40, { ...s, text: 50 }),
        recordingPill(40, { ...s, text: 50 }),
      );
      // ➤ coming or going changes only the room after the cloud.
      const before = recordingPill(40, s);
      const after = recordingPill(40, { ...s, text: 50 });
      // The profile's name stays whole, the count shows: only the name
      // behind ➤ gave way, which needs no room it would take from them.
      assert.ok(after.nameMax! >= 40);
      assert.strictEqual(after.textName, false);
      assert.strictEqual(after.count, before.count);
      assert.strictEqual(after.server, before.server);
    },
  ],
  [
    "➤'s sizes are RecordingOverlay.css's",
    () => {
      assert.match(cssRule(".splane"), /margin-inline-end: 6px;/);
      assert.match(cssRule(".splane-glyph"), /width: 14px;/);
      assert.match(cssRule(".splane-glyph"), /height: 14px;/);
      assert.match(cssRule(".splane-name"), /margin-inline-start: 3px;/);
    },
  ],
  [
    "while another program holds the keys, the receiver's name gives way before the Insert button and before the profile's name",
    () => {
      const shrink = (selector: string) => {
        const match = cssRule(selector).match(/flex-shrink: ([0-9]+);/);
        return match ? Number(match[1]) : 0;
      };
      // ➤ itself is `flex: none` elsewhere: in the locked card it shrinks,
      // its name cut with an ellipsis (`.splane-name`), far sooner than
      // the profile's name.
      const profile = shrink(
        ".scard.locked .sprofile,\n.scard.locked .sprofile-name",
      );
      assert.strictEqual(profile, 1, "the profile's name gives way");
      assert.ok(
        shrink(".scard.locked .splane") > 10 * profile,
        "➤ gives way first",
      );
      // Never below its plane, 14px as `.splane-glyph`.
      assert.match(cssRule(".scard.locked .splane"), /min-width: 14px;/);
      assert.match(cssRule(".splane-glyph"), /width: 14px;/);
      assert.match(cssRule(".splane-name"), /text-overflow: ellipsis;/);
      // The button keeps its room: a column of its own.
      assert.match(
        cssRule(".scard.locked .sbase"),
        /grid-template-columns: auto minmax\(0, 1fr\) auto;/,
      );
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
