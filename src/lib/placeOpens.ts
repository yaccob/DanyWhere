// DanyWhere: what opens at a place once its window shows it: the setup's
// questions, a new sign-in, a collected piece, a chapter of the manual. A
// button in this window asks for it with the place (`openLocation`), one in
// the other window over the backend (`PlaceOpens` of `danywhere_core::places`).
import type { PlaceOpens } from "@/bindings";
import { useCollectedPieceRequest } from "@/stores/collectedPieceRequest";
import {
  signInIntentOf,
  usePostProcessSetupStore,
} from "@/stores/postProcessSetupStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { useSetupScreens } from "@/stores/setupScreensStore";

/** With a collected piece, which only the backend asks for. */
export type Opens = PlaceOpens | { kind: "piece"; value: string };

/** The settings are read: a window made for this has none yet. */
const settingsRead = async () => {
  if (useSettingsStore.getState().settings === null)
    await useSettingsStore.getState().initialize();
};

const openQuestions = async () => {
  const setup = usePostProcessSetupStore.getState();
  if (setup.answers === null) {
    // "Keep the current setup" brings back what is there before the
    // questions, which the page hasn't read yet.
    await settingsRead();
    setup.hydrate(
      useSettingsStore.getState().settings?.post_process_setup ?? {},
    );
    await setup.loadStatus();
  }
  setup.openQuestions();
};

const signInAgain = async (provider: "chatgpt" | "openrouter") => {
  await settingsRead();
  const setup = usePostProcessSetupStore.getState();
  // OpenRouter for the way the answers chose (free, or only with credit), as
  // kept in the settings before the setup's page has read them; ChatGPT has
  // no such ways.
  await setup.startSignIn(
    provider,
    provider === "openrouter"
      ? signInIntentOf(
          setup.answers ??
            useSettingsStore.getState().settings?.post_process_setup?.answers,
        )
      : null,
  );
};

export const runOpens = (opens: Opens): void => {
  switch (opens.kind) {
    case "post_process_questions":
      void openQuestions();
      return;
    case "sign_in_again":
      void signInAgain(opens.value);
      return;
    case "piece":
      useCollectedPieceRequest.getState().request(opens.value);
      return;
    case "setup_preview":
    case "run_setup":
    case "run_model_migration":
      useSetupScreens.setState({ asked: opens });
      return;
    case "manual_chapter":
    case "manual_search":
    // The place itself names it.
  }
};
