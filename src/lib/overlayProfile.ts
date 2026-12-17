// DanyWhere: how the overlay shows a profile, as a glyph for the state of
// "choose the profile by application" and the profile's name, and how wide
// each pill that shows one is; also how wide a pill with one label is (where
// the text went, which word list is on). Pure, so `overlayProfile.test.ts`
// can check it.

import type {
  DictationSelection,
  OverlayProfile,
  ProfileMode,
} from "@/bindings";

/** The state of the switch (`app_profiles::ProfileMode`), a profile as the
 * overlay shows it (`app_profiles::OverlayProfile`) and the selected text
 * as the overlay hears of it (`overlay_look::DictationSelection`), as the
 * overlay's events carry them. */
export type { DictationSelection, OverlayProfile, ProfileMode };

export type ProfileGlyph = "window" | "lock" | "dot";

/** Width of each native overlay window, mirrored from `overlay.rs`. */
export const OVERLAY_WINDOW = {
  session: 320, // OVERLAY_WIDTH
  notice: 340, // OVERLAY_NOTICE_WIDTH
  live: 400, // OVERLAY_STREAM_WIDTH
};

/** Fixed pill widths, mirrored from `RecordingOverlay.css`. */
export const PILL = {
  rest: 172, // --ov-rest-w
  live: 184, // --ov-pill-w
  work: 216, // --ov-work-w
  open: 392, // --ov-open-w
};

// The rest of the geometry, mirrored from `RecordingOverlay.css`.
const BORDER = 2; // .scard's 1px border on each side
const ROW_PAD = 20; // .sbase: padding 0 10px
const SIDES = 44; // .sbase: two side columns of at least 22px
const WAVE = 68; // .swave: 9 bars of 4px, 8 gaps of 3px, 8px padding
const LABEL_PAD = 16; // .swork-label: padding 0 8px
const SEGMENT = 14; // .ssep: 1px and 7px after it; .sprofile-name: 6px after
const GLYPH = 19; // .sglyph: 14px and 5px after it
const NOTICE_CHROME = 47; // .sprofile-notice: padding 0 13px, 14px glyph, 7px gap
// The open Live panel's row: its waveform and segment stand centred between
// two side columns as wide as the wider one, the timer (about 26px), 10px
// and the ✕ (22px), inside the card's 392px (`--ov-open-w`).
const LIVE_SIDE = 58;
/** The room a Live pill's row may take, measured from `PILL.live`: the open
 * panel's, less what its side columns take beyond the pill's own. */
const LIVE_CONTENT = PILL.open - (ROW_PAD + 2 * LIVE_SIDE + WAVE - PILL.live);

/** The recording pill cuts a longer name than this, to stay a pill. */
export const RECORDING_NAME_MAX = 90;

/**
 * The glyph before a profile's name: a window while choosing by application
 * is on, the padlock while it is off. Without assignments the switch does
 * nothing, so a notice keeps the dot and a dictation's pill shows none.
 */
export function profileGlyph(
  mode: ProfileMode,
  where: "notice" | "dictation",
): ProfileGlyph | null {
  if (mode === "auto") return "window";
  if (mode === "lock") return "lock";
  return where === "notice" ? "dot" : null;
}

