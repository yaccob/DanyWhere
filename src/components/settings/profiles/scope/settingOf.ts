/** Names a setting of a profile in the page (`data-setting-of`), so that the
 * keyboard can go on from it. */
export const settingOf = (
  profileId: string,
  fields: readonly string[],
  entry?: string,
): string => JSON.stringify([profileId, fields, entry ?? null]);
