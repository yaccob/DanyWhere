import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { act, render } from "@testing-library/react";
import { Glob } from "bun";
import { readFileSync } from "node:fs";
import ts from "typescript";
import { callsOf, emitEvent } from "@/test/bindings-mock";
import {
  addressIsSecret,
  answerSelectionAsks,
  ownSelection,
} from "./ownSelection";

const field = (id: string) =>
  document.getElementById(id) as HTMLInputElement | HTMLTextAreaElement;

/** Selects `start` to `end` in the field `id`, which gets the focus. */
function select(id: string, start: number, end: number) {
  field(id).focus();
  field(id).setSelectionRange(start, end);
}

/** Selects all of `element`, as a drag over the page does. */
function selectAll(element: HTMLElement) {
  const range = document.createRange();
  range.selectNodeContents(element);
  const selection = document.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(range);
}

const PAGE = "Ein Satz auf der Seite";
const BUTTON = "Speichern";
const FREE = "Freier Text";

function Fields() {
  return (
    <div>
      <p id="page">{PAGE}</p>
      <input id="text" type="text" defaultValue="Lindenweg 4" />
      <input id="plain" defaultValue="ohne Typ" />
      <input id="search" type="search" defaultValue="Äpfel" />
      <textarea id="area" defaultValue={"Hallo Anna,\ndie Fotos"} />
      <textarea id="read-only" readOnly defaultValue="Aus dem Verlauf" />
      <input id="secret" type="password" defaultValue="sk-made-up" />
      <input id="shown" type="text" data-secret defaultValue="sk-made-up" />
      <div data-secret>
        <textarea id="inside" defaultValue="sk-made-up" />
      </div>
      <input id="check" type="checkbox" />
      <button id="button">{BUTTON}</button>
      <div id="editor" contentEditable suppressContentEditableWarning>
        {FREE}
      </div>
    </div>
  );
}

const selected = (text: string) => ({ kind: "selected" as const, text });

describe("ownSelection", () => {
  test("the selected part of the text field with the focus, whole", () => {
    render(<Fields />);
    select("text", 0, 9);
    expect(ownSelection()).toEqual(selected("Lindenweg"));
    select("plain", 0, 4);
    expect(ownSelection()).toEqual(selected("ohne"));
    select("search", 0, 5);
    expect(ownSelection()).toEqual(selected("Äpfel"));
    select("area", 6, 15);
    expect(ownSelection()).toEqual(selected("Anna,\ndie"));
    select("read-only", 0, 3);
    expect(ownSelection()).toEqual(selected("Aus"));
  });

  test("a field that is edited in place", () => {
    render(<Fields />);
    const editor = document.getElementById("editor")!;
    editor.tabIndex = 0;
    editor.focus();
    selectAll(editor);
    expect(ownSelection()).toEqual(selected(FREE));
  });

  test("a field that is edited in place counts only what is selected in it", () => {
    render(<Fields />);
    const editor = document.getElementById("editor")!;
    editor.tabIndex = 0;
    editor.focus();
    // On the page beside it, and from the page into it.
    selectAll(document.getElementById("page")!);
    expect(ownSelection()).toEqual({ kind: "nothing" });
    const across = document.createRange();
    across.setStart(document.getElementById("page")!, 0);
    across.setEnd(editor, 1);
    document.getSelection()!.removeAllRanges();
    document.getSelection()!.addRange(across);
    expect(ownSelection()).toEqual({ kind: "nothing" });
  });

  test("nothing selected in the field, also with words selected on the page", () => {
    render(<Fields />);
    selectAll(document.getElementById("page")!);
    select("text", 3, 3);
    expect(ownSelection()).toEqual({ kind: "nothing" });
  });

  test("a field for a key or a password never gives its text, shown or not", () => {
    render(<Fields />);
    for (const id of ["secret", "shown", "inside"]) {
      select(id, 0, 10);
      expect(ownSelection()).toEqual({ kind: "secret" });
    }
    // Nor does it say that nothing is selected.
    select("shown", 2, 2);
    expect(ownSelection()).toEqual({ kind: "secret" });
  });

  test("without a text field in focus nothing on the page counts", () => {
    render(<Fields />);
    selectAll(document.getElementById("page")!);
    expect(ownSelection()).toEqual({ kind: "no_field" });
    for (const id of ["button", "check"]) {
      document.getElementById(id)!.focus();
      expect(ownSelection()).toEqual({ kind: "no_field" });
    }
  });
});

