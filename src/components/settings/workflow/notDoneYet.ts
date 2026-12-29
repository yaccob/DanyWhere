/**
 * DanyWhere: something stands in the form that isn't made or stored yet: a change
 * that has to be asked first, an action that lacks its key. The page then says of
 * no change below the form that it is saved: that would be read as this one's.
 */
import { createContext, useContext, useLayoutEffect } from "react";

/** Tells the page that there is such a thing, until what it returns is called. */
export const NotDoneYet = createContext<() => () => void>(() => () => {});

export const useNotDoneYet = (is = true): void => {
  const begins = useContext(NotDoneYet);
  useLayoutEffect(() => (is ? begins() : undefined), [begins, is]);
};
