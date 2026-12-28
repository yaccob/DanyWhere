// The dropdown as a screen reader and a keyboard meet it: the select-only
// combobox of the ARIA Authoring Practices, a field with the role
// `combobox` that opens a `listbox`. The focus stays on the field; the
// option the keys are on is its `aria-activedescendant`.
import { afterEach, beforeEach, describe, expect, test, spyOn } from "bun:test";
import React, { useState } from "react";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
} from "@testing-library/react";
import { Dropdown, FloatingMenus, type DropdownOption } from "./Dropdown";
import { withSizes } from "@/test/layout";
import { expectSame } from "@/test/same";

const COLOURS: DropdownOption[] = [
  { value: "red", label: "Red" },
  { value: "green", label: "Green", description: "Like grass" },
  { value: "blue", label: "Blue", disabled: true },
  { value: "black", label: "Black" },
  { value: "brown", label: "Brown" },
];

/** A dropdown that keeps what is chosen, as a settings row does. */
const Field: React.FC<{
  options: DropdownOption[];
  initial?: string | null;
  disabled?: boolean;
  onSelect?: (value: string) => void;
}> = ({ options, initial = null, disabled, onSelect }) => {
  const [value, setValue] = useState<string | null>(initial);
  return (
    <Dropdown
      ariaLabel="Colour"
      options={options}
      selectedValue={value}
      placeholder="Pick one"
      disabled={disabled}
      onSelect={(next) => {
        setValue(next);
        onSelect?.(next);
      }}
    />
  );
};

/** A label on the screen that names a dropdown. */
const LABEL = "Colour of the day";

const field = () => screen.getByRole("combobox", { name: "Colour" });
const list = () => screen.queryByRole("listbox", { name: "Colour" });
const options = () => screen.queryAllByRole("option");
/** An option's name: its label, without what is written under it. */
const nameOf = (option: Element) => {
  const label = option.getAttribute("aria-labelledby");
  return label
    ? (document.getElementById(label)?.textContent ?? null)
    : option.textContent;
};
/** The option the keys are on, by the field's `aria-activedescendant`. */
const active = () => {
  const id = field().getAttribute("aria-activedescendant");
  const option = id ? document.getElementById(id) : null;
  return option ? nameOf(option) : null;
};

const key = async (name: string, init: KeyboardEventInit = {}) => {
  await act(async () => {
    fireEvent.keyDown(field(), { key: name, ...init });
  });
};
const click = async (element: Element) => {
  await act(async () => {
    fireEvent.mouseDown(element);
    fireEvent.click(element);
  });
};

describe("the field", () => {
  test("is a combobox named by its label, showing the chosen value", () => {
    render(<Field options={COLOURS} initial="green" />);
    expect(field().textContent).toBe("Green");
    expect(field().getAttribute("aria-haspopup")).toBe("listbox");
    expect(field().getAttribute("aria-expanded")).toBe("false");
    expect(field().getAttribute("aria-controls")).toBeNull();
  });

  test("can be named by an element on the screen", () => {
    render(
      <>
        <span id="colour-label">{LABEL}</span>
        <Dropdown
          ariaLabelledBy="colour-label"
          options={COLOURS}
          selectedValue="red"
          onSelect={() => {}}
        />
      </>,
    );
    expect(screen.getByRole("combobox", { name: LABEL })).toBeTruthy();
  });

  test("open, it controls a listbox of the same name", async () => {
    render(<Field options={COLOURS} initial="green" />);
    await click(field());
    expect(field().getAttribute("aria-expanded")).toBe("true");
    expect(field().getAttribute("aria-controls")).toBe(list()!.id);
    expect(options().map((o) => nameOf(o))).toEqual([
      "Red",
      "Green",
      "Blue",
      "Black",
      "Brown",
    ]);
  });

  test("its options say which is chosen, which can't be, and where each is", async () => {
    render(<Field options={COLOURS} initial="green" />);
    await click(field());
    const [red, green, blue] = options();
    expect(green.getAttribute("aria-selected")).toBe("true");
    expect(red.getAttribute("aria-selected")).toBe("false");
    expect(blue.getAttribute("aria-disabled")).toBe("true");
    expect(green.getAttribute("aria-posinset")).toBe("2");
    expect(green.getAttribute("aria-setsize")).toBe("5");
    // The name is the label; what is written under it describes it.
    expectSame(
      screen.getByRole("option", {
        name: "Green",
        description: "Like grass",
      }),
      green,
    );
  });

  test("a disabled field doesn't open by keys", async () => {
    render(<Field options={COLOURS} initial="red" disabled />);
    await key("ArrowDown");
    await key("Enter");
    expectSame(list(), null);
  });
});

