// The field with a list of its values, as a keyboard, a mouse and a screen
// reader meet it: the editable combobox of the ARIA Authoring Practices.
// What is typed stays a value of its own: an entry is taken only once an
// arrow key or the mouse went to it.
import { describe, expect, test } from "bun:test";
import React, { useState } from "react";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { Combobox, type ComboboxOption } from "./Combobox";
import { expectSame } from "@/test/same";

const PLANTS: ComboboxOption[] = [
  { id: "moss", label: "Moss", count: 3 },
  { id: "tall-oak", label: "Tall oak", hint: "Trees" },
  { id: "oak", label: "Oak", hint: "Trees" },
  { id: "soaked", label: "Soaked fern" },
];

/** A field that keeps what is typed and taken, as a page does. */
const Field: React.FC<{
  load?: () => Promise<readonly ComboboxOption[]>;
  initial?: string[];
  picked?: string[];
  single?: boolean;
}> = ({
  load = async () => PLANTS,
  initial = [],
  picked = [],
  single = false,
}) => {
  const [text, setText] = useState("");
  const [chosen, setChosen] = useState(initial);
  return (
    <>
      <Combobox
        label="Plant"
        title="Choose a plant"
        clearLabel="Clear"
        icon={null}
        text={text}
        onText={setText}
        load={load}
        chosen={chosen}
        single={single}
        sayCount={(count) => `${count} entries`}
        onPick={({ id }) => {
          setText("");
          picked.push(id);
          if (single) return setChosen([id]);
          setChosen((old) =>
            old.includes(id) ? old.filter((o) => o !== id) : [...old, id],
          );
        }}
        onRemoveLast={() => setChosen((old) => old.slice(0, -1))}
      />
      <output>{chosen.join(",")}</output>
    </>
  );
};

const field = () =>
  screen.getByRole("combobox", { name: "Plant" }) as HTMLInputElement;
const list = () => screen.queryByRole("listbox", { name: "Plant" });
const options = () => screen.queryAllByRole("option");
const nameOf = (option: Element) =>
  document.getElementById(option.getAttribute("aria-labelledby") ?? "")
    ?.textContent ?? null;
const names = () => options().map(nameOf);
const active = () => {
  const id = field().getAttribute("aria-activedescendant");
  const option = id ? document.getElementById(id) : null;
  return option ? nameOf(option) : null;
};
const chosen = () => screen.getByRole("status").textContent;

const settle = () => act(async () => {});
const key = async (name: string, init: KeyboardEventInit = {}) => {
  await act(async () => {
    fireEvent.keyDown(field(), { key: name, ...init });
  });
};
const type = async (text: string) => {
  await act(async () => {
    field().focus();
    fireEvent.change(field(), { target: { value: text } });
  });
};
const click = async (element: Element) => {
  await act(async () => {
    if (fireEvent.mouseDown(element)) (element as HTMLElement).focus?.();
    fireEvent.click(element);
  });
};
/** The mouse goes to an entry, coming from elsewhere. */
const point = async (element: Element, at = 50) => {
  await act(async () => {
    fireEvent.mouseMove(element, { screenX: 10, screenY: at - 1 });
    fireEvent.mouseMove(element, { screenX: 10, screenY: at });
  });
};

