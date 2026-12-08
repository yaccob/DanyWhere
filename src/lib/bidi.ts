// DanyWhere: text of its own direction inside a sentence written from right
// to left. A Latin name there (a speech model's, a prompt's, a server's)
// takes the digits that follow it into its run, and a time that ends the
// sentence is then drawn before the name ("… with 09:40 ,Parakeet Ultra"
// for the eye). What is put into such a sentence gets a direction of its
// own, so the sentence keeps its order.

/** Hebrew and Arabic letters: text of a language written from right to
 * left. */
const RIGHT_TO_LEFT = /[\u0590-\u08FF\uFB1D-\uFDFF\uFE70-\uFEFF]/u;

/** `text` as a run with a direction of its own (first strong isolate, pop
 * directional isolate); an empty text stays empty. */
const ownRun = (text: string): string =>
  text === "" ? text : `\u2068${text}\u2069`;

/** `text` as it goes into `sentence`: a run of its own where the sentence
 * is written from right to left, and unchanged everywhere else, so every
 * other language's sentences stay as they were. */
export const ownRunIn = (sentence: string, text: string): string =>
  RIGHT_TO_LEFT.test(sentence) ? ownRun(text) : text;