/** A pill's width (CSS content box) and how wide its name may get. */
export interface PillLayout {
  width: number;
  nameMax: number;
  /** The selection's count fits after its glyph. */
  count: boolean;
  /** The collected context pieces' length fits after their number. */
  length: boolean;
  /** With text pieces (`DictationSegment.textPieces`): whether their
   * length fits after their number; left out without them. */
  textLength?: boolean;
  /** False where the context pieces' number gave way beside the text
   * pieces' sign (the last thing before the pill would stick out of its
   * window: after the lengths and the profile's name); left out where it
   * shows. The text pieces' number never gives way, nor the paperclip's
   * without text pieces. */
  piecesCount?: boolean;
  /** A pill with a label (working, instruction) and the paperclip or the
   * cloud: how wide the label may get. It is cut only where the pill
   * wouldn't fit its window even with the name cut to nothing, since the
   * paperclip with its number never gives way (with the cloud: only after
   * the label), and never below `LABEL_KEPT`; left out: no label, or neither of them, and the
   * pill is as it was before it. */
  labelMax?: number;
  /** A segment with the cloud (`DictationSegment.server`): whether it
   * shows. It goes last of all signs: where the pill wouldn't fit its
   * window with everything cut as far as it goes, the other signs give way
   * first, whole, in the order of `GIVE_WAY_TO_CLOUD`, and the cloud only
   * where it wouldn't fit even alone; left out: no cloud asked for. */
  server?: boolean;
  /** With the cloud or ➤, the signs that gave way to them, whole; left
   * out: none did. */
  gaveWay?: GivenWay[];
  /** A segment with ➤ (`DictationSegment.text`): whether ➤ shows; it gives
   * way second to last, before the cloud. Left out: no ➤ asked for. */
  text?: boolean;
  /** Whether the receiver's name shows behind ➤, cut at `textNameMax`: it
   * gives way first of all. */
  textName?: boolean;
  textNameMax?: number;
}

/** A sign of a dictation's pill that gives way, whole, to the cloud. */
export type GivenWay =
  | "waiting"
  | "selection"
  | "context"
  | "profile"
  | "pieces"
  | "text";

/**
 * The order in which the signs give way to the cloud, and to the text
 * pieces' page, once the pieces' lengths, the selection's count, the
 * profile's name, the paperclip's number and the label are cut as far as
 * they go: the keys that wait, the selection's glyph, the speech
 * bubble, the profile (its glyph and what is left of its name), the
 * paperclip with its number, ➤ for the text; the cloud goes last of all,
 * since it says where the person's voice goes. The ✕ and the level never
 * give way. The receiver's name behind ➤ goes before any of them, as soon
 * as it doesn't fit (`textName`).
 */
export const GIVE_WAY_TO_CLOUD: readonly GivenWay[] = [
  "waiting",
  "selection",
  "context",
  "profile",
  "pieces",
  "text",
];

/** `chrome` plus the name, which is cut at `nameMax`, at least `min` wide. */
function layout(
  chrome: number,
  nameWidth: number,
  nameMax: number,
  min: number,
): PillLayout {
  const max = Math.max(0, nameMax);
  return {
    width: Math.max(min, chrome + Math.min(nameWidth, max)),
    nameMax: max,
    count: false,
    length: false,
  };
}

const segment = (glyph: boolean) => SEGMENT + (glyph ? GLYPH : 0);

/** The notice after a switch: glyph and name, cut at the window's edge. */
export function profileNoticeLayout(nameWidth: number): PillLayout {
  const content = OVERLAY_WINDOW.notice - BORDER;
  return layout(NOTICE_CHROME, nameWidth, content - NOTICE_CHROME, 0);
}

/**
 * The recording pill: dot, waveform, separator, glyph and name, cancel. The
 * Live pill keeps its own room for the timer and grows by the profile.
 */
export function recordingLayout(
  nameWidth: number,
  glyph: boolean,
  live = false,
): PillLayout {
  return recordingPill(nameWidth, { named: true, glyph, context: false }, live);
}

/**
 * The working pill: spinner, label, separator, glyph and name, cancel; the
 * name is cut only at the window's edge (in Live, the open panel's).
 */
export function workingLayout(
  labelWidth: number,
  nameWidth: number,
  glyph: boolean,
  live = false,
): PillLayout {
  return workingPill(
    labelWidth,
    nameWidth,
    { named: true, glyph, context: false },
    live,
  );
}

// DanyWhere: "Send Context" (`send_context.rs`). A dictation that sends
// earlier dictations as context shows a speech bubble after its profile's
// name, or, with a single profile, alone after the separator.

/** The bubble's state, as a glyph. */
export type ContextGlyph = "context";

