import { describe, expect, test } from "bun:test";
import { act, render } from "@testing-library/react";
import { useState } from "react";
import { callsOf, emitEvent } from "@/test/bindings-mock";
import { expectNotSame } from "@/test/same";
import { saving } from "@/lib/fieldSaves";
import { useUnsavedInputNote } from "./useUnsavedInputNote";

function Window({ children }: { children: React.ReactNode }) {
  useUnsavedInputNote();
  return <div>{children}</div>;
}

/** What the window told after the "nothing" of its load. */
function told(): boolean[] {
  return callsOf("noteUnsavedInput")
    .slice(1)
    .map((args) => args[0] as boolean);
}

function type(element: HTMLElement, value: string) {
  act(() => {
    element.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
    (element as HTMLInputElement).value = value;
    element.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

function leave(element: HTMLElement) {
  act(() => {
    element.dispatchEvent(new FocusEvent("focusout", { bubbles: true }));
  });
}

function byId(id: string): HTMLElement {
  const element = document.getElementById(id);
  if (!element) throw new Error(`no #${id}`);
  return element;
}

describe("useUnsavedInputNote", () => {
  test("a window that loads tells that it holds nothing typed", () => {
    render(
      <Window>
        <textarea id="draft" />
      </Window>,
    );
    expect(callsOf("noteUnsavedInput")).toEqual([[false, false]]);
  });

  test("text typed into an editor that saves by a button holds until the editor goes", async () => {
    function Editor() {
      const [open, setOpen] = useState(true);
      return (
        <Window>
          {open && <textarea id="draft" defaultValue="old text" />}
          <button id="save" onClick={() => setOpen(false)} />
        </Window>
      );
    }
    render(<Editor />);
    expect(told()).toEqual([]);
    type(byId("draft"), "old text, changed");
    expect(told()).toEqual([true]);
    leave(byId("draft"));
    expect(told()).toEqual([true]);
    // The page tells of a field taken off it once the change is done.
    await act(async () => byId("save").click());
    expect(told()).toEqual([true, false]);
  });

  test("a field that saves as it is left holds only while it is being typed in", () => {
    render(
      <Window>
        <input id="seconds" type="text" data-saves-on-blur defaultValue="5" />
      </Window>,
    );
    type(byId("seconds"), "7");
    expect(told()).toEqual([true]);
    leave(byId("seconds"));
    expect(told()).toEqual([true, false]);
  });

  test("what a field saves as it is left is not told as lost, a draft is", () => {
    render(
      <Window>
        <input id="seconds" type="text" data-saves-on-blur defaultValue="5" />
        <textarea id="draft" />
      </Window>,
    );
    type(byId("seconds"), "7");
    expect(callsOf("noteUnsavedInput").slice(1)).toEqual([[true, false]]);
    type(byId("draft"), "a draft");
    expect(callsOf("noteUnsavedInput").slice(2)).toEqual([[true, true]]);
  });

  test("before the restart somebody asked for, the field is left and stored first", async () => {
    const writes: (() => void)[] = [];
    const write = () =>
      saving(new Promise<void>((resolve) => writes.push(resolve)));
    render(
      <Window>
        <input
          id="seconds"
          type="text"
          data-saves-on-blur
          defaultValue="5"
          onBlur={() => void write()}
        />
      </Window>,
    );
    await act(async () => byId("seconds").focus());
    type(byId("seconds"), "7");
    await act(async () =>
      emitEvent("unsavedInputAsked", { asked: 9, leave_field: true }),
    );
    expectNotSame(document.activeElement, byId("seconds"));
    expect(writes.length).toBe(1);
    expect(callsOf("answerUnsavedInput")).toEqual([]);
    await act(async () => {
      writes[0]();
      await new Promise((resolve) => setTimeout(resolve, 50));
    });
    expect(callsOf("answerUnsavedInput")).toEqual([[9, false]]);
  });

  test("text typed back to what the field held holds nothing", () => {
    render(
      <Window>
        <input id="name" type="text" defaultValue="Work" />
      </Window>,
    );
    type(byId("name"), "Workx");
    expect(told()).toEqual([true]);
    act(() => {
      (byId("name") as HTMLInputElement).value = "Work";
      byId("name").dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(told()).toEqual([true, false]);
  });

  test("a search box, a checkbox and a slider hold nothing", () => {
    render(
      <Window>
        <input id="search" type="search" data-not-a-draft />
        <input id="box" type="checkbox" />
        <input id="range" type="range" />
      </Window>,
    );
    type(byId("search"), "find me");
    type(byId("box"), "on");
    type(byId("range"), "3");
    expect(told()).toEqual([]);
  });

  test("two drafts hold until the last of them goes", async () => {
    function Two() {
      const [shown, setShown] = useState(2);
      return (
        <Window>
          <textarea id="one" />
          {shown > 1 && <textarea id="two" />}
          <button id="close" onClick={() => setShown(1)} />
        </Window>
      );
    }
    render(<Two />);
    type(byId("one"), "a");
    type(byId("two"), "b");
    expect(told()).toEqual([true]);
    await act(async () => byId("close").click());
    expect(told()).toEqual([true]);
    act(() => {
      (byId("one") as HTMLTextAreaElement).value = "";
      byId("one").dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(told()).toEqual([true, false]);
  });

  test("a field the page empties after it saved what was typed holds nothing", async () => {
    function Words() {
      const [word, setWord] = useState("");
      return (
        <Window>
          <input
            id="word"
            value={word}
            onChange={(event) => setWord(event.target.value)}
          />
          <button id="add" onClick={() => setWord("")} />
        </Window>
      );
    }
    render(<Words />);
    const field = byId("word") as HTMLInputElement;
    act(() => {
      field.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
      // As a key does: past React's tracker of the value.
      Object.getOwnPropertyDescriptor(
        HTMLInputElement.prototype,
        "value",
      )!.set!.call(field, "Kubernetes");
      field.dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(told()).toEqual([true]);
    await act(async () => byId("add").click());
    expect(field.value).toBe("");
    // At the next look at the latest.
    await act(() => new Promise((done) => setTimeout(done, 600)));
    expect(told()).toEqual([true, false]);
  });

  test("a textarea the page empties without an event holds nothing at the next look", async () => {
    render(
      <Window>
        <textarea id="note" />
      </Window>,
    );
    type(byId("note"), "a draft");
    expect(told()).toEqual([true]);
    (byId("note") as HTMLTextAreaElement).value = "";
    await act(() => new Promise((done) => setTimeout(done, 600)));
    expect(told()).toEqual([true, false]);
  });

  test("text the person deleted with keys is a change that holds", async () => {
    render(
      <Window>
        <textarea id="prompt" defaultValue="Fix the grammar." />
      </Window>,
    );
    type(byId("prompt"), "");
    expect(told()).toEqual([true]);
    await act(() => new Promise((done) => setTimeout(done, 600)));
    expect(told()).toEqual([true]);
  });

  test("a field that saves by a button and keeps its text holds nothing once saved", async () => {
    // Renaming a word list: the field shows the saved name afterwards.
    function Rename() {
      const [saved, setSaved] = useState("Names");
      const [draft, setDraft] = useState("Names");
      return (
        <Window>
          <input
            id="name"
            type="text"
            data-saved-text={saved}
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
          />
          <button id="rename" onClick={() => setSaved(draft)} />
        </Window>
      );
    }
    render(<Rename />);
    const name = byId("name") as HTMLInputElement;
    act(() => {
      name.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
    });
    await act(async () => {
      const set = Object.getOwnPropertyDescriptor(
        HTMLInputElement.prototype,
        "value",
      )?.set;
      set?.call(name, "Names of people");
      name.dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(told()).toEqual([true]);
    await act(async () => byId("rename").click());
    expect(told()).toEqual([true, false]);
    // Typed again and not saved: it holds again.
    await act(async () => {
      const set = Object.getOwnPropertyDescriptor(
        HTMLInputElement.prototype,
        "value",
      )?.set;
      set?.call(name, "Names of people!");
      name.dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(told()).toEqual([true, false, true]);
  });

  test("the window answers the restart's question with what it holds now", async () => {
    render(
      <Window>
        <textarea id="draft" />
      </Window>,
    );
    await act(async () => {});
    await act(async () =>
      emitEvent("unsavedInputAsked", { asked: 7, leave_field: false }),
    );
    expect(callsOf("answerUnsavedInput")).toEqual([[7, false]]);
    type(byId("draft"), "a draft");
    await act(async () =>
      emitEvent("unsavedInputAsked", { asked: 8, leave_field: false }),
    );
    expect(callsOf("answerUnsavedInput")).toEqual([
      [7, false],
      [8, true],
    ]);
  });
});
