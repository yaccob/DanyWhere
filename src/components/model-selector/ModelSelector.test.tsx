// DanyWhere: the footer's list of speech models names the place too (680 a),
// and a download changes no choice's place.
import { describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import type { ModelPlaces } from "@/bindings";
import { useModelStore } from "@/stores/modelStore";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { rawTextIn } from "@/test/visible";
import ModelSelector from "./ModelSelector";

const ULTRA = "parakeet-ultra";
const TURBO = "whisper-turbo";
const HERE = `this-computer/${ULTRA}`;

/** `offered`: the server's models; `null`: no server is in use, "away": it
 * is, and nobody knows what it offers now. */
const show = async (chosen: string, offered: string[] | null | "away") => {
  let current = chosen;
  mockCommand("getAvailableModels", () =>
    ok([modelInfo(ULTRA, "Parakeet Ultra"), modelInfo(TURBO, "Turbo")]),
  );
  mockCommand("getCurrentModel", () => ok(current));
  mockCommand("setActiveModel", (id: string) => {
    current = id;
    return ok(null);
  });
  mockCommand("isRecording", async () => false);
  const places: ModelPlaces = {
    place: null,
    text_to: [],
    server: offered && {
      own_service: true,
      name: "x",
      models: offered === "away" ? null : offered,
      down: null,
    },
    not_offered: false,
    server_only: [],
  };
  mockCommand("getModelPlaces", async () => places);
  await useModelStore.getState().initialize();
  await act(async () => {
    await useModelStore.getState().loadModels();
    await useModelStore.getState().loadCurrentModel();
  });
  const page = await renderPage(<ModelSelector />);
  await settle();
  return page;
};

const open = async () => {
  await press(screen.getAllByRole("button")[0]);
  await settle();
};

/** The list's lines, by their first words, with whether each is active. */
const lines = () =>
  screen
    .getAllByRole("button")
    .slice(1)
    .map((line) => [
      line.querySelector(".text-sm")?.textContent ?? "",
      (line.textContent ?? "").includes("Active"),
    ]);

describe("the footer's list of speech models", () => {
  test("a model the server offers too stands once for each place, one of them active", async () => {
    await show(HERE, [ULTRA]);
    await open();
    expect(lines()).toEqual([
      ["Parakeet Ultra (on the server)", false],
      ["Parakeet Ultra (on this computer)", true],
      ["Turbo", false],
    ]);
    expect(rawTextIn()).toEqual([]);
    await press(screen.getByText("Parakeet Ultra (on the server)"));
    expect(callsOf("setActiveModel")).toEqual([[ULTRA]]);
  });

  test("the name on the button is the model's, never the stored choice", async () => {
    await show(HERE, null);
    expect(document.body.textContent).not.toContain("this-computer");
  });

  test("a model alone here is taken for this computer", async () => {
    await show(ULTRA, []);
    await open();
    await press(screen.getByText("Turbo"));
    expect(callsOf("setActiveModel")).toEqual([[`this-computer/${TURBO}`]]);
  });

  test("one for this computer that doesn't load stays chosen in the list, as the app keeps it", async () => {
    await show(ULTRA, [ULTRA]);
    mockCommand("setActiveModel", (id: string) => {
      mockCommand("getCurrentModel", () => ok(id));
      return err("the model doesn't load");
    });
    await open();
    await press(screen.getByText("Parakeet Ultra (on this computer)"));
    await settle();
    expect(useModelStore.getState().currentModel).toBe(HERE);
  });

  const downloaded = async (id: string) => {
    await act(async () => {
      emitEvent("modelDownloadComplete", id);
      await new Promise((resolve) => setTimeout(resolve, 700));
    });
    await settle();
  };

  test("a download of the chosen model leaves its place", async () => {
    await show(HERE, [ULTRA]);
    await downloaded(ULTRA);
    expect(callsOf("setActiveModel")).toEqual([]);
  });

  test("a download of a model the server offers leaves the choice", async () => {
    await show(`this-computer/${TURBO}`, [ULTRA]);
    await downloaded(ULTRA);
    expect(callsOf("setActiveModel")).toEqual([]);
  });

  test("a download of any other model is taken as before", async () => {
    await show(HERE, [ULTRA]);
    await downloaded(TURBO);
    expect(callsOf("setActiveModel")).toEqual([[`this-computer/${TURBO}`]]);
  });

  test("a download never takes the choice from the server's line", async () => {
    for (const offered of [[ULTRA], [], "away" as const]) {
      const { unmount } = await show(ULTRA, offered);
      await downloaded(TURBO);
      expect(callsOf("setActiveModel")).toEqual([]);
      unmount();
    }
    // Without a server there is no such line.
    await show(ULTRA, null);
    await downloaded(TURBO);
    expect(callsOf("setActiveModel")).toEqual([[`this-computer/${TURBO}`]]);
  });
});
