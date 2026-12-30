// DanyWhere: the state the workflow is in, said on the overlay as long as
// it applies (`danywhere_core::circle_sign`): the circle's name, or its
// number in the workflow's picture, or for a moment that rest applies again.
import { describe, expect, test } from "bun:test";
import { act, render } from "@testing-library/react";
import RecordingOverlay from "./RecordingOverlay";
import type { CircleSign } from "@/bindings";
import { emitEvent } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";

const says = async (sign: CircleSign) => {
  await act(async () => {
    emitEvent("circleShown", { sign });
  });
  await act(async () => {
    emitEvent("showOverlay", "circle");
  });
  await settle();
};

const overlay = async () => {
  render(<RecordingOverlay />);
  await settle();
};

const stage = () => document.querySelector(".ov-stage");

describe("the overlay's word on the workflow's state", () => {
  test("the circle's name, and no button to click", async () => {
    await overlay();
    await says({ kind: "named", name: "English" });
    expect(visibleText()).toBe("English");
    expect(document.querySelectorAll("button")).toHaveLength(0);
    expect(rawTextIn()).toEqual([]);
  });

  test("without a name its number, without one that it is another", async () => {
    await overlay();
    await says({ kind: "numbered", number: 2 });
    expect(visibleText()).toBe("State 2");
    await says({ kind: "unnumbered" });
    expect(visibleText()).toBe("Another State");
  });

  test("the next change replaces the text at once, back to rest too", async () => {
    await overlay();
    await says({ kind: "named", name: "English" });
    // The text comes before the overlay is shown again.
    await act(async () => {
      emitEvent("circleShown", { sign: { kind: "named", name: "Letters" } });
    });
    expect(visibleText()).toBe("Letters");
    await says({ kind: "rest" });
    expect(visibleText()).toBe("Back at rest");
  });

  test("a recording that begins meanwhile takes its place", async () => {
    await overlay();
    await says({ kind: "named", name: "English" });
    await act(async () => {
      emitEvent("showOverlay", "recording");
    });
    await settle();
    expect(visibleText()).not.toContain("English");
    expect(document.querySelectorAll(".swave").length).toBeGreaterThan(0);
  });

  test("in a right-to-left language a name keeps its own direction", async () => {
    await switchTestLanguage("he");
    await overlay();
    await says({ kind: "named", name: "English (fast)" });
    expect(stage()?.getAttribute("dir")).toBe("rtl");
    expect(document.querySelector(".swork-label bdi")?.textContent).toBe(
      "English (fast)",
    );
    await says({ kind: "numbered", number: 3 });
    expect(visibleText()).toBe("מצב 3");
  });
});