/** What a dictation's pill shows after its waveform or working label. */
export interface DictationSegment {
  /** The profile's name (from two profiles on). */
  named: boolean;
  /** The glyph of choosing the profile by application before the name. */
  glyph: boolean;
  /** The speech bubble: this dictation sends context. */
  context: boolean;
  /** The text selected when the recording started: the measured width of
   * its count; null or left out: nothing was selected. */
  selection?: number | null;
  /** The keys that wait for the text ("Forward Typed Keys"): the measured
   * width of their number; null or left out: none wait. */
  waiting?: number | null;
  /** The collected context's pieces (the paperclip): the measured widths
   * of their number and of their length with its dot; null or left out:
   * none. */
  pieces?: { count: number; length: number } | null;
  /** The collected text pieces, which the dictation puts in: the measured
   * widths of their number and of their length with its dot; null or left
   * out: none. */
  textPieces?: { count: number; length: number } | null;
  /** The cloud: the dictation's audio goes to a server
   * (`server_sign.rs`); false or left out: this computer transcribes. */
  server?: boolean;
  /** ➤: the text goes to somebody else than the server that gets the
   * audio (`words_go/sign.rs`): the measured width of the first
   * receiver's name; null or left out: no ➤. */
  text?: number | null;
  /** The other receivers' count behind the first name ("+1", "+2"): its
   * measured width; null or left out: one receiver alone. */
  textMore?: number | null;
}

// DanyWhere: the text selected when a recording starts
// (`selected_text.rs`), sent along as context by the same "Send Context".

/** The selection's glyph: crossed out while it doesn't go along. */
export type SelectionGlyph = "selection" | "selection-off";

/** How many characters of a selection go along at most
 * (`selected_text::CHAR_LIMIT`). */
export const SELECTION_LIMIT = 8000;

/**
 * The selection's glyph in a dictation's pill: plain while it goes along as
 * context, crossed out while the dictation doesn't send context; none when
 * nothing was selected.
 */
export function selectionGlyph(
  selection: DictationSelection | null,
  goesAlong: boolean,
): SelectionGlyph | null {
  if (!selection) return null;
  return goesAlong ? "selection" : "selection-off";
}

/**
 * The count after the glyph: the selection's length in the language's short
 * form ("342", "1.2K"); a selection cut to the limit counts as the limit and
 * more ("8K+").
 */
export function selectionCount(
  chars: number,
  truncated: boolean,
  lang: string,
): string {
  let format: Intl.NumberFormat;
  try {
    format = new Intl.NumberFormat(lang, {
      notation: "compact",
      maximumFractionDigits: 1,
    });
  } catch {
    format = new Intl.NumberFormat("en", {
      notation: "compact",
      maximumFractionDigits: 1,
    });
  }
  return truncated
    ? `${format.format(SELECTION_LIMIT)}+`
    : format.format(chars);
}

const SEPARATOR = 8; // .ssep: 1px and 7px after it
const CONTEXT = 20; // .sctx: 14px and 6px after it

/** The bubble in a dictation's pill, only while it sends context. */
export function contextGlyph(sends: boolean): ContextGlyph | null {
  return sends ? "context" : null;
}

const SELECTION = 20; // .ssel-glyph: 14px; .ssel: 6px after it (or the count)
const SELECTION_COUNT_GAP = 3; // .ssel-count: 3px before it

/**
 * A pill keeps this much of a profile's name (all of a shorter one) before
 * it shows the selection's count; the count gives way first.
 */
const NAME_KEPT = 40;

const hasSelection = (s: DictationSegment) =>
  s.selection !== undefined && s.selection !== null;

// DanyWhere: "Forward Typed Keys" holds the keys typed while a dictation
// runs until its text is in; the pill shows how many wait, after the bubble.
const WAITING = 20; // .skeys-glyph: 14px; .skeys: 6px after the number
const WAITING_COUNT_GAP = 3; // .skeys-count: 3px before it

/** The most waiting keys the pill counts; more read as this and "+". */
export const WAITING_MAX = 99;

/** The number after the keyboard sign: empty while none wait. */
export function waitingKeysCount(keys: number, lang: string): string {
  if (keys <= 0) return "";
  let format: Intl.NumberFormat;
  try {
    format = new Intl.NumberFormat(lang, { useGrouping: false });
  } catch {
    format = new Intl.NumberFormat("en", { useGrouping: false });
  }
  return keys > WAITING_MAX
    ? `${format.format(WAITING_MAX)}+`
    : format.format(keys);
}

