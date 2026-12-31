import i18next from "i18next";

/** `keys`, a combination as it is stored or several any of which is meant,
 * marked in a text for where keys are drawn as caps (`KeyedText`, the picture
 * of a workflow): it stands where the key's name would. */
export const marked = (keys: string | readonly string[]): string =>
  `\uE000${typeof keys === "string" ? keys : keys.join("\uE002")}\uE001`;

/** `text` around its marked keys: the words at the even places, at each odd
 * one the combinations that are meant there. */
export const keyedParts = (text: string): string[] =>
  text.split(/\uE000(.*?)\uE001/u);
export const combosIn = (part: string): string[] => part.split("\uE002");

/** `text` with the names of its marked keys, as `named` writes them. */
export const unmarked = (
  text: string,
  named: (keys: string) => string,
): string =>
  keyedParts(text)
    .map((part, at) => (at % 2 ? either(combosIn(part).map(named)) : part))
    .join("");

/** Several names, any of which is meant, in the language of the page. */
export const either = (names: readonly string[]): string =>
  names.length === 1
    ? names[0]
    : new Intl.ListFormat(i18next.language, { type: "disjunction" }).format(
        names,
      );
