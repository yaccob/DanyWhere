// DanyWhere: what a folded part says beside its title, a provider with a long
// model's name for example, is cut where the row has no room and then shows
// whole when the mouse points at it.
import { describe, expect, test } from "bun:test";
import { fireEvent, render, screen } from "@testing-library/react";
import { CollapsibleGroup, DisclosureRow } from "./Collapsible";
import { withSizes } from "@/test/layout";

const SUMMARY = "OpenRouter · google/gemma-4-26b-it:free";
const folded = { summary: SUMMARY, open: false, onToggle: () => {} };

describe("the summary beside a folded part's title", () => {
  for (const [name, part] of [
    [
      "a row",
      <DisclosureRow key="row" label="Provider" {...folded} children />,
    ],
    [
      "a section",
      <CollapsibleGroup key="group" title="Limits" {...folded} children />,
    ],
  ] as const) {
    test(`${name}: cut off, whole when one points at it`, () => {
      withSizes({ "span.truncate": { scrollWidth: 300, clientWidth: 200 } });
      render(part);
      const summary = screen.getByText(SUMMARY);
      fireEvent.mouseEnter(summary);
      expect(summary.title).toBe(SUMMARY);
    });

    test(`${name}: no title while it fits`, () => {
      withSizes({ "span.truncate": { scrollWidth: 200, clientWidth: 200 } });
      render(part);
      const summary = screen.getByText(SUMMARY);
      fireEvent.mouseEnter(summary);
      expect(summary.hasAttribute("title")).toBe(false);
    });
  }
});
