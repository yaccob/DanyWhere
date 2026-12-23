// DanyWhere: the page the window shows, kept for as long as the window lives
// (session storage). A window that comes back shows what it last showed,
// since closing only hides it; where the system loaded its page anew
// meanwhile (a web process that ended while the window was hidden), the page
// finds its place here. A new start of the app has a new window and finds
// nothing: then `startLocation` says what shows.

const KEY = "danywhere.shownPage";

/** The key (`locationKey`) of the page this window last showed; `null` in a
 * window that showed none yet. */
export const pageOfThisWindow = (): string | null => {
  try {
    return sessionStorage.getItem(KEY);
  } catch {
    // Without storage a page loaded anew begins as the app's start does.
    return null;
  }
};

/** Keeps `key` as the page this window shows. */
export const keepPageOfThisWindow = (key: string): void => {
  try {
    sessionStorage.setItem(KEY, key);
  } catch {
    // See `pageOfThisWindow`.
  }
};
