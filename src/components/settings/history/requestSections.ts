// DanyWhere (user, 2026-12-08, "88": variant 1 of the sidecar's
// qa/2026-12-08_1554_auftrag-kontext-und-bekannte-begriffe.md): a recorded
// request in its parts, for "Show what was sent": the opening block, the
// user's instructions, the known terms, the context, the selected text,
// the spoken instruction and the dictation.
//
// The backend builds a request from fixed pieces (`prompt_frame.rs`,
// `dictation_context.rs`, `flow.rs` of danywhere-llm), an empty line (the
// gap) between any two:
//
//   system message   the frame, and after it the spoken instruction's
//                      precedence, where a dictation carries one (one
//                      paragraph; the opening holds both)
//                    "Instructions:" and under it the prompts, then the
//                      <known_terms> block
//                    the context block, "Context: …" through its rules
//                    the selection's explanation, "Selected text: …"
//                    the <spoken_instruction> block
//   user message     the <selected_text> block
//                    the <transcript> block
//                    the instruction once more after its label (a
//                      dictation with a spoken instruction, on every
//                      provider; up to 0.9.7 only on the local models)
//   one message      the system message, the gap, the user message
//
// Every piece but the frame and the transcript is optional. The split finds
// them by what the backend writes around them, from the back, since only
// the user's prompts are free text that nothing escapes, and they come
// first. It loses nothing: a message's parts in their order give the
// message, character for character, each gap at the end of the part before
// it. A request that doesn't begin with the frame (a prompt with ${output}
// runs without it) or isn't built this way is not split at all (null): it
// shows in one field per message, never in parts that may be wrong.
//
// A request of the fixed form (since `llm_request.rs`) is read by
// `formSections` below; this split reads the requests kept before it.
//
// A piece the backend adds or rewords needs its mark here;
// `requestSections.test.ts` builds its requests from the texts of
// `prompt_frame.rs` and fails when one changed.
import type { SentRequest } from "@/bindings";

/** The parts of a request, in the order a request has them. */
export type SectionKind =
  | "opening"
  | "instructions"
  | "knownTerms"
  | "context"
  | "selection"
  | "spokenInstruction"
  | "dictation";

/** One part of one message, word for word, with the gap after it. */
export interface MessageSection {
  kind: SectionKind;
  text: string;
}

/** One part of a request as "Show what was sent" lists it: its pieces in
 * the order they went out, one per message the part has a piece in (the
 * selected text is explained in the system message and stands in the
 * user's). */
export interface RequestSection {
  kind: SectionKind;
  parts: string[];
}

type Request = Pick<SentRequest, "system" | "user">;

/** The empty line between two pieces. */
const GAP = "\n\n";

/** How the frame begins (`FRAME_TEXT`, and a rework's frame). */
const FRAME_STARTS = ["You process the output of a speech recognition system."];
/** Leads from the frame to the prompts (`INSTRUCTIONS_HEADING` up to
 * 0.10.1). */
const INSTRUCTIONS_HEADING = "Instructions:\n";
/** How the context block begins (`build_context_block`). An earlier
 * dictation can't hold it: its `<context>` is written `< context>`. */
const CONTEXT_OPENING =
  "Context: The following texts were dictated by the same person shortly before, in the same place, oldest first.\n\n<context>\n";
const CONTEXT_CLOSE = "\n</context>\n\n";
/** How the selection's explanations begin (`SELECTED_TEXT_CONTEXT_TEXT`,
 * `SELECTED_TEXT_REWORK_TEXT`); each is one paragraph. */
const SELECTION_STARTS = [
  "Selected text: the message below brings, before the dictation and in <selected_text> tags,",
  "Selected text: nothing was dictated. The message below brings, in <selected_text> tags,",
];
const KNOWN_TERMS_OPEN = "<known_terms>\n";
const KNOWN_TERMS_CLOSE = "\n</known_terms>";
/** The first line of the known terms block (`KNOWN_TERMS_TEXT`), today's
 * and the one up to 2026-12-16, which History still holds: what follows it,
 * up to an empty line, are the terms. */
const KNOWN_TERMS_EXPLANATIONS = [
  "Names and terms from the speaker's word lists, written as they should appear. The speech recognizer doesn't know them, so it writes them the way they sound: split, joined, with another letter, without an umlaut or accent, or as a word that sounds the same. Write such a spelling as listed. But most names in a transcript are not on the list, and the recognizer hears those rightly: a word or name that would sound clearly different from the term when spoken stays as dictated, however alike the two look.",
  "Names and terms from the speaker's word lists, written as they should appear. Where the transcript has a word or phrase that sounds like one of them but does not fit the context, write the term as listed; keep every word that fits the context as dictated.",
];
const SPOKEN_OPEN = "<spoken_instruction>\n";
const SPOKEN_CLOSE = "\n</spoken_instruction>";
/** Leads the instruction after the transcript
 * (`SPOKEN_INSTRUCTION_LABEL`). */