describe("opening", () => {
  test("a click into the field opens the list in the order given", async () => {
    render(<Field />);
    expect(field().getAttribute("aria-expanded")).toBe("false");
    expect(field().getAttribute("aria-autocomplete")).toBe("list");
    await click(field());
    expect(field().getAttribute("aria-expanded")).toBe("true");
    expect(field().getAttribute("aria-controls")).toBe(list()!.id);
    expect(names()).toEqual(["Moss", "Tall oak", "Oak", "Soaked fern"]);
    expect(active()).toBeNull();
  });

  test("the focus alone opens nothing", async () => {
    render(<Field />);
    await act(async () => field().focus());
    expectSame(list(), null);
  });

  test("ArrowDown opens it on its first entry, ArrowUp on its last", async () => {
    render(<Field />);
    await key("ArrowDown");
    expect(active()).toBe("Moss");
    await key("Escape");
    expectSame(list(), null);
    await key("ArrowUp");
    expect(active()).toBe("Soaked fern");
  });

  test("the entries are asked for each time it opens", async () => {
    let plants = PLANTS.slice(0, 1);
    render(<Field load={async () => plants} />);
    await click(field());
    expect(names()).toEqual(["Moss"]);
    await key("Escape");
    plants = PLANTS.slice(1, 3);
    await click(field());
    expect(names()).toEqual(["Tall oak", "Oak"]);
  });

  test("a late answer of an earlier opening is dropped", async () => {
    const answers: ((plants: ComboboxOption[]) => void)[] = [];
    render(
      <Field load={() => new Promise((resolve) => answers.push(resolve))} />,
    );
    await click(field());
    await key("Escape");
    await click(field());
    await act(async () => answers[answers.length - 1](PLANTS.slice(2, 3)));
    await act(async () => answers[0](PLANTS));
    expect(names()).toEqual(["Oak"]);
  });

  test("a list that can't be read doesn't say that there is nothing", async () => {
    const { error } = console;
    console.error = () => {};
    render(<Field load={() => Promise.reject(new Error("no database"))} />);
    await click(field());
    console.error = error;
    expectSame(list(), null);
    // Typing goes on, and the next opening asks again.
    await type("oa");
    expect(field().value).toBe("oa");
  });

  test("without any entry the list says so", async () => {
    render(<Field load={async () => []} />);
    await click(field());
    expect(options().map((o) => o.textContent)).toEqual(["No options found"]);
    await key("ArrowDown");
    await key("Enter");
    expect(chosen()).toBe("");
  });

  test("an entry says its count, where it belongs and whether it is chosen", async () => {
    render(<Field initial={["oak"]} />);
    await click(field());
    const [moss, , oak] = options();
    const said = (option: Element) =>
      (option.getAttribute("aria-describedby") ?? "")
        .split(" ")
        .map((id) => document.getElementById(id)?.textContent ?? "")
        .filter((text) => text !== "");
    expect(said(moss)).toEqual(["3 entries"]);
    expect(said(oak)).toEqual(["Trees"]);
    expect(oak.getAttribute("aria-selected")).toBe("true");
    expect(moss.getAttribute("aria-selected")).toBe("false");
    expect(oak.getAttribute("aria-posinset")).toBe("3");
    expect(oak.getAttribute("aria-setsize")).toBe("4");
    expect(list()!.getAttribute("aria-multiselectable")).toBe("true");
  });
});

describe("typing", () => {
  test("narrows by the beginning of a word, the label's own first", async () => {
    render(<Field />);
    await type("OA");
    expect(names()).toEqual(["Oak", "Tall oak"]);
    expect(
      options().map((option) =>
        [...option.querySelectorAll("mark")].map((mark) => mark.textContent),
      ),
    ).toEqual([["Oa"], ["oa"]]);
  });

  test("makes no entry active, and Enter leaves what is typed", async () => {
    const picked: string[] = [];
    render(<Field picked={picked} />);
    await click(field());
    await key("ArrowDown");
    expect(active()).toBe("Moss");
    await type("oa");
    expect(active()).toBeNull();
    await key("Enter");
    expectSame(list(), null);
    expect(field().value).toBe("oa");
    expect(picked).toEqual([]);
  });

  test("an arrow key goes to an entry, Enter takes it and empties the field", async () => {
    const picked: string[] = [];
    render(<Field picked={picked} />);
    await type("oa");
    await key("ArrowDown");
    await key("ArrowDown");
    expect(active()).toBe("Tall oak");
    await key("Enter");
    expect(picked).toEqual(["tall-oak"]);
    expect(field().value).toBe("");
    // The list stays for the next one, with nothing active: another Enter
    // takes nothing.
    expect(names().length).toBe(4);
    expect(active()).toBeNull();
    await key("Enter");
    expect(picked).toEqual(["tall-oak"]);
  });

  test("ArrowUp on the first entry goes back to the text", async () => {
    render(<Field />);
    await type("oa");
    await key("ArrowDown");
    expect(active()).toBe("Oak");
    await key("ArrowUp");
    expect(active()).toBeNull();
    await key("ArrowUp");
    expect(active()).toBeNull();
  });

  test("where nothing matches no list stands open, and Escape clears", async () => {
    render(<Field />);
    await type("xyz");
    expectSame(list(), null);
    expect(field().getAttribute("aria-expanded")).toBe("false");
    await key("Escape");
    expect(field().value).toBe("");
    expectSame(list(), null);
  });

  test("an arrow key where nothing matched chooses nothing later", async () => {
    render(<Field />);
    await type("xyz");
    await key("ArrowDown");
    await type("");
    expect(names().length).toBe(4);
    expect(active()).toBeNull();
  });

  test("a key of an input method's composition is the input method's", async () => {
    const picked: string[] = [];
    render(<Field picked={picked} />);
    await type("oa");
    await key("ArrowDown");
    await key("Enter", { isComposing: true });
    expect(picked).toEqual([]);
    expect(list()).not.toBeNull();
  });

  test("Home, End and Space stay the text's", async () => {
    render(<Field />);
    await type("oa");
    await act(async () => {
      for (const name of ["Home", "End", " "]) {
        expect(fireEvent.keyDown(field(), { key: name })).toBe(true);
      }
    });
    expect(active()).toBeNull();
  });
});

