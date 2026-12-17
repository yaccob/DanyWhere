// DanyWhere: when a running DanyWhere looks for updates again. It runs for
// weeks in the tray, so the look at start alone missed every release after
// it. The settings window's footer owns the check: the window is built
// hidden at start and only hidden when closed, so its page keeps running.

/** A successful look counts this long. */
export const CHECK_EVERY_MS = 24 * 60 * 60 * 1000;

/** After a failed look (no network, say), the next try waits this long. */
export const RETRY_AFTER_FAILURE_MS = 60 * 60 * 1000;

/** How often the page asks whether a look is due. Short, so a Mac that wakes
 * after a day asleep looks soon; the wall clock decides, not the timer, which
 * a hidden or sleeping page may run late. */
export const ASK_EVERY_MS = 15 * 60 * 1000;

export interface CheckHistory {
  /** When the last look got an answer (an update or none), in ms. */
  lastSuccessAt: number | null;
  /** When the last look failed, in ms. */
  lastFailureAt: number | null;
}

/** Whether a look for updates is due at `now`. A clock set back before the
 * last look counts as due, so a wrong clock can't hold looks off for long.
 * DanyWhere: with the setting `start` ("only at the start") no look is due
 * once one got its answer, as the core's `updates::checks::look_due` says;
 * `never` looks only when asked, which this isn't for. */
export const isCheckDue = (
  now: number,
  { lastSuccessAt, lastFailureAt }: CheckHistory,
  checks: "daily" | "start" | "never" = "daily",
): boolean => {
  if (checks === "never") return false;
  if (checks === "start" && lastSuccessAt !== null) return false;
  const failedLast =
    lastFailureAt !== null &&
    (lastSuccessAt === null || lastFailureAt > lastSuccessAt);
  if (failedLast) {
    return now < lastFailureAt || now - lastFailureAt >= RETRY_AFTER_FAILURE_MS;
  }
  if (lastSuccessAt === null) return true;
  return now < lastSuccessAt || now - lastSuccessAt >= CHECK_EVERY_MS;
};