describe("keys while it is closed", () => {
  for (const name of ["ArrowDown", "ArrowUp", "Enter", " "]) {
    test(`${JSON.stringify(name)} opens it on the chosen option`, async () => {
      render(<Field options={COLOURS} initial="black" />);
      await key(name);
      expect(list()).not.toBeNull();
      expect(active()).toBe("Black");
    });
  }

  test("Alt+ArrowDown opens it", async () => {
    render(<Field options={COLOURS} initial="red" />);
    await key("ArrowDown", { altKey: true });
    expect(list()).not.toBeNull();
  });

  test("Home and End open it on the first and the last option", async () => {
    render(<Field options={COLOURS} initial="green" />);
    await key("Home");
    expect(active()).toBe("Red");
    await key("Escape");
    await key("End");
    expect(active()).toBe("Brown");
  });

  test("without a choice it opens on the first option", async () => {
    render(<Field options={COLOURS} />);
    expect(field().textContent).toBe("Pick one");
    await key("ArrowDown");
    expect(active()).toBe("Red");
  });

  test("a letter opens it on the next option that starts with it", async () => {
    render(<Field options={COLOURS} initial="red" />);
    await key("b");
    expect(list()).not.toBeNull();
    // Blue can't be chosen; Black is the next one.
    expect(active()).toBe("Black");
  });
});

describe("keys while it is open", () => {
  test("ArrowDown and ArrowUp move by one, over options that can't be chosen, and stop at the ends", async () => {
    render(<Field options={COLOURS} initial="red" />);
    await key("ArrowDown");
    expect(active()).toBe("Red");
    await key("ArrowUp");
    expect(active()).toBe("Red");
    await key("ArrowDown");
    expect(active()).toBe("Green");
    await key("ArrowDown");
    expect(active()).toBe("Black");
    await key("ArrowDown");
    await key("ArrowDown");
    expect(active()).toBe("Brown");
    await key("ArrowUp");
    await key("ArrowUp");
    expect(active()).toBe("Green");
  });

  test("Home and End go to the first and the last option", async () => {
    render(<Field options={COLOURS} initial="green" />);
    await key("ArrowDown");
    await key("End");
    expect(active()).toBe("Brown");
    await key("Home");
    expect(active()).toBe("Red");
  });

  test("Enter chooses the option and closes the list", async () => {
    const chosen: string[] = [];
    render(
      <Field
        options={COLOURS}
        initial="red"
        onSelect={(v) => chosen.push(v)}
      />,
    );
    await key("ArrowDown");
    await key("ArrowDown");
    await key("Enter");
    expect(chosen).toEqual(["green"]);
    expectSame(list(), null);
    expect(field().textContent).toBe("Green");
    expectSame(document.activeElement, field());
  });

  test("Space chooses the option too", async () => {
    render(<Field options={COLOURS} initial="red" />);
    await key("ArrowDown");
    await key("End");
    await key(" ");
    expectSame(list(), null);
    expect(field().textContent).toBe("Brown");
  });

  test("Alt+ArrowUp chooses the option and closes the list", async () => {
    render(<Field options={COLOURS} initial="red" />);
    await key("ArrowDown");
    await key("End");
    await key("ArrowUp", { altKey: true });
    expectSame(list(), null);
    expect(field().textContent).toBe("Brown");
  });

  test("Escape closes it without a choice, and the focus is on the field", async () => {
    const chosen: string[] = [];
    render(
      <Field
        options={COLOURS}
        initial="red"
        onSelect={(v) => chosen.push(v)}
      />,
    );
    await key("ArrowDown");
    await key("End");
    await act(async () => {
      fireEvent.keyDown(window, { key: "Escape" });
    });
    expectSame(list(), null);
    expect(chosen).toEqual([]);
    expect(field().textContent).toBe("Red");
    expectSame(document.activeElement, field());
  });

  test("Tab closes it without a choice and isn't held back", async () => {
    const chosen: string[] = [];
    render(
      <Field
        options={COLOURS}
        initial="red"
        onSelect={(v) => chosen.push(v)}
      />,
    );
    await key("ArrowDown");
    await key("End");
    let held = false;
    await act(async () => {
      held = !fireEvent.keyDown(field(), { key: "Tab" });
    });
    expect(held).toBe(false);
    expectSame(list(), null);
    expect(chosen).toEqual([]);
  });

  test("letters typed in a row find an option by its start, the same letter again the next one", async () => {
    render(<Field options={COLOURS} initial="red" />);
    await key("ArrowDown");
    await key("b");
    expect(active()).toBe("Black");
    await key("b");
    expect(active()).toBe("Brown");
    await key("b");
    expect(active()).toBe("Black");
    await key("Escape");
    await key("ArrowDown");
    await key("b");
    await key("r");
    expect(active()).toBe("Brown");
  });

  test("opened by a click, the field has the focus, so the keys move in the list", async () => {
    // A browser on macOS doesn't give a clicked button the focus.
    render(<Field options={COLOURS} initial="red" />);
    await click(field());
    expectSame(document.activeElement, field());
    await key("ArrowDown");
    expect(active()).toBe("Green");
  });

  test("a click on an option chooses it, and the focus goes back to the field", async () => {
    render(<Field options={COLOURS} initial="red" />);
    await click(field());
    await click(screen.getByRole("option", { name: "Black" }));
    expectSame(list(), null);
    expect(field().textContent).toBe("Black");
    expectSame(document.activeElement, field());
  });

  test("Enter on an option that can't be chosen does nothing", async () => {
    const chosen: string[] = [];
    const blocked: DropdownOption[] = [
      { value: "a", label: "Alpha", disabled: true },
    ];
    render(
      <Field options={blocked} initial="a" onSelect={(v) => chosen.push(v)} />,
    );
    await key("ArrowDown");
    await key("Enter");
    expect(chosen).toEqual([]);
  });
});