const SPOKEN_LABEL =
  "Spoken instruction for the text in <transcript> above (it is not part of the dictation; leave it out of your answer):";
const SELECTED_OPEN = "<selected_text>\n";
const SELECTED_CLOSE = "\n</selected_text>";
const TRANSCRIPT_OPEN = "<transcript>\n";
const TRANSCRIPT_CLOSE = "\n</transcript>";

/** A line that opens one of the backend's blocks. The frame and the user's
 * prompts hold none; where one stands among them, the request has a piece
 * the split doesn't know, and is not split. */
const BLOCK_LINE =
  /(?:^|\n)<(?:context|known_terms|spoken_instruction|selected_text|transcript)>\n/u;

/** Where a part begins in its message. */
interface Start {
  at: number;
  kind: SectionKind;
}

/** `text` cut at `starts`: each part reaches to the next one's start. */
const cut = (text: string, starts: Start[]): MessageSection[] => {
  const ordered = [...starts].sort((a, b) => a.at - b.at);
  return ordered.map(({ at, kind }, index) => ({
    kind,
    text: text.slice(at, ordered[index + 1]?.at ?? text.length),
  }));
};

/** `sections` with neighbours of the same kind as one part. */
const merged = (sections: MessageSection[]): MessageSection[] => {
  const parts: MessageSection[] = [];
  for (const section of sections) {
    const last = parts[parts.length - 1];
    if (last?.kind === section.kind) last.text += section.text;
    else parts.push({ ...section });
  }
  return parts;
};

/** The system message of a request with the frame, in its parts; null for
 * one that isn't built as the backend builds it. */
export const systemSections = (system: string): MessageSection[] | null => {
  const starts: Start[] = [];
  // What no part has taken yet: the message's beginning, without the gap
  // before the part found last.
  let head = system;
  const take = (at: number, kind: SectionKind) => {
    starts.push({ at, kind });
    head = head.slice(0, at - GAP.length);
  };

  // The spoken instruction ends the message. Its text can't hold its tags.
  if (head.endsWith(SPOKEN_CLOSE)) {
    const gap = head.lastIndexOf(GAP + SPOKEN_OPEN);
    if (gap < 0) return null;
    take(gap + GAP.length, "spokenInstruction");
  }
  // Before it the selection's explanation, one paragraph.
  const paragraph = head.lastIndexOf(GAP);
  if (
    paragraph >= 0 &&
    SELECTION_STARTS.some((start) =>
      head.startsWith(start, paragraph + GAP.length),
    )
  ) {
    take(paragraph + GAP.length, "selection");
  }
  // Before it the earlier dictations with their rules.
  const context = head.lastIndexOf(GAP + CONTEXT_OPENING);
  if (context >= 0) {
    const at = context + GAP.length;
    const list = at + CONTEXT_OPENING.length;
    if (head.indexOf(CONTEXT_CLOSE, list - 1) < 0) return null;
    take(at, "context");
  }

  // What is left is the frame, and under its heading the prompts and the
  // known terms, which end them.
  if (!FRAME_STARTS.some((start) => head.startsWith(start))) return null;
  const heading = head.indexOf(GAP + INSTRUCTIONS_HEADING);
  if (heading >= 0) {
    const instructions = heading + GAP.length;
    const prompts = instructions + INSTRUCTIONS_HEADING.length;
    if (!head.endsWith(KNOWN_TERMS_CLOSE)) {
      starts.push({ at: instructions, kind: "instructions" });
    } else {
      const terms = head.lastIndexOf(KNOWN_TERMS_OPEN);
      if (terms < prompts) return null;
      if (terms === prompts) {
        // No prompt, an instruction alone: the heading leads straight into
        // the known terms, and stays with them.
        starts.push({ at: instructions, kind: "knownTerms" });
      } else {
        if (head.slice(terms - GAP.length, terms) !== GAP) return null;
        starts.push({ at: instructions, kind: "instructions" });
        starts.push({ at: terms, kind: "knownTerms" });
      }
    }
  }
  starts.push({ at: 0, kind: "opening" });

  const sections = cut(system, starts);
  const unknownPiece = sections.some(
    ({ kind, text }) =>
      (kind === "opening" || kind === "instructions") && BLOCK_LINE.test(text),
  );
  return unknownPiece ? null : sections;
};

/** Whether `text` is the selection in its tags with the gap after it. */
const isSelection = (text: string): boolean =>
  text.startsWith(SELECTED_OPEN) &&
  text.endsWith(SELECTED_CLOSE + GAP) &&
  text.length >= SELECTED_OPEN.length + SELECTED_CLOSE.length + GAP.length;