describe("closing", () => {
  test("Escape closes the list alone, the next one clears the field", async () => {
    render(<Field />);
    await type("oa");
    await key("Escape");
    expectSame(list(), null);
    expect(field().value).toBe("oa");
    await key("Escape");
    expect(field().value).toBe("");
  });

  test("Escape in the open list reaches nothing behind it", async () => {
    let heard = 0;
    const hear = () => heard++;
    document.addEventListener("keydown", hear);
    render(<Field />);
    await click(field());
    await key("Escape");
    expect(heard).toBe(0);
    document.removeEventListener("keydown", hear);
  });

  test("Tab and a focus that goes elsewhere close it", async () => {
    render(
      <>
        <Field />
        <button type="button">{"Elsewhere"}</button>
      </>,
    );
    await click(field());
    await key("Tab");
    expectSame(list(), null);
    await click(field());
    expect(list()).not.toBeNull();
    await act(async () =>
      screen.getByRole("button", { name: "Elsewhere" }).focus(),
    );
    expectSame(list(), null);
  });
});

describe("the mouse", () => {
  test("a click takes an entry and leaves the focus in the field", async () => {
    render(<Field />);
    await click(field());
    await click(options()[1]);
    expect(chosen()).toBe("tall-oak");
    expectSame(document.activeElement, field());
    // Open for the next one; taken again it is let go.
    await click(options()[2]);
    expect(chosen()).toBe("tall-oak,oak");
    await click(options()[1]);
    expect(chosen()).toBe("oak");
  });

  test("Enter takes the entry the mouse went to", async () => {
    render(<Field />);
    await click(field());
    await point(options()[2]);
    expect(active()).toBe("Oak");
    await key("Enter");
    expect(chosen()).toBe("oak");
  });

  test("a mouse that only lies where the list opens or changes takes none", async () => {
    render(<Field />);
    await type("o");
    // What a browser says of a mouse at rest once the list is under it.
    await act(async () => {
      fireEvent.mouseMove(options()[0], { screenX: 10, screenY: 50 });
    });
    expect(active()).toBeNull();
    await type("oa");
    await act(async () => {
      fireEvent.mouseMove(options()[1], { screenX: 10, screenY: 50 });
    });
    expect(active()).toBeNull();
    await key("Enter");
    expect(chosen()).toBe("");
  });

  test("once it leaves the list its entry isn't taken any more", async () => {
    render(<Field />);
    await click(field());
    await point(options()[2]);
    await act(async () => {
      fireEvent.mouseLeave(list()!);
    });
    expect(active()).toBeNull();
  });
});

describe("a field for one value", () => {
  test("closes its list once an entry is taken, by mouse or key", async () => {
    render(<Field single />);
    await click(field());
    expect(list()!.getAttribute("aria-multiselectable")).toBe("false");
    await click(options()[0]);
    expectSame(list(), null);
    expectSame(document.activeElement, field());
    expect(chosen()).toBe("moss");
    await type("oa");
    await key("ArrowDown");
    await key("Enter");
    expectSame(list(), null);
    expect(field().value).toBe("");
    expect(chosen()).toBe("oak");
    // It opens again with that one marked.
    await click(field());
    const marked = options().filter(
      (option) => option.getAttribute("aria-selected") === "true",
    );
    expect(marked.map(nameOf)).toEqual(["Oak"]);
  });
});