describe("answerSelectionAsks", () => {
  let stop = () => {};
  beforeEach(async () => {
    stop = await answerSelectionAsks();
  });
  afterEach(() => stop());

  test("answers a question to this window once, with its number", async () => {
    render(<Fields />);
    select("text", 0, 9);
    await act(async () =>
      emitEvent("ownSelectionAsked", { asked: 7, window: "main" }),
    );
    expect(callsOf("answerOwnSelection")).toEqual([[7, selected("Lindenweg")]]);
  });

  test("a question to another window is left to that one", async () => {
    render(<Fields />);
    select("text", 0, 9);
    await act(async () =>
      emitEvent("ownSelectionAsked", { asked: 8, window: "settings" }),
    );
    expect(callsOf("answerOwnSelection")).toEqual([]);
  });
});

describe("addressIsSecret", () => {
  test("an ordinary address may be given away", () => {
    for (const address of [
      "",
      "speech.example.com",
      "speech.example.com:8765",
      "ws://192.168.1.20:8765/",
      "wss://[fe80::1]:8765",
      "http://localhost:11434/v1",
      "https://api.example.com/v1beta/openai/",
      " https://eu-central-1.models.example.com/v1 ",
      // As they are typed.
      "https:",
      "https://",
      "https://speech.example.com:",
    ])
      expect([address, addressIsSecret(address)]).toEqual([address, false]);
  });

  test("one that holds a password or a key isn't, nor while it is typed", () => {
    for (const address of [
      "https://anna:made-up@api.example.com/v1",
      "anna@speech.example.com",
      "https://api.example.com/v1?key=made-up",
      "https://api.example.com/v1#made-up",
      // The password before its "@" is there.
      "https://anna:made-up",
      "anna:made-up",
      "https://anna:12345678",
      // A key in the path, as a gateway of one's own may want it.
      "https://gateway.example.com/k3y0madeup1madeup2madeup3/v1",
      "https://api.example.com/v1;key=made-up",
      // A key pasted into the wrong field.
      "sk-made-up-0123456789abcdef",
    ])
      expect([address, addressIsSecret(address)]).toEqual([address, true]);
  });
});

/** The fields for a key, a password or an address that may hold one. */
const GUARDED = [
  "components/settings/PostProcessingSettingsApi/ApiKeyField.tsx {draft}",
  "components/settings/PostProcessingSettingsApi/BaseUrlField.tsx {draft}",
  "components/settings/application/ServerSettings.tsx {draft}",
  "components/settings/application/ServerSignIn.tsx {draft}",
  "components/settings/post-processing/setup/GuidedKey.tsx {key}",
  "components/settings/profiles/ProfileImportDialog.tsx {password}",
  "components/settings/profiles/ProfilePasswordDialog.tsx {confirmation}",
  "components/settings/profiles/ProfilePasswordDialog.tsx {password}",
];