const hasWaiting = (s: DictationSegment) =>
  s.waiting !== undefined && s.waiting !== null;

// DanyWhere: the collected context (`collected_pill.rs`): a paperclip with
// how many pieces and their length, after the selection's glyph, plain
// while they go along with the dictation, crossed out while they stay
// behind; nothing without pieces.

/** The pieces as the overlay hears of them (`collected_pill::DictationPieces`). */
export interface DictationPieces {
  pieces: number;
  chars: number;
  /** They go along with the dictation's post-processing. */
  goes: boolean;
}

/** The paperclip: crossed out while the pieces stay behind. */
export type PiecesGlyph = "pieces" | "pieces-off";

/** The paperclip in a dictation's pill; none without pieces. */
export function piecesGlyph(shown: DictationPieces | null): PiecesGlyph | null {
  if (!shown || shown.pieces <= 0) return null;
  return shown.goes ? "pieces" : "pieces-off";
}

/** The two signs of the collected pieces as the overlay hears of them
 * (`collected_pill::DictationPieces`): the text's and the context's, each
 * left out without pieces. */
export interface CollectedSigns {
  text: DictationPieces | null;
  context: DictationPieces | null;
}

/** How many pieces, in the language's digits; empty without any. */
export function piecesCount(pieces: number, lang: string): string {
  if (pieces <= 0) return "";
  let format: Intl.NumberFormat;
  try {
    format = new Intl.NumberFormat(lang);
  } catch {
    format = new Intl.NumberFormat("en");
  }
  return format.format(pieces);
}

/** Their length in the language's short form, as the selection's
 * ("342", "1.2K"). */
export function piecesLength(chars: number, lang: string): string {
  return selectionCount(chars, false, lang);
}

const PIECES = 20; // .sclip-glyph: 14px; .sclip: 6px after it
const PIECES_COUNT_GAP = 3; // .sclip-count: 3px before it
const PIECES_LENGTH_GAP = 4; // .sclip-length: 4px before it

const hasPieces = (s: DictationSegment) =>
  s.pieces !== undefined && s.pieces !== null;

// DanyWhere: the collected text pieces, which the dictation puts in: a
// page with lines, before the paperclip, with their number and length as
// the paperclip has them. Their number never gives way.
const TEXT_PIECES = 20; // .stxt-glyph: 14px; .stxt: 6px after it
const TEXT_PIECES_COUNT_GAP = 3; // .stxt-count: 3px before it
const TEXT_PIECES_LENGTH_GAP = 4; // .stxt-length: 4px before it

const hasTextPieces = (s: DictationSegment) =>
  s.textPieces !== undefined && s.textPieces !== null;

// DanyWhere: the dictation's audio goes to a server (`server_sign.rs`): a
// cloud, last in the segment, crossed out while the recording waits in
// History. It goes last of all signs (`GIVE_WAY_TO_CLOUD`).
const SERVER = 20; // .ssrv-glyph: 14px; .ssrv: 6px after it

// DanyWhere: the dictation's text goes to somebody else than the server
// that gets its audio (`words_go/sign.rs`): a paper plane after the cloud,
// with the receiver's name behind it while it fits.
const TEXT = 20; // .splane-glyph: 14px; .splane: 6px after it
const TEXT_NAME_GAP = 3; // .splane-name: 3px before it
/** The pill cuts a longer receiver's name than this: the first one's, where
 * several receive the text; the others' count behind it is never cut. */
export const TEXT_NAME_MAX = 90;
const TEXT_MORE_GAP = 3; // .splane-more: 3px before it
/** What a cut receiver's name keeps at least, else it goes: about three
 * letters and the ellipsis. */
export const TEXT_NAME_KEPT = 24;

const hasText = (s: DictationSegment) =>
  s.text !== undefined && s.text !== null;

/** Whether a dictation's pill shows a segment after its waveform or label. */
const hasSegment = (s: DictationSegment) =>
  s.named ||
  s.context ||
  hasSelection(s) ||
  hasWaiting(s) ||
  hasPieces(s) ||
  hasTextPieces(s) ||
  s.server === true ||
  hasText(s);

/** What of the collected pieces' signs shows: their lengths and the
 * context's number. */
