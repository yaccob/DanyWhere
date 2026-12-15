/**
 * DanyWhere: a stored key as the window sees it. The settings the window
 * gets hold a mark in place of every stored API key and access key: eight
 * bullets and a tail the backend chose, the same for the same key during a
 * run (`danywhere_core::settings::secrets`). A mark says that a key is
 * stored and nothing of the key; written back, the backend puts the key in
 * its place again.
 */

/** How every mark starts; a password field shows it as dots. */
export const STORED_SECRET = "•".repeat(8);

/** Whether `value` is the mark of a stored key. */
export const isStoredMark = (value: string): boolean =>
  value.startsWith(STORED_SECRET);

/**
 * What the person means by `typed` in a field that showed `shown`, without
 * the spaces around it: a key typed after the mark is that key, the mark
 * alone the stored key, an empty field no key.
 */
export const enteredKey = (shown: string, typed: string): string => {
  const trimmed = typed.trim();
  if (isStoredMark(shown) && trimmed !== shown && trimmed.startsWith(shown)) {
    return trimmed.slice(shown.length).trim();
  }
  return trimmed;
};
