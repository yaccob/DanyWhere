// DanyWhere: which entries of History are open and which one is chosen, in
// the two forms of the page. Narrow: a list whose entries open in place,
// several at once (`isExpanded`). Wide: the list beside the one entry
// chosen. Dragging the window from one form to the other keeps the chosen
// entry; what the user opened in the narrow form is open there again.

/** From this width of the page on, in pixels, the list and the chosen entry
 * stand side by side: the list's 26rem, a gap and an entry not narrower
 * than its lines and its buttons need. With the sidebar a window of about
 * 1155 pixels; the one DanyWhere opens with is narrower. */
export const WIDE_FROM = 900;

export const isWide = (width: number): boolean => width >= WIDE_FROM;

export type Selection = {
  /** The entries the user opened or closed in the narrow form. */
  opened: ReadonlyMap<number, boolean>;
  /** The entry the user chose, opened or worked in last; null: none, the
   * wide form then shows the newest. */
  chosen: number | null;
};

export const NOTHING_CHOSEN: Selection = { opened: new Map(), chosen: null };

/** Narrow: the user opened or closed entry `id`. The one opened last is the
 * chosen one; closed again, none is. */
export const setOpenIn = (
  selection: Selection,
  id: number,
  open: boolean,
): Selection => ({
  opened: new Map(selection.opened).set(id, open),
  chosen: open ? id : selection.chosen === id ? null : selection.chosen,
});

/** Wide: the user chose entry `id`. In both: they work in it. The entries
 * looked at one after the other don't pile up as open ones. */
export const choose = (selection: Selection, id: number): Selection =>
  selection.chosen === id ? selection : { ...selection, chosen: id };

/** The window became narrow: the chosen entry is open there. */
export const intoNarrow = (selection: Selection): Selection =>
  selection.chosen === null || selection.opened.get(selection.chosen) === true
    ? selection
    : setOpenIn(selection, selection.chosen, true);

/** The entry beside the list `ids`: the chosen one while the list has it
 * (a search or a filter may not), else the list's first. */
export const besideList = (
  ids: readonly number[],
  chosen: number | null,
): number | null =>
  chosen !== null && ids.includes(chosen) ? chosen : (ids[0] ?? null);

/** The entry that takes the place of `id` when it is deleted: the one after
 * it, for the last one the one before. */
export const neighbourOf = (
  ids: readonly number[],
  id: number,
): number | null => {
  const index = ids.indexOf(id);
  if (index === -1) return null;
  return ids[index + 1] ?? ids[index - 1] ?? null;
};

/** The row an arrow key leads to from row `index` of `count`; null when the
 * key is none of them or the list ends there. */
export const rowAfterKey = (
  key: string,
  index: number,
  count: number,
): number | null => {
  if (index < 0) return null;
  const next =
    key === "ArrowDown" ? index + 1 : key === "ArrowUp" ? index - 1 : -1;
  return next >= 0 && next < count ? next : null;
};