/** The fields whose selected text may go into a piece. */
const OPEN = [
  "EditorWindow.tsx {kept.sheet.text}",
  "EditorWindow.tsx {kept.sheet.title}",
  "components/editor/FindBar.tsx {query}",
  "components/onboarding/screens/NameExercise.tsx {text}",
  "components/onboarding/screens/TryIt.tsx ",
  "components/settings/CustomWords.tsx {newWord}",
  "components/settings/PostProcessTimeouts.tsx {draft}",
  "components/settings/PreferredLanguages.tsx {query}",
  "components/settings/WordLists.tsx {newName}",
  "components/settings/WordLists.tsx {shownName}",
  "components/settings/about/ProblemReport.tsx {out.address}",
  "components/settings/dictation-context/DictationContextSettings.tsx {draft}",
  "components/settings/dictation-context/DictationContextSettings.tsx {draft}",
  "components/settings/history/HistoryTextBox.tsx {draft}",
  "components/settings/history/InstructionField.tsx {text}",
  "components/settings/post-processing/PromptLibraryList.tsx {draft ?? String(number)}",
  "components/settings/post-processing/PromptLibraryList.tsx {draft.name}",
  "components/settings/post-processing/PromptLibraryList.tsx {draft.text}",
  "components/settings/profiles/ProfileApps.tsx {typed}",
  "components/settings/profiles/ProfileNameDialog.tsx {draft}",
  "components/settings/workflow/CircleNameField.tsx {draft}",
  "components/settings/workflow/EntryName.tsx {name}",
  "components/settings/workflow/NewStateForm.tsx {form.name}",
  "components/settings/workflow/StepDetails.tsx {text.draft}",
  "components/settings/workflow/WorkflowDefaults.tsx {typed}",
  "components/settings/workflow/WorkflowDefaults.tsx {typed}",
  "components/shared/LanguagePicker.tsx {picker.query}",
  "components/shared/modelTable/ModelTable.tsx {filters.query}",
  "components/ui/Input.tsx ",
  "components/ui/SearchField.tsx {value}",
  "components/ui/Textarea.tsx ",
];

/** The types of an input whose selected text no page can read. */
const WITHOUT_TEXT = ["checkbox", "radio", "range", "number"];

/** The fields `source` (`path`) holds, each as the path and what it shows:
 * `guarded` where its text is never given away, `open` where it may be. */
function fieldsOf(path: string, source: string) {
  const guarded: string[] = [];
  const open: string[] = [];
  const file = ts.createSourceFile(
    path,
    source,
    ts.ScriptTarget.Latest,
    true,
    ts.ScriptKind.TSX,
  );
  const visit = (node: ts.Node) => {
    if (ts.isJsxOpeningElement(node) || ts.isJsxSelfClosingElement(node)) {
      const attributes = new Map<string, string>();
      for (const it of node.attributes.properties)
        if (ts.isJsxAttribute(it))
          attributes.set(it.name.getText(), it.initializer?.getText() ?? "");
      const type = attributes.get("type")?.replace(/^"(.*)"$/, "$1");
      const isField =
        /^(Input|Textarea|input|textarea)$/.test(node.tagName.getText()) ||
        attributes.has("contentEditable");
      if (isField && !WITHOUT_TEXT.includes(type ?? "")) {
        const shows =
          attributes.get("value") ?? attributes.get("defaultValue") ?? "";
        const safe = type === "password" || attributes.has("data-secret");
        (safe ? guarded : open).push(`${path} ${shows}`);
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  return { guarded, open };
}

describe("the app's text fields", () => {
  test("a field whose text may be read is found, whatever its type says", () => {
    const source = `
      <Input type={kind} value={key} onChange={(event) => put(event)} />
      <textarea value={note}></textarea>
      <div contentEditable />
      <Input type={shown ? "text" : "password"} value={token} />
      <Input type="password" value={password} />
      <Input data-secret type={kind} value={secret} />
      <input type="checkbox" value={on} />`;
    expect(fieldsOf("New.tsx", `<>${source}</>`)).toEqual({
      open: ["New.tsx {key}", "New.tsx {note}", "New.tsx ", "New.tsx {token}"],
      guarded: ["New.tsx {password}", "New.tsx {secret}"],
    });
  });

  // A new field fails here until it is sorted in. One for a key, a password
  // or an address that may hold one belongs to the guarded ones: of the type
  // "password", or marked `data-secret`.
  test("each one is known, and those for keys and passwords are guarded", () => {
    const root = new URL("..", import.meta.url).pathname;
    const guarded: string[] = [];
    const open: string[] = [];
    for (const path of new Glob("**/*.tsx").scanSync(root)) {
      if (path.endsWith(".test.tsx") || path.startsWith("test/")) continue;
      const found = fieldsOf(path, readFileSync(`${root}/${path}`, "utf8"));
      guarded.push(...found.guarded);
      open.push(...found.open);
    }
    expect({ guarded: guarded.sort(), open: open.sort() }).toEqual({
      guarded: GUARDED,
      open: OPEN,
    });
  });
});