interface PiecesShown {
  length: boolean;
  textLength: boolean;
  contextCount: boolean;
}

const ALL_PIECES: PiecesShown = {
  length: true,
  textLength: true,
  contextCount: true,
};

/** The segment's width without the name, which `layout` adds; with or
 * without the selection's count, the pieces' lengths, the context's number
 * and the receiver's name behind ➤. The text pieces' sign always has its
 * number. */
const segmentChrome = (
  s: DictationSegment,
  count = false,
  pieces: PiecesShown = { ...ALL_PIECES, length: false, textLength: false },
  textName = 0,
) =>
  (s.named ? segment(s.glyph) : SEPARATOR) +
  (s.context ? CONTEXT : 0) +
  (hasSelection(s)
    ? SELECTION + (count ? SELECTION_COUNT_GAP + (s.selection ?? 0) : 0)
    : 0) +
  (s.textPieces
    ? TEXT_PIECES +
      TEXT_PIECES_COUNT_GAP +
      s.textPieces.count +
      (pieces.textLength ? TEXT_PIECES_LENGTH_GAP + s.textPieces.length : 0)
    : 0) +
  (s.pieces
    ? PIECES +
      (pieces.contextCount ? PIECES_COUNT_GAP + s.pieces.count : 0) +
      (pieces.length ? PIECES_LENGTH_GAP + s.pieces.length : 0)
    : 0) +
  (hasWaiting(s) ? WAITING + WAITING_COUNT_GAP + (s.waiting ?? 0) : 0) +
  (s.server ? SERVER : 0) +
  (hasText(s)
    ? TEXT +
      (textName > 0
        ? TEXT_NAME_GAP +
          textName +
          (s.textMore ? TEXT_MORE_GAP + s.textMore : 0)
        : 0)
    : 0);

/**
 * `base` and the segment, then the name, cut at `nameCap` and at the edge
 * of `content`. The pieces' lengths (the text's first, then the
 * context's), then the selection's count, show when they still leave the
 * name `NAME_KEPT` and fit; the lengths give way first. The receiver's
 * name behind ➤ takes only the room left after all of that and the whole
 * name, cut down to `TEXT_NAME_KEPT`, so it gives way before anything
 * else. Then the profile's name is cut, to nothing where it must, and only
 * then, beside the text pieces' sign, does the context's number give way;
 * the paperclip stays, and the text pieces' sign with its number never
 * gives way. A pill without a
 * segment (`segmented` false) is `base` alone.
 */
function segmentLayout(
  base: number,
  s: DictationSegment,
  nameWidth: number,
  nameCap: number,
  content: number,
  min: number,
  segmented = true,
): PillLayout {
  const chromeOf = (count: boolean, pieces: PiecesShown, textName = 0) =>
    base + (segmented ? segmentChrome(s, count, pieces, textName) : 0);
  const name = s.named ? nameWidth : 0;
  const fits = (count: boolean, pieces: PiecesShown) =>
    chromeOf(count, pieces) + Math.min(name, NAME_KEPT) <= content;
  const none = { length: false, textLength: false, contextCount: true };
  const count = segmented && hasSelection(s) && fits(true, none);
  const textLength =
    segmented && hasTextPieces(s) && fits(count, { ...none, textLength: true });
  const length =
    segmented &&
    hasPieces(s) &&
    fits(count, { ...none, textLength, length: true });
  // Beside the text pieces' sign, the context's number gives way last,
  // once the name is cut to nothing; the paperclip alone keeps it, as it
  // did before there were two collections.
  const contextCount =
    !segmented ||
    !hasPieces(s) ||
    !hasTextPieces(s) ||
    chromeOf(count, { length, textLength, contextCount: true }) <= content;
  const pieces = { length, textLength, contextCount };
  // The receiver's name: what is left once the profile's name is whole.
  const wanted = Math.min(s.text ?? 0, TEXT_NAME_MAX);
  const more = s.textMore ? TEXT_MORE_GAP + s.textMore : 0;
  const room =
    content -
    chromeOf(count, pieces) -
    Math.min(name, nameCap) -
    TEXT_NAME_GAP -
    more;
  const textNameMax = Math.min(wanted, room);
  const textName =
    segmented &&
    hasText(s) &&
    wanted > 0 &&
    textNameMax >= Math.min(wanted, TEXT_NAME_KEPT);
  const chrome = chromeOf(count, pieces, textName ? textNameMax : 0);
  const shown: PillLayout = {
    ...layout(chrome, name, Math.min(nameCap, content - chrome), min),
    count,
    length,
    ...(hasTextPieces(s) ? { textLength } : {}),
    ...(contextCount ? {} : { piecesCount: false }),
  };
  return hasText(s)
    ? {
        ...shown,
        text: true,
        textName,
        textNameMax: textName ? textNameMax : wanted,
      }
    : shown;
}

