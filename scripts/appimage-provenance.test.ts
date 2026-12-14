// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/appimage-provenance.test.ts
//
// What the notices say about the AppImages the library list was made from.
// Since 0.9.9 the release's AppImages are built on the project's own build
// machines, GitHub's runner is only the way back, and a list may be made from
// such a build too: the sentence has to say which build it was, and must not
// promise that a later AppImage differs only by newer updates (0.9.9's carried
// older ones of krb5 and ncurses, and lacked four GStreamer plugins).
import assert from "node:assert/strict";
import { appImageListSentence } from "./appimage-provenance";

let failures = 0;
function check(name: string, body: () => void) {
  try {
    body();
    console.log(`ok     ${name}`);
  } catch (error) {
    failures += 1;
    console.log(
      `FAILED ${name}\n       ${String((error as Error).message).replace(/\n/g, "\n       ")}`,
    );
  }
}

const commit = "2c49d074e47a4d5a15bbfdd0f99c8b2e33a40f6f";

check("a release's AppImages: names the release", () => {
  const sentence = appImageListSentence("0.9.10");
  assert.match(
    sentence,
    /This list was made from the AppImages of DanyWhere 0\.9\.10;/,
  );
});

check(
  "a workflow run on GitHub: names the run, the workflow and the commit",
  () => {
    const sentence = appImageListSentence("0.9.6", {
      workflow: "Build Test",
      run: 48821789130,
      commit: "abd3865a4cd306f61378563f5cb22203ab9e40c3",
    });
    assert.match(
      sentence,
      /run 48821789130 of the workflow "Build Test" in DanyWhere's repository on GitHub, at commit abd3865a\)/,
    );
  },
);

// A build on the project's own machines: one run per architecture, no workflow.
const own = {
  runs: {
    arm64: "20261214-095026-release-linux",
    amd64: "20261214-110000-release-linux",
  },
  commit,
} as unknown as Parameters<typeof appImageListSentence>[1];

check(
  "a build on the project's own machines: says so, with each architecture's run and the commit",
  () => {
    const sentence = appImageListSentence("0.9.9", own);
    assert.match(
      sentence,
      /AppImages that a test build of DanyWhere 0\.9\.9 produced on the project's own build machines/,
    );
    assert.match(sentence, /run 20261214-095026-release-linux for arm64/);
    assert.match(sentence, /run 20261214-110000-release-linux for amd64/);
    assert.match(sentence, /at commit 2c49d074\)/);
  },
);

check(
  "a build on the project's own machines: names no workflow and no GitHub",
  () => {
    const sentence = appImageListSentence("0.9.9", own);
    assert.doesNotMatch(sentence, /GitHub|workflow|undefined/);
  },
);

check(
  "a build on the project's own machines with one architecture: names that one alone",
  () => {
    const one = {
      runs: { arm64: "20261214-095026-release-linux" },
      commit,
    } as unknown as Parameters<typeof appImageListSentence>[1];
    const sentence = appImageListSentence("0.9.9", one);
    assert.match(
      sentence,
      /\(run 20261214-095026-release-linux for arm64 of its Linux release recipe, at commit 2c49d074\)/,
    );
  },
);

for (const [name, build] of [
  ["a release's AppImages", undefined],
  ["a workflow run", { workflow: "Build Test", run: 48821789130, commit }],
  ["the project's own machines", own],
] as const) {
  check(
    `${name}: a later AppImage may hold other updates, not only newer ones`,
    () => {
      const sentence = appImageListSentence("0.9.9", build);
      assert.doesNotMatch(sentence, /newer/);
      assert.match(
        sentence,
        /an AppImage built at another time or on another machine may hold other Ubuntu updates of the same packages until the list is made again\.$/,
      );
    },
  );
}

if (failures > 0) {
  console.log(`${failures} failed`);
  process.exit(1);
}
console.log("all passed");
