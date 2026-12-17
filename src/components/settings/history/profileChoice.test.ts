import assert from "node:assert/strict";
import {
  choiceOfValue,
  profileNameNow,
  profileOptions,
  valueOfChoice,
  type ProfileWords,
} from "./profileChoice";

let failures = 0;
const check = (name: string, run: () => void) => {
  try {
    run();
  } catch (error) {
    failures += 1;
    console.error(`FAILED: ${name}\n  ${(error as Error).message}`);
  }
};

const WORK = "profile_1795300000001";
const MAIL = "profile_1795300000002";
const MAIL_AGAIN = "profile_1795300000003";
const OLD = "profile_1795300000004";

const words: ProfileWords = {
  defaults: "Defaults",
  without: "No profile",
  unnamed: "Unnamed profile",
  deleted: (name) => `${name} (deleted)`,
  deletedOn: (name, date) => `${name} (deleted, last used ${date})`,
  renamed: (now, then) => `${now} (${then})`,
};
const date = (at: number) => `day ${at}`;

const today = [
  { id: WORK, name: "Work" },
  { id: MAIL_AGAIN, name: "Mail" },
];

const labels = (options: { label: string }[]) => options.map((o) => o.label);

check("the defaults, today's profiles, the deleted ones, then none", () => {
  const known = [
    { id: MAIL_AGAIN, name: "Mail", last_at: 50 },
    { id: "default", name: "", last_at: 40 },
    { id: WORK, name: "Job", last_at: 30 },
    { id: MAIL, name: "Mail", last_at: 20 },
  ];
  assert.deepEqual(labels(profileOptions(today, known, [], words, date)), [
    "Defaults",
    "Work",
    "Mail",
    "Mail (deleted)",
    "No profile",
  ]);
});

check("each option carries its choice by id, and its value reads back", () => {
  const known = [{ id: MAIL, name: "Mail", last_at: 20 }];
  const options = profileOptions(today, known, [], words, date);
  assert.deepEqual(
    options.map((o) => o.choice),
    [
      { kind: "profile", id: "default" },
      { kind: "profile", id: WORK },
      { kind: "profile", id: MAIL_AGAIN },
      { kind: "profile", id: MAIL },
      { kind: "without" },
    ],
  );
  for (const option of options) {
    assert.equal(option.value, valueOfChoice(option.choice));
    assert.deepEqual(choiceOfValue(option.value), option.choice);
  }
  assert.equal(valueOfChoice(null), "");
  assert.equal(choiceOfValue(""), null);
  assert.equal(choiceOfValue("nonsense"), null);
});

check(
  "two deleted profiles of one name are told apart by their last day",
  () => {
    const known = [
      { id: MAIL, name: "Mail", last_at: 20 },
      { id: OLD, name: "Mail", last_at: 10 },
      { id: "profile_1795300000005", name: "Notes", last_at: 5 },
    ];
    assert.deepEqual(labels(profileOptions([], known, [], words, date)), [
      "Defaults",
      "Mail (deleted, last used day 20)",
      "Mail (deleted, last used day 10)",
      "Notes (deleted)",
      "No profile",
    ]);
  },
);

check("a deleted profile without a name is named as such", () => {
  const known = [{ id: OLD, name: " ", last_at: 10 }];
  assert.deepEqual(labels(profileOptions([], known, [], words, date)), [
    "Defaults",
    "Unnamed profile (deleted)",
    "No profile",
  ]);
});

check("a profile chosen and then deleted stays, as deleted", () => {
  // No entry names it yet: what the window remembers of it keeps it.
  const remembered = [{ id: WORK, name: "Work", last_at: 0 }];
  const after = profileOptions(
    [{ id: MAIL_AGAIN, name: "Mail" }],
    [],
    remembered,
    words,
    date,
  );
  assert.deepEqual(labels(after), [
    "Defaults",
    "Mail",
    "Work (deleted)",
    "No profile",
  ]);
  // While it still exists, it is today's.
  assert.deepEqual(labels(profileOptions(today, [], remembered, words, date)), [
    "Defaults",
    "Work",
    "Mail",
    "No profile",
  ]);
});

check("settings not loaded yet call nothing deleted", () => {
  const known = [{ id: MAIL, name: "Mail", last_at: 20 }];
  assert.deepEqual(labels(profileOptions(null, known, [], words, date)), [
    "Defaults",
    "Mail",
    "No profile",
  ]);
});

check("the line of a version names the profile as it is called today", () => {
  assert.equal(
    profileNameNow({ id: WORK, name: "Work" }, today, words),
    "Work",
  );
  assert.equal(
    profileNameNow({ id: WORK, name: "Job" }, today, words),
    "Work (Job)",
  );
  // A name kept empty, or the same up to spaces, isn't repeated.
  assert.equal(profileNameNow({ id: WORK, name: "" }, today, words), "Work");
  assert.equal(
    profileNameNow({ id: WORK, name: " Work " }, today, words),
    "Work",
  );
  assert.equal(
    profileNameNow({ id: MAIL, name: "Mail" }, today, words),
    "Mail (deleted)",
  );
  assert.equal(
    profileNameNow({ id: MAIL, name: "" }, today, words),
    "Unnamed profile (deleted)",
  );
  assert.equal(
    profileNameNow({ id: "default", name: "" }, today, words),
    "Defaults",
  );
  assert.equal(
    profileNameNow({ id: "default", name: "Standard" }, today, words),
    "Defaults",
  );
  assert.equal(profileNameNow({ id: MAIL, name: "Mail" }, null, words), "Mail");
});

if (failures > 0) {
  console.error(`${failures} failed`);
  process.exit(1);
}
console.log("profileChoice: all passed");