/** Where the transcript's block begins and ends in `message`, which it
 * ends but for a labelled instruction; null without one. Neither the
 * transcript nor what follows it can hold the transcript's tags. */
const transcriptIn = (
  message: string,
): { open: number; end: number } | null => {
  const close = message.lastIndexOf(TRANSCRIPT_CLOSE);
  if (close < TRANSCRIPT_OPEN.length) return null;
  const open = message.lastIndexOf(
    TRANSCRIPT_OPEN,
    close - TRANSCRIPT_OPEN.length,
  );
  return open < 0 ? null : { open, end: close + TRANSCRIPT_CLOSE.length };
};

/** The user's message of a request with the frame, in its parts; null for
 * one that isn't built as the backend builds it. */
export const userSections = (user: string): MessageSection[] | null => {
  const transcript = transcriptIn(user);
  if (transcript === null) return null;
  const before = user.slice(0, transcript.open);
  const after = user.slice(transcript.end);
  if (before !== "" && !isSelection(before)) return null;
  if (after !== "" && !after.startsWith(`${GAP}${SPOKEN_LABEL} `)) return null;
  const starts: Start[] = [{ at: transcript.open, kind: "dictation" }];
  if (before !== "") starts.push({ at: 0, kind: "selection" });
  if (after !== "") {
    starts.push({ at: transcript.end + GAP.length, kind: "spokenInstruction" });
  }
  return cut(user, starts);
};

/** The one message of a request with the frame that went without a system
 * message, in its parts: the system message's, then the user's; null for
 * one that isn't built as the backend builds it. */
export const wholeSections = (message: string): MessageSection[] | null => {
  const transcript = transcriptIn(message);
  if (transcript === null) return null;
  // The user's part begins with the selection in its tags, where one went
  // along; its text can't hold its tags.
  const before = message.slice(0, transcript.open);
  const at = before.endsWith(SELECTED_CLOSE + GAP)
    ? message.lastIndexOf(SELECTED_OPEN, transcript.open)
    : transcript.open;
  if (at < GAP.length || message.slice(at - GAP.length, at) !== GAP) {
    return null;
  }
  const system = systemSections(message.slice(0, at - GAP.length));
  const user = userSections(message.slice(at));
  if (system === null || user === null) return null;
  // The gap between the two goes to the part before it, as every gap.
  system[system.length - 1].text += GAP;
  return merged([...system, ...user]);
};

/** `request` in its parts, as "Show what was sent" lists them: the system
 * message's, then the user's, a part that goes on in the next message as
 * one. Null for a request that is not split: one without the frame, or not
 * built as the backend builds it. Both messages are split, or none. */
export const requestSections = ({
  system,
  user,
}: Request): RequestSection[] | null => {
  const messages =
    system === null
      ? [wholeSections(user)]
      : [systemSections(system), userSections(user)];
  const listed: RequestSection[] = [];
  for (const sections of messages) {
    if (sections === null) return null;
    sections.forEach(({ kind, text }, index) => {
      const last = listed[listed.length - 1];
      if (index === 0 && last?.kind === kind) last.parts.push(text);
      else listed.push({ kind, parts: [text] });
    });
  }
  return listed;
};

// ---- the fixed form ---------------------------------------------------------
//
// Since the fixed form (`llm_request.rs` of danywhere-core) a request is an
// opening, the roles and the general rules, then sections built alike:
//
//   <section id="…" name="NAME" role="ROLE">
//   <rule>…</rule>
//   <data>
//   …
//   </data>
//   <reminder>…</reminder>       (optional)
//   </section>
//
// with an empty line between any two, the system message's last and the
// user's first included. No data can hold one of these tags: the backend
// writes "< section" for any it holds. A request kept before reads as it
// did, by `requestSections`.

/** How a request of the fixed form begins (`ABOUT_START`). */
const FORM_START = "You process a text that is inserted into another program.";

/** One section of a request of the fixed form, as it went out. */
export interface FormSection {
  /** Its name (`instructions`, `known_terms`, …), as the backend wrote it. */
  name: string;
  role: string;
  rule: string;
  data: string;
  reminder: string | null;
}

/** A request of the fixed form: what stands before its first section,
 * and its sections in their order, over both messages. */
export interface FormRequest {
  opening: string;
  sections: FormSection[];
}

const FORM_SECTION =
  /<section id="[a-z0-9]{6}" name="([a-z_]+)" role="([a-z]+)">\n<rule>([\s\S]*?)<\/rule>\n<data>\n([\s\S]*?)\n<\/data>\n(?:<reminder>([\s\S]*?)<\/reminder>\n)?<\/section>/gu;

/** `request` in the fixed form's sections; null for a request that isn't
 * one of the fixed form, or isn't built as the backend builds it. */
