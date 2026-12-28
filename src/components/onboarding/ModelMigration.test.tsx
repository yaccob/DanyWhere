// DanyWhere: the models that take an old format's place ran on this computer
// alone, so their successors are chosen for it too (`lib/modelChoice`), also
// where the server in use offers them.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import type { ModelInfo, RetiredModel } from "@/bindings";
import { useModelStore } from "@/stores/modelStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import ModelMigration from "./ModelMigration";
import { useOnboardingStore } from "./onboardingStore";
import { ReplaceModel } from "./StandaloneScreens";

const ULTRA = "parakeet-ultra";
const ultra = modelInfo(ULTRA, "Parakeet Ultra", {
  source: {
    HuggingFace: {
      repo_id: "handy-computer/parakeet-ultra-gguf",
      revision: "main",
    },
  },
});
const OLD = "parakeet-old";
const retired = {
  id: OLD,
  name: "Parakeet Old",
  size_mb: 400,
  replacement_repo: "handy-computer/parakeet-ultra-gguf",
} as unknown as RetiredModel;

/** Presses the screen's last button, which goes on. */
const goOn = async () => {
  const buttons = screen.getAllByRole("button");
  await press(buttons[buttons.length - 1]);
  await settle();
};

const withModels = (models: ModelInfo[]) => {
  mockCommand("getAvailableModels", async () => ok(models));
  mockCommand("getRetiredModels", async () => [retired]);
  mockCommand("deleteRetiredModel", async () => ok(null));
  mockCommand("setActiveModel", async () => ok(null));
  useModelStore.setState({ models, initialized: true, loading: false });
};

describe("what takes an old model's place", () => {
  test("its successor is chosen for this computer", async () => {
    withModels([ultra]);
    await renderPage(
      <ModelMigration
        inUseModelId={OLD}
        onComplete={() => {}}
        onChooseAnother={() => {}}
      />,
    );
    await settle();
    await goOn();
    expect(callsOf("setActiveModel")).toEqual([[`this-computer/${ULTRA}`]]);
  });

  test("and so is another one picked instead", async () => {
    withModels([ultra]);
    useOnboardingStore.getState().reset(false);
    await renderPage(<ReplaceModel onBack={() => {}} onComplete={() => {}} />);
    await settle();
    await goOn();
    expect(callsOf("setActiveModel")).toEqual([[`this-computer/${ULTRA}`]]);
  });
});
