// DanyWhere: how a notice with "Undo" names what was deleted by its text.

/** How many characters of a text name it. */
const NAMED_BY = 40;

/** The beginning of `text` on one line. */
export const nameOf = (text: string): string => {
  const line = text.replace(/\s+/gu, " ").trim();
  const characters = Array.from(line.slice(0, 4 * NAMED_BY));
  return characters.length > NAMED_BY
    ? `${characters.slice(0, NAMED_BY).join("").trimEnd()}…`
    : line;
};
