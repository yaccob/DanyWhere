/** A small button of the field, with a ring where the keys are on it. */
export const FIELD_BUTTON =
  "rounded border border-line bg-wash px-1.5 py-0.5 text-xs cursor-pointer hover:bg-logo-primary/15 hover:border-logo-primary focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary disabled:opacity-50 disabled:cursor-default";

/** The class of a list's menu, where one of `options` has a sentence of its
 * own under it: wide enough for that, since a menu is else only as wide as
 * its names; undefined where none has. */
export const menuFor = (
  options: readonly { description?: string }[],
): string | undefined =>
  options.some(({ description }) => description)
    ? "min-w-full w-[min(20rem,calc(100vw-16px))]"
    : undefined;