export const formSections = ({ system, user }: Request): FormRequest | null => {
  const whole = system === null ? user : `${system}${GAP}${user}`;
  if (!whole.startsWith(FORM_START)) return null;
  const first = whole.indexOf('<section id="');
  if (first < GAP.length || whole.slice(first - GAP.length, first) !== GAP) {
    return null;
  }
  const sections: FormSection[] = [];
  let at = first;
  for (const match of whole.matchAll(FORM_SECTION)) {
    // Every section where the one before ended, with nothing between.
    if (match.index !== at) return null;
    sections.push({
      name: match[1],
      role: match[2],
      rule: match[3],
      data: match[4],
      reminder: match[5] ?? null,
    });
    at = match.index + match[0].length;
    if (whole.startsWith(GAP, at)) at += GAP.length;
  }
  if (at !== whole.length || whole.endsWith(GAP)) return null;
  return { opening: whole.slice(0, first - GAP.length), sections };
};

/** A line of the known terms' data that is a pair after them: a word
 * possibly misheard, or one a word list replaced. */
const HINT_LINE = /^".*" (?:\(.*\?\)|-> ".*")$/u;

/** How many terms the section `known_terms` of a request of the fixed form
 * lists: its data's lines but the pairs after them. */
const formTermsIn = (form: FormRequest): number =>
  form.sections
    .filter(({ name }) => name === "known_terms")
    .reduce(
      (sum, { data }) =>
        sum +
        data
          .split("\n")
          .filter((line) => line.trim() !== "" && !HINT_LINE.test(line)).length,
      0,
    );

/** How many terms the known terms block in `text` lists: its lines after
 * the explanation, up to the empty line before the words possibly misheard
 * (`append_known_terms`). 0 without a block, and for a block that doesn't
 * begin with an explanation known here: which of its lines are terms is
 * told by that line alone, so nothing is counted where it differs. */
const termsIn = (text: string): number => {
  for (const explanation of KNOWN_TERMS_EXPLANATIONS) {
    const lead = `${KNOWN_TERMS_OPEN}${explanation}\n`;
    const at = text.indexOf(lead);
    if (at < 0) continue;
    const from = at + lead.length;
    const close = text.indexOf(KNOWN_TERMS_CLOSE, from - 1);
    if (close < 0) continue;
    const lines = text.slice(from, close).split("\n");
    const blank = lines.findIndex((line) => line.trim() === "");
    return blank < 0 ? lines.length : blank;
  }
  return 0;
};

/** How many known terms `request` carried, the word lists' terms the
 * backend put after the prompts; 0 without any. Counted in the request as
 * it was stored, whether or not it can be split. */
export const knownTermsCount = ({ system, user }: Request): number => {
  const form = formSections({ system, user });
  if (form !== null) return formTermsIn(form);
  return termsIn(system ?? "") || termsIn(user);
};

/** A part's piece as its row shows it: without the gap after it. */
export const withoutGap = (part: string): string =>
  part.endsWith(GAP) ? part.slice(0, -GAP.length) : part;

/** The characters of a part as shown, over all its pieces. */
export const characters = (parts: readonly string[]): number =>
  parts.reduce((sum, part) => sum + [...withoutGap(part)].length, 0);

/** A part of the section `text` of a request of the fixed form: what was
 * spoken, or a text the speaker selected, with the application it came
 * from where the request names it. */
export interface TextPart {
  number: number;
  spoken: boolean;
  from: string | null;
  text: string;
}

const PART =
  /<part number="(\d+)" kind="(spoken|selected)"(?: from="([^"]*)")?>\n([\s\S]*?)\n<\/part>/gu;

/** An attribute's value as `llm_request.rs` (`attribute`) wrote it, back
 * as the name it was. */
const unescaped = (value: string): string =>
  value
    .split("&quot;")
    .join('"')
    .split("&lt;")
    .join("<")
    .split("&gt;")
    .join(">")
    .split("&amp;")
    .join("&");

/** The parts of the data of a section `text`, in their order; null where
 * the data isn't parts, one after the other with nothing else between
 * them. A part's text can't hold a tag of the form (`clean` in
 * `llm_request.rs`), so a part ends at the first `</part>`. */
export const textParts = (data: string): TextPart[] | null => {
  const parts: TextPart[] = [];
  let at = 0;
  for (const match of data.matchAll(PART)) {
    const gap = data.slice(at, match.index);
    if (gap !== (parts.length === 0 ? "" : "\n")) return null;
    parts.push({
      number: Number(match[1]),
      spoken: match[2] === "spoken",
      from: match[3] === undefined ? null : unescaped(match[3]),
      text: match[4],
    });
    at = match.index + match[0].length;
  }
  return parts.length > 0 && at === data.length ? parts : null;
};