describe("lists of every length", () => {
  const many: DropdownOption[] = Array.from({ length: 60 }, (_, i) => ({
    value: `v${i}`,
    label: `Item ${String(i).padStart(2, "0")}`,
  }));

  test("a long list: every key reaches its end, and each option knows its place", async () => {
    render(<Field options={many} initial="v30" />);
    await key("ArrowDown");
    expect(active()).toBe("Item 30");
    await key("End");
    expect(active()).toBe("Item 59");
    expect(
      screen
        .getByRole("option", { name: "Item 59" })
        .getAttribute("aria-posinset"),
    ).toBe("60");
    await key("PageUp");
    expect(active()).toBe("Item 49");
    await key("Home");
    await key("PageDown");
    expect(active()).toBe("Item 10");
    await key("Enter");
    expect(field().textContent).toBe("Item 10");
  });

  test("a list with one option", async () => {
    render(<Field options={[{ value: "only", label: "Only" }]} />);
    await key("ArrowDown");
    expect(active()).toBe("Only");
    await key("ArrowDown");
    await key("ArrowUp");
    await key("End");
    expect(active()).toBe("Only");
    expect(
      screen.getByRole("option", { name: "Only" }).getAttribute("aria-setsize"),
    ).toBe("1");
    await key("Enter");
    expect(field().textContent).toBe("Only");
  });

  test("an empty list says so, and no key chooses anything", async () => {
    const chosen: string[] = [];
    render(<Field options={[]} onSelect={(v) => chosen.push(v)} />);
    await key("ArrowDown");
    expect(list()).not.toBeNull();
    // Its one line says there is nothing, and can't be chosen.
    const [none] = options();
    expect(none.textContent).toBe("No options found");
    expect(none.getAttribute("aria-disabled")).toBe("true");
    for (const name of ["ArrowDown", "ArrowUp", "Home", "End", "x", "Enter"]) {
      await key(name);
    }
    expect(chosen).toEqual([]);
    expect(field().textContent).toBe("Pick one");
  });

  test("right to left: the same keys do the same", async () => {
    render(
      <div dir="rtl">
        <Field
          options={[
            { value: "a", label: "أحمر" },
            { value: "b", label: "أخضر" },
            { value: "c", label: "بني" },
          ]}
          initial="a"
        />
      </div>,
    );
    await key("ArrowDown");
    expect(active()).toBe("أحمر");
    await key("ArrowDown");
    expect(active()).toBe("أخضر");
    // Left and right don't move in a list, whichever way it reads.
    await key("ArrowLeft");
    await key("ArrowRight");
    expect(active()).toBe("أخضر");
    await key("ب");
    expect(active()).toBe("بني");
    await key("Enter");
    expect(field().textContent).toBe("بني");
  });
});

