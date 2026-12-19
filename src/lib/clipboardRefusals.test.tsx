// DanyWhere: what `copy_to_clipboard` answers where it copies nothing, as
// the window says it. Its answers are constants on both sides: this test
// reads Rust's from `src-tauri/src/commands/text_output.rs` and sends each
// through the window's own clipboard (`danyWhereClipboard`), so a constant
// changed on one side only fails here.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import React from "react";
import {
  COPY_REFUSED_FOR_QUIT,
  COPY_REFUSED_FOR_RESTART,
  copyText,
  copyTextTellingFailure,
} from "./clipboard";
import { TextDisplay } from "@/components/ui/TextDisplay";
import { err, mockCommand } from "@/test/bindings-mock";
import { press, raisedNotices, renderPage } from "@/test/render";

const RUST = readFileSync(
  join(import.meta.dir, "../../src-tauri/src/commands/text_output.rs"),
  "utf8",
);

const rustConstant = (name: string): string => {
  const found = RUST.match(new RegExp(`const ${name}: &str = "([^"]*)";`));
  if (!found) throw new Error(`${name} isn't in text_output.rs`);
  return found[1];
};

const RESTART =
  "DanyWhere starts again in a moment. Nothing was copied: copy again once it is back.";
const QUIT = "DanyWhere is quitting. Nothing was copied.";
const FAILED = "Nothing was copied: the clipboard couldn't be written.";

describe("a copy the app refuses", () => {
  test("Rust's answers are the window's", () => {
    expect(rustConstant("COPY_REFUSED_FOR_RESTART")).toBe(
      COPY_REFUSED_FOR_RESTART,
    );
    expect(rustConstant("COPY_REFUSED_FOR_QUIT")).toBe(COPY_REFUSED_FOR_QUIT);
  });

  for (const [name, sentence] of [
    ["COPY_REFUSED_FOR_RESTART", RESTART],
    ["COPY_REFUSED_FOR_QUIT", QUIT],
  ] as const) {
    test(`Rust's ${name} says so once, as a toast`, async () => {
      mockCommand("copyToClipboard", async () => err(rustConstant(name)));
      expect(await copyText("text")).toBe("refused");
      expect(raisedNotices()).toEqual([sentence]);
    });
  }

  test("another answer is a failure the caller tells", async () => {
    mockCommand("copyToClipboard", async () => err("the clipboard is gone"));
    expect(await copyText("text")).toBe("failed");
    expect(raisedNotices()).toEqual([]);
    expect(await copyTextTellingFailure("text")).toBe("failed");
    expect(raisedNotices()).toEqual([FAILED]);
  });
});

describe("a copy button without words of its own", () => {
  test("says that copying failed", async () => {
    mockCommand("copyToClipboard", async () => err("the clipboard is gone"));
    await renderPage(
      <TextDisplay label="Path" description="" value="/tmp" copyable />,
    );
    await press(screen.getByTitle("Copy to clipboard"));
    expect(raisedNotices()).toEqual([FAILED]);
  });
});
