import { useRef, useState } from "react";
import { useSettingsScope } from "@/components/settings/profiles/scope/SettingsScope";
import { placeOfScope } from "@/lib/profileScope";
import {
  keepDraft,
  NO_PLACE,
  useScopedDrafts,
  type DraftEntry,
} from "@/stores/scopedDraftStore";

/** The new value, or what makes it of the one before. */
type Next<T> = T | ((now: T) => T);

const nextOf = <T>(next: Next<T>, now: T): T =>
  typeof next === "function" ? (next as (now: T) => T)(now) : next;

/** The defaults or the profile whose page is around, as one name. */
export const useScopePlace = (): string => {
  const scope = useSettingsScope();
  return scope ? placeOfScope(scope) : NO_PLACE;
};

/**
 * DanyWhere: as `useState`, for what is begun on a page of the defaults or
 * of a profile and waits for an Enter or a button (a word, a new list's
 * name, a new exit). A page that turns to another profile keeps its
 * components and with them a `useState`; this belongs to the profile it was
 * begun in: the other one shows its own, and it is there again once its
 * profile's page is, for as long as the window is open. An answer that comes
 * once the page shows another profile still changes the one it is for.
 *
 * `name` tells a page's drafts apart. `place` is the profile where no scope
 * is around. `unsaved` says whether a value is something typed or chosen that
 * a restart may not take. `entry` is the list's entry it is begun for (a word
 * list, whose id then belongs into `name` unless the value names it): the
 * draft goes once the entry does. A field that stores as it is left uses `useDraft`.
 */
export const useScopedDraft = <T>(
  name: string,
  initial: T,
  {
    place: given,
    unsaved = () => false,
    entry,
  }: {
    place?: string;
    unsaved?: (value: T) => boolean;
    entry?: DraftEntry;
  } = {},
): [T, (next: Next<T>) => void] => {
  const around = useScopePlace();
  const place = given ?? around;
  const kept = useScopedDrafts((state) => state.drafts[place]?.[name]);
  const set = (next: Next<T>) => {
    const now = useScopedDrafts.getState().drafts[place]?.[name];
    const before = now ? (now.value as T) : initial;
    const value = nextOf(next, before);
    if (Object.is(value, before)) return;
    keepDraft(
      place,
      name,
      Object.is(value, initial)
        ? null
        : { value, unsaved: unsaved(value), entry },
    );
  };
  return [kept ? (kept.value as T) : initial, set];
};

/**
 * DanyWhere: as `useState`, for what must not outlive the page's turn to
 * another profile, or to another page of it (`place`): an open question, a
 * mark on a field. It begins anew there, and an answer that comes later for
 * the place before changes nothing.
 */
export const useScopedState = <T>(
  initial: T,
  given?: string,
): [T, (next: T) => void] => {
  const around = useScopePlace();
  const place = given ?? around;
  const [held, setHeld] = useState({ place, value: initial });
  const shown = useRef(place);
  shown.current = place;
  if (held.place !== place) setHeld({ place, value: initial });
  const set = (value: T) => {
    if (shown.current === place) setHeld({ place, value });
  };
  return [held.place === place ? held.value : initial, set];
};
