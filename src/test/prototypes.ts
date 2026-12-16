// Replacing a DOM method for a test and leaving the prototype as it was.
//
// happy-dom defines `scrollIntoView` and `getBoundingClientRect` on
// `Element.prototype` only. A test that sets one on `HTMLElement.prototype`
// and "restores" it by assigning the original back leaves an own property
// there, which hides every later replacement on `Element.prototype` for the
// rest of the process: all test files run in one, so such a test fails or
// passes by which files ran before it.

/** Replaces `name` on `prototype` with `replacement`; the function returned
 * puts back exactly what the prototype held itself, and deletes the
 * property where it held none, so the inherited one shows again. */
export const replaceMethod = <T extends object, K extends keyof T>(
  prototype: T,
  name: K,
  replacement: T[K],
): (() => void) => {
  const own = Object.getOwnPropertyDescriptor(prototype, name);
  Object.defineProperty(prototype, name, {
    value: replacement,
    configurable: true,
    writable: true,
  });
  return () => {
    if (own) Object.defineProperty(prototype, name, own);
    else delete prototype[name];
  };
};

/** Calls `record` with each element scrolled into view until the function
 * returned is called, which puts `scrollIntoView` back. It replaces the
 * method on `HTMLElement.prototype` and `Element.prototype`, so no own
 * property in between hides it. */
export const recordScrolls = (
  record: (element: Element) => void,
): (() => void) => {
  const spy = function (this: Element) {
    record(this);
  };
  const restores = [
    replaceMethod(HTMLElement.prototype, "scrollIntoView", spy),
    replaceMethod(Element.prototype, "scrollIntoView", spy),
  ];
  return () => {
    for (const restore of restores.reverse()) restore();
  };
};
