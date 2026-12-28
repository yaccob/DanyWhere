// DanyWhere: sizes for component tests of what a component does with a
// layout. happy-dom lays nothing out: every size is 0, so everything fits.
// `withSizes` gives the elements a selector names the sizes a browser would
// have measured, until the test ends (`putBack.ts`).

/** The sizes a test may give, as the DOM names them; `top`, `width` and
 * `height` are those of `getBoundingClientRect`. */
export type Sizes = Partial<
  Record<
    | "clientWidth"
    | "scrollWidth"
    | "clientHeight"
    | "scrollHeight"
    | "offsetTop"
    | "offsetWidth"
    | "offsetHeight"
    | "top"
    | "width"
    | "height",
    number | ((element: Element) => number)
  >
>;

let given: [string, Sizes][] = [];
let restore: (() => void) | null = null;

const sizeOf = (element: Element, name: keyof Sizes): number | undefined => {
  const size = given.find(
    ([selector, sizes]) =>
      sizes[name] !== undefined && element.matches(selector),
  )?.[1][name];
  return typeof size === "function" ? size(element) : size;
};

const install = () => {
  const names = [
    "clientWidth",
    "scrollWidth",
    "clientHeight",
    "scrollHeight",
    "offsetTop",
    "offsetWidth",
    "offsetHeight",
  ] as const;
  const own = names.map((name) =>
    Object.getOwnPropertyDescriptor(HTMLElement.prototype, name),
  );
  for (const name of names) {
    Object.defineProperty(HTMLElement.prototype, name, {
      configurable: true,
      get(this: HTMLElement) {
        return sizeOf(this, name) ?? 0;
      },
    });
  }
  const measured = HTMLElement.prototype.getBoundingClientRect;
  HTMLElement.prototype.getBoundingClientRect = function () {
    const [top, width, height] = (["top", "width", "height"] as const).map(
      (name) => sizeOf(this, name),
    );
    return top === undefined && width === undefined && height === undefined
      ? measured.call(this)
      : new DOMRect(0, top ?? 0, width ?? 0, height ?? 0);
  };
  return () => {
    // The prototype has its own values again, or those it inherits.
    names.forEach((name, index) => {
      const before = own[index];
      if (before) Object.defineProperty(HTMLElement.prototype, name, before);
      else
        delete (HTMLElement.prototype as unknown as Record<string, unknown>)[
          name
        ];
    });
    HTMLElement.prototype.getBoundingClientRect = measured;
  };
};

/** Elements that match a selector have its sizes from now on, the first
 * selector that gives one winning. */
export const withSizes = (sizes: Record<string, Sizes>): void => {
  given = Object.entries(sizes);
  restore ??= install();
};

/** Every element has the sizes happy-dom gives it again. */
export const forgetSizes = (): void => {
  given = [];
  restore?.();
  restore = null;
};
