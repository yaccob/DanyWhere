// DanyWhere: what the person typed or began that no text field on the page
// shows right now and nothing saved yet: a page keeps it until its field
// comes back (a profile's, while another profile shows; an entry's in
// History, while another entry shows), or it is chosen, not typed (a new
// exit of the workflow, a change whose question isn't answered). A restart
// would lose it like the text in a field, so `useUnsavedInputNote` counts
// both.

/** A page that keeps such work. */
export interface DraftHolder {
  /** Whether it keeps something typed or begun and not saved now. */
  holdsDraft(): boolean;
}

const holders = new Set<DraftHolder>();
const listeners = new Set<() => void>();

/** A holder's drafts changed. */
export const draftsChanged = (): void => {
  for (const tell of [...listeners]) tell();
};

/** Counts `holder` until the answer is called: its page is left. */
export const holdDrafts = (holder: DraftHolder): (() => void) => {
  holders.add(holder);
  draftsChanged();
  return () => {
    holders.delete(holder);
    draftsChanged();
  };
};

/** Whether any page keeps something typed or begun and not saved. */
export const anyDraftHeld = (): boolean =>
  [...holders].some((holder) => holder.holdsDraft());

/** Calls `tell` at each change; the answer ends it. */
export const onDraftsChange = (tell: () => void): (() => void) => {
  listeners.add(tell);
  return () => {
    listeners.delete(tell);
  };
};
