// DanyWhere: an entry whose dictation had text pieces shows, under its
// text, each part it was made of with where it came from: what was spoken,
// and each piece with its application.
import { describe, expect, test } from "bun:test";
import { render } from "@testing-library/react";
import React from "react";
import type { EntryPart } from "@/bindings";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn, visibleText } from "@/test/visible";
import { TextPartsLine } from "./TextPartsLine";

const PARTS: EntryPart[] = [
  { spoken: false, app: "Mail", text: "Können wir das Treffen verschieben?" },
  { spoken: true, app: null, text: "bei mir geht das" },
  { spoken: false, app: null, text: "Gruß, Tom" },
];

const items = () =>
  Array.from(document.querySelectorAll<HTMLElement>("li")).map((item) =>
    visibleText(item).trim(),
  );

describe("the parts of an entry's text", () => {
  test("each with where it came from, in their order", () => {
    render(<TextPartsLine parts={PARTS} />);
    expect(visibleText(document.body)).toContain("Made of these parts:");
    expect(items()).toEqual([
      "Selected in Mail: Können wir das Treffen verschieben?",
      "Spoken: bei mir geht das",
      "Selected: Gruß, Tom",
    ]);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("nothing without parts", () => {
    render(<TextPartsLine parts={[]} />);
    expect(visibleText(document.body).trim()).toBe("");
    render(<TextPartsLine parts={undefined} />);
    expect(visibleText(document.body).trim()).toBe("");
  });

  test("in the user's language", async () => {
    await switchTestLanguage("de");
    render(<TextPartsLine parts={PARTS} />);
    expect(items()).toEqual([
      "Markiert in Mail: Können wir das Treffen verschieben?",
      "Gesprochen: bei mir geht das",
      "Markiert: Gruß, Tom",
    ]);
  });
});
