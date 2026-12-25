// DanyWhere: a backend that keeps the library of prompts for component
// tests: it adds, changes and deletes them and takes that back, as
// `prompt_library.rs` does, without the profiles' orders (Rust tests those).
import type {
  AppSettings,
  LLMPrompt,
  PromptOrderEntry,
  UpdatedPrompt,
} from "@/bindings";
import { err, mockCommand, ok } from "./bindings-mock";
import { settingsWith } from "./fixtures";
import { setBackendSettings } from "./render";
import { usePromptUndoStore } from "@/stores/promptUndoStore";

/** Gives every "Undo" ten minutes instead of ten seconds, which are over too
 * soon in a run on a busy computer; the answer ends it. */
export const withoutHurry = (): (() => void) =>
  usePromptUndoStore.subscribe(({ notices }) => {
    const later = Date.now() + 600_000;
    if (notices.some(({ expiresAt }) => expiresAt < later - 300_000))
      usePromptUndoStore.setState({
        notices: notices.map((n) => ({ ...n, expiresAt: later + n.id })),
      });
  });

export const promptBackend = (
  library: LLMPrompt[],
  profiles: { id: string; name: string }[],
) => {
  let stored = settingsWith({
    app: { onboarding_completed: true, post_process_prompts: library },
    profiles,
  });
  const prompts = () => stored.post_process_prompts ?? [];
  const change = (next: (now: AppSettings) => AppSettings) => {
    stored = next(stored);
    setBackendSettings(stored);
  };
  const store = (next: LLMPrompt[]) =>
    change((now) => ({ ...now, post_process_prompts: next }));
  const replace = (id: string, by: LLMPrompt) =>
    store(prompts().map((prompt) => (prompt.id === id ? by : prompt)));

  /** Answers the window's commands; again after a test answered one. */
  const answer = () => {
    mockCommand("profilesUsingPrompt", async () => []);
    mockCommand("updatePostProcessPrompt", async (id, name, prompt) => {
      const before = prompts().find((one) => one.id === id);
      if (!before) return err("prompt_not_found");
      const updated: UpdatedPrompt = { before, after: { id, name, prompt } };
      replace(id, updated.after);
      return ok(updated);
    });
    mockCommand("takeBackPromptUpdate", async ({ before }) => {
      replace(before.id, before);
      return ok(null);
    });
    mockCommand("deletePostProcessPrompt", async (id, earlier) => {
      const ids = prompts().map((prompt) => prompt.id);
      const defaults: PromptOrderEntry[] = [];
      // Enough for a test in which only deletings change the order.
      const before = {
        library: earlier?.library ?? ids,
        defaults,
        profiles: {},
      };
      const prompt = prompts().find((one) => one.id === id);
      if (!prompt) return err("prompt_not_found");
      store(prompts().filter((one) => one !== prompt));
      return ok({ prompt, before });
    });
    mockCommand("restorePostProcessPrompt", async ({ prompt, before }) => {
      const place = (id: string) => before.library.indexOf(id);
      store([...prompts(), prompt].sort((a, b) => place(a.id) - place(b.id)));
      return ok(null);
    });
  };

  return {
    settings: () => stored,
    texts: () => prompts().map((prompt) => prompt.prompt),
    library: prompts,
    change,
    answer,
  };
};
