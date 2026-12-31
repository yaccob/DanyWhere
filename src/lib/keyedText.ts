/** `keys`, a combination as it is stored, marked in a text for where keys
 * are drawn as caps (`KeyedText`, the picture of a workflow): it stands where
 * the key's name would. */
export const marked = (keys: string): string => `${keys}`;

/** `text` around its marked keys: the words at the even places, a
 * combination at each odd one. */
export const keyedParts = (text: string): string[] => text.split(/(.*?)/u);
