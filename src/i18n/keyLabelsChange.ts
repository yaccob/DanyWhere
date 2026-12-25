/**
 * DanyWhere: i18next's event after which every text with a key's label is
 * made anew (`lib/followKeyLabels.ts`): a component that writes one has `t`
 * from `useTranslation`, which gives it a new `t` then, as after a change of
 * the language, so that lists and pictures kept for the old one go too.
 */
export const KEY_LABELS_CHANGED = "keyLabelsChanged";

/** What `useTranslation` listens to. */
export const BIND_I18N = `languageChanged ${KEY_LABELS_CHANGED}`;
