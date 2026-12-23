import assert from "node:assert/strict";
import type { KnownApp } from "@/bindings";
import {
  EMPTY_SEARCH,
  isSearchActive,
  searchQuery,
  type AppChoice,
  type SearchFields,
  type WindowChoice,
} from "./historySearch";
import {
  appId,
  idsToTell,
  toggleApp,
  toggleWindow,
  windowId,
  withoutLastApp,
  withoutLastWindow,
} from "./placeChoice";

let failures = 0;
const check = (name: string, run: () => void) => {
  try {
    run();
  } catch (error) {
    failures += 1;
    console.error(`FAILED: ${name}\n  ${(error as Error).message}`);
  }
};

const app = (id: string, name: string): AppChoice => ({
  app: { kind: "id", id },
  name,
});
const LETTERS = app("com.example.letters", "Letters");
const BROWSER = app("com.example.browser", "Browser");
const windowOf = ({ app, name }: AppChoice, title: string): WindowChoice => ({
  window: { kind: "window", app, title },
  app_name: name,
});
const INBOX = windowOf(LETTERS, "Inbox");
const WEATHER = windowOf(BROWSER, "Weather");
const NO_APP: WindowChoice = {
  window: { kind: "window", app: null, title: "Inbox" },
  app_name: null,
};
const FILE: WindowChoice = {
  window: { kind: "file", name: "Interview.m4a" },
  app_name: null,
};

const names = (fields: SearchFields) => fields.apps.map(({ name }) => name);
const windows = (fields: SearchFields) =>
  fields.windows.map(({ window }) =>
    window.kind === "file" ? window.name : window.title,
  );
const chosen = (...choices: WindowChoice[]) =>
  choices.reduce(toggleWindow, EMPTY_SEARCH);

check("a chosen app or window alone is a search, by exactly it", () => {
  const byApp = toggleApp(EMPTY_SEARCH, LETTERS);
  assert.equal(isSearchActive(byApp), true);
  assert.deepEqual(searchQuery(byApp, null, null).apps, [LETTERS.app]);
  assert.deepEqual(searchQuery(byApp, null, null).app, "");
  const byWindow = chosen(FILE);
  assert.equal(isSearchActive(byWindow), true);
  assert.deepEqual(searchQuery(byWindow, null, null).windows, [FILE.window]);
  assert.equal(isSearchActive(EMPTY_SEARCH), false);
});

check("chosen again it is let go; the others stay in their order", () => {
  let fields = toggleApp(toggleApp(EMPTY_SEARCH, LETTERS), BROWSER);
  assert.deepEqual(names(fields), ["Letters", "Browser"]);
  // By its id, whatever it is called by now.
  fields = toggleApp(fields, app("com.example.letters", "Letters 2"));
  assert.deepEqual(names(fields), ["Browser"]);
  assert.deepEqual(windows(chosen(INBOX, FILE, INBOX)), ["Interview.m4a"]);
});

check("an app chosen keeps only its own windows chosen", () => {
  const fields = toggleApp(chosen(INBOX, WEATHER, NO_APP, FILE), LETTERS);
  assert.deepEqual(windows(fields), ["Inbox"]);
  // A second app beside it takes none away.
  assert.deepEqual(windows(toggleApp(fields, BROWSER)), ["Inbox"]);
});

check("an app taken away takes its windows with it", () => {
  let fields = toggleApp(toggleApp(EMPTY_SEARCH, LETTERS), BROWSER);
  fields = toggleWindow(toggleWindow(fields, INBOX), WEATHER);
  assert.deepEqual(windows(toggleApp(fields, LETTERS)), ["Weather"]);
  assert.deepEqual(windows(withoutLastApp(fields)), ["Inbox"]);
  assert.deepEqual(windows(withoutLastApp(withoutLastApp(fields))), []);
});

check("without anything chosen there is nothing to take away", () => {
  assert.equal(withoutLastApp(EMPTY_SEARCH), EMPTY_SEARCH);
  assert.equal(withoutLastWindow(EMPTY_SEARCH), EMPTY_SEARCH);
  // The windows chosen stay where no app was.
  const fields = chosen(INBOX, FILE);
  assert.deepEqual(windows(withoutLastApp(fields)), ["Inbox", "Interview.m4a"]);
  assert.deepEqual(windows(withoutLastWindow(fields)), ["Inbox"]);
});

check("windows of one title in two apps, and a file of it, are three", () => {
  const same: WindowChoice[] = [
    INBOX,
    windowOf(BROWSER, "Inbox"),
    NO_APP,
    { window: { kind: "file", name: "Inbox" }, app_name: null },
  ];
  assert.equal(new Set(same.map(({ window }) => windowId(window))).size, 4);
  assert.notEqual(
    appId({ kind: "id", id: "Mail" }),
    appId({ kind: "name", name: "Mail" }),
  );
});

check("two apps of one name show their ids, no other does", () => {
  const known = (choice: AppChoice): KnownApp => ({ ...choice, count: 1 });
  const ids = idsToTell([
    known(app("com.example.chat", "Chat")),
    known(LETTERS),
    known(app("chat.exe", "Chat")),
  ]);
  assert.deepEqual([...ids.values()], ["com.example.chat", "chat.exe"]);
});

if (failures > 0) process.exit(1);
console.log("placeChoice: ok");