describe("a field where only what the list has can be taken", () => {
  const MustChoose: React.FC<{
    load?: () => Promise<readonly ComboboxOption[]>;
    picked?: string[];
  }> = ({ load = async () => PLANTS, picked = [] }) => {
    const [text, setText] = useState("");
    return (
      <Combobox
        label="Plant"
        title="Choose a plant"
        clearLabel="Clear"
        icon={null}
        text={text}
        onText={setText}
        load={load}
        chosen={[]}
        single
        openAtOnce
        emptyText="No plant yet"
        onPick={({ id }) => picked.push(id)}
      />
    );
  };
  const show = async (props: React.ComponentProps<typeof MustChoose> = {}) => {
    render(<MustChoose {...props} />);
    await settle();
  };

  test("has the focus and its list from the start", async () => {
    await show();
    expectSame(document.activeElement, field());
    expect(names()).toEqual(["Moss", "Tall oak", "Oak", "Soaked fern"]);
    expect(active()).toBeNull();
  });

  test("says that nothing matches and keeps the list", async () => {
    await show();
    await type("birch");
    expect(names()).toEqual([null]);
    expect(options()[0].textContent).toBe("No options found");
    await key("Enter");
    expect(options().length).toBe(1);
    expect(field().value).toBe("birch");
  });

  test("says in its own words that there is nothing to choose from", async () => {
    await show({ load: async () => [] });
    expect(options().map((option) => option.textContent)).toEqual([
      "No plant yet",
    ]);
    expect(options()[0].getAttribute("aria-disabled")).toBe("true");
  });

  test("Enter takes the only match, and none of several", async () => {
    const picked: string[] = [];
    await show({ picked });
    await type("oa");
    await key("Enter");
    expect(picked).toEqual([]);
    expect(names()).toEqual(["Oak", "Tall oak"]);
    await type("tall");
    await key("Enter");
    expect(picked).toEqual(["tall-oak"]);
  });
});

describe("Backspace", () => {
  test("in the empty field takes the last value away, else a letter", async () => {
    render(<Field initial={["moss", "oak"]} />);
    await type("a");
    await key("Backspace");
    expect(chosen()).toBe("moss,oak");
    await type("");
    await key("Backspace");
    expect(chosen()).toBe("moss");
    // Held down to empty the field it stops there.
    await key("Backspace", { repeat: true });
    expect(chosen()).toBe("moss");
  });
});

describe("a long list", () => {
  const MANY = Array.from({ length: 5000 }, (_, i) => ({
    id: `${i}`,
    label: `Plant ${i}`,
  }));

  test("draws only what is in sight, and the entry the keys are on", async () => {
    render(<Field load={async () => MANY} />);
    await click(field());
    expect(options().length).toBeGreaterThan(5);
    expect(options().length).toBeLessThan(40);
    expect(options()[0].getAttribute("aria-setsize")).toBe("5000");
    for (let i = 0; i < 5; i++) await key("PageDown");
    expect(active()).toBe("Plant 34");
    expect(options().length).toBeLessThan(40);
    await key("Escape");
    await key("ArrowUp");
    expect(active()).toBe("Plant 4999");
    expect(options().length).toBeLessThan(40);
  });

  test("low in the window it is shorter, and the last entry is in sight all the same", async () => {
    render(<Field load={async () => MANY} />);
    const bottom = window.innerHeight - 140;
    field().parentElement!.getBoundingClientRect = () =>
      ({ left: 0, right: 0, width: 0, bottom }) as DOMRect;
    await key("ArrowUp");
    expect(active()).toBe("Plant 4999");
    const height = parseFloat(list()!.style.maxHeight);
    expect(height).toBeLessThan(140);
    const inSight = list()!.scrollTop + height - 2 * 4;
    expect(inSight).toBeGreaterThanOrEqual(5000 * 32);
  });

  test("scrolled, it draws what is in sight then", async () => {
    render(<Field load={async () => MANY} />);
    await click(field());
    await act(async () => {
      list()!.scrollTop = 32 * 1000;
      fireEvent.scroll(list()!);
    });
    expect(names()).toContain("Plant 1002");
    expect(names()).not.toContain("Plant 0");
    await settle();
  });
});