/** `s` without the sign `sign`; whether it had it. */
function without(
  s: DictationSegment,
  sign: GivenWay,
): [DictationSegment, boolean] {
  switch (sign) {
    case "waiting":
      return [{ ...s, waiting: null }, hasWaiting(s)];
    case "selection":
      return [{ ...s, selection: null }, hasSelection(s)];
    case "context":
      return [{ ...s, context: false }, s.context];
    case "profile":
      return [{ ...s, named: false, glyph: false }, s.named];
    case "pieces":
      return [{ ...s, pieces: null }, hasPieces(s)];
    case "text":
      return [{ ...s, text: null }, hasText(s)];
  }
}

/**
 * `pill` of `s`, with the cloud and ➤ where it asks for them. Where that
 * pill doesn't fit in `content`, the other signs give way, whole, in the
 * order of `GIVE_WAY_TO_CLOUD` (➤ second to last), until it fits; where it
 * wouldn't fit even with all of them gone but the cloud, the pill without
 * the cloud and ➤, as it was before there were any. Without either `pill`
 * of `s` as it is.
 */
function withCloud(
  s: DictationSegment,
  content: number,
  pill: (s: DictationSegment) => PillLayout,
): PillLayout {
  // The text pieces' page, whose number never gives way, makes the others
  // give way in the same order where the pill wouldn't fit its window.
  if (!s.server && !hasText(s) && !hasTextPieces(s)) return pill(s);
  let kept = s;
  let shown = pill(kept);
  const gone: GivenWay[] = [];
  for (const sign of GIVE_WAY_TO_CLOUD) {
    if (shown.width <= content) break;
    const [rest, had] = without(kept, sign);
    if (!had) continue;
    kept = rest;
    gone.push(sign);
    shown = pill(kept);
  }
  // Whether the cloud and ➤ show, where they were asked for.
  const asked = (layout: PillLayout, fits: boolean): PillLayout => ({
    ...layout,
    ...(s.server ? { server: fits } : {}),
    ...(hasText(s) && !(fits && hasText(kept)) ? { text: false } : {}),
  });
  if (shown.width <= content)
    return asked(gone.length > 0 ? { ...shown, gaveWay: gone } : shown, true);
  return asked(pill({ ...s, server: false, text: null }), false);
}

/** The recording pill with `segment` after the waveform. */
export function recordingPill(
  nameWidth: number,
  s: DictationSegment,
  live = false,
): PillLayout {
  const content = live ? LIVE_CONTENT : OVERLAY_WINDOW.session - BORDER;
  return withCloud(s, content, (s) => recordingPillOf(nameWidth, s, live));
}

function recordingPillOf(
  nameWidth: number,
  s: DictationSegment,
  live: boolean,
): PillLayout {
  const min = live ? PILL.live : PILL.rest;
  const base = live ? PILL.live : ROW_PAD + SIDES + WAVE;
  const content = live ? LIVE_CONTENT : OVERLAY_WINDOW.session - BORDER;
  return segmentLayout(base, s, nameWidth, RECORDING_NAME_MAX, content, min);
}

/**
 * A pill with the dot and one label (`LabelPill.tsx`): where the text went,
 * or which word list is on. As wide as the label, at least the resting
 * pill, and cut only at the edge of the notice window it shows in.
 */
