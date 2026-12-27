// DanyWhere: "Insert" while a language model's answer is waited for
// (`danywhere_core::insert_now`): the backend says when, the overlay shows
// the button beside the ✕ of its post-processing row alone, in both looks,
// and the pill makes room for it.
import { describe, expect, test } from "bun:test";
import { act, render, screen } from "@testing-library/react";
import React from "react";
import RecordingOverlay from "./RecordingOverlay";
import { callsOf, emitEvent } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, settle } from "@/test/render";
import { rawTextIn } from "@/test/visible";
import { expectSame } from "@/test/same";

const show = async (state: string) => {
  await act(async () => {
    emitEvent("showOverlay", state);
  });
  await settle();
};

let turns = 0;
/** The backend's next change of the offer; its number. */
const offered = async (offered: boolean, turn = ++turns) => {
  await act(async () => {
    emitEvent("insertNowOffered", { offered, turn });
  });
  await settle();
  return turn;
};

const work = async (kind: "transcribing" | "polishing") => {
  await act(async () => {
    emitEvent("streamPhaseEvent", { phase: "working", kind });
  });
  await settle();
};

const overlay = async (state: string) => {
  render(<RecordingOverlay />);
  await settle();
  await show(state);
};

const insert = (name = "Insert") => screen.queryByRole("button", { name });
const card = () => document.querySelector<HTMLElement>(".scard")!;

describe("Insert while a language model's answer is waited for", () => {
  test("comes beside the cancel button once it is offered, and goes", async () => {
    await overlay("processing");
    expectSame(insert(), null);
    expect(card().style.width).toBe("");

    await offered(true);
    expect(insert() !== null).toBe(true);
    expect(screen.queryByRole("button", { name: "Cancel" }) !== null).toBe(
      true,
    );
    expect(card().style.width).not.toBe("");
    expect(rawTextIn()).toEqual([]);

    await offered(false);
    expectSame(insert(), null);
    expect(card().style.width).toBe("");
  });

  test("asks for the text without the answer, and cancels nothing", async () => {
    await overlay("processing");
    const turn = await offered(true);
    await press(insert()!);
    expect(callsOf("insertWithoutWaiting")).toEqual([[turn]]);
    expect(callsOf("cancelOperation")).toHaveLength(0);
    expect(callsOf("endRecordingInsertingOnly")).toHaveLength(0);
  });

  test("names the offer that stands, whichever order the changes come in", async () => {
    await overlay("processing");
    const first = await offered(true);
    const second = first + 2;
    turns = second;
    await offered(true, second);
    // The first one's end, late.
    await offered(false, first + 1);
    await press(insert()!);
    expect(callsOf("insertWithoutWaiting")).toEqual([[second]]);
  });

  test("shows in the Live panel while it post-processes, not before", async () => {
    await overlay("streaming");
    await offered(true);
    expectSame(insert(), null);
    await work("transcribing");
    expectSame(insert(), null);
    await work("polishing");
    await press(insert()!);
    expect(callsOf("insertWithoutWaiting")).toHaveLength(1);
  });

  test("shows in no other state of the overlay", async () => {
    await overlay("recording");
    await offered(true);
    for (const state of ["recording", "transcribing", "ready", "circle"]) {
      await show(state);
      expectSame(insert(), null);
    }
  });

  test("stands in the app's language", async () => {
    await switchTestLanguage("de");
    await overlay("processing");
    await offered(true);
    expect(insert("Einfügen") !== null).toBe(true);
  });
});