// DanyWhere: a chosen entry that doesn't fit the button ends in "…"; the
// mouse over it shows it whole. One that fits gets no title, which a screen
// reader would read a second time.
describe("a chosen entry cut off", () => {
  const point = () => fireEvent.pointerEnter(field());

  test("shows whole when the mouse points at it", () => {
    withSizes({ "[data-may-cut]": { scrollWidth: 140, clientWidth: 119 } });
    render(<Field options={COLOURS} initial="black" />);
    point();
    expect(field().title).toBe("Black");
  });

  test("is cut too where its second line isn't its last", () => {
    withSizes({ "[data-may-cut]": { scrollHeight: 49, clientHeight: 33 } });
    render(<Field options={COLOURS} initial="black" />);
    point();
    expect(field().title).toBe("Black");
  });

  test("loses the title once it fits", () => {
    withSizes({ "[data-may-cut]": { scrollWidth: 140, clientWidth: 119 } });
    render(<Field options={COLOURS} initial="black" />);
    point();
    withSizes({ "[data-may-cut]": { scrollWidth: 119, clientWidth: 119 } });
    point();
    expect(field().hasAttribute("title")).toBe(false);
  });

  // A disabled button gets no mouse events, only pointer events.
  test("shows whole in a dropdown that is switched off", () => {
    withSizes({ "[data-may-cut]": { scrollWidth: 140, clientWidth: 119 } });
    render(<Field options={COLOURS} initial="black" disabled />);
    point();
    expect(field().title).toBe("Black");
  });
});

describe("a floating list whose entries say more than their names", () => {
  const SAYING = COLOURS.map((one) => ({
    ...one,
    description: "What it means, in a sentence.",
  }));
  /** The height it may take, with 300 pixels of entries, in a window
   * `height` high whose field ends at 100. */
  const heightIn = async (height: number) => {
    const { clientHeight } = document.documentElement;
    const scrolls = Object.getOwnPropertyDescriptor(
      Element.prototype,
      "scrollHeight",
    )!;
    const root = document.documentElement;
    Object.defineProperty(root, "clientHeight", {
      configurable: true,
      value: height,
    });
    Object.defineProperty(Element.prototype, "scrollHeight", {
      configurable: true,
      get: () => 300,
    });
    const lies = spyOn(
      HTMLElement.prototype,
      "getBoundingClientRect",
    ).mockReturnValue(new DOMRect(20, 70, 200, 30));
    try {
      render(
        <FloatingMenus.Provider value={true}>
          <Field options={SAYING} />
        </FloatingMenus.Provider>,
      );
      await act(async () => {
        fireEvent.click(field());
      });
      return parseFloat(list()!.style.maxHeight);
    } finally {
      cleanup();
      Object.defineProperty(root, "clientHeight", {
        configurable: true,
        value: clientHeight,
      });
      Object.defineProperty(Element.prototype, "scrollHeight", scrolls);
      lies.mockRestore();
    }
  };

  test("is whole where the window has the room, else it ends in the window and scrolls", async () => {
    // Its border is one pixel on each side.
    expect((await heightIn(900)) >= 302).toBe(true);
    expect(await heightIn(300)).toBe(300 - 100 - 4 - 8);
  });
});

describe("the option the keys are on comes in sight", () => {
  const before = Element.prototype.scrollIntoView;
  let asked = 0;
  beforeEach(() => {
    asked = 0;
    Element.prototype.scrollIntoView = () => {
      asked += 1;
    };
  });
  afterEach(() => {
    Element.prototype.scrollIntoView = before;
  });
  /** Options 30 pixels high in a list that shows two of them. */
  const lay = () => {
    const menu = list()!;
    Object.defineProperty(menu, "clientHeight", {
      configurable: true,
      value: 60,
    });
    menu.getBoundingClientRect = () => new DOMRect(0, 100, 200, 60);
    options().forEach((option, i) => {
      option.getBoundingClientRect = () =>
        new DOMRect(0, 100 + i * 30 - menu.scrollTop, 200, 30);
    });
    return menu;
  };
  const key = (name: string) =>
    act(async () => {
      fireEvent.keyDown(field(), { key: name });
    });

  test("in a floating list only the list scrolls, never what holds the field", async () => {
    render(
      <FloatingMenus.Provider value={true}>
        <Field options={COLOURS} />
      </FloatingMenus.Provider>,
    );
    await act(async () => {
      fireEvent.click(field());
    });
    const menu = lay();
    await key("End");
    expect(menu.scrollTop).toBe(90);
    await key("Home");
    expect(menu.scrollTop).toBe(0);
    expect(asked).toBe(0);
  });

  test("in every other list as before, by the browser", async () => {
    render(<Field options={COLOURS} />);
    await act(async () => {
      fireEvent.click(field());
    });
    expect(asked).toBe(1);
    await key("End");
    expect(asked).toBe(2);
  });
});