export function labelPill(labelWidth: number): number {
  const chrome = ROW_PAD + SIDES + LABEL_PAD;
  const content = OVERLAY_WINDOW.notice - BORDER;
  return Math.min(content, Math.max(PILL.rest, chrome + labelWidth));
}

/** The room one line of a key hint's sentence has in its pill
 * (`KeyHintPill.tsx`): its window, as wide as the open Live panel's
 * (`overlay.rs`, `KEY_HINT_STATE`), less the pill's chrome. */
export const KEY_HINT_LINE_ROOM =
  OVERLAY_WINDOW.live - BORDER - (ROW_PAD + SIDES + LABEL_PAD);

/** How many lines a key hint's sentence may take. */
export const KEY_HINT_MAX_LINES = 2;

/**
 * A key hint's pill (`KeyHintPill.tsx`): as wide as its sentence on one
 * line where that fits, at least the resting pill; else as wide as its
 * window, the sentence on two lines.
 */
export function keyHintPill(labelWidth: number): {
  width: number;
  lines: number;
} {
  const chrome = ROW_PAD + SIDES + LABEL_PAD;
  const content = OVERLAY_WINDOW.live - BORDER;
  return {
    width: Math.min(content, Math.max(PILL.rest, chrome + labelWidth)),
    lines: labelWidth <= KEY_HINT_LINE_ROOM ? 1 : KEY_HINT_MAX_LINES,
  };
}

/** The working pill with `segment` after the label. */
export function workingPill(
  labelWidth: number,
  nameWidth: number,
  s: DictationSegment,
  live = false,
): PillLayout {
  const base = ROW_PAD + SIDES + LABEL_PAD + labelWidth;
  const content = live ? PILL.open : OVERLAY_WINDOW.session - BORDER;
  return withCloud(s, content, (s) =>
    cutLabel(
      segmentLayout(base, s, nameWidth, Infinity, content, PILL.work),
      s,
      labelWidth,
      content,
    ),
  );
}

/** What a cut label keeps: about its first letter and the ellipsis. */
export const LABEL_KEPT = 24;

/** With the paperclip or the cloud, `pill` with its label of `labelWidth`
 * cut by what it is wider than `content`, as the last thing that gives
 * way, down to `LABEL_KEPT`; a pill that is wider still sticks out of its
 * window as one without them may. Without either `pill` as it is. */
function cutLabel(
  pill: PillLayout,
  s: DictationSegment,
  labelWidth: number,
  content: number,
): PillLayout {
  if (!hasPieces(s) && !hasTextPieces(s) && !s.server && !hasText(s))
    return pill;
  const over = Math.min(
    Math.max(0, labelWidth - LABEL_KEPT),
    Math.max(0, pill.width - content),
  );
  return { ...pill, width: pill.width - over, labelMax: labelWidth - over };
}

// DanyWhere: the spoken instruction's pill, mirrored from `RecordingOverlay.css`.
const INSTRUCTION_GLYPH = 19; // .sinstr-glyph: 14px and 5px after it
const INSTRUCTION_LABEL_GAP = 6; // .sinstr-label: 6px after it
const TEXT_READY = 24; // .sready: 4px before it, 14px and 6px after it

/**
 * DanyWhere: the recording pill while it records a spoken instruction
 * (`RecordingOverlay.tsx`): its glyph and "Instruction" before the
 * waveform, the segment after it, and a check mark once the text is
 * transcribed; the Live pill keeps its own room for the timer.
 */
export function instructionPill(
  labelWidth: number,
  nameWidth: number,
  s: DictationSegment,
  live = false,
): PillLayout {
  const min = live ? PILL.live : PILL.rest;
  const base =
    (live ? PILL.live : ROW_PAD + SIDES + WAVE) +
    INSTRUCTION_GLYPH +
    labelWidth +
    INSTRUCTION_LABEL_GAP +
    TEXT_READY;
  const content = live ? LIVE_CONTENT : OVERLAY_WINDOW.session - BORDER;
  return withCloud(s, content, (s) =>
    cutLabel(
      segmentLayout(
        base,
        s,
        nameWidth,
        RECORDING_NAME_MAX,
        content,
        min,
        hasSegment(s),
      ),
      s,
      labelWidth,
      content,
    ),
  );
}
