// DanyWhere: where one read last in the user manual, kept across the app's
// starts (local storage): its window closed only hides, but one made anew
// begins here.
const KEY = "danywhere.manualLastRead";

/** A page of the manual by its slug (`manualSlugOf`), whatever language it
 * was read in, and how far down it was scrolled, in pixels. */
export interface LastRead {
  page: string;
  top: number;
}

export const lastRead = (): LastRead => {
  try {
    const kept = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (typeof kept?.page === "string" && Number.isFinite(kept.top))
      return { page: kept.page, top: kept.top };
  } catch {
    // Without storage, or with something else in it, at the home page.
  }
  return { page: "", top: 0 };
};

export const keepLastRead = (read: LastRead): void => {
  try {
    localStorage.setItem(KEY, JSON.stringify(read));
  } catch {
    // See `lastRead`.
  }
};
